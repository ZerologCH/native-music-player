//! `music-sdk`: Provider-neutral MIT-licensed native desktop music SDK facade for ZeroLog Music.
//!
//! Re-exports **only** provider-neutral local/native primitives:
//! - [`nmp_core`] — domain types, queue state machine, compliance policy gates, playlist I/O
//! - [`nmp_audio`] — native Symphonia decoding, lock-free SPSC ring buffer, 10-band EQ & DSP
//! - [`nmp_gpu`] — iGPU-preferred `wgpu` adapter selection, bounded texture LRU cache, render-on-demand
//! - [`nmp_storage`] — local SQLite library, settings, session restore, cover cache
//! - [`music_power`] — adaptive performance profiles, 1 GiB RAM budgets, pressure monitor, local perf HUD
//! - [`music_offline`] — provider-independent encrypted local/synthetic offline vault, 13-state entitlement lifecycle, and bounded scheduler (`edition-core` only)
//!
//! **Zero commercial provider SDKs, OAuth/credential stores, client secrets, tokens, or
//! network clients** are imported or re-exported by this crate.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

/// Re-exported provider-independent local/synthetic offline vault, lifecycle, and bounded scheduler (`edition-core` only).
pub use music_offline;
/// Re-exported adaptive performance profiles, 1 GiB budgets, memory pressure monitor, and local HUD.
pub use music_power;
/// Re-exported native audio decoding, lock-free SPSC ring buffer, 10-band EQ, and output backends.
pub use nmp_audio;
/// Re-exported core domain types, compliance policies, queue, and playback actor state machine.
pub use nmp_core;
/// Re-exported iGPU-first adapter selection, bounded texture LRU cache, and render-on-demand policy.
pub use nmp_gpu;
/// Re-exported local SQLite storage, migrations, settings, session persistence, and cover cache.
pub use nmp_storage;

pub mod accessibility;
pub mod bench;
pub mod engine;
pub mod error;
pub mod library;
pub mod shortcuts;

pub use accessibility::{AccessibilityConfig, DEFAULT_FONT_SCALE, MAX_FONT_SCALE, MIN_FONT_SCALE};
pub use bench::{BenchConfig, BenchReport, RenderMeasurementScope, RendererBenchHarness};
pub use engine::{EvictionOutcome, SdkConfig, SdkEngine, StorageMode};
pub use error::SdkError;
pub use library::{
    DuplicateDetectorConfig, DuplicateGroup, DuplicateMatchReason, LibraryMaintenance,
    LibraryTrackEntry, PlaylistDiff, PlaylistHistory, PlaylistItemPlacement, PlaylistReorder,
    PlaylistRevision, DEFAULT_DUPLICATE_DURATION_TOLERANCE_MS, DEFAULT_PLAYLIST_HISTORY_CAPACITY,
};
pub use shortcuts::{
    KeyBinding, KeyCode, Modifiers, ShortcutAction, ShortcutConflict, ShortcutRegistry,
};

/// Compile-time invariant proving `crates/music-sdk/Cargo.toml` has zero commercial provider,
/// credential-store, OAuth, or HTTP client dependencies.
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
        b"hyper",
        b"ureq",
    ];

    let mut idx = 0;
    while idx < FORBIDDEN_DEPS.len() {
        if contains_ascii_ci(MANIFEST, FORBIDDEN_DEPS[idx]) {
            panic!("music-sdk/Cargo.toml must remain strictly provider-neutral with zero forbidden dependencies");
        }
        idx += 1;
    }
};

#[cfg(test)]
mod tests {
    use super::*;
    use music_power::{PerformanceProfile, PowerSource, SystemCapabilities};

    #[test]
    fn compile_time_and_manifest_proof_of_zero_provider_dependencies() {
        // The `const _: ()` assertion above already fails compilation if any forbidden
        // dependency enters `crates/music-sdk/Cargo.toml`. Verify exact allowed dependency
        // surface here as well.
        let manifest = include_str!("../Cargo.toml");
        let deps_section = manifest
            .split("[dependencies]")
            .nth(1)
            .expect("[dependencies] section present");

        let allowed_crates = [
            "music-offline",
            "music-power",
            "nmp-audio",
            "nmp-core",
            "nmp-gpu",
            "nmp-storage",
            "serde",
            "serde_json",
            "thiserror",
        ];

        assert!(
            deps_section.contains("music-offline")
                && deps_section.contains("edition-core")
                && !deps_section.contains("edition-spotify")
                && !deps_section.contains("edition-youtube")
                && !deps_section.contains("edition-multi"),
            "music-sdk must depend on music-offline strictly with `edition-core`"
        );

        for line in deps_section.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') {
                break;
            }
            let dep_name = trimmed
                .split('=')
                .next()
                .expect("dependency key before '='")
                .trim();
            assert!(
                allowed_crates.contains(&dep_name),
                "unexpected dependency `{dep_name}` in music-sdk/Cargo.toml"
            );
        }
    }

    #[test]
    fn end_to_end_provider_neutral_sdk_workflow() {
        let caps = SystemCapabilities::simulated_1gib_device(PowerSource::Battery);
        let mut engine = SdkConfig::new()
            .with_profile(PerformanceProfile::Automatic)
            .with_capabilities_override(caps)
            .build()
            .expect("build 1 GiB SDK engine");

        assert_eq!(engine.budget().effective_profile, PerformanceProfile::Eco);
        assert_eq!(engine.budget().artwork_gpu_cache_mib, 8);
        assert!(engine.shortcuts().validate().is_ok());
        assert!(!engine.perf_hud().is_enabled());

        // Validate shortcut conflict detection directly through SdkEngine.
        let conflict = engine.shortcuts_mut().bind(
            ShortcutAction::ToggleQueue,
            KeyBinding::plain(KeyCode::Space),
        );
        assert!(matches!(conflict, Err(SdkError::ShortcutConflict { .. })));
    }
}
