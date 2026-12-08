//! Process and system memory pressure monitoring with safe eviction recommendations.
//!
//! Evaluates current process RSS (`VmRSS` / `VmHWM` from `/proc/self/status` on Linux)
//! alongside host `MemAvailable` against adaptive thresholds and emits deterministic,
//! strictly safe eviction plans:
//! - Evict decoded RGBA8 artwork GPU textures (LRU) first.
//! - Shrink non-essential disk/query caches and disable visual effects next.
//! - **NEVER** drop active playback state, playback queue, or user library data.

use serde::{Deserialize, Serialize};

use crate::budget::ResourceBudget;
use crate::capabilities::{LowMemoryTier, SystemCapabilities};

/// Severity classification of observed process + host memory pressure.
#[derive(
    Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum MemoryPressureLevel {
    /// Memory usage and host headroom are comfortably within budget.
    #[default]
    Normal,
    /// Process RSS or host available RAM crossed the elevated warning threshold.
    Elevated,
    /// Process RSS or host available RAM crossed the critical threshold; immediate
    /// non-essential cache eviction is recommended.
    Critical,
}

impl MemoryPressureLevel {
    /// Stable lowercase identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Elevated => "elevated",
            Self::Critical => "critical",
        }
    }
}

/// Point-in-time memory reading for the current process and host.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessMemorySample {
    /// Process resident set size (`VmRSS`) in KiB.
    pub rss_kib: u64,
    /// Process peak resident set size (`VmHWM`) in KiB.
    pub hwm_kib: u64,
    /// Host `MemAvailable` in MiB if available.
    pub system_available_mib: Option<u64>,
}

impl ProcessMemorySample {
    /// Constructs a [`ProcessMemorySample`] directly from MiB figures.
    #[must_use]
    pub const fn from_mib(rss_mib: u64, hwm_mib: u64, system_available_mib: Option<u64>) -> Self {
        Self {
            rss_kib: rss_mib.saturating_mul(1_024),
            hwm_kib: hwm_mib.saturating_mul(1_024),
            system_available_mib,
        }
    }

    /// Current process RSS expressed in MiB.
    #[must_use]
    pub fn rss_mib(&self) -> f64 {
        self.rss_kib as f64 / 1_024.0
    }

    /// Peak process RSS (`VmHWM`) expressed in MiB.
    #[must_use]
    pub fn hwm_mib(&self) -> f64 {
        self.hwm_kib as f64 / 1_024.0
    }

    /// Reads current process RSS/HWM from `/proc/self/status` and host `MemAvailable`
    /// from `/proc/meminfo` on Linux, returning a safe zero/None sample elsewhere.
    #[must_use]
    pub fn read_current() -> Self {
        let (rss_kib, hwm_kib) = read_proc_self_rss_hwm_kib();
        let system_available_mib = read_system_available_mib();
        Self {
            rss_kib,
            hwm_kib,
            system_available_mib,
        }
    }
}

/// Parses Linux `/proc/self/status` content and extracts `(vm_rss_kib, vm_hwm_kib)`.
#[must_use]
pub fn parse_proc_self_status(content: &str) -> (u64, u64) {
    let mut rss_kib = 0_u64;
    let mut hwm_kib = 0_u64;
    for line in content.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let parsed = rest
            .split_whitespace()
            .next()
            .and_then(|token| token.parse::<u64>().ok());
        let Some(kib) = parsed else {
            continue;
        };
        match key.trim() {
            "VmRSS" => rss_kib = kib,
            "VmHWM" => hwm_kib = kib,
            _ => {}
        }
    }
    (rss_kib, hwm_kib)
}

#[cfg(target_os = "linux")]
fn read_proc_self_rss_hwm_kib() -> (u64, u64) {
    std::fs::read_to_string("/proc/self/status")
        .map(|content| parse_proc_self_status(&content))
        .unwrap_or((0, 0))
}

#[cfg(not(target_os = "linux"))]
fn read_proc_self_rss_hwm_kib() -> (u64, u64) {
    (0, 0)
}

#[cfg(target_os = "linux")]
fn read_system_available_mib() -> Option<u64> {
    let content = std::fs::read_to_string("/proc/meminfo").ok()?;
    crate::capabilities::parse_proc_meminfo(&content).map(|(_, avail)| avail)
}

#[cfg(not(target_os = "linux"))]
fn read_system_available_mib() -> Option<u64> {
    None
}

