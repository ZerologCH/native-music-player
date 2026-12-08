//! Lazy-initialized provider-neutral desktop SDK engine and configuration builder.

use std::path::PathBuf;

use music_power::{
    EvictionAction, EvictionPlan, LocalPerfHud, LocalPerfHudSnapshot, MemoryPressureMonitor,
    PerformanceProfile, ProcessMemorySample, ResourceBudget, SystemCapabilities,
};
use nmp_audio::{AudioEngine, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext};
use nmp_core::{PlaybackBackend, PlayerActor, PolicyGate, ProviderId};
use nmp_gpu::{GpuPreference, RepaintPolicy, TextureCache};
use nmp_storage::{CoverCachePolicy, Storage};
use serde::{Deserialize, Serialize};

use crate::accessibility::AccessibilityConfig;
use crate::error::SdkError;
use crate::shortcuts::ShortcutRegistry;

/// Local SQLite persistence mode for [`SdkEngine`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StorageMode {
    /// Ephemeral in-memory SQLite database (ideal for tests, examples, and stateless tools).
    #[default]
    InMemory,
    /// Persistent on-disk SQLite database at the specified local path.
    SqliteFile(PathBuf),
}

/// Provider-neutral configuration builder for [`SdkEngine`].
///
/// Contains strictly local settings (performance profile, accessibility, shortcuts, local
/// SQLite storage mode, GPU adapter preference, and opt-in local perf HUD) with zero
/// commercial provider credentials, client secrets, tokens, or network client settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SdkConfig {
    /// Requested adaptive performance profile (`Automatic` by default).
    pub profile: PerformanceProfile,
    /// Accessibility settings (`font_scale` in `0.85..=2.0`, contrast, reduced motion, etc.).
    pub accessibility: AccessibilityConfig,
    /// Configurable desktop keyboard shortcuts validated for zero conflicts.
    pub shortcuts: ShortcutRegistry,
    /// Local storage persistence mode (lazily opened on first storage access).
    pub storage_mode: StorageMode,
    /// GPU adapter selection preference (`Auto` = iGPU-first).
    pub gpu_preference: GpuPreference,
    /// Opt-in flag for the strictly local performance HUD (`false` by default, zero telemetry).
    pub enable_perf_hud: bool,
    /// Optional explicit hardware capability snapshot (useful for deterministic 1 GiB testing).
    pub capabilities_override: Option<SystemCapabilities>,
}

impl Default for SdkConfig {
    fn default() -> Self {
        Self {
            profile: PerformanceProfile::Automatic,
            accessibility: AccessibilityConfig::default(),
            shortcuts: ShortcutRegistry::default_desktop(),
            storage_mode: StorageMode::InMemory,
            gpu_preference: GpuPreference::Auto,
            enable_perf_hud: false,
            capabilities_override: None,
        }
    }
}

impl SdkConfig {
    /// Creates a new default provider-neutral [`SdkConfig`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the requested [`PerformanceProfile`].
    #[must_use]
    pub fn with_profile(mut self, profile: PerformanceProfile) -> Self {
        self.profile = profile;
        self
    }

    /// Sets the [`AccessibilityConfig`].
    #[must_use]
    pub fn with_accessibility(mut self, accessibility: AccessibilityConfig) -> Self {
        self.accessibility = accessibility;
        self
    }

    /// Sets a custom [`ShortcutRegistry`].
    #[must_use]
    pub fn with_shortcuts(mut self, shortcuts: ShortcutRegistry) -> Self {
        self.shortcuts = shortcuts;
        self
    }

