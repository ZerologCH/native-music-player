//! Desktop `eframe::App` shell and unified application controller for
//! ZeroLog Native Music Player (`native-music-player`).
//!
//! Coordinates [`nmp_ui::AppViewModel`], [`nmp_core::PlayerActor`],
//! [`nmp_audio::AudioEngine`], [`nmp_storage::Storage`],
//! [`nmp_providers::ProviderRegistry`], [`nmp_auth::TokenStore`],
//! [`nmp_gpu`] (adapter diagnostics, bounded texture cache, render-on-demand
//! repaint policy), and [`nmp_platform`] (single-instance lock, OS media
//! session bridge, strict HTTPS external opener).
//!
//! Design invariants enforced on every frame and action:
//! - **Zero telemetry & zero startup network calls.**
//! - **Never autoplays** on application restart or provider switch.
//! - **Instant layout switching** (`Library`, `Discovery`, `Classic`) via
//!   UI buttons or `Ctrl+1/2/3` / `Alt+1/2/3` preserving playback, queue,
//!   position, and search query.
//! - **Strict DSP policy gating**: 10-band EQ and ReplayGain are permitted
//!   only for approved local/self-hosted native playback and are strictly
//!   bypassed/disabled for commercial external providers (e.g., Spotify,
//!   YouTube Music, Apple Music, Bandcamp).
//! - **Honest capability & compliance banners** for blocked, approval-gated,
//!   and external-only providers.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use egui::{Key, Modifiers};
#[cfg(feature = "cpal-output")]
use nmp_audio::CpalAudioOutput;
use nmp_audio::{
    AudioDeviceInfo, AudioEngine, AudioError, AudioFormat, AudioOutputBackend, NullAudioOutput,
    PlaybackPolicyContext, EQ_BAND_COUNT, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB,
};
#[cfg(feature = "os-keyring")]
use nmp_auth::OsKeyringTokenStore;
use nmp_auth::{MemoryTokenStore, TokenStore};
use nmp_core::{
    AccountId, CapabilitySet, LayoutMode, MultiServicePolicy, PlaybackBackend, PlaybackSource,
    PlayerActor, PlayerCommand, PlayerEvent, PlayerState, PolicyGate, PolicyStatus, ProviderId,
    Track, TrackRef,
};
use nmp_gpu::{
    AdapterInfoSummary, GpuDiagnostics, GpuPreference, RepaintDecision, RepaintPolicy, TextureCache,
};
use nmp_platform::{
    default_media_session, open_external_https_url, validate_external_https_url, MediaMetadata,
    MediaPlaybackStatus, MediaSessionBridge, NoopMediaSession, SingleInstanceGuard, TrayConfig,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::youtube::{
    YouTubeMusicProvider, YouTubeOptInConfig, DEFAULT_YT_RESOLVER_BINARY,
};
use nmp_providers::{MusicProvider, PageRequest, ProviderRegistry};
use nmp_storage::{AppSettings, PlaybackSession, Storage};
use nmp_ui::{
    apply_theme, next_repeat_mode, render_app, AppViewModel, NavSection, ProviderAccountView,
    UiAction,
};

/// Upper bound on tracks loaded into the active view-model slice from SQLite.
const MAX_VIEW_TRACKS: usize = 50_000;

/// Maximum frames rendered per UI pump slice (~100 ms at 48 kHz) so frame time stays low.
const MAX_PUMP_FRAMES_PER_TICK: usize = 4_800;

/// Desktop audio output backend selecting real OS audio (`cpal-output` feature)
/// with automatic fallback to [`NullAudioOutput`] on headless systems.
pub enum DesktopAudioOutput {
    Null(NullAudioOutput),
    #[cfg(feature = "cpal-output")]
    Cpal(CpalAudioOutput),
}

impl DesktopAudioOutput {
    /// Creates the preferred audio output backend for desktop execution.
    ///
    /// When compiled with the `cpal-output` feature, initializes [`CpalAudioOutput`]
    /// and falls back cleanly to [`NullAudioOutput`] if the host lacks audio hardware.
    #[must_use]
    pub fn default_for_desktop() -> Self {
        #[cfg(feature = "cpal-output")]
        {
            match CpalAudioOutput::new(AudioFormat::default()) {
                Ok(output) => return Self::Cpal(output),
                Err(err) => {
                    tracing::warn!(
                        error = %err,
                        "CPAL audio backend unavailable; falling back to null audio output"
                    );
                }
            }
        }
        Self::null()
    }

    /// Creates a deterministic headless [`NullAudioOutput`] backend.
    #[must_use]
    pub fn null() -> Self {
        Self::Null(NullAudioOutput::default())
    }
}

impl AudioOutputBackend for DesktopAudioOutput {
    fn name(&self) -> &str {
        match self {
            Self::Null(inner) => inner.name(),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.name(),
        }
    }

    fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        match self {
            Self::Null(inner) => inner.list_devices(),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.list_devices(),
        }
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError> {
        match self {
            Self::Null(inner) => inner.write_samples(samples),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.write_samples(samples),
        }
    }

    fn current_format(&self) -> AudioFormat {
        match self {
            Self::Null(inner) => inner.current_format(),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.current_format(),
        }
    }

    fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError> {
        match self {
            Self::Null(inner) => inner.set_format(format),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.set_format(format),
        }
    }

    fn flush(&mut self) -> Result<(), AudioError> {
        match self {
            Self::Null(inner) => inner.flush(),
            #[cfg(feature = "cpal-output")]
            Self::Cpal(inner) => inner.flush(),
        }
    }
}

/// Parses a persisted settings string into a [`GpuPreference`], defaulting safely to
/// [`GpuPreference::Auto`] (low-power iGPU-first).
#[must_use]
pub fn parse_gpu_preference(raw: &str) -> GpuPreference {
    match raw.trim().to_ascii_lowercase().as_str() {
        "integrated" => GpuPreference::Integrated,
        "high_performance" => GpuPreference::HighPerformance,
        "software_fallback" => GpuPreference::SoftwareFallback,
        _ => GpuPreference::Auto,
    }
}

/// Resolves the default user music directory if one exists on disk.
///
/// Checks `NMP_MUSIC_DIR` first, then `$HOME/Music` (Unix) or `%USERPROFILE%\Music` (Windows).
/// Never performs network I/O or creates directories.
#[must_use]
pub fn default_music_dir() -> Option<PathBuf> {
    if let Some(env_dir) = std::env::var_os("NMP_MUSIC_DIR") {
        let candidate = PathBuf::from(env_dir);
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    #[cfg(unix)]
    if let Some(home) = std::env::var_os("HOME") {
        let candidate = PathBuf::from(home).join("Music");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    #[cfg(windows)]
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let candidate = PathBuf::from(profile).join("Music");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }

    None
}

/// Builds the default credential store (`OsKeyringTokenStore` when `os-keyring` feature is
/// enabled, otherwise in-memory [`MemoryTokenStore`]).
fn build_default_token_store() -> Box<dyn TokenStore> {
    #[cfg(feature = "os-keyring")]
    {
        Box::new(OsKeyringTokenStore::new())
    }
    #[cfg(not(feature = "os-keyring"))]
    {
        Box::new(MemoryTokenStore::new())
    }
}

/// Primary desktop application shell implementing [`eframe::App`].
pub struct NativeMusicPlayerApp {
    vm: AppViewModel,
    actor: PlayerActor,
    audio: AudioEngine<DesktopAudioOutput>,
    storage: Storage,
    registry: ProviderRegistry,
    local_provider: Option<Arc<LocalProvider>>,
    youtube_provider: Option<Arc<YouTubeMusicProvider>>,
    token_store: Box<dyn TokenStore>,
    media_session: Box<dyn MediaSessionBridge>,
    texture_cache: TextureCache,
    repaint_policy: RepaintPolicy,
    settings: AppSettings,
    tray_config: TrayConfig,
    started_at: Instant,
    last_audio_pump: Option<Instant>,
    local_scan_root: Option<PathBuf>,
    allow_external_browser_launch: bool,
    runtime: tokio::runtime::Runtime,
    _single_instance: Option<SingleInstanceGuard>,
}

impl NativeMusicPlayerApp {
    /// Initializes the full desktop GUI shell from an [`eframe::CreationContext`].
    ///
    /// Performs zero network calls and zero telemetry. Captures the live `wgpu`
    /// adapter diagnostics directly from `cc.wgpu_render_state` when available.
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
    ) -> Result<Self> {
        let settings = storage
            .load_settings()
            .context("failed to load application settings")?;
        let gpu_pref = parse_gpu_preference(&settings.gpu_preference);

        let texture_cache = TextureCache::default();
        let repaint_policy = RepaintPolicy::new();

        let gpu_diagnostics = if let Some(render_state) = &cc.wgpu_render_state {
            let selected = AdapterInfoSummary::from(render_state.adapter.get_info());
            #[cfg(not(target_arch = "wasm32"))]
            let available: Vec<AdapterInfoSummary> = render_state
                .available_adapters
                .iter()
                .map(|a| AdapterInfoSummary::from(a.get_info()))
                .collect();
            #[cfg(target_arch = "wasm32")]
            let available = vec![selected.clone()];

            let available_adapters = if available.is_empty() {
                vec![selected.clone()]
            } else {
                available
            };

            let mut diag = GpuDiagnostics::from_components(
                gpu_pref,
                available_adapters,
                &texture_cache,
                &repaint_policy,
            );
            diag.selected_adapter = Some(selected);
            diag
        } else {
            GpuDiagnostics::probe_live(gpu_pref, &texture_cache, &repaint_policy)
        };

        let app = Self::init_internal(
            storage,
            settings,
            DesktopAudioOutput::default_for_desktop(),
            build_default_token_store(),
            default_media_session(),
            texture_cache,
            repaint_policy,
            gpu_diagnostics,
            single_instance,
            initial_music_dir,
            true,
        )?;

        apply_theme(
            &cc.egui_ctx,
            app.vm.theme,
            app.vm.layout,
            app.vm.density,
            app.vm.font_scale,
        );

        Ok(app)
    }

    /// Initializes the application controller completely headless without requiring
    /// a display server, audio hardware, or OS keyring.
    #[allow(dead_code)]
    pub fn new_headless(storage: Storage) -> Result<Self> {
        let settings = storage
            .load_settings()
            .context("failed to load application settings")?;
        let gpu_pref = parse_gpu_preference(&settings.gpu_preference);

        let texture_cache = TextureCache::default();
        let repaint_policy = RepaintPolicy::new();
        let gpu_diagnostics =
            GpuDiagnostics::from_components(gpu_pref, Vec::new(), &texture_cache, &repaint_policy);

        Self::init_internal(
            storage,
            settings,
            DesktopAudioOutput::null(),
            Box::new(MemoryTokenStore::new()),
            Box::new(NoopMediaSession::new()),
            texture_cache,
            repaint_policy,
            gpu_diagnostics,
            None,
            None,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn init_internal(
        storage: Storage,
        settings: AppSettings,
        audio_output: DesktopAudioOutput,
        token_store: Box<dyn TokenStore>,
        media_session: Box<dyn MediaSessionBridge>,
        texture_cache: TextureCache,
        repaint_policy: RepaintPolicy,
        gpu_diagnostics: GpuDiagnostics,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
        allow_external_browser_launch: bool,
    ) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .context("failed to initialize local async runtime")?;

        let mut registry = ProviderRegistry::with_default_providers();
        let local_provider = if registry.contains(ProviderId::Local) {
            let local = Arc::new(LocalProvider::new_default());
            registry.register(Arc::clone(&local) as Arc<dyn MusicProvider>);
            Some(local)
        } else {
            None
        };
        let youtube_provider = if registry.contains(ProviderId::YouTubeMusic) {
            let yt = Arc::new(YouTubeMusicProvider::new_default());
            registry.register(Arc::clone(&yt) as Arc<dyn MusicProvider>);
            Some(yt)
        } else {
            None
        };

        let initial_provider = if registry.contains(ProviderId::Local) {
            ProviderId::Local
        } else {
            registry
                .provider_ids()
                .first()
                .copied()
                .unwrap_or(ProviderId::Spotify)
        };
        let initial_account = AccountId::local_default();

        let tray_config = TrayConfig {
            enabled: settings.minimize_to_tray,
            minimize_to_tray: settings.minimize_to_tray,
        };

        let mut actor = PlayerActor::new();
        let initial_gate = registry
            .policy_gate(initial_provider)
            .unwrap_or_else(|| PolicyGate::default_for(initial_provider));
        let _ = actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider: initial_provider,
                account: initial_account.clone(),
            },
            &initial_gate,
        );
        let _ = actor.apply_command(PlayerCommand::SetVolume(settings.volume), &initial_gate);
        if settings.muted {
            let _ = actor.apply_command(PlayerCommand::ToggleMute, &initial_gate);
        }

        let mut audio = AudioEngine::new(audio_output);
        audio.set_volume(settings.volume);
        audio.set_muted(settings.muted);
        audio.eq_mut().set_gains(settings.eq_gains_db);

        let accounts = build_provider_account_views(&registry, &storage);

        let vm = AppViewModel {
            layout: settings.layout_mode,
            theme: settings.theme,
            density: settings.density,
            font_scale: settings.font_scale,
            sidebar_width: settings.sidebar_width,
            show_queue: settings.show_queue,
            active_section: NavSection::Home,
            active_provider: initial_provider,
            search_query: String::new(),
            tracks: Vec::new(),
            playlists: Vec::new(),
            queue: Vec::new(),
            current_track: None,
            player_state: PlayerState::Idle,
            position_ms: 0,
            duration_ms: 0,
            volume: settings.volume,
            muted: settings.muted,
            shuffle: false,
            repeat: actor.queue().repeat_mode(),
            eq_enabled: false,
            eq_gains_db: settings.eq_gains_db,
            replay_gain_enabled: false,
            accounts,
            gpu_diagnostics,
            status_banner: None,
            youtube_opt_in_enabled: false,
            youtube_opt_in_risk_checked: false,
            youtube_resolver_binary: DEFAULT_YT_RESOLVER_BINARY.to_string(),
        };

        let mut app = Self {
            vm,
            actor,
            audio,
            storage,
            registry,
            local_provider,
            youtube_provider,
            token_store,
            media_session,
            texture_cache,
            repaint_policy,
            settings,
            tray_config,
            started_at: Instant::now(),
            last_audio_pump: None,
            local_scan_root: initial_music_dir.clone(),
            allow_external_browser_launch,
            runtime,
            _single_instance: single_instance,
        };

        // Enforce DSP policy for the initial active provider.
        app.sync_dsp_policy_to_engine();

        // Load persisted library metadata for the active provider (zero network calls).
        app.reload_active_provider_library();

        // Optional explicit --music-dir local scan on startup (local filesystem only).
        if let Some(dir) = initial_music_dir {
            if app.local_provider.is_some() {
                app.scan_local_directory(&dir);
            }
        }

        // Restore persisted playback session WITHOUT autoplaying.
        app.restore_saved_session();

        // Display honest compliance banner if the active provider is blocked/restricted.
        app.update_provider_policy_banner();

        Ok(app)
    }

    /// Read-only view of the unified [`AppViewModel`].
    #[allow(dead_code)]
    #[must_use]
    pub fn view_model(&self) -> &AppViewModel {
        &self.vm
    }

    /// Mutable access to the unified [`AppViewModel`] (intended for tests and inspection).
    #[allow(dead_code)]
    pub fn view_model_mut(&mut self) -> &mut AppViewModel {
        &mut self.vm
    }

    /// Read-only reference to the deterministic [`PlayerActor`].
    #[allow(dead_code)]
    #[must_use]
    pub fn player_actor(&self) -> &PlayerActor {
        &self.actor
    }

    /// Read-only reference to the [`AudioEngine`].
    #[allow(dead_code)]
    #[must_use]
    pub fn audio_engine(&self) -> &AudioEngine<DesktopAudioOutput> {
        &self.audio
    }

    /// Read-only reference to the SQLite [`Storage`].
    #[allow(dead_code)]
    #[must_use]
    pub fn storage(&self) -> &Storage {
        &self.storage
    }

    /// Read-only reference to the static [`ProviderRegistry`].
    #[allow(dead_code)]
    #[must_use]
    pub fn registry(&self) -> &ProviderRegistry {
        &self.registry
    }

    /// Read-only reference to the current [`TrayConfig`].
    #[allow(dead_code)]
    #[must_use]
    pub fn tray_config(&self) -> &TrayConfig {
        &self.tray_config
    }

    /// Configures the root directory used by [`UiAction::ScanLocalFolder`].
    #[allow(dead_code)]
    pub fn set_local_scan_root(&mut self, root: Option<PathBuf>) {
        self.local_scan_root = root;
    }

    /// Scans a local music folder into [`LocalProvider`] and persists metadata into SQLite.
    pub fn scan_local_directory(&mut self, dir: &Path) -> usize {
        let Some(local) = self.local_provider.clone() else {
            self.vm.status_banner = Some(
                "Local library scanning is unavailable in this build configuration.".to_string(),
            );
            return 0;
        };

        match local.scan_directory(dir) {
            Ok(scanned) => {
                let tracks = self.collect_local_tracks(&local);
                let playlists = self.collect_local_playlists(&local);

                if !tracks.is_empty() {
                    if let Err(err) = self.storage.upsert_tracks(&tracks) {
                        tracing::warn!(error = %err, "failed to persist scanned local tracks");
                    }
                }
                for playlist in &playlists {
                    if let Err(err) = self.storage.upsert_playlist(playlist) {
                        tracing::warn!(
                            playlist = %playlist.name,
                            error = %err,
                            "failed to persist scanned local playlist"
                        );
                    }
                }

                if self.vm.active_provider == ProviderId::Local {
                    self.reload_active_provider_library();
                }

                self.vm.status_banner = Some(format!(
                    "Scanned {scanned} local audio file(s) from {}.",
                    dir.display()
                ));
                scanned
            }
            Err(err) => {
                self.vm.status_banner = Some(format!("Local folder scan failed: {err}"));
                0
            }
        }
    }

    /// Enables or disables ReplayGain with strict DSP policy enforcement.
    pub fn set_replay_gain_enabled(&mut self, enabled: bool) {
        if enabled && !self.is_dsp_allowed_for_active() {
            let policy = self.active_policy_gate();
            self.audio.replay_gain_mut().enabled = false;
            self.vm.replay_gain_enabled = false;
            self.vm.status_banner = Some(format!(
                "ReplayGain DSP is disabled by policy for {} ({}).",
                self.vm.active_provider.display_name(),
                policy.adr_ref
            ));
            return;
        }

        self.audio.replay_gain_mut().enabled = enabled;
        self.vm.replay_gain_enabled = enabled;
        self.settings.replay_gain_enabled = enabled;
        self.persist_settings();
    }

    /// Dispatches a single [`UiAction`] emitted by `nmp_ui::render_app` or desktop shortcuts.
    pub fn dispatch_action(&mut self, action: UiAction) {
        match action {
            UiAction::PlayTrack(track_ref) => self.handle_play_track(track_ref),
            UiAction::TogglePlayPause => self.handle_toggle_play_pause(),
            UiAction::Next => self.handle_next(),
            UiAction::Previous => self.handle_previous(),
            UiAction::SeekMs(position_ms) => self.handle_seek_ms(position_ms),
            UiAction::SetVolume(volume) => self.handle_set_volume(volume),
            UiAction::ToggleMute => self.handle_toggle_mute(),
            UiAction::ToggleShuffle => self.handle_toggle_shuffle(),
            UiAction::CycleRepeat => self.handle_cycle_repeat(),
            UiAction::SwitchLayout(layout) => self.handle_switch_layout(layout),
            UiAction::SwitchProvider(provider) => self.handle_switch_provider(provider),
            UiAction::SearchChanged(query) => {
                self.vm.search_query = query;
            }
            UiAction::ToggleQueue => {
                self.settings.show_queue = !self.settings.show_queue;
                self.vm.show_queue = self.settings.show_queue;
                self.persist_settings();
            }
            UiAction::SetTheme(theme) => {
                self.vm.theme = theme;
                self.settings.theme = theme;
                self.persist_settings();
            }
            UiAction::SetDensity(density) => {
                self.vm.density = density;
                self.settings.density = density;
                self.persist_settings();
            }
            UiAction::SetFontScale(scale) => {
                let clamped = if scale.is_finite() {
                    scale.clamp(0.8, 1.6)
                } else {
                    1.0
                };
                self.vm.font_scale = clamped;
                self.settings.font_scale = clamped;
                self.persist_settings();
            }
            UiAction::SetEqEnabled(enabled) => self.handle_set_eq_enabled(enabled),
            UiAction::SetEqBand { band, gain_db } => self.handle_set_eq_band(band, gain_db),
            UiAction::SetGpuPreference(pref) => self.handle_set_gpu_preference(pref),
            UiAction::DisconnectAccount(provider) => self.handle_disconnect_account(provider),
            UiAction::ClearProviderCache(provider) => self.handle_clear_provider_cache(provider),
            UiAction::OpenExternalUrl(url) => self.handle_open_external_url(&url),
            UiAction::ScanLocalFolder => self.handle_scan_local_folder(),
            UiAction::SetYouTubeOptIn {
                enabled,
                risk_acknowledged,
                resolver_binary,
            } => self.handle_set_youtube_opt_in(enabled, risk_acknowledged, resolver_binary),
        }
    }

    /// Executes one full UI + controller + audio pump frame for the supplied [`egui::Context`].
    ///
    /// Separated from [`eframe::App::update`] so headless integration tests can drive
    /// exact frame rendering and keyboard shortcuts without an OS window.
    pub fn step_ui_frame(&mut self, ctx: &egui::Context) {
        let now_ms = self.elapsed_ms();

        let (minimized, inner_rect, has_events) = ctx.input(|i| {
            (
                i.viewport().minimized.unwrap_or(false),
                i.viewport().inner_rect,
                !i.events.is_empty(),
            )
        });

        self.repaint_policy.set_minimized(minimized);
        if let Some(rect) = inner_rect {
            let w = rect.width();
            let h = rect.height();
            if w.is_finite() && h.is_finite() && w >= 320.0 && h >= 240.0 {
                self.settings.window_width = w;
                self.settings.window_height = h;
            }
        }
        if has_events {
            self.repaint_policy.record_interaction(now_ms);
        }

        // Desktop-specific Ctrl+1/2/3 layout switching shortcuts (when no text widget is focused).
        let mut actions = handle_desktop_shortcuts(ctx, &mut self.vm);

        // Render unified multi-layout UI (handles Alt+1/2/3, Ctrl+F, Space when unfocused).
        let replay_gain_before = self.vm.replay_gain_enabled;
        actions.extend(render_app(ctx, &mut self.vm));
        let replay_gain_after = self.vm.replay_gain_enabled;

        for action in actions {
            self.dispatch_action(action);
        }

        // Reconcile Settings panel's direct ReplayGain checkbox mutation through policy gate.
        if replay_gain_after != replay_gain_before {
            self.set_replay_gain_enabled(replay_gain_after);
        }

        self.settings.sidebar_width = self.vm.sidebar_width;

        // Advance native local playback when actively playing.
        self.pump_audio_playback();

        // Update render-on-demand repaint policy (0 FPS idle/minimized, 2 Hz playing,
        // immediate only during active interaction).
        self.repaint_policy
            .set_playing(*self.actor.state() == PlayerState::Playing);
        let decision = self.repaint_policy.on_frame_painted(self.elapsed_ms());
        match decision {
            RepaintDecision::Wait => {}
            RepaintDecision::AfterMs(ms) => {
                ctx.request_repaint_after(Duration::from_millis(ms));
            }
            RepaintDecision::Immediate => {
                ctx.request_repaint();
            }
        }

        // Refresh live repaint and cache counters in diagnostics view.
        self.vm.gpu_diagnostics.total_repaints = self.repaint_policy.total_repaints();
        self.vm.gpu_diagnostics.texture_cache_bytes = self.texture_cache.current_bytes();
        self.vm.gpu_diagnostics.texture_cache_entries = self.texture_cache.len();
    }

    /// Gracefully stops active audio, clears OS media controls, and persists
    /// application settings and playback session (`autoplay_on_restart = false`).
    pub fn shutdown(&mut self) {
        self.last_audio_pump = None;
        if let Err(err) = self.audio.unload() {
            tracing::warn!(error = %err, "failed to unload audio engine on shutdown");
        }
        self.media_session.clear();
        self.persist_settings();
        self.persist_session();
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn active_policy_gate(&self) -> PolicyGate {
        self.registry
            .policy_gate(self.vm.active_provider)
            .unwrap_or_else(|| PolicyGate::default_for(self.vm.active_provider))
    }

    fn active_capabilities(&self) -> CapabilitySet {
        self.registry
            .get(self.vm.active_provider)
            .map(|p| p.capabilities())
            .unwrap_or_default()
    }

    fn is_dsp_allowed_for_active(&self) -> bool {
        let gate = self.active_policy_gate();
        let caps = self.active_capabilities();
        caps.dsp_allowed && MultiServicePolicy::can_apply_dsp(&gate, caps.playback_backend)
    }

    fn sync_dsp_policy_to_engine(&mut self) {
        let allowed = self.is_dsp_allowed_for_active();
        if allowed {
            self.audio.eq_mut().set_gains(self.settings.eq_gains_db);
            let eq_ok = self.audio.set_eq_enabled(self.settings.eq_enabled).is_ok();
            self.vm.eq_enabled = eq_ok && self.settings.eq_enabled;
            self.vm.eq_gains_db = self.settings.eq_gains_db;
            self.audio.replay_gain_mut().enabled = self.settings.replay_gain_enabled;
            self.vm.replay_gain_enabled = self.settings.replay_gain_enabled;
        } else {
            self.audio.eq_mut().enabled = false;
            self.audio.replay_gain_mut().enabled = false;
            self.vm.eq_enabled = false;
            self.vm.replay_gain_enabled = false;
        }
    }

    fn handle_play_track(&mut self, track_ref: TrackRef) {
        let provider = track_ref.provider;
        let gate = self
            .registry
            .policy_gate(provider)
            .unwrap_or_else(|| PolicyGate::default_for(provider));
        let caps = self
            .registry
            .get(provider)
            .map(|p| p.capabilities())
            .unwrap_or_default();

        if gate.is_blocked() || caps.playback_backend == PlaybackBackend::Unavailable {
            self.vm.status_banner = Some(format!(
                "{} playback is blocked by compliance policy ({}): {}",
                provider.display_name(),
                gate.adr_ref,
                gate.notes
            ));
            return;
        }

        if gate.status == PolicyStatus::ExternalOnly
            || caps.playback_backend == PlaybackBackend::ExternalLink
        {
            self.vm.status_banner = Some(format!(
                "{} supports external browser playback only ({}). Use 'Open External' on a track.",
                provider.display_name(),
                gate.adr_ref
            ));
            return;
        }

        let Some(track) = self.find_track_by_ref(&track_ref) else {
            self.vm.status_banner = Some(format!(
                "Track '{}' could not be found in the {} library.",
                track_ref.opaque_id,
                provider.display_name()
            ));
            return;
        };

        // Ensure actor scope matches the track's provider/account.
        if self.actor.active_provider() != provider {
            let _ = self.audio.unload();
            self.last_audio_pump = None;
            let _ = self.actor.apply_command(
                PlayerCommand::SwitchProvider {
                    provider,
                    account: track.id.account_scope.clone(),
                },
                &gate,
            );
            self.vm.active_provider = provider;
            self.sync_dsp_policy_to_engine();
        }

        let events = self
            .actor
            .apply_command(PlayerCommand::PlayTrack(track.clone()), &gate);
        self.process_actor_events(&events);

        if matches!(self.actor.state(), PlayerState::Loading) {
            self.load_and_confirm_current_track(&gate, caps.playback_backend);
        }

        self.sync_view_from_actor();
    }

    fn handle_toggle_play_pause(&mut self) {
        let gate = self.active_policy_gate();
        let caps = self.active_capabilities();

        if gate.is_blocked() || caps.playback_backend == PlaybackBackend::Unavailable {
            self.vm.status_banner = Some(format!(
                "{} playback is blocked by compliance policy ({}).",
                self.vm.active_provider.display_name(),
                gate.adr_ref
            ));
            return;
        }

        if gate.status == PolicyStatus::ExternalOnly
            || caps.playback_backend == PlaybackBackend::ExternalLink
        {
            self.vm.status_banner = Some(format!(
                "{} is external-only ({}): open tracks in your browser instead of in-app playback.",
                self.vm.active_provider.display_name(),
                gate.adr_ref
            ));
            return;
        }

        // If queue is empty and tracks exist in current library, start the first track.
        if self.actor.queue().is_empty() {
            if let Some(first_ref) = self.vm.tracks.first().map(|t| t.id.clone()) {
                self.handle_play_track(first_ref);
                return;
            }
            self.vm.status_banner = Some(
                "No tracks loaded. Scan a local music folder or select a track to play."
                    .to_string(),
            );
            return;
        }

        let events = self
            .actor
            .apply_command(PlayerCommand::TogglePlayPause, &gate);
        self.process_actor_events(&events);

        match self.actor.state() {
            PlayerState::Loading => {
                if self.audio.current_metadata().is_some()
                    && self.actor.active_provider() == ProviderId::Local
                {
                    let pos = self.audio.position_ms();
                    let generation = self.actor.generation();
                    let confirm_events = self.actor.apply_command(
                        PlayerCommand::ReconcileRemoteState {
                            generation,
                            state: PlayerState::Playing,
                            position_ms: pos,
                        },
                        &gate,
                    );
                    self.process_actor_events(&confirm_events);
                    self.last_audio_pump = Some(Instant::now());
                } else {
                    self.load_and_confirm_current_track(&gate, caps.playback_backend);
                }
            }
            PlayerState::Playing => {
                self.last_audio_pump = Some(Instant::now());
            }
            PlayerState::Paused
            | PlayerState::Idle
            | PlayerState::Ended
            | PlayerState::Error(_) => {
                self.last_audio_pump = None;
            }
            PlayerState::Buffering => {}
        }

        self.sync_view_from_actor();
    }

    fn handle_next(&mut self) {
        let gate = self.active_policy_gate();
        let caps = self.active_capabilities();
        let events = self.actor.apply_command(PlayerCommand::Next, &gate);
        self.process_actor_events(&events);

        if matches!(self.actor.state(), PlayerState::Loading) {
            self.load_and_confirm_current_track(&gate, caps.playback_backend);
        } else {
            self.last_audio_pump = None;
            let _ = self.audio.unload();
        }

        self.sync_view_from_actor();
    }

    fn handle_previous(&mut self) {
        let gate = self.active_policy_gate();
        let caps = self.active_capabilities();
        let prev_track_id = self.actor.queue().current_track().map(|t| t.id.clone());

        let events = self.actor.apply_command(PlayerCommand::Previous, &gate);
        self.process_actor_events(&events);

        let cur_track_id = self.actor.queue().current_track().map(|t| t.id.clone());
        if cur_track_id != prev_track_id && matches!(self.actor.state(), PlayerState::Loading) {
            self.load_and_confirm_current_track(&gate, caps.playback_backend);
        } else if self.audio.current_metadata().is_some() {
            let _ = self.audio.seek_ms(self.actor.position_ms());
        }

        self.sync_view_from_actor();
    }

    fn handle_seek_ms(&mut self, position_ms: u64) {
        if !self.vm.active_provider_can_seek() {
            return;
        }
        let gate = self.active_policy_gate();
        let clamped_target = if self.audio.current_metadata().is_some() {
            position_ms.min(self.audio.duration_ms())
        } else if self.actor.duration_ms() > 0 {
            position_ms.min(self.actor.duration_ms())
        } else {
            position_ms
        };

        let events = self
            .actor
            .apply_command(PlayerCommand::SeekMs(clamped_target), &gate);
        self.process_actor_events(&events);

        if self.audio.current_metadata().is_some() {
            if let Err(err) = self.audio.seek_ms(clamped_target) {
                tracing::warn!(error = %err, position_ms = clamped_target, "audio seek failed");
            }
        }

        self.sync_view_from_actor();
    }

    fn handle_set_volume(&mut self, volume: f32) {
        let clamped = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            self.settings.volume
        };
        let gate = self.active_policy_gate();
        let _ = self
            .actor
            .apply_command(PlayerCommand::SetVolume(clamped), &gate);
        self.audio.set_volume(clamped);
        self.vm.volume = clamped;
        self.settings.volume = clamped;
        self.persist_settings();
    }

    fn handle_toggle_mute(&mut self) {
        // Compute from authoritative actor state so pre-mutated UI widgets never double-toggle.
        let gate = self.active_policy_gate();
        let _ = self.actor.apply_command(PlayerCommand::ToggleMute, &gate);
        let muted = self.actor.is_muted();
        self.audio.set_muted(muted);
        self.vm.muted = muted;
        self.settings.muted = muted;
        self.persist_settings();
    }

    fn handle_toggle_shuffle(&mut self) {
        let next_shuffle = !self.actor.queue().is_shuffled();
        let gate = self.active_policy_gate();
        let events = self
            .actor
            .apply_command(PlayerCommand::SetShuffle(next_shuffle), &gate);
        self.process_actor_events(&events);
        self.sync_view_from_actor();
    }

    fn handle_cycle_repeat(&mut self) {
        let next_repeat = next_repeat_mode(self.actor.queue().repeat_mode());
        let gate = self.active_policy_gate();
        let events = self
            .actor
            .apply_command(PlayerCommand::SetRepeat(next_repeat), &gate);
        self.process_actor_events(&events);
        self.sync_view_from_actor();
    }

    fn handle_switch_layout(&mut self, layout: LayoutMode) {
        // Strictly mutates only layout mode — preserves playback, queue, position, and search.
        self.vm.switch_layout(layout);
        self.settings.layout_mode = layout;
        self.persist_settings();
    }

    fn handle_switch_provider(&mut self, provider: ProviderId) {
        self.last_audio_pump = None;
        if let Err(err) = self.audio.unload() {
            tracing::warn!(error = %err, "failed to unload audio engine during provider switch");
        }
        self.media_session.clear();

        let gate = self
            .registry
            .policy_gate(provider)
            .unwrap_or_else(|| PolicyGate::default_for(provider));
        let account = AccountId::local_default();

        let events = self
            .actor
            .apply_command(PlayerCommand::SwitchProvider { provider, account }, &gate);
        self.process_actor_events(&events);

        self.vm.active_provider = provider;
        self.sync_dsp_policy_to_engine();
        self.reload_active_provider_library();
        self.sync_view_from_actor();
        self.update_provider_policy_banner();
    }

    fn handle_set_eq_enabled(&mut self, enabled: bool) {
        if enabled && !self.is_dsp_allowed_for_active() {
            let policy = self.active_policy_gate();
            self.audio.eq_mut().enabled = false;
            self.vm.eq_enabled = false;
            self.vm.status_banner = Some(format!(
                "10-band EQ is disabled by policy for {} ({}).",
                self.vm.active_provider.display_name(),
                policy.adr_ref
            ));
            return;
        }

        match self.audio.set_eq_enabled(enabled) {
            Ok(()) => {
                self.vm.eq_enabled = enabled;
                self.settings.eq_enabled = enabled;
                self.persist_settings();
            }
            Err(err) => {
                self.vm.eq_enabled = false;
                self.vm.status_banner = Some(format!("Equalizer policy gate: {err}"));
            }
        }
    }

    fn handle_set_eq_band(&mut self, band: usize, gain_db: f32) {
        if band >= EQ_BAND_COUNT {
            return;
        }

        let clamped = if gain_db.is_finite() {
            gain_db.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
        } else {
            0.0
        };

        if !self.is_dsp_allowed_for_active() {
            let policy = self.active_policy_gate();
            self.audio.eq_mut().enabled = false;
            self.vm.eq_enabled = false;
            self.vm.status_banner = Some(format!(
                "10-band EQ adjustments are disabled by policy for {} ({}).",
                self.vm.active_provider.display_name(),
                policy.adr_ref
            ));
            return;
        }

        self.audio.eq_mut().set_band_gain(band, clamped);
        self.vm.eq_gains_db[band] = clamped;
        self.settings.eq_gains_db[band] = clamped;
        self.persist_settings();
    }

    fn handle_set_gpu_preference(&mut self, pref: GpuPreference) {
        self.settings.gpu_preference = pref.as_str().to_string();

        let available = self.vm.gpu_diagnostics.available_adapters.clone();
        self.vm.gpu_diagnostics = GpuDiagnostics::from_components(
            pref,
            available,
            &self.texture_cache,
            &self.repaint_policy,
        );
        self.vm.status_banner = Some(format!(
            "GPU preference set to '{}'. Restart the application to re-initialize the wgpu adapter.",
            pref.display_name()
        ));
        self.persist_settings();
    }

    fn handle_disconnect_account(&mut self, provider: ProviderId) {
        let account = AccountId::local_default();

        if self.actor.active_provider() == provider {
            self.last_audio_pump = None;
            let _ = self.audio.unload();
            self.media_session.clear();
            let gate = self
                .registry
                .policy_gate(provider)
                .unwrap_or_else(|| PolicyGate::default_for(provider));
            let _ = self.actor.apply_command(PlayerCommand::Stop, &gate);
            self.actor.queue_mut().clear();
        }

        if let Some(instance) = self.registry.get(provider) {
            let _ = self.runtime.block_on(instance.disconnect());
        }

        if provider == ProviderId::Local {
            if let Some(local) = &self.local_provider {
                local.clear();
            }
        }
        if provider == ProviderId::YouTubeMusic {
            if let Some(yt) = &self.youtube_provider {
                yt.disable_at_own_risk();
            }
            self.vm.youtube_opt_in_enabled = false;
            self.vm.youtube_opt_in_risk_checked = false;
        }

        if let Err(err) = self.token_store.clear_provider(provider) {
            tracing::warn!(provider = %provider, error = %err, "failed to clear provider tokens");
        }
        if let Err(err) = self.storage.purge_provider_account(provider, &account) {
            tracing::warn!(provider = %provider, error = %err, "failed to purge provider storage");
        }

        self.texture_cache.clear();
        self.vm.accounts = build_provider_account_views(&self.registry, &self.storage);

        if self.vm.active_provider == provider {
            self.reload_active_provider_library();
            self.sync_view_from_actor();
        }

        self.vm.status_banner = Some(format!(
            "Disconnected {} and cleared stored tokens and cached data.",
            provider.display_name()
        ));
    }

    fn handle_clear_provider_cache(&mut self, provider: ProviderId) {
        let account = AccountId::local_default();
        self.texture_cache.clear();
        let _ = self.storage.purge_expired_covers();

        if provider != ProviderId::Local {
            let _ = self.storage.purge_provider_account(provider, &account);
        }

        if self.vm.active_provider == provider {
            self.reload_active_provider_library();
        }

        self.vm.gpu_diagnostics.texture_cache_bytes = self.texture_cache.current_bytes();
        self.vm.gpu_diagnostics.texture_cache_entries = self.texture_cache.len();
        self.vm.status_banner = Some(format!(
            "Cleared local cache for {}.",
            provider.display_name()
        ));
    }

    fn handle_open_external_url(&mut self, raw_url: &str) {
        match validate_external_https_url(raw_url) {
            Ok(valid_url) => {
                if self.allow_external_browser_launch {
                    if let Err(err) = open_external_https_url(valid_url.as_str()) {
                        self.vm.status_banner =
                            Some(format!("Failed to launch external browser: {err}"));
                    } else {
                        self.vm.status_banner = Some(format!(
                            "Opened external HTTPS link in default browser: {valid_url}"
                        ));
                    }
                } else {
                    self.vm.status_banner = Some(format!(
                        "Validated external HTTPS link (headless mode): {valid_url}"
                    ));
                }
            }
            Err(err) => {
                self.vm.status_banner = Some(format!("Blocked unsafe external URL: {err}"));
            }
        }
    }

    fn handle_scan_local_folder(&mut self) {
        let target = self.local_scan_root.clone().or_else(default_music_dir);
        let Some(dir) = target else {
            self.vm.status_banner = Some(
                "No default music folder found. Launch with --music-dir <DIR> or set NMP_MUSIC_DIR."
                    .to_string(),
            );
            return;
        };
        self.scan_local_directory(&dir);
    }

    fn handle_set_youtube_opt_in(
        &mut self,
        enabled: bool,
        risk_acknowledged: bool,
        resolver_binary: String,
    ) {
        let Some(yt) = self.youtube_provider.as_ref().map(Arc::clone) else {
            self.vm.status_banner =
                Some("YouTube Music provider is not registered in this build.".to_string());
            return;
        };

        if enabled {
            let trimmed = resolver_binary.trim().to_string();
            let config = YouTubeOptInConfig {
                enabled: true,
                risk_acknowledged,
                resolver_binary: trimmed.clone(),
            };
            match yt.enable_at_own_risk(config) {
                Ok(()) => {
                    self.vm.youtube_opt_in_enabled = true;
                    self.vm.youtube_opt_in_risk_checked = true;
                    self.vm.youtube_resolver_binary = trimmed.clone();
                    self.vm.accounts = build_provider_account_views(&self.registry, &self.storage);
                    if self.vm.active_provider == ProviderId::YouTubeMusic {
                        self.sync_dsp_policy_to_engine();
                    }
                    self.vm.status_banner = Some(format!(
                        "YouTube Music connected at your own risk via local resolver '{trimmed}'. \
                         ZeroLog bundles no stream extraction or DRM bypass; you assume sole ToS responsibility."
                    ));
                }
                Err(err) => {
                    self.vm.youtube_opt_in_enabled = yt.is_opt_in_enabled();
                    self.vm.status_banner = Some(format!("YouTube Music opt-in rejected: {err}"));
                }
            }
        } else {
            yt.disable_at_own_risk();
            self.vm.youtube_opt_in_enabled = false;
            self.vm.youtube_opt_in_risk_checked = false;
            if self.actor.active_provider() == ProviderId::YouTubeMusic {
                self.last_audio_pump = None;
                let _ = self.audio.unload();
                self.media_session.clear();
                let gate = self.active_policy_gate();
                let _ = self.actor.apply_command(PlayerCommand::Stop, &gate);
                self.actor.queue_mut().clear();
                self.sync_view_from_actor();
            }
            self.vm.accounts = build_provider_account_views(&self.registry, &self.storage);
            if self.vm.active_provider == ProviderId::YouTubeMusic {
                self.sync_dsp_policy_to_engine();
                self.update_provider_policy_banner();
            } else {
                self.vm.status_banner = Some(
                    "YouTube Music disconnected — restored default ADR-002 blocked posture."
                        .to_string(),
                );
            }
        }
    }

    fn load_and_confirm_current_track(&mut self, gate: &PolicyGate, backend: PlaybackBackend) {
        let Some(track) = self.actor.queue().current_track().cloned() else {
            return;
        };

        let policy_ctx = PlaybackPolicyContext::new(gate.clone(), backend);

        if track.id.provider == ProviderId::Local {
            let resolved_path = self.resolve_local_file_path(&track);
            let Some(path) = resolved_path else {
                let err_msg = format!("Local audio file not found: {}", track.id.opaque_id);
                self.fail_current_playback(err_msg, gate);
                return;
            };

            match self.audio.load_file(&path, policy_ctx) {
                Ok(decoded_meta) => {
                    // Apply ReplayGain track metadata only when DSP is allowed.
                    if self.is_dsp_allowed_for_active() {
                        self.audio.replay_gain_mut().track_gain_db =
                            track.replay_gain_db.map(|db| db as f32);
                    } else {
                        self.audio.replay_gain_mut().enabled = false;
                        self.audio.eq_mut().enabled = false;
                    }

                    let generation = self.actor.generation();
                    let events = self.actor.apply_command(
                        PlayerCommand::ReconcileRemoteState {
                            generation,
                            state: PlayerState::Playing,
                            position_ms: 0,
                        },
                        gate,
                    );
                    self.process_actor_events(&events);
                    self.last_audio_pump = Some(Instant::now());

                    let mut media_meta = MediaMetadata::from_track(&track);
                    if decoded_meta.duration_ms > 0 {
                        media_meta.duration_ms = decoded_meta.duration_ms;
                    }
                    self.media_session.set_metadata(&media_meta);
                    self.media_session
                        .set_status(MediaPlaybackStatus::Playing, 0);
                }
                Err(err) => {
                    self.fail_current_playback(
                        format!("Failed to decode '{}': {err}", track.title),
                        gate,
                    );
                }
            }
        } else {
            // Non-local providers: never report optimistic playback without confirmed stream/SDK.
            self.last_audio_pump = None;
            self.vm.status_banner = Some(format!(
                "{} track '{}' queued (awaiting configured {} session).",
                track.id.provider.display_name(),
                track.title,
                nmp_ui::playback_backend_badge(backend)
            ));
        }
    }

    fn fail_current_playback(&mut self, err_msg: String, gate: &PolicyGate) {
        self.last_audio_pump = None;
        let _ = self.audio.unload();
        let generation = self.actor.generation();
        let events = self.actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation,
                state: PlayerState::Error(err_msg.clone()),
                position_ms: 0,
            },
            gate,
        );
        self.process_actor_events(&events);
        self.vm.status_banner = Some(err_msg);
        self.media_session.clear();
    }

    fn resolve_local_file_path(&self, track: &Track) -> Option<PathBuf> {
        let direct = PathBuf::from(&track.id.opaque_id);
        if direct.is_file() {
            return Some(direct);
        }

        if let Some(local) = &self.local_provider {
            if let Ok(PlaybackSource::NativeFile { path }) =
                self.runtime.block_on(local.resolve_playback(&track.id))
            {
                let candidate = PathBuf::from(path);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }

        None
    }

    fn pump_audio_playback(&mut self) {
        if *self.actor.state() != PlayerState::Playing || self.audio.current_metadata().is_none() {
            return;
        }

        let now = Instant::now();
        let elapsed = self
            .last_audio_pump
            .map_or(Duration::from_millis(20), |prev| {
                now.saturating_duration_since(prev)
            });
        self.last_audio_pump = Some(now);

        let sample_rate = u64::from(self.audio.current_format().sample_rate_hz.max(1));
        let frames_u64 = (elapsed.as_millis() as u64).saturating_mul(sample_rate) / 1_000;
        let frames = usize::try_from(frames_u64)
            .unwrap_or(MAX_PUMP_FRAMES_PER_TICK)
            .clamp(1, MAX_PUMP_FRAMES_PER_TICK);

        match self.audio.render_frames(frames) {
            Ok(_) => {
                let pos_ms = self.audio.position_ms();
                let dur_ms = self.audio.duration_ms();
                self.vm.position_ms = pos_ms;
                if dur_ms > 0 {
                    self.vm.duration_ms = dur_ms;
                }

                if self.audio.is_track_ended() {
                    self.handle_next();
                } else {
                    self.media_session
                        .set_status(MediaPlaybackStatus::Playing, pos_ms);
                }
            }
            Err(err) => {
                let gate = self.active_policy_gate();
                self.fail_current_playback(format!("Audio output error: {err}"), &gate);
                self.sync_view_from_actor();
            }
        }
    }

    fn process_actor_events(&mut self, events: &[PlayerEvent]) {
        for event in events {
            match event {
                PlayerEvent::Error(msg) => {
                    self.vm.status_banner = Some(msg.clone());
                }
                PlayerEvent::TrackChanged(Some(track)) => {
                    self.media_session
                        .set_metadata(&MediaMetadata::from_track(track));
                }
                PlayerEvent::TrackChanged(None) => {
                    self.media_session.clear();
                }
                PlayerEvent::StateChanged(state) => {
                    let status = MediaPlaybackStatus::from_player_state(state);
                    self.media_session
                        .set_status(status, self.actor.position_ms());
                }
                PlayerEvent::PositionUpdated { .. }
                | PlayerEvent::LeaseChanged(_)
                | PlayerEvent::QueueChanged => {}
            }
        }
    }

    fn sync_view_from_actor(&mut self) {
        self.vm.player_state = self.actor.state().clone();
        self.vm.current_track = self.actor.queue().current_track().cloned();
        self.vm.queue = self
            .actor
            .queue()
            .ordered_tracks()
            .into_iter()
            .cloned()
            .collect();
        self.vm.position_ms = if self.audio.current_metadata().is_some()
            && self.actor.active_provider() == ProviderId::Local
        {
            self.audio.position_ms()
        } else {
            self.actor.position_ms()
        };
        let audio_dur = self.audio.duration_ms();
        self.vm.duration_ms = if audio_dur > 0 && self.actor.active_provider() == ProviderId::Local
        {
            audio_dur
        } else {
            self.actor.duration_ms()
        };
        self.vm.volume = self.actor.volume();
        self.vm.muted = self.actor.is_muted();
        self.vm.shuffle = self.actor.queue().is_shuffled();
        self.vm.repeat = self.actor.queue().repeat_mode();
    }

    fn reload_active_provider_library(&mut self) {
        let provider = self.vm.active_provider;
        let account = self.actor.active_account().clone();

        match self
            .storage
            .list_tracks(provider, &account, 0, MAX_VIEW_TRACKS)
        {
            Ok(tracks) => {
                if provider == ProviderId::Local {
                    if let Some(local) = &self.local_provider {
                        for track in &tracks {
                            local.add_track(track.clone());
                        }
                    }
                }
                self.vm.tracks = tracks;
            }
            Err(err) => {
                tracing::warn!(provider = %provider, error = %err, "failed to load tracks from storage");
                self.vm.tracks.clear();
            }
        }

        match self.storage.list_playlists(provider, &account) {
            Ok(playlists) => {
                self.vm.playlists = playlists;
            }
            Err(err) => {
                tracing::warn!(provider = %provider, error = %err, "failed to load playlists from storage");
                self.vm.playlists.clear();
            }
        }
    }

    fn restore_saved_session(&mut self) {
        let Ok(Some(session)) = self.storage.load_session() else {
            return;
        };

        // Never autoplay on restart (double-enforced alongside Storage::load_session).
        debug_assert!(!session.autoplay_on_restart);

        if !self.registry.contains(session.provider_id) {
            return;
        }

        let gate = self
            .registry
            .policy_gate(session.provider_id)
            .unwrap_or_else(|| PolicyGate::default_for(session.provider_id));
        if gate.is_blocked() {
            return;
        }

        let _ = self.actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider: session.provider_id,
                account: session.account_id.clone(),
            },
            &gate,
        );
        self.vm.active_provider = session.provider_id;
        self.sync_dsp_policy_to_engine();
        self.reload_active_provider_library();

        for opaque_id in &session.queue_track_ids {
            if let Some(track) = self
                .vm
                .tracks
                .iter()
                .find(|t| t.id.opaque_id == *opaque_id)
                .cloned()
            {
                let _ = self.actor.queue_mut().push(track, &gate);
            }
        }

        if let Some(idx) = session.current_index {
            let _ = self.actor.queue_mut().set_current_index(idx);
        }

        if session.position_ms > 0 {
            let _ = self
                .actor
                .apply_command(PlayerCommand::SeekMs(session.position_ms), &gate);
        }

        self.sync_view_from_actor();
        // Ensure state remains Idle — never auto-started on restart.
        debug_assert_eq!(*self.actor.state(), PlayerState::Idle);
    }

    fn update_provider_policy_banner(&mut self) {
        let gate = self.active_policy_gate();
        let caps = self.active_capabilities();

        if gate.is_blocked() || caps.playback_backend == PlaybackBackend::Unavailable {
            self.vm.status_banner = Some(format!(
                "{} is blocked / unavailable ({}): {}",
                self.vm.active_provider.display_name(),
                gate.adr_ref,
                gate.notes
            ));
        } else if gate.status == PolicyStatus::RequiresApproval {
            self.vm.status_banner = Some(format!(
                "{} requires provider approval ({}): {}",
                self.vm.active_provider.display_name(),
                gate.adr_ref,
                gate.notes
            ));
        } else if gate.status == PolicyStatus::ExternalOnly
            || caps.playback_backend == PlaybackBackend::ExternalLink
        {
            self.vm.status_banner = Some(format!(
                "{} is external-only ({}): {}",
                self.vm.active_provider.display_name(),
                gate.adr_ref,
                gate.notes
            ));
        } else {
            self.vm.status_banner = None;
        }
    }

    fn find_track_by_ref(&self, track_ref: &TrackRef) -> Option<Track> {
        if let Some(found) = self.vm.tracks.iter().find(|t| t.id == *track_ref) {
            return Some(found.clone());
        }
        if let Some(found) = self.vm.queue.iter().find(|t| t.id == *track_ref) {
            return Some(found.clone());
        }
        self.storage
            .list_tracks(
                track_ref.provider,
                &track_ref.account_scope,
                0,
                MAX_VIEW_TRACKS,
            )
            .ok()
            .and_then(|tracks| tracks.into_iter().find(|t| t.id == *track_ref))
    }

    fn collect_local_tracks(&self, local: &LocalProvider) -> Vec<Track> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = match self.runtime.block_on(local.library_tracks(PageRequest {
                cursor,
                limit: 1_000,
            })) {
                Ok(page) => page,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to read tracks from LocalProvider");
                    break;
                }
            };
            all.extend(page.items);
            if all.len() >= MAX_VIEW_TRACKS {
                break;
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        all
    }

    fn collect_local_playlists(&self, local: &LocalProvider) -> Vec<nmp_core::Playlist> {
        let mut all = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let page = match self.runtime.block_on(local.playlists(PageRequest {
                cursor,
                limit: 1_000,
            })) {
                Ok(page) => page,
                Err(err) => {
                    tracing::warn!(error = %err, "failed to read playlists from LocalProvider");
                    break;
                }
            };
            all.extend(page.items);
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        all
    }

    fn persist_settings(&self) {
        if let Err(err) = self.storage.save_settings(&self.settings) {
            tracing::warn!(error = %err, "failed to persist application settings");
        }
    }

    fn persist_session(&self) {
        let queue_track_ids: Vec<String> = self
            .actor
            .queue()
            .ordered_tracks()
            .into_iter()
            .map(|t| t.id.opaque_id.clone())
            .collect();

        let session = PlaybackSession {
            provider_id: self.actor.active_provider(),
            account_id: self.actor.active_account().clone(),
            queue_track_ids,
            current_index: self.actor.queue().current_index(),
            position_ms: self.vm.position_ms,
            autoplay_on_restart: false,
        };

        if let Err(err) = self.storage.save_session(&session) {
            tracing::warn!(error = %err, "failed to persist playback session");
        }
    }
}