/// Thresholds governing transitions to [`MemoryPressureLevel::Elevated`] and
/// [`MemoryPressureLevel::Critical`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PressureThresholds {
    /// Process RSS (MiB) at or above which pressure becomes `Elevated`.
    pub elevated_rss_mib: u32,
    /// Process RSS (MiB) at or above which pressure becomes `Critical`.
    pub critical_rss_mib: u32,
    /// Host `MemAvailable` (MiB) at or below which pressure becomes `Elevated`.
    pub elevated_sys_available_mib: u64,
    /// Host `MemAvailable` (MiB) at or below which pressure becomes `Critical`.
    pub critical_sys_available_mib: u64,
}

impl PressureThresholds {
    /// Computes adaptive thresholds from the active [`ResourceBudget`] and host tier.
    #[must_use]
    pub const fn for_budget(budget: &ResourceBudget, caps: &SystemCapabilities) -> Self {
        let base_playback = budget.playback_target_mib;
        match caps.memory_tier() {
            LowMemoryTier::UltraLow1GiB => Self {
                elevated_rss_mib: if base_playback > 15 {
                    base_playback - 15
                } else {
                    base_playback
                },
                critical_rss_mib: base_playback + 20,
                elevated_sys_available_mib: 256,
                critical_sys_available_mib: 128,
            },
            LowMemoryTier::Low2GiB => Self {
                elevated_rss_mib: base_playback,
                critical_rss_mib: base_playback + 50,
                elevated_sys_available_mib: 384,
                critical_sys_available_mib: 192,
            },
            LowMemoryTier::Standard => Self {
                elevated_rss_mib: base_playback + 20,
                critical_rss_mib: base_playback + 100,
                elevated_sys_available_mib: 512,
                critical_sys_available_mib: 256,
            },
        }
    }
}

/// Safe, non-destructive memory reclamation action emitted by [`MemoryPressureMonitor`].
///
/// Every action preserves active audio playback state, the playback queue, and all
/// user-owned library/playlist data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EvictionAction {
    /// Evict least-recently-used decoded RGBA8 artwork textures down to `target_cap_mib`.
    /// Always emitted first under memory pressure.
    EvictArtworkGpuLru {
        /// New temporary artwork GPU texture cache cap in MiB.
        target_cap_mib: u32,
    },
    /// Shrink ephemeral on-disk cover cache budget to `target_cap_mib`.
    ShrinkCoverDiskCache {
        /// New temporary disk cover cache cap in MiB.
        target_cap_mib: u32,
    },
    /// Disable non-essential animations and ambient background tinting.
    DisableNonEssentialVisualEffects,
    /// Trim transient search/query read caches (never deletes persisted SQLite data).
    TrimTransientQueryCaches,
    /// Reduce concurrent background artwork decoding to `max_concurrent`.
    ThrottleBackgroundDecodes {
        /// Maximum concurrent image decodes while pressure persists.
        max_concurrent: usize,
    },
    /// Release speculative gapless preload PCM buffer on critical pressure while keeping
    /// the active track, playback position, and queue completely intact.
    ClearSpeculativePreloadBuffer,
}

impl EvictionAction {
    /// Priority rank (`1` = executed first). Artwork LRU eviction always runs first.
    #[must_use]
    pub const fn priority_rank(self) -> u8 {
        match self {
            Self::EvictArtworkGpuLru { .. } => 1,
            Self::ShrinkCoverDiskCache { .. } => 2,
            Self::DisableNonEssentialVisualEffects => 3,
            Self::TrimTransientQueryCaches => 4,
            Self::ThrottleBackgroundDecodes { .. } => 5,
            Self::ClearSpeculativePreloadBuffer => 6,
        }
    }

    /// Always returns `true`: no eviction action ever drops playback state or user data.
    #[must_use]
    pub const fn preserves_playback_and_user_data(self) -> bool {
        true
    }
}

/// Ordered safe eviction plan produced by [`MemoryPressureMonitor::evaluate`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvictionPlan {
    /// Evaluated memory pressure severity.
    pub level: MemoryPressureLevel,
    /// Memory sample used for this evaluation.
    pub sample: ProcessMemorySample,
    /// Human-readable reasons explaining the evaluated pressure level.
    pub reasons: Vec<String>,
    /// Ordered safe reclamation steps (`EvictArtworkGpuLru` is always first when non-empty).
    pub actions: Vec<EvictionAction>,
    /// Invariant confirmation that active playback state and queue are preserved.
    pub preserves_playback_state: bool,
    /// Invariant confirmation that user library/playlist data is preserved.
    pub preserves_user_data: bool,
}