    /// Configures persistent SQLite storage at `path` (opened lazily on first access).
    #[must_use]
    pub fn with_storage_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.storage_mode = StorageMode::SqliteFile(path.into());
        self
    }

    /// Configures ephemeral in-memory SQLite storage (opened lazily on first access).
    #[must_use]
    pub fn with_in_memory_storage(mut self) -> Self {
        self.storage_mode = StorageMode::InMemory;
        self
    }

    /// Sets the [`GpuPreference`] (default: [`GpuPreference::Auto`] iGPU-first).
    #[must_use]
    pub fn with_gpu_preference(mut self, preference: GpuPreference) -> Self {
        self.gpu_preference = preference;
        self
    }

    /// Enables or disables the strictly local opt-in performance HUD (`false` by default).
    #[must_use]
    pub fn with_perf_hud_enabled(mut self, enabled: bool) -> Self {
        self.enable_perf_hud = enabled;
        self
    }

    /// Overrides automatic host capability detection with an explicit [`SystemCapabilities`].
    #[must_use]
    pub fn with_capabilities_override(mut self, capabilities: SystemCapabilities) -> Self {
        self.capabilities_override = Some(capabilities);
        self
    }

    /// Validates accessibility bounds and shortcut conflict freedom.
    pub fn validate(&self) -> Result<(), SdkError> {
        self.accessibility.validate()?;
        if let Err(conflicts) = self.shortcuts.validate() {
            if let Some(first) = conflicts.into_iter().next() {
                return Err(SdkError::ShortcutConflict {
                    binding: first.binding,
                    existing_action: first.existing_action,
                    requested_action: first.conflicting_action,
                });
            }
        }
        Ok(())
    }

    /// Validates configuration and constructs a lazy-initialized [`SdkEngine`].
    pub fn build(self) -> Result<SdkEngine, SdkError> {
        SdkEngine::new(self)
    }
}

/// Summary of safe cache evictions applied by [`SdkEngine::apply_eviction_plan`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvictionOutcome {
    /// Bytes freed from the decoded RGBA8 GPU artwork texture cache.
    pub artwork_gpu_bytes_freed: usize,
    /// Whether visual animations/ambient tint were disabled due to pressure.
    pub visual_effects_disabled: bool,
    /// Whether a speculative gapless preload track buffer was released.
    pub speculative_preload_cleared: bool,
    /// Always `true`: active playback state and user data are never dropped.
    pub playback_and_user_data_preserved: bool,
}

/// Provider-neutral local desktop SDK engine with lazy subsystem initialization.
///
/// Heavy subsystems (`nmp_storage::Storage`, `nmp_gpu::TextureCache`, and
/// `nmp_audio::AudioEngine`) are created strictly on demand so startup latency and idle
/// memory stay well within the 1 GiB / 30 MiB idle native target.
pub struct SdkEngine {
    config: SdkConfig,
    capabilities: SystemCapabilities,
    budget: ResourceBudget,
    player: PlayerActor,
    repaint_policy: RepaintPolicy,
    pressure_monitor: MemoryPressureMonitor,
    perf_hud: LocalPerfHud,
    storage: Option<Storage>,
    texture_cache: Option<TextureCache>,
    audio_engine: Option<AudioEngine<NullAudioOutput>>,
}

impl SdkEngine {
    /// Validates `config` and constructs a lightweight [`SdkEngine`] without eagerly
    /// opening SQLite, allocating texture buffers, or spawning audio pipelines.
    pub fn new(config: SdkConfig) -> Result<Self, SdkError> {
        config.validate()?;

        let capabilities = config
            .capabilities_override
            .clone()
            .unwrap_or_else(SystemCapabilities::detect);
        let budget = ResourceBudget::compute_with_accessibility(
            config.profile,
            &capabilities,
            config.accessibility.reduced_motion,
        );
        let repaint_policy = RepaintPolicy::with_intervals(
            budget.render_cadence.progress_tick_ms(),
            budget.render_cadence.interaction_window_ms(),
        );
        let pressure_monitor = MemoryPressureMonitor::new(budget.clone(), &capabilities);
        let mut perf_hud = LocalPerfHud::new();
        perf_hud.set_enabled(config.enable_perf_hud);

        Ok(Self {
            config,
            capabilities,
            budget,
            player: PlayerActor::new(),
            repaint_policy,
            pressure_monitor,
            perf_hud,
            storage: None,
            texture_cache: None,
            audio_engine: None,
        })
    }

    /// Returns the active [`SdkConfig`].
    #[must_use]
    pub fn config(&self) -> &SdkConfig {
        &self.config
    }

    /// Returns the detected (or overridden) [`SystemCapabilities`].
    #[must_use]
    pub fn capabilities(&self) -> &SystemCapabilities {
        &self.capabilities
    }

