//! ZeroLog Native Music Player — Pure Rust Android Mobile App.
//!
//! Shares `nmp-core`, `nmp-audio`, `nmp-storage`, `nmp-providers`, and `nmp-ui`
//! directly with the desktop client. Renders a touch-first mobile interface via
//! `egui 0.31` + `eframe` (`glow` OpenGL ES 3.0 + `android-native-activity`) and
//! outputs native PCM audio via `cpal` / Oboe / AAudio.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use nmp_audio::{
    AudioEngine, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext, EQ_BAND_COUNT,
    EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB,
};
use nmp_core::{
    AccountId, AccountStatus, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerActor,
    PlayerCommand, PlayerState, PolicyGate, ProviderId, RepeatMode, ThemePreference, Track,
    UiDensity,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::youtube::{
    YouTubeMusicProvider, YouTubeOptInConfig, DEFAULT_YT_RESOLVER_BINARY,
};
use nmp_providers::{MusicProvider, PageRequest, ProviderRegistry};
use nmp_storage::Storage;
use nmp_ui::{apply_theme, format_duration_ms, next_repeat_mode, policy_status_label};

/// Mobile bottom navigation tabs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MobileTab {
    Library,
    NowPlaying,
    Sources,
    Equalizer,
}

impl MobileTab {
    pub fn label(self) -> &'static str {
        match self {
            MobileTab::Library => "Library",
            MobileTab::NowPlaying => "Playing",
            MobileTab::Sources => "Sources",
            MobileTab::Equalizer => "EQ",
        }
    }
}

/// Dynamic audio output wrapper so Android can use Oboe/AAudio via CPAL and
/// gracefully fall back to `NullAudioOutput` in headless/emulator environments.
pub enum MobileAudioOutput {
    #[cfg(feature = "cpal-output")]
    Cpal(nmp_audio::CpalAudioOutput),
    Null(NullAudioOutput),
}

impl MobileAudioOutput {
    pub fn new_best_effort() -> Self {
        #[cfg(feature = "cpal-output")]
        {
            if let Ok(cpal) = nmp_audio::CpalAudioOutput::new(nmp_audio::AudioFormat::default()) {
                return Self::Cpal(cpal);
            }
        }
        Self::Null(NullAudioOutput::default())
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(_) => "CPAL / Oboe (AAudio)",
            Self::Null(_) => "Null Audio Output",
        }
    }
}

impl AudioOutputBackend for MobileAudioOutput {
    fn name(&self) -> &str {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.name(),
            Self::Null(n) => n.name(),
        }
    }

    fn list_devices(&self) -> Result<Vec<nmp_audio::AudioDeviceInfo>, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.list_devices(),
            Self::Null(n) => n.list_devices(),
        }
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.write_samples(samples),
            Self::Null(n) => n.write_samples(samples),
        }
    }

    fn current_format(&self) -> nmp_audio::AudioFormat {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.current_format(),
            Self::Null(n) => n.current_format(),
        }
    }

    fn set_format(&mut self, format: nmp_audio::AudioFormat) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.set_format(format),
            Self::Null(n) => n.set_format(format),
        }
    }

    fn flush(&mut self) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.flush(),
            Self::Null(n) => n.flush(),
        }
    }
}

/// Core mobile player application state and `eframe::App` implementation.
pub struct MobileMusicApp {
    tab: MobileTab,
    theme: ThemePreference,
    active_provider: ProviderId,
    search_query: String,
    tracks: Vec<Track>,
    actor: PlayerActor,
    audio: AudioEngine<MobileAudioOutput>,
    _storage: Storage,
    registry: ProviderRegistry,
    local_provider: Arc<LocalProvider>,
    youtube_provider: Arc<YouTubeMusicProvider>,
    rt: tokio::runtime::Runtime,
    eq_enabled: bool,
    eq_gains_db: [f32; EQ_BAND_COUNT],
    volume: f32,
    muted: bool,
    shuffle: bool,
    youtube_risk_checked: bool,
    youtube_resolver_binary: String,
    status_banner: Option<String>,
    music_dirs: Vec<PathBuf>,
    last_pump: Option<Instant>,
}

