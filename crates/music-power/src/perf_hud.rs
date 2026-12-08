//! Strictly local, opt-in performance HUD diagnostics (disabled by default, zero telemetry).
//!
//! Maintains a fixed-capacity rolling ring buffer of recent frame intervals in milliseconds
//! and produces [`LocalPerfHudSnapshot`] readings containing live FPS, mean, p50, p95, p99,
//! current process RSS (MiB), active profile, and memory pressure level.

use std::collections::VecDeque;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::pressure::MemoryPressureLevel;
use crate::profile::PerformanceProfile;

/// Default maximum number of recent frame intervals retained in [`LocalPerfHud`].
pub const DEFAULT_PERF_HUD_RING_CAPACITY: usize = 240;

/// Summary timing statistics computed over a set of frame intervals in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameTimingStats {
    /// Number of valid finite frame interval samples included.
    pub sample_count: usize,
    /// Arithmetic mean frame interval in milliseconds.
    pub mean_ms: f64,
    /// Median (50th percentile) frame interval in milliseconds.
    pub p50_ms: f64,
    /// 95th percentile frame interval in milliseconds.
    pub p95_ms: f64,
    /// 99th percentile frame interval in milliseconds.
    pub p99_ms: f64,
    /// Minimum observed frame interval in milliseconds.
    pub min_ms: f64,
    /// Maximum observed frame interval in milliseconds.
    pub max_ms: f64,
    /// Effective average frames per second (`1000.0 / mean_ms`, or `0.0` when empty).
    pub live_fps: f64,
}

/// Computes exact mean, min, max, live FPS, and linear-interpolated p50/p95/p99
/// percentiles for a slice of positive finite frame intervals in milliseconds.
#[must_use]
pub fn compute_frame_timing_stats(samples_ms: &[f64]) -> FrameTimingStats {
    let mut valid: Vec<f64> = samples_ms
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();

    if valid.is_empty() {
        return FrameTimingStats::default();
    }

    valid.sort_by(f64::total_cmp);
    let sample_count = valid.len();
    let sum: f64 = valid.iter().sum();
    let mean_ms = sum / sample_count as f64;
    let live_fps = if mean_ms > 0.0 {
        1_000.0 / mean_ms
    } else {
        0.0
    };

    FrameTimingStats {
        sample_count,
        mean_ms,
        p50_ms: linear_percentile_sorted(&valid, 50.0),
        p95_ms: linear_percentile_sorted(&valid, 95.0),
        p99_ms: linear_percentile_sorted(&valid, 99.0),
        min_ms: valid[0],
        max_ms: valid[sample_count - 1],
        live_fps,
    }
}

fn linear_percentile_sorted(sorted: &[f64], percentile: f64) -> f64 {
    debug_assert!(!sorted.is_empty());
    if sorted.len() == 1 {
        return sorted[0];
    }
    let clamped_p = percentile.clamp(0.0, 100.0);
    let rank = (clamped_p / 100.0) * (sorted.len() - 1) as f64;
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    let frac = rank - lo as f64;
    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}

/// Immutable diagnostic snapshot rendered by an opt-in local performance HUD.
///
/// Defaults to `enabled: false` and `telemetry_enabled: false` (strictly local — never
/// transmits metrics over the network).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LocalPerfHudSnapshot {
    /// Whether the opt-in local performance HUD is enabled (`false` by default).
    pub enabled: bool,
    /// Invariant flag confirming zero telemetry transmission (always `false`).
    pub telemetry_enabled: bool,
    /// Number of frame interval samples represented in this snapshot.
    pub sample_count: usize,
    /// Rolling average frames per second (`1000.0 / mean_ms`).
    pub live_fps: f64,
    /// Rolling mean frame interval in milliseconds.
    pub mean_ms: f64,
    /// Rolling 50th percentile (median) frame interval in milliseconds.
    pub p50_ms: f64,
    /// Rolling 95th percentile frame interval in milliseconds.
    pub p95_ms: f64,
    /// Rolling 99th percentile frame interval in milliseconds.
    pub p99_ms: f64,
    /// Rolling minimum frame interval in milliseconds.
    pub min_ms: f64,
    /// Rolling maximum frame interval in milliseconds.
    pub max_ms: f64,
    /// Current process resident set size (MiB).
    pub current_rss_mib: f64,
    /// Active performance profile.
    pub active_profile: PerformanceProfile,
    /// Current evaluated memory pressure level.
    pub memory_pressure: MemoryPressureLevel,
}