/// Stateful memory pressure evaluator producing safe cache-eviction plans.
#[derive(Clone, Debug)]
pub struct MemoryPressureMonitor {
    budget: ResourceBudget,
    thresholds: PressureThresholds,
    last_plan: Option<EvictionPlan>,
    evaluation_count: u64,
}

impl MemoryPressureMonitor {
    /// Creates a new [`MemoryPressureMonitor`] calibrated to `budget` and `caps`.
    #[must_use]
    pub fn new(budget: ResourceBudget, caps: &SystemCapabilities) -> Self {
        let thresholds = PressureThresholds::for_budget(&budget, caps);
        Self {
            budget,
            thresholds,
            last_plan: None,
            evaluation_count: 0,
        }
    }

    /// Creates a [`MemoryPressureMonitor`] with explicit custom thresholds.
    #[must_use]
    pub fn with_thresholds(budget: ResourceBudget, thresholds: PressureThresholds) -> Self {
        Self {
            budget,
            thresholds,
            last_plan: None,
            evaluation_count: 0,
        }
    }

    /// Updates the underlying budget and recalibrates thresholds.
    pub fn update_budget(&mut self, budget: ResourceBudget, caps: &SystemCapabilities) {
        self.thresholds = PressureThresholds::for_budget(&budget, caps);
        self.budget = budget;
    }

    /// Returns the active [`PressureThresholds`].
    #[must_use]
    pub const fn thresholds(&self) -> PressureThresholds {
        self.thresholds
    }

    /// Returns the most recently evaluated [`EvictionPlan`], if any.
    #[must_use]
    pub fn last_plan(&self) -> Option<&EvictionPlan> {
        self.last_plan.as_ref()
    }

    /// Returns the current [`MemoryPressureLevel`] (defaults to `Normal` before first sample).
    #[must_use]
    pub fn current_level(&self) -> MemoryPressureLevel {
        self.last_plan
            .as_ref()
            .map_or(MemoryPressureLevel::Normal, |plan| plan.level)
    }

    /// Returns total number of pressure evaluations performed.
    #[must_use]
    pub const fn evaluation_count(&self) -> u64 {
        self.evaluation_count
    }

    /// Reads current process/host memory and evaluates pressure.
    pub fn sample_and_evaluate(&mut self) -> EvictionPlan {
        self.evaluate(ProcessMemorySample::read_current())
    }