impl MobileMusicApp {
    /// Initializes the mobile player with SQLite storage inside `data_dir` (or in-memory fallback).
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        let storage = data_dir
            .as_ref()
            .and_then(|dir| {
                let _ = std::fs::create_dir_all(dir);
                Storage::open(&dir.join("zerolog-music.db")).ok()
            })
            .unwrap_or_else(|| {
                Storage::open_in_memory().expect("in-memory SQLite storage must open")
            });

        let mut registry = ProviderRegistry::with_default_providers();
        let local_provider = Arc::new(LocalProvider::new_default());
        registry.register(Arc::clone(&local_provider) as Arc<dyn MusicProvider>);

        let youtube_provider = Arc::new(YouTubeMusicProvider::new_default());
        registry.register(Arc::clone(&youtube_provider) as Arc<dyn MusicProvider>);

        let mut actor = PlayerActor::new();
        let local_gate = registry
            .policy_gate(ProviderId::Local)
            .unwrap_or_else(|| PolicyGate::default_for(ProviderId::Local));
        let _ = actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider: ProviderId::Local,
                account: AccountId::local_default(),
            },
            &local_gate,
        );

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime must start");

        let mut music_dirs = vec![
            PathBuf::from("/storage/emulated/0/Music"),
            PathBuf::from("/sdcard/Music"),
            PathBuf::from("/storage/emulated/0/Download"),
        ];
        if let Some(dir) = data_dir {
            music_dirs.push(dir.join("Music"));
        }

        let audio = AudioEngine::new(MobileAudioOutput::new_best_effort());
        let mut app = Self {
            tab: MobileTab::Library,
            theme: ThemePreference::Dark,
            active_provider: ProviderId::Local,
            search_query: String::new(),
            tracks: Vec::new(),
            actor,
            audio,
            _storage: storage,
            registry,
            local_provider,
            youtube_provider,
            rt,
            eq_enabled: false,
            eq_gains_db: [0.0; EQ_BAND_COUNT],
            volume: 0.85,
            muted: false,
            shuffle: false,
            youtube_risk_checked: false,
            youtube_resolver_binary: DEFAULT_YT_RESOLVER_BINARY.to_string(),
            status_banner: None,
            music_dirs,
            last_pump: None,
        };

        app.scan_local_music();
        app
    }

    /// Scans known Android / local music directories for audio files.
    pub fn scan_local_music(&mut self) {
        let mut total_scanned = 0usize;
        for dir in &self.music_dirs {
            if dir.is_dir() {
                if let Ok(count) = self.local_provider.scan_directory(dir) {
                    total_scanned = total_scanned.saturating_add(count);
                }
            }
        }
        self.reload_active_tracks();
        if total_scanned > 0 {
            self.status_banner = Some(format!(
                "Indexed {total_scanned} local tracks ({}).",
                self.audio.output().backend_name()
            ));
        } else if self.tracks.is_empty() {
            self.status_banner = Some(
                "Place FLAC, MP3, AAC, OGG, or WAV files in /sdcard/Music and tap Scan."
                    .to_string(),
            );
        }
    }

    /// Scans an explicit directory (used in tests and custom folder picks).
    pub fn scan_directory(&mut self, dir: &Path) -> usize {
        match self.local_provider.scan_directory(dir) {
            Ok(count) => {
                self.reload_active_tracks();
                count
            }
            Err(_) => 0,
        }
    }

    fn active_gate(&self) -> PolicyGate {
        self.registry
            .policy_gate(self.active_provider)
            .unwrap_or_else(|| PolicyGate::default_for(self.active_provider))
    }

    fn active_backend(&self) -> PlaybackBackend {
        self.registry
            .get(self.active_provider)
            .map(|p| p.capabilities().playback_backend)
            .unwrap_or(PlaybackBackend::Unavailable)
    }

    fn is_dsp_allowed(&self) -> bool {
        let gate = self.active_gate();
        MultiServicePolicy::can_apply_dsp(&gate, self.active_backend())
    }

    fn reload_active_tracks(&mut self) {
        let Some(provider) = self.registry.get(self.active_provider) else {
            self.tracks.clear();
            return;
        };
        let page = PageRequest::new(500);
        match self.rt.block_on(provider.library_tracks(page)) {
            Ok(p) => {
                self.tracks = p.items;
            }
            Err(_) => {
                self.tracks.clear();
            }
        }
    }

    pub fn switch_provider(&mut self, provider: ProviderId) {
        if self.active_provider == provider {
            return;
        }
        self.active_provider = provider;
        self.last_pump = None;
        let _ = self.audio.unload();
        let gate = self.active_gate();
        let _ = self.actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider,
                account: AccountId::local_default(),
            },
            &gate,
        );
        if !self.is_dsp_allowed() {
            self.eq_enabled = false;
            self.audio.eq_mut().enabled = false;
        }
        self.reload_active_tracks();
        self.status_banner = Some(format!(
            "{}: {}",
            provider.display_name(),
            policy_status_label(gate.status)
        ));
    }

    pub fn toggle_youtube_opt_in(&mut self, enable: bool) {
        if enable {
            let cfg = YouTubeOptInConfig {
                enabled: true,
                risk_acknowledged: self.youtube_risk_checked,
                resolver_binary: self.youtube_resolver_binary.trim().to_string(),
            };
            match self.youtube_provider.enable_at_own_risk(cfg) {
                Ok(()) => {
                    self.status_banner = Some(
                        "YouTube Music connected at your own risk (BYO local yt-dlp). Zero DRM/ad bypass."
                            .to_string(),
                    );
                }
                Err(err) => {
                    self.status_banner = Some(format!("YouTube Music opt-in rejected: {err}"));
                }
            }
        } else {
            self.youtube_provider.disable_at_own_risk();
            self.youtube_risk_checked = false;
            self.status_banner = Some(
                "YouTube Music disconnected — restored ADR-002 default blocked posture."
                    .to_string(),
            );
        }
    }

    pub fn play_track(&mut self, track: Track) {
        let gate = self.active_gate();
        let backend = self.active_backend();
        if gate.is_blocked() || backend == PlaybackBackend::Unavailable {
            self.status_banner = Some(format!(
                "Playback blocked by policy ({}) for {}.",
                gate.adr_ref,
                self.active_provider.display_name()
            ));
            return;
        }

        let _ = self
            .actor
            .apply_command(PlayerCommand::PlayTrack(track.clone()), &gate);

        if track.id.provider == ProviderId::Local {
            let path = PathBuf::from(&track.id.opaque_id);
            let policy = PlaybackPolicyContext::new(gate.clone(), backend);
            match self.audio.load_file(&path, policy) {
                Ok(_meta) => {
                    let gen = self.actor.generation();
                    let _ = self.actor.apply_command(PlayerCommand::ReconcileRemoteState { generation: gen, state: PlayerState::Playing, position_ms: 0 }, &gate);
                    self.last_pump = Some(Instant::now());
                    self.tab = MobileTab::NowPlaying;
                    self.status_banner = Some(format!("Playing: {}", track.title));
                }
                Err(err) => {
                    self.status_banner = Some(format!("Decode error: {err}"));
                }
            }
        } else {
            self.status_banner = Some(format!(
                "{} playback requires active server/resolver stream.",
                track.id.provider.display_name()
            ));
        }
    }

    pub fn toggle_play_pause(&mut self) {
        let gate = self.active_gate();
        match self.actor.state() {
            PlayerState::Playing => {
                let _ = self.actor.apply_command(PlayerCommand::Pause, &gate);
                self.last_pump = None;
            }
            PlayerState::Paused => {
                let _ = self.actor.apply_command(PlayerCommand::Resume, &gate);
                self.last_pump = Some(Instant::now());
            }
            _ => {
                if let Some(first) = self.tracks.first().cloned() {
                    self.play_track(first);
                }
            }
        }
    }

    fn pump_audio(&mut self) {
        if *self.actor.state() != PlayerState::Playing {
            return;
        }
        let now = Instant::now();
        let elapsed = self
            .last_pump
            .map(|prev| now.saturating_duration_since(prev))
            .unwrap_or_else(|| Duration::from_millis(20))
            .min(Duration::from_millis(100));
        self.last_pump = Some(now);

        let sr = self.audio.current_format().sample_rate_hz.max(8_000) as f64;
        let frames = ((elapsed.as_secs_f64() * sr).round() as usize).clamp(256, 8192);
        let _ = self.audio.render_frames(frames);
        let pos_ms = self.audio.position_ms();
        let gen = self.actor.generation();
        let gate = self.active_gate();
        let _ = self.actor.apply_command(PlayerCommand::ReconcileRemoteState { generation: gen, state: PlayerState::Playing, position_ms: pos_ms }, &gate);
    }

    fn filtered_tracks(&self) -> Vec<&Track> {
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.tracks.iter().collect();
        }
        self.tracks
            .iter()
            .filter(|t| {
                t.title.to_ascii_lowercase().contains(&q)
                    || t.artist.to_ascii_lowercase().contains(&q)
                    || t.album.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        apply_theme(
            ctx,
            self.theme,
            LayoutMode::Library,
            UiDensity::Comfortable,
            1.15,
        );
        self.pump_audio();

        // Top app header bar
        egui::TopBottomPanel::top("mobile_top_bar")
            .exact_height(56.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.heading("ZeroLog Music");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let theme_lbl = match self.theme {
                            ThemePreference::Dark => "Light",
                            _ => "Dark",
                        };
                        if ui
                            .add_sized([68.0, 36.0], egui::Button::new(theme_lbl))
                            .clicked()
                        {
                            self.theme = match self.theme {
                                ThemePreference::Dark => ThemePreference::Light,
                                _ => ThemePreference::Dark,
                            };
                        }
                        if ui
                            .add_sized([68.0, 36.0], egui::Button::new("Scan"))
                            .clicked()
                        {
                            self.scan_local_music();
                        }
                    });
                });
            });

        // Bottom touch navigation bar
        egui::TopBottomPanel::bottom("mobile_bottom_nav")
            .exact_height(64.0)
            .show(ctx, |ui| {
                let width = (ui.available_width() / 4.0 - 6.0).max(60.0);
                ui.horizontal_centered(|ui| {
                    for tab in [
                        MobileTab::Library,
                        MobileTab::NowPlaying,
                        MobileTab::Sources,
                        MobileTab::Equalizer,
                    ] {
                        let selected = self.tab == tab;
                        if ui
                            .add_sized(
                                [width, 46.0],
                                egui::SelectableLabel::new(selected, tab.label()),
                            )
                            .clicked()
                        {
                            self.tab = tab;
                        }
                    }
                });
            });

        // Main screen content
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(banner) = &self.status_banner {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(banner).small());
                });
                ui.add_space(8.0);
            }

            match self.tab {
                MobileTab::Library => self.render_library_tab(ui),
                MobileTab::NowPlaying => self.render_now_playing_tab(ui),
                MobileTab::Sources => self.render_sources_tab(ui),
                MobileTab::Equalizer => self.render_eq_tab(ui),
            }
        });

        if *self.actor.state() == PlayerState::Playing {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
    }

    fn render_library_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(self.active_provider.display_name())
                    .strong()
                    .size(16.0),
            );
            ui.label(format!("({} tracks)", self.tracks.len()));
        });
        ui.add_space(6.0);

        ui.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .desired_width(f32::INFINITY)
                .hint_text("Search tracks, artists, albums..."),
        );
        ui.add_space(8.0);

        let tracks_cloned: Vec<Track> = self.filtered_tracks().into_iter().cloned().collect();
        if tracks_cloned.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.label("No tracks loaded for this source yet.");
                ui.add_space(8.0);
                if self.active_provider == ProviderId::Local
                    && ui
                        .add_sized([200.0, 46.0], egui::Button::new("Scan /sdcard/Music"))
                        .clicked()
                {
                    self.scan_local_music();
                }
            });
            return;
        }

        let current_id = self.actor.queue().current_track().map(|t| t.id.clone());

        egui::ScrollArea::vertical().show(ui, |ui| {
            for track in tracks_cloned {
                let is_active = current_id.as_ref() == Some(&track.id);
                let title = if is_active {
                    format!("> {}", track.title)
                } else {
                    track.title.clone()
                };
                let subtitle = format!(
                    "{} · {} · {}",
                    track.artist,
                    track.album,
                    format_duration_ms(track.duration_ms)
                );
                let resp = ui.add_sized(
                    [ui.available_width(), 54.0],
                    egui::Button::new(format!("{title}\n{subtitle}")),
                );
                if resp.clicked() {
                    self.play_track(track);
                }
                ui.add_space(4.0);
            }
        });
    }

    fn render_now_playing_tab(&mut self, ui: &mut egui::Ui) {
        let current = self.actor.queue().current_track().cloned();
        let state = self.actor.state().clone();
        let pos_ms = self.actor.position_ms();
        let dur_ms = current.as_ref().map_or(0, |t| t.duration_ms);

        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            if let Some(track) = &current {
                ui.heading(&track.title);
                ui.add_space(4.0);
                ui.label(egui::RichText::new(&track.artist).size(15.0));
                ui.label(egui::RichText::new(&track.album).weak());
            } else {
                ui.heading("Nothing Playing");
                ui.label("Pick a track from Library to start playback.");
            }
            ui.add_space(20.0);
        });

        let mut seek_val = pos_ms as f32;
        let max_val = dur_ms.max(1) as f32;
        if ui
            .add(egui::Slider::new(&mut seek_val, 0.0..=max_val).show_value(false))
            .changed()
        {
            let target_ms = seek_val as u64;
            let _ = self.audio.seek_ms(target_ms);
            let gate = self.active_gate();
            let _ = self.actor.apply_command(PlayerCommand::SeekMs(target_ms), &gate);
        }
        ui.horizontal(|ui| {
            ui.label(format_duration_ms(pos_ms));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format_duration_ms(dur_ms));
            });
        });

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            let btn_w = ((ui.available_width() - 16.0) / 3.0).max(72.0);
            if ui
                .add_sized([btn_w, 52.0], egui::Button::new("Prev"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Previous, &gate);
            }
            let play_label = if state == PlayerState::Playing {
                "Pause"
            } else {
                "Play"
            };
            if ui
                .add_sized([btn_w, 52.0], egui::Button::new(play_label))
                .clicked()
            {
                self.toggle_play_pause();
            }
            if ui
                .add_sized([btn_w, 52.0], egui::Button::new("Next"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Next, &gate);
            }
        });

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label("Volume");
            if ui
                .add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false))
                .changed()
            {
                self.audio.set_volume(self.volume);
            }
            if ui
                .button(if self.muted { "Unmute" } else { "Mute" })
                .clicked()
            {
                self.muted = !self.muted;
                self.audio.set_muted(self.muted);
            }
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.selectable_label(self.shuffle, "Shuffle").clicked() {
                self.shuffle = !self.shuffle;
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::SetShuffle(self.shuffle), &gate);
            }
            let repeat_mode = self.actor.queue().repeat_mode();
            let repeat_label = match repeat_mode {
                RepeatMode::Off => "Repeat: Off",
                RepeatMode::All => "Repeat: All",
                RepeatMode::One => "Repeat: One",
            };
            if ui.button(repeat_label).clicked() {
                let next = next_repeat_mode(repeat_mode);
                let gate = self.active_gate();
                let _ = self
                    .actor
                    .apply_command(PlayerCommand::SetRepeat(next), &gate);
            }
        });
    }

    fn render_sources_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Music Sources (14 Providers)");
        ui.label(
            egui::RichText::new(
                "ZeroLog enforces honest provider policy gates — zero hidden scraping or DRM bypass.",
            )
            .small()
            .weak(),
        );
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let opt_in_active = self.youtube_provider.is_opt_in_enabled();
            ui.label(
                egui::RichText::new(if opt_in_active {
                    "YouTube Music — Connected at Your Own Risk (BYO yt-dlp)"
                } else {
                    "YouTube Music — Blocked by default (ADR-002)"
                })
                .strong(),
            );
            if opt_in_active {
                if ui
                    .add_sized(
                        [ui.available_width(), 44.0],
                        egui::Button::new("Disconnect (restore ADR-002 default)"),
                    )
                    .clicked()
                {
                    self.toggle_youtube_opt_in(false);
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("Resolver:");
                    ui.text_edit_singleline(&mut self.youtube_resolver_binary);
                });
                ui.checkbox(
                    &mut self.youtube_risk_checked,
                    "I accept sole YouTube ToS responsibility (BYO local yt-dlp)",
                );
                let can_connect =
                    self.youtube_risk_checked && !self.youtube_resolver_binary.trim().is_empty();
                if ui
                    .add_enabled(
                        can_connect,
                        egui::Button::new("Connect at your own risk")
                            .min_size(egui::vec2(ui.available_width(), 44.0)),
                    )
                    .clicked()
                {
                    self.toggle_youtube_opt_in(true);
                }
            }
        });

        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for &pid in ProviderId::all() {
                let gate = self
                    .registry
                    .policy_gate(pid)
                    .unwrap_or_else(|| PolicyGate::default_for(pid));
                let status = self
                    .registry
                    .get(pid)
                    .map(|p| p.account_status())
                    .unwrap_or(AccountStatus::Disconnected);
                let badge = match &status {
                    AccountStatus::Connected { display_name } => {
                        format!("Connected ({display_name})")
                    }
                    _ => policy_status_label(gate.status).to_string(),
                };
                let selected = self.active_provider == pid;
                let row_text = format!("{} — {badge}", pid.display_name());
                if ui
                    .add_sized(
                        [ui.available_width(), 46.0],
                        egui::SelectableLabel::new(selected, row_text),
                    )
                    .clicked()
                {
                    self.switch_provider(pid);
                }
                ui.add_space(3.0);
            }
        });
    }

    fn render_eq_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("10-Band Parametric EQ");
        let allowed = self.is_dsp_allowed();
        if !allowed {
            ui.label(
                egui::RichText::new(format!(
                    "EQ disabled by policy for {}. Switch to Local Files, Internet Radio, or a self-hosted server to enable DSP.",
                    self.active_provider.display_name()
                ))
                .color(egui::Color32::from_rgb(220, 140, 60)),
            );
            return;
        }

        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.eq_enabled, "Enable 10-Band EQ")
                .changed()
            {
                self.audio.eq_mut().enabled = self.eq_enabled;
            }
            if ui.button("Reset Flat").clicked() {
                self.eq_gains_db = [0.0; EQ_BAND_COUNT];
                self.audio.eq_mut().set_gains(self.eq_gains_db);
            }
        });
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            for idx in 0..EQ_BAND_COUNT {
                let hz = EQ_BAND_FREQUENCIES_HZ[idx];
                let lbl = if hz >= 1000.0 {
                    format!("{:.0} kHz", hz / 1000.0)
                } else {
                    format!("{hz:.0} Hz")
                };
                ui.horizontal(|ui| {
                    ui.add_sized([58.0, 28.0], egui::Label::new(lbl));
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.eq_gains_db[idx],
                                EQ_MIN_GAIN_DB..=EQ_MAX_GAIN_DB,
                            )
                            .suffix(" dB"),
                        )
                        .changed()
                    {
                        self.audio.eq_mut().set_gains(self.eq_gains_db);
                    }
                });
            }
        });
    }
}