    /// Returns the currently active adaptive [`ResourceBudget`].
    #[must_use]
    pub fn budget(&self) -> &ResourceBudget {
        &self.budget
    }

    /// Returns an immutable reference to the deterministic [`PlayerActor`].
    #[must_use]
    pub fn player(&self) -> &PlayerActor {
        &self.player
    }

    /// Returns a mutable reference to the deterministic [`PlayerActor`].
    #[must_use]
    pub fn player_mut(&mut self) -> &mut PlayerActor {
        &mut self.player
    }

    /// Returns an immutable reference to the render-on-demand [`RepaintPolicy`].
    #[must_use]
    pub fn repaint_policy(&self) -> &RepaintPolicy {
        &self.repaint_policy
    }

    /// Returns a mutable reference to the render-on-demand [`RepaintPolicy`].
    #[must_use]
    pub fn repaint_policy_mut(&mut self) -> &mut RepaintPolicy {
        &mut self.repaint_policy
    }

    /// Returns the active [`AccessibilityConfig`].
    #[must_use]
    pub fn accessibility(&self) -> &AccessibilityConfig {
        &self.config.accessibility
    }

    /// Updates [`AccessibilityConfig`], recomputing [`ResourceBudget`] and repaint cadence.
    pub fn update_accessibility(
        &mut self,
        accessibility: AccessibilityConfig,
    ) -> Result<(), SdkError> {
        accessibility.validate()?;
        self.config.accessibility = accessibility;
        self.recompute_budget();
        Ok(())
    }

    /// Returns the active [`ShortcutRegistry`].
    #[must_use]
    pub fn shortcuts(&self) -> &ShortcutRegistry {
        &self.config.shortcuts
    }

    /// Returns a mutable reference to the active [`ShortcutRegistry`].
    #[must_use]
    pub fn shortcuts_mut(&mut self) -> &mut ShortcutRegistry {
        &mut self.config.shortcuts
    }

    /// Switches the requested [`PerformanceProfile`], recomputing [`ResourceBudget`] and
    /// dynamically resizing any already-initialized artwork cache.
    pub fn set_performance_profile(&mut self, profile: PerformanceProfile) {
        self.config.profile = profile;
        self.recompute_budget();
    }

    /// Returns an immutable reference to the opt-in [`LocalPerfHud`].
    #[must_use]
    pub fn perf_hud(&self) -> &LocalPerfHud {
        &self.perf_hud
    }

    /// Returns a mutable reference to the opt-in [`LocalPerfHud`].
    #[must_use]
    pub fn perf_hud_mut(&mut self) -> &mut LocalPerfHud {
        &mut self.perf_hud
    }

    /// Captures a [`LocalPerfHudSnapshot`] using the active profile and latest pressure state.
    #[must_use]
    pub fn perf_hud_snapshot(&self, current_rss_mib: f64) -> LocalPerfHudSnapshot {
        self.perf_hud.snapshot(
            current_rss_mib,
            self.budget.effective_profile,
            self.pressure_monitor.current_level(),
        )
    }

    /// Returns `true` if the SQLite storage subsystem has been lazily initialized.
    #[must_use]
    pub fn is_storage_initialized(&self) -> bool {
        self.storage.is_some()
    }

    /// Returns `true` if the decoded GPU artwork texture cache has been lazily initialized.
    #[must_use]
    pub fn is_texture_cache_initialized(&self) -> bool {
        self.texture_cache.is_some()
    }

    /// Returns `true` if the default local audio engine has been lazily initialized.
    #[must_use]
    pub fn is_audio_engine_initialized(&self) -> bool {
        self.audio_engine.is_some()
    }

    /// Lazily opens and returns the local [`Storage`] subsystem, sized to the active budget's
    /// disk cover cache cap.
    pub fn storage(&mut self) -> Result<&mut Storage, SdkError> {
        if self.storage.is_none() {
            let opened = match &self.config.storage_mode {
                StorageMode::InMemory => Storage::open_in_memory()?,
                StorageMode::SqliteFile(path) => Storage::open(path)?,
            };
            let cover_policy = CoverCachePolicy {
                max_total_bytes: self.budget.cover_disk_cache_bytes(),
                ..CoverCachePolicy::default()
            };
            self.storage = Some(opened.with_cover_policy(cover_policy));
        }
        Ok(self.storage.as_mut().expect("storage just initialized"))
    }