impl Default for LocalPerfHudSnapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            telemetry_enabled: false,
            sample_count: 0,
            live_fps: 0.0,
            mean_ms: 0.0,
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            min_ms: 0.0,
            max_ms: 0.0,
            current_rss_mib: 0.0,
            active_profile: PerformanceProfile::Automatic,
            memory_pressure: MemoryPressureLevel::Normal,
        }
    }
}

impl LocalPerfHudSnapshot {
    /// Builds a [`LocalPerfHudSnapshot`] from an explicit slice of frame intervals (ms).
    #[must_use]
    pub fn from_intervals(
        enabled: bool,
        intervals_ms: &[f64],
        current_rss_mib: f64,
        active_profile: PerformanceProfile,
        memory_pressure: MemoryPressureLevel,
    ) -> Self {
        let stats = if enabled {
            compute_frame_timing_stats(intervals_ms)
        } else {
            FrameTimingStats::default()
        };
        let sanitized_rss = if current_rss_mib.is_finite() && current_rss_mib >= 0.0 {
            current_rss_mib
        } else {
            0.0
        };
        Self {
            enabled,
            telemetry_enabled: false,
            sample_count: stats.sample_count,
            live_fps: stats.live_fps,
            mean_ms: stats.mean_ms,
            p50_ms: stats.p50_ms,
            p95_ms: stats.p95_ms,
            p99_ms: stats.p99_ms,
            min_ms: stats.min_ms,
            max_ms: stats.max_ms,
            current_rss_mib: sanitized_rss,
            active_profile,
            memory_pressure,
        }
    }
}

/// Strictly local opt-in rolling ring buffer feeding [`LocalPerfHudSnapshot`].
///
/// Disabled by default (`enabled: false`), causing [`Self::record_frame_ms`] to perform
/// zero allocations or buffer mutations until the user explicitly opts in.
#[derive(Clone, Debug)]
pub struct LocalPerfHud {
    enabled: bool,
    capacity: usize,
    intervals_ms: VecDeque<f64>,
}