impl eframe::App for NativeMusicPlayerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.step_ui_frame(ctx);
    }

    fn on_exit(&mut self) {
        self.shutdown();
    }
}

/// Handles desktop keyboard shortcuts (`Ctrl+1/2/3` / `Cmd+1/2/3` layout switching)
/// strictly when no text input widget currently has keyboard focus.
///
/// (`Alt+1/2/3`, `Ctrl+F`, and `Space` are handled directly inside [`nmp_ui::render_app`].)
fn handle_desktop_shortcuts(ctx: &egui::Context, vm: &mut AppViewModel) -> Vec<UiAction> {
    if ctx.wants_keyboard_input() {
        return Vec::new();
    }

    let mut actions = Vec::new();
    ctx.input_mut(|input| {
        if input.consume_key(Modifiers::COMMAND, Key::Num1) {
            if vm.layout != LayoutMode::Library {
                vm.switch_layout(LayoutMode::Library);
                actions.push(UiAction::SwitchLayout(LayoutMode::Library));
            }
        } else if input.consume_key(Modifiers::COMMAND, Key::Num2) {
            if vm.layout != LayoutMode::Discovery {
                vm.switch_layout(LayoutMode::Discovery);
                actions.push(UiAction::SwitchLayout(LayoutMode::Discovery));
            }
        } else if input.consume_key(Modifiers::COMMAND, Key::Num3)
            && vm.layout != LayoutMode::Classic
        {
            vm.switch_layout(LayoutMode::Classic);
            actions.push(UiAction::SwitchLayout(LayoutMode::Classic));
        }
    });
    actions
}

