//! `music-power`: Adaptive performance profiles, 1 GiB low-memory resource budgets,
//! process/host memory pressure monitoring, and strictly local opt-in performance HUD
//! diagnostics for ZeroLog Music.
//!
//! Design invariants:
//! - **Zero network, provider, or telemetry dependencies**: pure Rust standard library plus
//!   `serde` / `serde_json` / `thiserror`.
//! - **Battery-safe automatic selection**: [`PerformanceProfile::Automatic`] never selects
//!   [`PerformanceProfile::ExtremePerformance`] on battery power.
//! - **1 GiB hardware safety**: [`LowMemoryTier::UltraLow1GiB`] clamps artwork caches,
//!   image decode concurrency, and visual effects safely under every profile.
//! - **Zero-idle-cost rendering**: no [`RenderCadenceMode`] ever busy-loops a static window.
//! - **Non-destructive eviction**: [`MemoryPressureMonitor`] evicts artwork LRU textures and
//!   transient caches first and never drops playback state or user data.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod budget;
pub mod capabilities;
pub mod perf_hud;
pub mod pressure;
pub mod profile;

pub use budget::{
    RenderCadenceMode, ResourceBudget, BALANCED_ARTWORK_GPU_CACHE_MIB, DEFAULT_IDLE_TARGET_MIB,
    DEFAULT_LOADED_TARGET_MIB, DEFAULT_PLAYBACK_TARGET_MIB, ECO_ARTWORK_GPU_CACHE_MIB,
    EXTREME_ARTWORK_GPU_CACHE_MIB,
};
pub use capabilities::{
    classify_power_supply_readings, parse_proc_meminfo, LowMemoryTier, PowerSource,
    PowerSupplyReading, SystemCapabilities, FALLBACK_AVAILABLE_RAM_MIB, FALLBACK_TOTAL_RAM_MIB,
    LOW_MEMORY_MAX_MIB, ULTRA_LOW_MEMORY_MAX_MIB,
};
pub use perf_hud::{
    compute_frame_timing_stats, FrameTimingStats, LocalPerfHud, LocalPerfHudSnapshot,
    DEFAULT_PERF_HUD_RING_CAPACITY,
};
pub use pressure::{
    parse_proc_self_status, EvictionAction, EvictionPlan, MemoryPressureLevel,
    MemoryPressureMonitor, PressureThresholds, ProcessMemorySample,
};
pub use profile::{
    PerformanceProfile, ProfileResolution, ProfileWarning, AUTOMATIC_ECO_BATTERY_THRESHOLD_PERCENT,
};

/// Compile-time invariant proving `crates/music-power/Cargo.toml` has zero commercial
/// provider, credential-store, OAuth, or HTTP client dependencies.
const _: () = {
    const fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
        if needle.is_empty() {
            return true;
        }
        if needle.len() > haystack.len() {
            return false;
        }
        let mut i = 0;
        while i <= haystack.len() - needle.len() {
            let mut j = 0;
            let mut matched = true;
            while j < needle.len() {
                if !haystack[i + j].eq_ignore_ascii_case(&needle[j]) {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
            i += 1;
        }
        false
    }

    const MANIFEST: &[u8] = include_bytes!("../Cargo.toml");
    const FORBIDDEN_DEPS: &[&[u8]] = &[
        b"nmp-providers",
        b"nmp-auth",
        b"spotify",
        b"youtube",
        b"reqwest",
        b"keyring",
        b"rspotify",
        b"librespot",
        b"oauth",
        b"tokio",
    ];

    let mut idx = 0;
    while idx < FORBIDDEN_DEPS.len() {
        if contains_ascii_ci(MANIFEST, FORBIDDEN_DEPS[idx]) {
            panic!(
                "music-power/Cargo.toml must not depend on provider, network, or credential crates"
            );
        }
        idx += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_contains_zero_provider_network_or_credential_dependencies() {
        let manifest = include_str!("../Cargo.toml").to_ascii_lowercase();
        for forbidden in [
            "spotify",
            "youtube",
            "reqwest",
            "keyring",
            "nmp-providers",
            "nmp-auth",
            "oauth",
            "tokio",
        ] {
            assert!(
                !manifest.contains(forbidden),
                "music-power/Cargo.toml must not depend on `{forbidden}`"
            );
        }
    }

    #[test]
    fn end_to_end_1gib_battery_budget_pressure_and_hud_flow() {
        let caps = SystemCapabilities::simulated_1gib_device(PowerSource::Battery)
            .with_battery_percent(35);
        let budget = ResourceBudget::compute(PerformanceProfile::Automatic, &caps);
        assert_eq!(budget.effective_profile, PerformanceProfile::Eco);
        assert_eq!(budget.artwork_gpu_cache_mib, 8);
        assert_eq!(budget.max_concurrent_image_decodes, 1);
        assert!(!budget.animations_allowed);

        let mut monitor = MemoryPressureMonitor::new(budget.clone(), &caps);
        let plan = monitor.evaluate(ProcessMemorySample::from_mib(92, 96, Some(220)));
        assert_eq!(plan.level, MemoryPressureLevel::Elevated);
        assert!(matches!(
            plan.actions.first(),
            Some(EvictionAction::EvictArtworkGpuLru { .. })
        ));

        let mut hud = LocalPerfHud::default();
        assert!(!hud.is_enabled());
        hud.set_enabled(true);
        hud.record_frame_ms(16.0);
        hud.record_frame_ms(20.0);
        let snap = hud.snapshot(92.0, budget.effective_profile, plan.level);
        assert!(snap.enabled);
        assert!(!snap.telemetry_enabled);
        assert_eq!(snap.active_profile, PerformanceProfile::Eco);
        assert_eq!(snap.memory_pressure, MemoryPressureLevel::Elevated);
        assert!((snap.mean_ms - 18.0).abs() < 1e-9);
    }
}