    /// Lazily allocates and returns the bounded RGBA8 [`TextureCache`], strictly capped to
    /// [`ResourceBudget::artwork_gpu_cache_bytes`] and [`ResourceBudget::max_artwork_dimension_px`].
    pub fn texture_cache(&mut self) -> &mut TextureCache {
        if self.texture_cache.is_none() {
            let max_bytes = self.budget.artwork_gpu_cache_bytes();
            let max_dim = self.budget.max_artwork_dimension_px;
            let max_entry_bytes = (max_dim as usize)
                .saturating_mul(max_dim as usize)
                .saturating_mul(4)
                .min(max_bytes);
            self.texture_cache = Some(TextureCache::with_limits(
                max_bytes,
                max_entry_bytes.max(4),
                max_dim,
            ));
        }
        self.texture_cache
            .as_mut()
            .expect("texture_cache just initialized")
    }

    /// Lazily initializes and returns the default local [`AudioEngine<NullAudioOutput>`]
    /// sized to [`ResourceBudget::audio_ringbuf_samples`].
    pub fn audio_engine(&mut self) -> &mut AudioEngine<NullAudioOutput> {
        if self.audio_engine.is_none() {
            self.audio_engine = Some(self.create_audio_engine(NullAudioOutput::default()));
        }
        self.audio_engine
            .as_mut()
            .expect("audio_engine just initialized")
    }

    /// Constructs a budget-sized [`AudioEngine`] backed by any caller-supplied
    /// [`AudioOutputBackend`] (e.g., `CaptureAudioOutput`, `NullAudioOutput`, or `CpalAudioOutput`).
    #[must_use]
    pub fn create_audio_engine<B: AudioOutputBackend>(&self, output: B) -> AudioEngine<B> {
        AudioEngine::with_ringbuf_capacity(output, self.budget.audio_ringbuf_samples)
    }

    /// Returns the provider-neutral [`PlaybackPolicyContext`] for local user-owned files.
    #[must_use]
    pub fn local_policy_context() -> PlaybackPolicyContext {
        PlaybackPolicyContext::new(
            PolicyGate::default_for(ProviderId::Local),
            PlaybackBackend::NativeAuthorized,
        )
    }

    /// Evaluates `sample` against [`MemoryPressureMonitor`] and returns an ordered safe
    /// [`EvictionPlan`].
    pub fn evaluate_memory_pressure(&mut self, sample: ProcessMemorySample) -> EvictionPlan {
        self.pressure_monitor.evaluate(sample)
    }

    /// Applies safe cache-eviction actions from `plan` to any initialized SDK caches without
    /// ever dropping active playback state, playback queue, or user library data.
    pub fn apply_eviction_plan(&mut self, plan: &EvictionPlan) -> EvictionOutcome {
        let mut outcome = EvictionOutcome {
            artwork_gpu_bytes_freed: 0,
            visual_effects_disabled: false,
            speculative_preload_cleared: false,
            playback_and_user_data_preserved: true,
        };

        for action in &plan.actions {
            match *action {
                EvictionAction::EvictArtworkGpuLru { target_cap_mib } => {
                    if let Some(cache) = self.texture_cache.as_mut() {
                        let before = cache.current_bytes();
                        let new_cap = (target_cap_mib as usize).saturating_mul(1024 * 1024);
                        cache.set_max_bytes(new_cap);
                        let after = cache.current_bytes();
                        outcome.artwork_gpu_bytes_freed = outcome
                            .artwork_gpu_bytes_freed
                            .saturating_add(before.saturating_sub(after));
                    }
                }
                EvictionAction::DisableNonEssentialVisualEffects => {
                    self.budget.animations_allowed = false;
                    self.budget.ambient_tint_allowed = false;
                    self.repaint_policy.set_active_animation(false);
                    outcome.visual_effects_disabled = true;
                }
                EvictionAction::ClearSpeculativePreloadBuffer => {
                    if let Some(audio) = self.audio_engine.as_mut() {
                        if audio.has_preloaded_next() {
                            audio.clear_preloaded_next();
                            outcome.speculative_preload_cleared = true;
                        }
                    }
                }
                EvictionAction::ShrinkCoverDiskCache { .. }
                | EvictionAction::TrimTransientQueryCaches
                | EvictionAction::ThrottleBackgroundDecodes { .. } => {}
            }
        }

        outcome
    }