/// Builds the UI account-matrix projection from the static [`ProviderRegistry`],
/// overlaying persisted non-secret account records without ever overriding a
/// compliance-blocked provider's blocked status.
fn build_provider_account_views(
    registry: &ProviderRegistry,
    storage: &Storage,
) -> Vec<ProviderAccountView> {
    let stored_accounts = storage.list_accounts().unwrap_or_default();

    registry
        .all()
        .into_iter()
        .map(|provider| {
            let id = provider.id();
            let capabilities = provider.capabilities();
            let policy = provider.policy_gate();
            let mut status = provider.account_status();

            if !policy.is_blocked() && capabilities.playback_backend != PlaybackBackend::Unavailable
            {
                if let Some(record) = stored_accounts.iter().find(|r| r.provider_id == id) {
                    status = record.status.clone();
                }
            }

            ProviderAccountView {
                provider: id,
                status,
                capabilities,
                policy,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use nmp_core::{PlayerState, ProviderId};

    use super::*;

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    use nmp_core::{LayoutMode, RepeatMode, ThemePreference};
    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    use nmp_test_support::write_fixture_library;
    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    use std::time::{SystemTime, UNIX_EPOCH};

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    struct TempDirGuard(PathBuf);

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    fn unique_temp_dir(label: &str) -> TempDirGuard {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nmp-desktop-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        TempDirGuard(dir)
    }

    #[test]
    fn headless_initialization_has_zero_autoplay_and_valid_registry() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");

        assert_eq!(*app.player_actor().state(), PlayerState::Idle);
        assert_eq!(app.view_model().player_state, PlayerState::Idle);
        assert!(app.view_model().current_track.is_none());

        if ProviderRegistry::is_spotify_standalone_build() {
            assert_eq!(app.registry().len(), 1);
            assert_eq!(app.view_model().active_provider, ProviderId::Spotify);
        } else {
            assert_eq!(app.registry().len(), 14);
            assert_eq!(app.view_model().accounts.len(), 14);
            assert_eq!(app.view_model().active_provider, ProviderId::Local);
        }
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    #[test]
    fn local_scan_playback_seek_next_prev_and_layout_switch_preserve_state() {
        let fixture_dir = unique_temp_dir("playback-layout");
        let wav_paths = write_fixture_library(&fixture_dir.0, 3).expect("write wav fixtures");
        assert_eq!(wav_paths.len(), 3);

        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let mut app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");

        let scanned = app.scan_local_directory(&fixture_dir.0);
        assert_eq!(scanned, 3);
        assert_eq!(app.view_model().tracks.len(), 3);

        // Play first track and verify real Symphonia WAV decoding succeeds.
        let first_ref = app.view_model().tracks[0].id.clone();
        let second_ref = app.view_model().tracks[1].id.clone();
        app.dispatch_action(UiAction::PlayTrack(first_ref.clone()));

        assert_eq!(*app.player_actor().state(), PlayerState::Playing);
        assert_eq!(
            app.view_model().current_track.as_ref().map(|t| &t.id),
            Some(&first_ref)
        );
        assert!(app.audio_engine().current_metadata().is_some());

        // Seek within track and queue second track.
        app.dispatch_action(UiAction::SeekMs(100));
        assert_eq!(app.view_model().position_ms, 100);

        app.dispatch_action(UiAction::SearchChanged("track_0001".to_string()));
        let expected_track = app.view_model().current_track.clone();
        let expected_queue = app.view_model().queue.clone();

        // Switch through all three layouts: playback, queue, position, and search MUST persist.
        for target in [
            LayoutMode::Discovery,
            LayoutMode::Classic,
            LayoutMode::Library,
        ] {
            app.dispatch_action(UiAction::SwitchLayout(target));
            assert_eq!(app.view_model().layout, target);
            assert_eq!(app.view_model().player_state, PlayerState::Playing);
            assert_eq!(app.view_model().current_track, expected_track);
            assert_eq!(app.view_model().position_ms, 100);
            assert_eq!(app.view_model().queue, expected_queue);
            assert_eq!(app.view_model().search_query, "track_0001");
        }

        // Toggle play/pause pauses cleanly and resumes without losing track.
        app.dispatch_action(UiAction::TogglePlayPause);
        assert_eq!(*app.player_actor().state(), PlayerState::Paused);
        app.dispatch_action(UiAction::TogglePlayPause);
        assert_eq!(*app.player_actor().state(), PlayerState::Playing);

        // Play second track (adds to queue), then Previous/Next navigate cleanly.
        app.dispatch_action(UiAction::PlayTrack(second_ref.clone()));
        assert_eq!(
            app.view_model().current_track.as_ref().map(|t| &t.id),
            Some(&second_ref)
        );
        app.dispatch_action(UiAction::Previous);
        assert_eq!(
            app.view_model().current_track.as_ref().map(|t| &t.id),
            Some(&first_ref)
        );
        app.dispatch_action(UiAction::Next);
        assert_eq!(
            app.view_model().current_track.as_ref().map(|t| &t.id),
            Some(&second_ref)
        );

        // Cycle repeat & shuffle actions work deterministically.
        app.dispatch_action(UiAction::CycleRepeat);
        assert_eq!(app.view_model().repeat, RepeatMode::All);
        app.dispatch_action(UiAction::ToggleShuffle);
        assert!(app.view_model().shuffle);
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    #[test]
    fn dsp_eq_and_replay_gain_are_policy_gated_for_external_providers() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let mut app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");

        // Local provider allows 10-band EQ and ReplayGain.
        app.dispatch_action(UiAction::SetEqEnabled(true));
        app.dispatch_action(UiAction::SetEqBand {
            band: 0,
            gain_db: 4.5,
        });
        app.set_replay_gain_enabled(true);
        assert!(app.view_model().eq_enabled);
        assert!(app.audio_engine().eq().enabled);
        assert!((app.audio_engine().eq().gains_db[0] - 4.5).abs() < 0.01);
        assert!(app.view_model().replay_gain_enabled);
        assert!(app.audio_engine().replay_gain().enabled);

        // Switch to Spotify: DSP MUST be immediately bypassed and re-enabling rejected.
        app.dispatch_action(UiAction::SwitchProvider(ProviderId::Spotify));
        assert!(!app.view_model().eq_enabled);
        assert!(!app.audio_engine().eq().enabled);
        assert!(!app.view_model().replay_gain_enabled);
        assert!(!app.audio_engine().replay_gain().enabled);

        app.dispatch_action(UiAction::SetEqEnabled(true));
        assert!(!app.view_model().eq_enabled);
        assert!(!app.audio_engine().eq().enabled);
        app.set_replay_gain_enabled(true);
        assert!(!app.view_model().replay_gain_enabled);
        assert!(!app.audio_engine().replay_gain().enabled);

        // Switch to YouTube Music (Blocked): honest blocked banner & DSP strictly disabled.
        app.dispatch_action(UiAction::SwitchProvider(ProviderId::YouTubeMusic));
        assert!(!app.view_model().active_provider_can_play_in_app());
        assert!(!app.view_model().eq_enabled);
        assert!(app
            .view_model()
            .status_banner
            .as_deref()
            .is_some_and(|b| b.contains("ADR-002")));

        // Returning to Local restores user's saved EQ & ReplayGain preferences.
        app.dispatch_action(UiAction::SwitchProvider(ProviderId::Local));
        assert!(app.view_model().eq_enabled);
        assert!(app.audio_engine().eq().enabled);
        assert!(app.view_model().replay_gain_enabled);
        assert!(app.audio_engine().replay_gain().enabled);
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    #[test]
    fn theme_toggle_external_url_validation_and_graceful_shutdown_persist_state() {
        let db_dir = unique_temp_dir("shutdown-persist");
        let db_path = db_dir.0.join("library.db");
        let fixture_dir = unique_temp_dir("shutdown-wavs");
        let _ = write_fixture_library(&fixture_dir.0, 2).expect("write wav fixtures");

        {
            let storage = Storage::open(&db_path).expect("open disk storage");
            let mut app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");
            app.scan_local_directory(&fixture_dir.0);

            let first_ref = app.view_model().tracks[0].id.clone();
            app.dispatch_action(UiAction::PlayTrack(first_ref));
            app.dispatch_action(UiAction::SeekMs(80));
            app.dispatch_action(UiAction::SetTheme(ThemePreference::Dark));
            app.dispatch_action(UiAction::SwitchLayout(LayoutMode::Classic));

            // Unsafe URLs must be rejected; HTTPS URLs accepted cleanly.
            app.dispatch_action(UiAction::OpenExternalUrl("javascript:alert(1)".to_string()));
            assert!(app
                .view_model()
                .status_banner
                .as_deref()
                .is_some_and(|b| b.contains("Blocked unsafe external URL")));

            app.dispatch_action(UiAction::OpenExternalUrl(
                "https://zerolog.ch/music-player/".to_string(),
            ));
            assert!(app
                .view_model()
                .status_banner
                .as_deref()
                .is_some_and(|b| b.contains("Validated external HTTPS link")));

            // Graceful shutdown persists settings & session with autoplay_on_restart = false.
            app.shutdown();
        }

        // Reopen database and confirm restored settings & session NEVER autoplay.
        let reopened_storage = Storage::open(&db_path).expect("reopen disk storage");
        let restored =
            NativeMusicPlayerApp::new_headless(reopened_storage).expect("reopen headless app");
        assert_eq!(restored.view_model().theme, ThemePreference::Dark);
        assert_eq!(restored.view_model().layout, LayoutMode::Classic);
        assert_eq!(restored.view_model().player_state, PlayerState::Idle);
        assert_eq!(restored.view_model().position_ms, 80);
        assert_eq!(restored.view_model().queue.len(), 1);
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    #[test]
    fn keyboard_shortcuts_ctrl_1_2_3_ctrl_f_and_space_respect_text_focus() {
        let fixture_dir = unique_temp_dir("shortcuts");
        let _ = write_fixture_library(&fixture_dir.0, 1).expect("write wav fixture");

        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let mut app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");
        app.scan_local_directory(&fixture_dir.0);

        let ctx = egui::Context::default();

        // Warm-up frame so widgets initialize cleanly.
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.step_ui_frame(ctx);
        });

        // Ctrl+2 -> Discovery, Ctrl+3 -> Classic, Ctrl+1 -> Library.
        for (key, expected) in [
            (Key::Num2, LayoutMode::Discovery),
            (Key::Num3, LayoutMode::Classic),
            (Key::Num1, LayoutMode::Library),
        ] {
            let mut raw = egui::RawInput::default();
            raw.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            });
            let _ = ctx.run(raw, |ctx| {
                app.step_ui_frame(ctx);
            });
            assert_eq!(app.view_model().layout, expected);
        }

        // Space toggles play/pause when no text input is focused.
        let mut space_input = egui::RawInput::default();
        space_input.events.push(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let _ = ctx.run(space_input, |ctx| {
            app.step_ui_frame(ctx);
        });
        assert_eq!(*app.player_actor().state(), PlayerState::Playing);

        // Ctrl+F switches to Search section and focuses the search bar.
        app.view_model_mut().active_section = NavSection::Settings;
        let mut ctrl_f = egui::RawInput::default();
        ctrl_f.events.push(egui::Event::Key {
            key: Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });
        let _ = ctx.run(ctrl_f, |ctx| {
            app.step_ui_frame(ctx);
        });
        assert_eq!(app.view_model().active_section, NavSection::Search);

        // Next frame renders the Search TextEdit and transfers focus to it.
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            app.step_ui_frame(ctx);
        });
        assert!(ctx.wants_keyboard_input());

        // Space while text input has focus MUST NOT pause playback.
        let mut space_while_typing = egui::RawInput::default();
        space_while_typing.events.push(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let _ = ctx.run(space_while_typing, |ctx| {
            app.step_ui_frame(ctx);
        });
        assert_eq!(*app.player_actor().state(), PlayerState::Playing);
    }

    #[cfg(not(all(feature = "spotify-standalone", not(feature = "multi-service"))))]
    #[test]
    fn youtube_opt_in_connect_at_own_risk_toggles_cleanly() {
        let storage = Storage::open_in_memory().expect("open in-memory storage");
        let mut app = NativeMusicPlayerApp::new_headless(storage).expect("init headless app");

        app.dispatch_action(UiAction::SwitchProvider(ProviderId::YouTubeMusic));
        assert!(!app.view_model().youtube_opt_in_enabled);
        assert!(!app.view_model().active_provider_can_play_in_app());

        // Attempting opt-in without risk acknowledgement MUST fail closed.
        app.dispatch_action(UiAction::SetYouTubeOptIn {
            enabled: true,
            risk_acknowledged: false,
            resolver_binary: "yt-dlp".to_string(),
        });
        assert!(!app.view_model().youtube_opt_in_enabled);
        assert!(!app.view_model().active_provider_can_play_in_app());

        // Explicit risk acknowledgement enables BYO local yt-dlp mode while keeping DSP disabled.
        app.dispatch_action(UiAction::SetYouTubeOptIn {
            enabled: true,
            risk_acknowledged: true,
            resolver_binary: "/usr/bin/yt-dlp".to_string(),
        });
        assert!(app.view_model().youtube_opt_in_enabled);
        assert_eq!(app.view_model().youtube_resolver_binary, "/usr/bin/yt-dlp");
        assert!(app.view_model().active_provider_can_play_in_app());
        assert!(!app.view_model().is_dsp_allowed());

        // Disabling restores default ADR-002 blocked state.
        app.dispatch_action(UiAction::SetYouTubeOptIn {
            enabled: false,
            risk_acknowledged: false,
            resolver_binary: "yt-dlp".to_string(),
        });
        assert!(!app.view_model().youtube_opt_in_enabled);
        assert!(!app.view_model().active_provider_can_play_in_app());
        assert!(app
            .view_model()
            .status_banner
            .as_deref()
            .is_some_and(|b| b.contains("ADR-002")));
    }
}