impl eframe::App for MobileMusicApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }
}

/// Android NativeActivity entry point called by the Android OS loader.
#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: android_activity::AndroidApp) {
    let data_dir = app.internal_data_path();
    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);

    let _ = eframe::run_native(
        "ZeroLog Music",
        options,
        Box::new(move |_cc| Ok(Box::new(MobileMusicApp::new(data_dir)))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_app_initializes_and_renders_all_tabs() {
        let mut app = MobileMusicApp::new(None);
        assert_eq!(app.active_provider, ProviderId::Local);
        assert!(app.is_dsp_allowed());

        let ctx = egui::Context::default();
        for tab in [
            MobileTab::Library,
            MobileTab::NowPlaying,
            MobileTab::Sources,
            MobileTab::Equalizer,
        ] {
            app.tab = tab;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.render_ui(ctx);
            });
        }
    }

    #[test]
    fn mobile_youtube_opt_in_fails_closed_without_risk_ack() {
        let mut app = MobileMusicApp::new(None);
        app.switch_provider(ProviderId::YouTubeMusic);
        assert!(!app.is_dsp_allowed());

        app.youtube_risk_checked = false;
        app.toggle_youtube_opt_in(true);
        assert!(!app.youtube_provider.is_opt_in_enabled());

        app.youtube_risk_checked = true;
        app.toggle_youtube_opt_in(true);
        assert!(app.youtube_provider.is_opt_in_enabled());
        assert!(!app.is_dsp_allowed());

        app.toggle_youtube_opt_in(false);
        assert!(!app.youtube_provider.is_opt_in_enabled());
    }
}
