//! Concrete adaptive resource budgets for 1 GiB low-memory and high-performance desktop operation.

use serde::{Deserialize, Serialize};

use crate::capabilities::{LowMemoryTier, SystemCapabilities};
use crate::profile::{PerformanceProfile, ProfileWarning};

/// Baseline native component RSS target while idle (MiB).
pub const DEFAULT_IDLE_TARGET_MIB: u32 = 30;

/// Baseline native component RSS target with a loaded library (MiB).
pub const DEFAULT_LOADED_TARGET_MIB: u32 = 60;

/// Baseline native component RSS target during active audio playback (MiB).
pub const DEFAULT_PLAYBACK_TARGET_MIB: u32 = 100;

/// Artwork GPU texture cache cap for Eco or 1 GiB tier (MiB).
pub const ECO_ARTWORK_GPU_CACHE_MIB: u32 = 8;

/// Artwork GPU texture cache cap for Balanced profile (MiB).
pub const BALANCED_ARTWORK_GPU_CACHE_MIB: u32 = 16;

/// Artwork GPU texture cache cap for ExtremePerformance profile on Standard RAM (MiB).
pub const EXTREME_ARTWORK_GPU_CACHE_MIB: u32 = 32;

/// Render loop pacing strategy for active vs. static frames.
///
/// Every cadence mode enforces **event-driven sleep (0 FPS) when the window is static
/// or minimized** — ZeroLog Music never busy-loops a static UI.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RenderCadenceMode {
    /// Wait indefinitely on OS/UI events when static (0 FPS); 500 ms sparse progress
    /// ticks while playing; immediate wakeups during active interaction.
    EventDrivenWait,
    /// Synchronize active interactive/animated frames to display VSync while still
    /// sleeping at 0 FPS when static.
    DisplaySync,
    /// Aggressive power-saving pacing: 0 FPS when static, 1000 ms sparse playback ticks,
    /// and 30 Hz interaction pacing for Eco and 1 GiB devices.
    EcoThrottled,
    /// Uncapped interactive throughput for ExtremePerformance while actively interacting
    /// or benchmarking; still enters event-driven wait (0 FPS) when static.
    UncappedExtreme,
}

impl RenderCadenceMode {
    /// Always returns `false`: no cadence mode is permitted to busy-loop a static UI.
    #[must_use]
    pub const fn busy_loops_when_static(self) -> bool {
        false
    }

    /// Sparse progress-bar tick interval in milliseconds while playing and visible.
    #[must_use]
    pub const fn progress_tick_ms(self) -> u64 {
        match self {
            Self::EcoThrottled => 1_000,
            Self::EventDrivenWait => 500,
            Self::DisplaySync => 500,
            Self::UncappedExtreme => 250,
        }
    }

    /// Active interaction grace window in milliseconds before returning to sparse ticks / wait.
    #[must_use]
    pub const fn interaction_window_ms(self) -> u64 {
        match self {
            Self::EcoThrottled => 150,
            Self::EventDrivenWait => 250,
            Self::DisplaySync => 250,
            Self::UncappedExtreme => 300,
        }
    }

    /// Target active interaction frame pacing in milliseconds (`None` = display VSync,
    /// `Some(0)` = uncapped during active input only).
    #[must_use]
    pub const fn active_interaction_pacing_ms(self) -> Option<u64> {
        match self {
            Self::EcoThrottled => Some(33),
            Self::EventDrivenWait => Some(16),
            Self::DisplaySync => None,
            Self::UncappedExtreme => Some(0),
        }
    }
}

/// Concrete adaptive limits computed for `(PerformanceProfile, SystemCapabilities)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudget {
    /// Originally requested performance profile.
    pub requested_profile: PerformanceProfile,
    /// Concrete effective profile after capability resolution.
    pub effective_profile: PerformanceProfile,
    /// Classified host memory tier.
    pub memory_tier: LowMemoryTier,
    /// Whether user accessibility `reduced_motion` was applied.
    pub reduced_motion: bool,
    /// Native component idle memory target in MiB (`30 MiB` baseline).
    pub idle_target_mib: u32,
    /// Native component loaded-library memory target in MiB (`60 MiB` baseline).
    pub loaded_target_mib: u32,
    /// Native component active-playback memory target in MiB (`100 MiB` baseline).
    pub playback_target_mib: u32,
    /// Maximum GPU/decoded RGBA8 artwork texture cache size in MiB.
    pub artwork_gpu_cache_mib: u32,
    /// Maximum width/height in pixels allowed per decoded artwork texture.
    pub max_artwork_dimension_px: u32,
    /// Maximum on-disk SQLite artwork cache size in MiB.
    pub cover_disk_cache_mib: u32,
    /// Maximum concurrent artwork image decode workers (`>= 1`).
    pub max_concurrent_image_decodes: usize,
    /// Lock-free audio ring buffer capacity in `f32` samples.
    pub audio_ringbuf_samples: usize,
    /// Whether non-essential UI animations are permitted.
    pub animations_allowed: bool,
    /// Whether ambient artwork background tinting is permitted.
    pub ambient_tint_allowed: bool,
    /// Active/idle render scheduling cadence mode (never busy-loops when static).
    pub render_cadence: RenderCadenceMode,
    /// Explicit invariant flag confirming static windows sleep with zero polling.
    pub static_idle_wait: bool,
    /// Optional battery/thermal warning carried from the resolved profile.
    pub warning: Option<ProfileWarning>,
}

