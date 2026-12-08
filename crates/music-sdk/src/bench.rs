//! Sustained uncapped frame-throughput benchmark helper with strict measurement-scope tagging.
//!
//! Explicitly separates [`RenderMeasurementScope::CpuSceneThroughput`] from
//! [`RenderMeasurementScope::GpuCompletedPresent`] so CPU scene-building numbers are never
//! conflated with end-to-end GPU swapchain presentation latency.

use std::hint::black_box;
use std::time::Instant;

use music_power::compute_frame_timing_stats;
use serde::{Deserialize, Serialize};

use crate::error::SdkError;

/// Explicit scope tag distinguishing CPU scene-build throughput from full GPU present timing.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RenderMeasurementScope {
    /// Measures CPU-side layout, widget, and mesh scene construction throughput only.
    /// Does NOT include GPU command execution or swapchain present synchronization.
    CpuSceneThroughput,
    /// Measures complete frame execution through GPU queue submission and completed
    /// swapchain presentation.
    GpuCompletedPresent,
}

impl RenderMeasurementScope {
    /// Stable lowercase identifier for structured JSON reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CpuSceneThroughput => "cpu_scene_throughput",
            Self::GpuCompletedPresent => "gpu_completed_present",
        }
    }

    /// Returns `true` only when GPU swapchain presentation is included in the timing scope.
    #[must_use]
    pub const fn includes_gpu_present(self) -> bool {
        matches!(self, Self::GpuCompletedPresent)
    }

    /// Human-readable methodological disclaimer attached to every [`BenchReport`].
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::CpuSceneThroughput => {
                "CPU-side scene/layout build throughput only (excludes GPU swapchain present)."
            }
            Self::GpuCompletedPresent => {
                "End-to-end frame time including GPU submission and completed swapchain present."
            }
        }
    }
}

/// Configuration for [`RendererBenchHarness`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchConfig {
    /// Number of unmeasured warmup frames executed prior to timing.
    pub warmup_frames: usize,
    /// Number of sustained uncapped frames measured (must be `>= 1`).
    pub measured_frames: usize,
    /// Explicit measurement scope tag (never inferred implicitly).
    pub scope: RenderMeasurementScope,
}

impl BenchConfig {
    /// Creates a benchmark configuration explicitly scoped to [`RenderMeasurementScope::CpuSceneThroughput`].
    #[must_use]
    pub const fn cpu_scene(warmup_frames: usize, measured_frames: usize) -> Self {
        Self {
            warmup_frames,
            measured_frames,
            scope: RenderMeasurementScope::CpuSceneThroughput,
        }
    }

    /// Creates a benchmark configuration explicitly scoped to [`RenderMeasurementScope::GpuCompletedPresent`].
    #[must_use]
    pub const fn gpu_present(warmup_frames: usize, measured_frames: usize) -> Self {
        Self {
            warmup_frames,
            measured_frames,
            scope: RenderMeasurementScope::GpuCompletedPresent,
        }
    }
}

/// Statistical summary emitted by [`RendererBenchHarness`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BenchReport {
    /// Explicit scope tag preventing conflation of CPU scene throughput vs. GPU completed present.
    pub scope: RenderMeasurementScope,
    /// Methodological disclaimer matching `scope`.
    pub scope_note: String,
    /// Number of unmeasured warmup frames executed.
    pub warmup_frames: usize,
    /// Number of measured frame intervals included in the summary.
    pub measured_frames: usize,
    /// Total elapsed time across all measured frames in milliseconds.
    pub total_elapsed_ms: f64,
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
    /// Mean sustained throughput in frames per second (`1000.0 / mean_ms`).
    pub mean_fps: f64,
    /// Median-derived throughput in frames per second (`1000.0 / p50_ms`).
    pub p50_fps: f64,
    /// Tail (p99)-derived throughput in frames per second (`1000.0 / p99_ms`).
    pub p99_fps: f64,
}

impl BenchReport {
    /// Returns `true` only if `self` and `other` share the exact same [`RenderMeasurementScope`].
    ///
    /// Prevents accidentally comparing a [`RenderMeasurementScope::CpuSceneThroughput`] run
    /// directly against a [`RenderMeasurementScope::GpuCompletedPresent`] run.
    #[must_use]
    pub const fn is_comparable_with(&self, other: &Self) -> bool {
        matches!(
            (self.scope, other.scope),
            (
                RenderMeasurementScope::CpuSceneThroughput,
                RenderMeasurementScope::CpuSceneThroughput
            ) | (
                RenderMeasurementScope::GpuCompletedPresent,
                RenderMeasurementScope::GpuCompletedPresent
            )
        )
    }
}

/// Deterministic helper for measuring sustained uncapped frame-build or present throughput.
#[derive(Clone, Copy, Debug)]
pub struct RendererBenchHarness {
    config: BenchConfig,
}