impl Default for LocalPerfHud {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalPerfHud {
    /// Creates a new disabled [`LocalPerfHud`] with the default ring capacity (`240` frames).
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_PERF_HUD_RING_CAPACITY)
    }

    /// Creates a new disabled [`LocalPerfHud`] with an explicit ring capacity (clamped `>= 1`).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            enabled: false,
            capacity: capacity.max(1),
            intervals_ms: VecDeque::new(),
        }
    }

    /// Returns `true` if the opt-in HUD recorder is currently enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Enables or disables local HUD recording. Disabling clears buffered samples to free memory.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled {
            if self.intervals_ms.capacity() < self.capacity {
                self.intervals_ms
                    .reserve(self.capacity - self.intervals_ms.len());
            }
        } else {
            self.intervals_ms.clear();
            self.intervals_ms.shrink_to_fit();
        }
    }

    /// Configured rolling ring buffer capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Current number of frame intervals stored in the ring buffer.
    #[must_use]
    pub fn sample_count(&self) -> usize {
        self.intervals_ms.len()
    }

    /// Clears all buffered frame interval samples.
    pub fn clear(&mut self) {
        self.intervals_ms.clear();
    }

    /// Records a single frame interval in milliseconds if enabled.
    ///
    /// No-op when disabled, or if `interval_ms` is non-finite or `<= 0.0`.
    pub fn record_frame_ms(&mut self, interval_ms: f64) {
        if !self.enabled || !interval_ms.is_finite() || interval_ms <= 0.0 {
            return;
        }
        if self.intervals_ms.len() >= self.capacity {
            let _ = self.intervals_ms.pop_front();
        }
        self.intervals_ms.push_back(interval_ms);
    }

    /// Records a single frame [`Duration`] if enabled.
    pub fn record_frame_duration(&mut self, duration: Duration) {
        self.record_frame_ms(duration.as_secs_f64() * 1_000.0);
    }

    /// Produces an immutable [`LocalPerfHudSnapshot`] of current local metrics.
    #[must_use]
    pub fn snapshot(
        &self,
        current_rss_mib: f64,
        active_profile: PerformanceProfile,
        memory_pressure: MemoryPressureLevel,
    ) -> LocalPerfHudSnapshot {
        if !self.enabled {
            return LocalPerfHudSnapshot::from_intervals(
                false,
                &[],
                current_rss_mib,
                active_profile,
                memory_pressure,
            );
        }
        let samples: Vec<f64> = self.intervals_ms.iter().copied().collect();
        LocalPerfHudSnapshot::from_intervals(
            true,
            &samples,
            current_rss_mib,
            active_profile,
            memory_pressure,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perf_hud_and_snapshot_default_disabled_with_zero_telemetry() {
        let mut hud = LocalPerfHud::default();
        assert!(!hud.is_enabled());
        hud.record_frame_ms(16.67);
        assert_eq!(hud.sample_count(), 0);

        let snap = hud.snapshot(
            42.0,
            PerformanceProfile::Balanced,
            MemoryPressureLevel::Normal,
        );
        assert!(!snap.enabled);
        assert!(!snap.telemetry_enabled);
        assert_eq!(snap.sample_count, 0);
        assert_eq!(snap.live_fps, 0.0);

        let default_snap = LocalPerfHudSnapshot::default();
        assert!(!default_snap.enabled);
        assert!(!default_snap.telemetry_enabled);
    }

    #[test]
    fn computes_accurate_percentiles_and_rolling_ring_eviction() {
        let mut hud = LocalPerfHud::with_capacity(100);
        hud.set_enabled(true);

        // Push 110 frames: 0.5.. then 1.0..=100.0; oldest 10 must be evicted so 1.0..=100.0 remain.
        for _ in 0..10 {
            hud.record_frame_ms(999.0);
        }
        for i in 1..=100 {
            hud.record_frame_ms(i as f64);
        }
        assert_eq!(hud.sample_count(), 100);

        let snap = hud.snapshot(58.5, PerformanceProfile::Eco, MemoryPressureLevel::Elevated);
        assert!(snap.enabled);
        assert!(!snap.telemetry_enabled);
        assert_eq!(snap.sample_count, 100);
        assert!((snap.mean_ms - 50.5).abs() < 1e-9);
        assert!((snap.p50_ms - 50.5).abs() < 1e-9);
        assert!((snap.p95_ms - 95.05).abs() < 1e-9);
        assert!((snap.p99_ms - 99.01).abs() < 1e-9);
        assert!((snap.min_ms - 1.0).abs() < 1e-9);
        assert!((snap.max_ms - 100.0).abs() < 1e-9);
        assert!((snap.live_fps - (1_000.0 / 50.5)).abs() < 1e-9);
        assert!((snap.current_rss_mib - 58.5).abs() < 1e-9);
        assert_eq!(snap.active_profile, PerformanceProfile::Eco);
        assert_eq!(snap.memory_pressure, MemoryPressureLevel::Elevated);

        // Disabling clears buffered samples cleanly.
        hud.set_enabled(false);
        assert_eq!(hud.sample_count(), 0);
    }

    #[test]
    fn ignores_non_finite_and_non_positive_frame_intervals() {
        let mut hud = LocalPerfHud::new();
        hud.set_enabled(true);
        hud.record_frame_ms(f64::NAN);
        hud.record_frame_ms(f64::INFINITY);
        hud.record_frame_ms(0.0);
        hud.record_frame_ms(-5.0);
        hud.record_frame_ms(16.0);
        hud.record_frame_duration(Duration::from_millis(16));

        let snap = hud.snapshot(
            30.0,
            PerformanceProfile::Balanced,
            MemoryPressureLevel::Normal,
        );
        assert_eq!(snap.sample_count, 2);
        assert!((snap.mean_ms - 16.0).abs() < 1e-9);
        assert!((snap.live_fps - 62.5).abs() < 1e-9);
    }
}