impl ResourceBudget {
    /// Computes an adaptive [`ResourceBudget`] assuming `reduced_motion = false`.
    #[must_use]
    pub fn compute(profile: PerformanceProfile, caps: &SystemCapabilities) -> Self {
        Self::compute_with_accessibility(profile, caps, false)
    }

    /// Computes an adaptive [`ResourceBudget`] factoring in accessibility `reduced_motion`.
    ///
    /// Safety clamping rules:
    /// - `UltraLow1GiB` ALWAYS clamps artwork GPU cache to `<= 8 MiB`, max concurrent
    ///   image decodes to `1`, artwork dimensions to `<= 512 px`, disables animations and
    ///   ambient tint, and enforces `EcoThrottled` cadence (even if a higher profile was
    ///   explicitly requested) so 1 GiB devices never OOM.
    /// - `Eco` profile enforces `8 MiB` artwork cache, `1` concurrent decode, no animations
    ///   or ambient tint, and `EcoThrottled` cadence.
    /// - `reduced_motion == true` unconditionally disables animations and ambient tint.
    #[must_use]
    pub fn compute_with_accessibility(
        profile: PerformanceProfile,
        caps: &SystemCapabilities,
        reduced_motion: bool,
    ) -> Self {
        let resolution = profile.resolve(caps);
        let effective = resolution.effective;
        let tier = caps.memory_tier();
        let cpu_cores = caps.logical_cpu_cores.max(1);

        let (
            mut artwork_gpu_cache_mib,
            mut max_artwork_dimension_px,
            mut cover_disk_cache_mib,
            mut max_concurrent_image_decodes,
            mut audio_ringbuf_samples,
            mut animations_allowed,
            mut ambient_tint_allowed,
            mut render_cadence,
        ) = match effective {
            PerformanceProfile::Eco => (
                ECO_ARTWORK_GPU_CACHE_MIB,
                512,
                16,
                1,
                22_050,
                false,
                false,
                RenderCadenceMode::EcoThrottled,
            ),
            PerformanceProfile::Balanced | PerformanceProfile::Automatic => (
                BALANCED_ARTWORK_GPU_CACHE_MIB,
                1_024,
                32,
                2,
                44_100,
                true,
                true,
                RenderCadenceMode::EventDrivenWait,
            ),
            PerformanceProfile::ExtremePerformance => (
                EXTREME_ARTWORK_GPU_CACHE_MIB,
                1_024,
                64,
                4,
                88_200,
                true,
                true,
                RenderCadenceMode::UncappedExtreme,
            ),
        };

        // Clamp strictly by detected host memory tier so constrained systems stay safe
        // regardless of the requested profile.
        match tier {
            LowMemoryTier::UltraLow1GiB => {
                artwork_gpu_cache_mib = artwork_gpu_cache_mib.min(ECO_ARTWORK_GPU_CACHE_MIB);
                max_artwork_dimension_px = max_artwork_dimension_px.min(512);
                cover_disk_cache_mib = cover_disk_cache_mib.min(16);
                max_concurrent_image_decodes = 1;
                audio_ringbuf_samples = audio_ringbuf_samples.min(22_050);
                animations_allowed = false;
                ambient_tint_allowed = false;
                render_cadence = RenderCadenceMode::EcoThrottled;
            }
            LowMemoryTier::Low2GiB => {
                artwork_gpu_cache_mib = artwork_gpu_cache_mib.min(BALANCED_ARTWORK_GPU_CACHE_MIB);
                cover_disk_cache_mib = cover_disk_cache_mib.min(32);
                max_concurrent_image_decodes = max_concurrent_image_decodes.min(2);
                audio_ringbuf_samples = audio_ringbuf_samples.min(44_100);
                if matches!(render_cadence, RenderCadenceMode::UncappedExtreme) {
                    render_cadence = RenderCadenceMode::DisplaySync;
                }
            }
            LowMemoryTier::Standard => {}
        }

        // Never schedule more concurrent image decoders than logical CPU cores.
        max_concurrent_image_decodes = max_concurrent_image_decodes.min(cpu_cores).max(1);

        // Accessibility reduced_motion unconditionally turns off animations & ambient tint.
        if reduced_motion {
            animations_allowed = false;
            ambient_tint_allowed = false;
        }

        Self {
            requested_profile: profile,
            effective_profile: effective,
            memory_tier: tier,
            reduced_motion,
            idle_target_mib: DEFAULT_IDLE_TARGET_MIB,
            loaded_target_mib: DEFAULT_LOADED_TARGET_MIB,
            playback_target_mib: DEFAULT_PLAYBACK_TARGET_MIB,
            artwork_gpu_cache_mib,
            max_artwork_dimension_px,
            cover_disk_cache_mib,
            max_concurrent_image_decodes,
            audio_ringbuf_samples,
            animations_allowed,
            ambient_tint_allowed,
            render_cadence,
            static_idle_wait: !render_cadence.busy_loops_when_static(),
            warning: resolution.warning,
        }
    }