impl RendererBenchHarness {
    /// Creates a validated [`RendererBenchHarness`].
    pub fn new(config: BenchConfig) -> Result<Self, SdkError> {
        if config.measured_frames == 0 {
            return Err(SdkError::InvalidBenchmarkConfig(
                "measured_frames must be at least 1".to_string(),
            ));
        }
        Ok(Self { config })
    }

    /// Returns the active [`BenchConfig`].
    #[must_use]
    pub const fn config(&self) -> BenchConfig {
        self.config
    }

    /// Runs `warmup_frames` unmeasured iterations followed by `measured_frames` uncapped
    /// timed iterations of `frame_fn`, returning a scope-tagged [`BenchReport`].
    pub fn run<F>(&self, mut frame_fn: F) -> BenchReport
    where
        F: FnMut(usize),
    {
        for warmup_idx in 0..self.config.warmup_frames {
            frame_fn(black_box(warmup_idx));
        }

        let mut samples_ms = Vec::with_capacity(self.config.measured_frames);
        for frame_idx in 0..self.config.measured_frames {
            let start = Instant::now();
            frame_fn(black_box(frame_idx));
            let elapsed_ms = start.elapsed().as_secs_f64() * 1_000.0;
            // Clamp sub-nanosecond zero readings to a tiny positive epsilon so FPS remains finite.
            samples_ms.push(elapsed_ms.max(1e-6));
        }

        Self::summarize_samples(self.config.scope, self.config.warmup_frames, &samples_ms)
            .expect("samples_ms is non-empty and positive")
    }

    /// Aggregates an explicit slice of measured frame intervals (ms) into a scope-tagged
    /// [`BenchReport`].
    pub fn summarize_samples(
        scope: RenderMeasurementScope,
        warmup_frames: usize,
        frame_intervals_ms: &[f64],
    ) -> Result<BenchReport, SdkError> {
        let stats = compute_frame_timing_stats(frame_intervals_ms);
        if stats.sample_count == 0 {
            return Err(SdkError::InvalidBenchmarkConfig(
                "at least one positive finite frame interval sample is required".to_string(),
            ));
        }

        let total_elapsed_ms: f64 = frame_intervals_ms
            .iter()
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .sum();

        Ok(BenchReport {
            scope,
            scope_note: scope.description().to_string(),
            warmup_frames,
            measured_frames: stats.sample_count,
            total_elapsed_ms,
            mean_ms: stats.mean_ms,
            p50_ms: stats.p50_ms,
            p95_ms: stats.p95_ms,
            p99_ms: stats.p99_ms,
            min_ms: stats.min_ms,
            max_ms: stats.max_ms,
            mean_fps: stats.live_fps,
            p50_fps: 1_000.0 / stats.p50_ms,
            p99_fps: 1_000.0 / stats.p99_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_harness_distinguishes_cpu_scene_and_gpu_present_scopes() {
        let samples: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        let cpu_report = RendererBenchHarness::summarize_samples(
            RenderMeasurementScope::CpuSceneThroughput,
            10,
            &samples,
        )
        .expect("cpu summary succeeds");
        let gpu_report = RendererBenchHarness::summarize_samples(
            RenderMeasurementScope::GpuCompletedPresent,
            10,
            &samples,
        )
        .expect("gpu summary succeeds");

        assert!(!cpu_report.scope.includes_gpu_present());
        assert!(gpu_report.scope.includes_gpu_present());
        assert!(!cpu_report.is_comparable_with(&gpu_report));
        assert!(cpu_report.is_comparable_with(&cpu_report));

        assert_eq!(cpu_report.measured_frames, 100);
        assert!((cpu_report.mean_ms - 50.5).abs() < 1e-9);
        assert!((cpu_report.p50_ms - 50.5).abs() < 1e-9);
        assert!((cpu_report.p95_ms - 95.05).abs() < 1e-9);
        assert!((cpu_report.p99_ms - 99.01).abs() < 1e-9);
        assert!((cpu_report.mean_fps - (1_000.0 / 50.5)).abs() < 1e-9);
    }

    #[test]
    fn bench_harness_executes_warmup_and_measured_frames() {
        assert!(matches!(
            RendererBenchHarness::new(BenchConfig::cpu_scene(5, 0)),
            Err(SdkError::InvalidBenchmarkConfig(_))
        ));

        let harness =
            RendererBenchHarness::new(BenchConfig::cpu_scene(5, 25)).expect("valid harness");
        let mut total_calls = 0usize;
        let report = harness.run(|idx| {
            total_calls += 1;
            let _ = black_box(idx.wrapping_mul(31));
        });

        assert_eq!(total_calls, 30);
        assert_eq!(report.scope, RenderMeasurementScope::CpuSceneThroughput);
        assert_eq!(report.warmup_frames, 5);
        assert_eq!(report.measured_frames, 25);
        assert!(report.mean_ms > 0.0);
        assert!(report.mean_fps.is_finite() && report.mean_fps > 0.0);
        assert!(report.min_ms <= report.p50_ms);
        assert!(report.p50_ms <= report.p95_ms);
        assert!(report.p95_ms <= report.p99_ms);
        assert!(report.p99_ms <= report.max_ms);
    }
}