    /// Evaluates `sample` against configured thresholds and emits a strictly ordered,
    /// non-destructive [`EvictionPlan`].
    pub fn evaluate(&mut self, sample: ProcessMemorySample) -> EvictionPlan {
        let rss_mib_whole = sample.rss_kib / 1_024;
        let mut level = MemoryPressureLevel::Normal;
        let mut reasons = Vec::new();

        if rss_mib_whole >= u64::from(self.thresholds.critical_rss_mib) {
            level = MemoryPressureLevel::Critical;
            reasons.push(format!(
                "process RSS ({rss_mib_whole} MiB) reached critical threshold ({} MiB)",
                self.thresholds.critical_rss_mib
            ));
        } else if rss_mib_whole >= u64::from(self.thresholds.elevated_rss_mib) {
            level = level.max(MemoryPressureLevel::Elevated);
            reasons.push(format!(
                "process RSS ({rss_mib_whole} MiB) reached elevated threshold ({} MiB)",
                self.thresholds.elevated_rss_mib
            ));
        }

        if let Some(sys_avail) = sample.system_available_mib {
            if sys_avail <= self.thresholds.critical_sys_available_mib {
                level = MemoryPressureLevel::Critical;
                reasons.push(format!(
                    "system MemAvailable ({sys_avail} MiB) dropped to critical threshold ({} MiB)",
                    self.thresholds.critical_sys_available_mib
                ));
            } else if sys_avail <= self.thresholds.elevated_sys_available_mib {
                level = level.max(MemoryPressureLevel::Elevated);
                reasons.push(format!(
                    "system MemAvailable ({sys_avail} MiB) dropped to elevated threshold ({} MiB)",
                    self.thresholds.elevated_sys_available_mib
                ));
            }
        }

        let actions = match level {
            MemoryPressureLevel::Normal => Vec::new(),
            MemoryPressureLevel::Elevated => {
                let reduced_artwork_cap = (self.budget.artwork_gpu_cache_mib / 2).max(4);
                let reduced_disk_cap = (self.budget.cover_disk_cache_mib / 2).max(8);
                vec![
                    EvictionAction::EvictArtworkGpuLru {
                        target_cap_mib: reduced_artwork_cap,
                    },
                    EvictionAction::ShrinkCoverDiskCache {
                        target_cap_mib: reduced_disk_cap,
                    },
                    EvictionAction::DisableNonEssentialVisualEffects,
                    EvictionAction::TrimTransientQueryCaches,
                    EvictionAction::ThrottleBackgroundDecodes { max_concurrent: 1 },
                ]
            }
            MemoryPressureLevel::Critical => {
                let emergency_artwork_cap = (self.budget.artwork_gpu_cache_mib / 4).clamp(2, 4);
                let emergency_disk_cap = (self.budget.cover_disk_cache_mib / 4).clamp(4, 8);
                vec![
                    EvictionAction::EvictArtworkGpuLru {
                        target_cap_mib: emergency_artwork_cap,
                    },
                    EvictionAction::ShrinkCoverDiskCache {
                        target_cap_mib: emergency_disk_cap,
                    },
                    EvictionAction::DisableNonEssentialVisualEffects,
                    EvictionAction::TrimTransientQueryCaches,
                    EvictionAction::ThrottleBackgroundDecodes { max_concurrent: 1 },
                    EvictionAction::ClearSpeculativePreloadBuffer,
                ]
            }
        };

        let plan = EvictionPlan {
            level,
            sample,
            reasons,
            actions,
            preserves_playback_state: true,
            preserves_user_data: true,
        };
        self.evaluation_count = self.evaluation_count.saturating_add(1);
        self.last_plan = Some(plan.clone());
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capabilities::PowerSource;
    use crate::profile::PerformanceProfile;

    #[test]
    fn parses_proc_self_status_rss_and_hwm() {
        let sample_status = "\
Name:\tzerolog-music
State:\tS (sleeping)
VmPeak:\t  210000 kB
VmSize:\t  205000 kB
VmHWM:\t   65536 kB
VmRSS:\t   49152 kB
Threads:\t4
";
        let (rss, hwm) = parse_proc_self_status(sample_status);
        assert_eq!(rss, 49_152);
        assert_eq!(hwm, 65_536);

        let sample = ProcessMemorySample {
            rss_kib: rss,
            hwm_kib: hwm,
            system_available_mib: Some(512),
        };
        assert!((sample.rss_mib() - 48.0).abs() < f64::EPSILON);
        assert!((sample.hwm_mib() - 64.0).abs() < f64::EPSILON);
    }

    #[test]
    fn monitor_triggers_safe_ordered_eviction_starting_with_artwork_lru() {
        let caps = SystemCapabilities::simulated_1gib_device(PowerSource::Battery);
        let budget = ResourceBudget::compute(PerformanceProfile::Automatic, &caps);
        let mut monitor = MemoryPressureMonitor::new(budget, &caps);

        // Normal: comfortably below thresholds -> no evictions.
        let normal = monitor.evaluate(ProcessMemorySample::from_mib(45, 50, Some(480)));
        assert_eq!(normal.level, MemoryPressureLevel::Normal);
        assert!(normal.actions.is_empty());
        assert!(normal.preserves_playback_state);
        assert!(normal.preserves_user_data);

        // Elevated: RSS crosses elevated threshold -> artwork LRU evicted first.
        let elevated = monitor.evaluate(ProcessMemorySample::from_mib(90, 95, Some(400)));
        assert_eq!(elevated.level, MemoryPressureLevel::Elevated);
        assert!(matches!(
            elevated.actions.first(),
            Some(EvictionAction::EvictArtworkGpuLru { target_cap_mib: 4 })
        ));
        assert!(elevated
            .actions
            .windows(2)
            .all(|pair| pair[0].priority_rank() < pair[1].priority_rank()));
        assert!(elevated
            .actions
            .iter()
            .all(|action| action.preserves_playback_and_user_data()));
        assert!(!elevated
            .actions
            .contains(&EvictionAction::ClearSpeculativePreloadBuffer));

        // Critical: system MemAvailable drops to critical level -> full safe eviction order.
        let critical = monitor.evaluate(ProcessMemorySample::from_mib(60, 95, Some(96)));
        assert_eq!(critical.level, MemoryPressureLevel::Critical);
        assert!(matches!(
            critical.actions.first(),
            Some(EvictionAction::EvictArtworkGpuLru { target_cap_mib: 2 })
        ));
        assert!(critical
            .actions
            .contains(&EvictionAction::ClearSpeculativePreloadBuffer));
        assert!(critical
            .actions
            .windows(2)
            .all(|pair| pair[0].priority_rank() < pair[1].priority_rank()));
        assert!(critical.preserves_playback_state);
        assert!(critical.preserves_user_data);
        assert_eq!(monitor.evaluation_count(), 3);
    }
}