    /// Returns [`Self::artwork_gpu_cache_mib`] converted to bytes (`MiB * 1024 * 1024`).
    #[must_use]
    pub const fn artwork_gpu_cache_bytes(&self) -> usize {
        (self.artwork_gpu_cache_mib as usize).saturating_mul(1024 * 1024)
    }

    /// Returns [`Self::cover_disk_cache_mib`] converted to bytes (`MiB * 1024 * 1024`).
    #[must_use]
    pub const fn cover_disk_cache_bytes(&self) -> usize {
        (self.cover_disk_cache_mib as usize).saturating_mul(1024 * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::PowerSource;

    #[test]
    fn ultra_low_1gib_clamps_budgets_safely_even_under_extreme_request() {
        let dev_1gib = SystemCapabilities::simulated_1gib_device(PowerSource::Ac);
        assert_eq!(dev_1gib.memory_tier(), LowMemoryTier::UltraLow1GiB);

        for &profile in PerformanceProfile::all() {
            let budget = ResourceBudget::compute(profile, &dev_1gib);
            assert_eq!(budget.idle_target_mib, 30);
            assert_eq!(budget.loaded_target_mib, 60);
            assert_eq!(budget.playback_target_mib, 100);
            assert_eq!(budget.artwork_gpu_cache_mib, 8);
            assert_eq!(budget.artwork_gpu_cache_bytes(), 8 * 1024 * 1024);
            assert_eq!(budget.max_concurrent_image_decodes, 1);
            assert!(!budget.animations_allowed);
            assert!(!budget.ambient_tint_allowed);
            assert_eq!(budget.render_cadence, RenderCadenceMode::EcoThrottled);
            assert!(budget.static_idle_wait);
            assert!(!budget.render_cadence.busy_loops_when_static());
        }
    }

    #[test]
    fn standard_desktop_scales_across_eco_balanced_and_extreme() {
        let desktop = SystemCapabilities::simulated_standard_device(PowerSource::Ac);

        let eco = ResourceBudget::compute(PerformanceProfile::Eco, &desktop);
        assert_eq!(eco.artwork_gpu_cache_mib, 8);
        assert_eq!(eco.max_concurrent_image_decodes, 1);
        assert!(!eco.animations_allowed);
        assert!(!eco.ambient_tint_allowed);
        assert_eq!(eco.render_cadence, RenderCadenceMode::EcoThrottled);

        let balanced = ResourceBudget::compute(PerformanceProfile::Balanced, &desktop);
        assert_eq!(balanced.artwork_gpu_cache_mib, 16);
        assert_eq!(balanced.max_concurrent_image_decodes, 2);
        assert!(balanced.animations_allowed);
        assert!(balanced.ambient_tint_allowed);
        assert_eq!(balanced.render_cadence, RenderCadenceMode::EventDrivenWait);

        let extreme = ResourceBudget::compute(PerformanceProfile::ExtremePerformance, &desktop);
        assert_eq!(extreme.artwork_gpu_cache_mib, 32);
        assert_eq!(extreme.max_concurrent_image_decodes, 4);
        assert!(extreme.animations_allowed);
        assert!(extreme.ambient_tint_allowed);
        assert_eq!(extreme.render_cadence, RenderCadenceMode::UncappedExtreme);
        assert!(extreme.static_idle_wait);
        assert!(!extreme.render_cadence.busy_loops_when_static());
        assert!(extreme.warning.is_some());
    }

    #[test]
    fn reduced_motion_disables_animations_and_ambient_tint() {
        let desktop = SystemCapabilities::simulated_standard_device(PowerSource::Ac);
        let budget = ResourceBudget::compute_with_accessibility(
            PerformanceProfile::ExtremePerformance,
            &desktop,
            true,
        );
        assert!(budget.reduced_motion);
        assert!(!budget.animations_allowed);
        assert!(!budget.ambient_tint_allowed);
    }

    #[test]
    fn decode_concurrency_respects_single_core_cpu() {
        let single_core = SystemCapabilities::new(8_192, 4_096, 1, PowerSource::Ac);
        let budget = ResourceBudget::compute(PerformanceProfile::ExtremePerformance, &single_core);
        assert_eq!(budget.max_concurrent_image_decodes, 1);
    }

    #[test]
    fn low_2gib_tier_clamps_extreme_profile_safely() {
        let dev_2gib = SystemCapabilities::simulated_2gib_device(PowerSource::Ac);
        assert_eq!(dev_2gib.memory_tier(), LowMemoryTier::Low2GiB);

        let budget = ResourceBudget::compute(PerformanceProfile::ExtremePerformance, &dev_2gib);
        assert_eq!(budget.artwork_gpu_cache_mib, 16);
        assert_eq!(budget.max_concurrent_image_decodes, 2);
        assert_eq!(budget.render_cadence, RenderCadenceMode::DisplaySync);
        assert!(budget.static_idle_wait);
        assert!(!budget.render_cadence.busy_loops_when_static());
    }
}