    fn recompute_budget(&mut self) {
        self.budget = ResourceBudget::compute_with_accessibility(
            self.config.profile,
            &self.capabilities,
            self.config.accessibility.reduced_motion,
        );
        self.pressure_monitor
            .update_budget(self.budget.clone(), &self.capabilities);

        let was_playing = self.repaint_policy.is_playing;
        let was_minimized = self.repaint_policy.is_minimized;
        let mut next_policy = RepaintPolicy::with_intervals(
            self.budget.render_cadence.progress_tick_ms(),
            self.budget.render_cadence.interaction_window_ms(),
        );
        next_policy.set_playing(was_playing);
        next_policy.set_minimized(was_minimized);
        if !self.budget.animations_allowed {
            next_policy.set_active_animation(false);
        }
        self.repaint_policy = next_policy;

        if let Some(cache) = self.texture_cache.as_mut() {
            cache.set_max_bytes(self.budget.artwork_gpu_cache_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_power::{LowMemoryTier, MemoryPressureLevel, PowerSource, RenderCadenceMode};
    use nmp_audio::DecodedMetadata;
    use nmp_core::{PlayerCommand, PlayerState, Track, TrackRef};

    #[test]
    fn low_memory_1gib_initialization_is_lazy_and_strictly_clamped() {
        let caps = SystemCapabilities::simulated_1gib_device(PowerSource::Battery);
        let config = SdkConfig::new()
            .with_profile(PerformanceProfile::Automatic)
            .with_capabilities_override(caps)
            .with_accessibility(AccessibilityConfig {
                font_scale: 1.15,
                high_contrast: true,
                reduced_motion: false,
                keyboard_focus_visible: true,
                readable_spacing: true,
            });

        let mut engine = config.build().expect("1 GiB SDK initialization succeeds");

        // Lazy initialization proof: no heavy subsystem allocated at startup.
        assert!(!engine.is_storage_initialized());
        assert!(!engine.is_texture_cache_initialized());
        assert!(!engine.is_audio_engine_initialized());

        // 1 GiB + battery budget guarantees.
        let budget = engine.budget();
        assert_eq!(budget.memory_tier, LowMemoryTier::UltraLow1GiB);
        assert_eq!(budget.effective_profile, PerformanceProfile::Eco);
        assert_eq!(budget.idle_target_mib, 30);
        assert_eq!(budget.loaded_target_mib, 60);
        assert_eq!(budget.playback_target_mib, 100);
        assert_eq!(budget.artwork_gpu_cache_mib, 8);
        assert_eq!(budget.max_concurrent_image_decodes, 1);
        assert!(!budget.animations_allowed);
        assert!(!budget.ambient_tint_allowed);
        assert_eq!(budget.render_cadence, RenderCadenceMode::EcoThrottled);
        assert!(!engine.perf_hud().is_enabled());

        // Lazy texture cache respects 8 MiB / 512px 1 GiB cap upon first access.
        let cache = engine.texture_cache();
        assert_eq!(cache.max_bytes(), 8 * 1024 * 1024);
        assert_eq!(cache.max_dimension(), 512);
        assert!(engine.is_texture_cache_initialized());

        // Lazy storage initializes cleanly on demand.
        let storage = engine.storage().expect("lazy in-memory SQLite opens");
        assert_eq!(storage.schema_version().expect("schema version"), 2);
        assert!(engine.is_storage_initialized());
    }

    #[test]
    fn memory_pressure_eviction_shrinks_artwork_and_preload_without_dropping_playback_state() {
        let caps = SystemCapabilities::simulated_1gib_device(PowerSource::Ac);
        let mut engine = SdkConfig::new()
            .with_capabilities_override(caps)
            .build()
            .expect("engine builds");

        // Start local playback state on the player actor.
        let track = Track {
            id: TrackRef::local("song-1"),
            title: "Stay Intact".to_string(),
            artist: "Local Artist".to_string(),
            album: "Album".to_string(),
            album_artist: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 180_000,
            year: None,
            genre: None,
            artwork: nmp_core::ArtworkRef::None,
            codec: Some("pcm".to_string()),
            sample_rate_hz: Some(44_100),
            bitrate_kbps: None,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        };
        let gate = PolicyGate::default_for(ProviderId::Local);
        let _ = engine
            .player_mut()
            .apply_command(PlayerCommand::PlayTrack(track.clone()), &gate);
        assert_eq!(engine.player().state(), &PlayerState::Loading);

        // Populate 6 MiB of decoded artwork textures (six 512x512 RGBA8 images = 1 MiB each).
        {
            let cache = engine.texture_cache();
            for i in 0..6 {
                cache
                    .insert(format!("art-{i}"), 512, 512, vec![i as u8; 512 * 512 * 4])
                    .expect("insert 1 MiB cover");
            }
            assert_eq!(cache.current_bytes(), 6 * 1024 * 1024);
        }

        // Load a current track and a speculative gapless next track in the audio engine.
        {
            let meta = DecodedMetadata {
                duration_ms: 100,
                sample_rate_hz: 44_100,
                channels: 2,
                codec: "pcm".to_string(),
                title: Some("Stay Intact".to_string()),
                artist: None,
                album: None,
            };
            let pcm = vec![0.0_f32; 4410 * 2];
            let policy = SdkEngine::local_policy_context();
            let audio = engine.audio_engine();
            audio
                .load_pcm(meta.clone(), pcm.clone(), policy.clone())
                .expect("load active pcm");
            audio
                .preload_next_pcm(meta, pcm, policy)
                .expect("preload speculative next");
            assert!(audio.has_preloaded_next());
        }

        // Trigger critical memory pressure and apply safe evictions.
        let plan =
            engine.evaluate_memory_pressure(ProcessMemorySample::from_mib(130, 132, Some(96)));
        assert_eq!(plan.level, MemoryPressureLevel::Critical);
        let outcome = engine.apply_eviction_plan(&plan);

        assert!(outcome.artwork_gpu_bytes_freed >= 4 * 1024 * 1024);
        assert!(outcome.visual_effects_disabled);
        assert!(outcome.speculative_preload_cleared);
        assert!(outcome.playback_and_user_data_preserved);

        // Active playback state, queue, and active loaded audio track remain intact!
        assert_eq!(engine.player().state(), &PlayerState::Loading);
        assert_eq!(engine.player().queue().current_track(), Some(&track));
        assert!(engine.audio_engine().current_metadata().is_some());
        assert!(!engine.audio_engine().has_preloaded_next());
    }

    #[test]
    fn rejects_invalid_config_and_dynamically_updates_profile_and_accessibility() {
        let bad_font = SdkConfig::new().with_accessibility(AccessibilityConfig {
            font_scale: 0.5,
            ..Default::default()
        });
        assert!(matches!(
            bad_font.build(),
            Err(SdkError::InvalidFontScale(_))
        ));

        let caps = SystemCapabilities::simulated_standard_device(PowerSource::Ac);
        let mut engine = SdkConfig::new()
            .with_profile(PerformanceProfile::ExtremePerformance)
            .with_capabilities_override(caps)
            .build()
            .expect("standard desktop engine builds");

        assert_eq!(engine.texture_cache().max_bytes(), 32 * 1024 * 1024);
        assert!(engine.budget().animations_allowed);

        // Switching to Eco dynamically shrinks initialized TextureCache to 8 MiB.
        engine.set_performance_profile(PerformanceProfile::Eco);
        assert_eq!(engine.texture_cache().max_bytes(), 8 * 1024 * 1024);
        assert!(!engine.budget().animations_allowed);

        // Switching back to Balanced, then enabling reduced_motion disables animations.
        engine.set_performance_profile(PerformanceProfile::Balanced);
        assert!(engine.budget().animations_allowed);
        engine
            .update_accessibility(AccessibilityConfig {
                reduced_motion: true,
                ..Default::default()
            })
            .expect("valid accessibility update");
        assert!(!engine.budget().animations_allowed);
        assert!(!engine.budget().ambient_tint_allowed);
    }
}
