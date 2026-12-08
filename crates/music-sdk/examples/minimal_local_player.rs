//! Minimal runnable example demonstrating the provider-neutral ZeroLog Music SDK
//! using ZERO third-party music providers, tokens, secrets, or network calls.
//!
//! Demonstrates:
//! 1. 1 GiB RAM + battery adaptive profile initialization (`Automatic` -> `Eco`).
//! 2. Keyboard shortcut conflict detection and clean rebinding.
//! 3. Local library duplicate detection (normalized title/artist/duration + ISRC).
//! 4. Deterministic playlist diffing (`added`, `removed`, `reordered`) and bounded `undo()` / `redo()`.
//! 5. Local synthetic PCM playback via `nmp_audio::AudioEngine` + `NullAudioOutput` with 10-band EQ.
//! 6. Scope-tagged `RendererBenchHarness` (`CpuSceneThroughput`) + opt-in local perf HUD snapshot.

use std::f32::consts::TAU;

use music_sdk::music_power::{
    PerformanceProfile, PowerSource, ProcessMemorySample, SystemCapabilities,
};
use music_sdk::nmp_audio::{AudioEngine, DecodedMetadata, NullAudioOutput};
use music_sdk::nmp_core::{
    ArtworkRef, PlayerCommand, Playlist, PolicyGate, ProviderId, Track, TrackRef,
};
use music_sdk::{
    AccessibilityConfig, BenchConfig, DuplicateDetectorConfig, KeyBinding, KeyCode,
    LibraryMaintenance, LibraryTrackEntry, RendererBenchHarness, SdkConfig, SdkEngine, SdkError,
    ShortcutAction, ShortcutRegistry,
};

fn make_local_track(id: &str, title: &str, artist: &str, duration_ms: u64) -> Track {
    Track {
        id: TrackRef::local(id),
        title: title.to_string(),
        artist: artist.to_string(),
        album: "Synthetic Local Demos".to_string(),
        album_artist: None,
        track_number: None,
        disc_number: None,
        duration_ms,
        year: Some(2026),
        genre: Some("Electronic".to_string()),
        artwork: ArtworkRef::None,
        codec: Some("pcm".to_string()),
        sample_rate_hz: Some(44_100),
        bitrate_kbps: Some(1_411),
        external_url: None,
        attribution: None,
        replay_gain_db: None,
    }
}

fn synthesize_stereo_sine_pcm(sample_rate_hz: u32, duration_ms: u64, freq_hz: f32) -> Vec<f32> {
    let total_frames = ((u64::from(sample_rate_hz) * duration_ms) / 1_000) as usize;
    let mut samples = Vec::with_capacity(total_frames * 2);
    for frame in 0..total_frames {
        let t = frame as f32 / sample_rate_hz as f32;
        let sample = (TAU * freq_hz * t).sin() * 0.25;
        samples.push(sample);
        samples.push(sample);
    }
    samples
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== ZeroLog Music Provider-Neutral SDK: Minimal Local Player ===");

    // 1. Shortcut registry + conflict detection.
    let mut shortcuts = ShortcutRegistry::default_desktop();
    match shortcuts.bind(
        ShortcutAction::FocusSearch,
        KeyBinding::plain(KeyCode::Space),
    ) {
        Err(SdkError::ShortcutConflict {
            binding,
            existing_action,
            requested_action,
        }) => {
            println!(
                "[shortcuts] caught conflict on `{binding}`: `{existing_action:?}` vs `{requested_action:?}`"
            );
        }
        other => panic!("expected shortcut conflict, got {other:?}"),
    }
    shortcuts.bind(
        ShortcutAction::FocusSearch,
        KeyBinding::ctrl(KeyCode::char('K')),
    )?;
    println!(
        "[shortcuts] rebound FocusSearch cleanly to {}",
        shortcuts
            .binding_for(&ShortcutAction::FocusSearch)
            .expect("FocusSearch binding exists")
    );

    // 2. Initialize SDK engine on a simulated 1 GiB RAM battery-powered device.
    let caps =
        SystemCapabilities::simulated_1gib_device(PowerSource::Battery).with_battery_percent(45);
    let mut engine = SdkConfig::new()
        .with_profile(PerformanceProfile::Automatic)
        .with_capabilities_override(caps)
        .with_accessibility(AccessibilityConfig {
            font_scale: 1.15,
            high_contrast: false,
            reduced_motion: false,
            keyboard_focus_visible: true,
            readable_spacing: true,
        })
        .with_shortcuts(shortcuts)
        .build()?;

    println!(
        "[1GiB init] tier={:?}, effective_profile={:?}, artwork_cap={} MiB, decodes={}, animations={}, lazy_storage_open={}",
        engine.budget().memory_tier,
        engine.budget().effective_profile,
        engine.budget().artwork_gpu_cache_mib,
        engine.budget().max_concurrent_image_decodes,
        engine.budget().animations_allowed,
        engine.is_storage_initialized(),
    );

    // 3. Provider-neutral local duplicate detection.
    let track_a = make_local_track("loc-1", "Alpine Dawn", "ZeroLog Ensemble", 180_000);
    let track_a_dup = make_local_track("loc-2", "  alpine dawn! ", "zerolog ensemble", 181_200);
    let track_b = make_local_track("loc-3", "Night Harbour", "Synth Lab", 205_000);
    let track_c = make_local_track("loc-4", "Night Harbour (Remaster)", "Synth Lab", 206_000);

    let library_entries = vec![
        LibraryTrackEntry::new(track_a.clone()).with_isrc("CH-ZL0-26-00001"),
        LibraryTrackEntry::new(track_a_dup),
        LibraryTrackEntry::new(track_b.clone()).with_isrc("CH-ZL0-26-00002"),
        LibraryTrackEntry::new(track_c.clone()).with_isrc("chzl02600002"),
    ];
    let duplicates =
        LibraryMaintenance::find_duplicates(&library_entries, DuplicateDetectorConfig::default());
    println!(
        "[library] detected {} duplicate group(s):",
        duplicates.len()
    );
    for group in &duplicates {
        println!(
            "  - key={} reason={:?} indices={:?}",
            group.canonical_key, group.reason, group.track_indices
        );
    }

    // 4. Deterministic playlist diff and bounded undo/redo history.
    let initial_playlist = Playlist {
        id: TrackRef::local("pl-local-demo"),
        name: "Offline Focus".to_string(),
        description: Some("100% local user-owned playlist".to_string()),
        owner: Some("local".to_string()),
        track_count: 2,
        tracks: vec![track_a.clone(), track_b.clone()],
        editable: true,
    };
    let mut history = LibraryMaintenance::create_history(initial_playlist, 16)?;

    let mut reordered_playlist = history.current().playlist.clone();
    reordered_playlist.tracks = vec![track_b.clone(), track_a.clone(), track_c.clone()];
    reordered_playlist.track_count = reordered_playlist.tracks.len() as u32;

    let diff = history.push(reordered_playlist, "Reorder + append track C");
    println!(
        "[playlist] diff -> added={}, removed={}, reordered={}",
        diff.added.len(),
        diff.removed.len(),
        diff.reordered.len()
    );
    let after_undo = history.undo().expect("undo reverts edit");
    println!(
        "[playlist] after undo -> revision={}, tracks={}",
        after_undo.label,
        after_undo.playlist.tracks.len()
    );
    let after_redo = history.redo().expect("redo reapplies edit");
    println!(
        "[playlist] after redo -> revision={}, tracks={}",
        after_redo.label,
        after_redo.playlist.tracks.len()
    );

    // 5. Local synthetic playback setup (ZERO commercial providers).
    let local_gate = PolicyGate::default_for(ProviderId::Local);
    let events = engine
        .player_mut()
        .apply_command(PlayerCommand::PlayTrack(track_a), &local_gate);
    println!(
        "[player] emitted {} actor event(s) for local track",
        events.len()
    );

    let mut audio: AudioEngine<NullAudioOutput> =
        engine.create_audio_engine(NullAudioOutput::default());
    let sample_rate_hz = 44_100;
    let duration_ms = 250;
    let synthetic_pcm = synthesize_stereo_sine_pcm(sample_rate_hz, duration_ms, 440.0);
    let metadata = DecodedMetadata {
        duration_ms,
        sample_rate_hz,
        channels: 2,
        codec: "pcm_f32".to_string(),
        title: Some("Synthetic 440 Hz Tone".to_string()),
        artist: Some("Local Generator".to_string()),
        album: Some("Minimal Local Player".to_string()),
    };
    audio.load_pcm(metadata, synthetic_pcm, SdkEngine::local_policy_context())?;
    audio.set_eq_enabled(true)?;
    let frames_rendered = audio.render_frames(4_096)?;
    println!(
        "[audio] rendered {frames_rendered} frames through local 10-band EQ (dsp_allowed={}, output_frames={})",
        audio.is_dsp_allowed(),
        audio.output().frames_played()
    );

    // 6. Scope-tagged CPU scene benchmark + opt-in local perf HUD snapshot.
    let harness = RendererBenchHarness::new(BenchConfig::cpu_scene(5, 40))?;
    let report = harness.run(|frame_idx| {
        let _checksum = (frame_idx as u64).wrapping_mul(2_654_435_761);
    });
    println!(
        "[bench] scope={} mean={:.4} ms p95={:.4} ms p99={:.4} ms mean_fps={:.1}",
        report.scope.as_str(),
        report.mean_ms,
        report.p95_ms,
        report.p99_ms,
        report.mean_fps
    );

    let sample = ProcessMemorySample::read_current();
    let pressure_plan = engine.evaluate_memory_pressure(sample);
    engine.perf_hud_mut().set_enabled(true);
    engine.perf_hud_mut().record_frame_ms(report.mean_ms);
    let hud_snap = engine.perf_hud_snapshot(sample.rss_mib());
    println!(
        "[perf_hud] enabled={} telemetry={} rss={:.1} MiB profile={} pressure={}",
        hud_snap.enabled,
        hud_snap.telemetry_enabled,
        hud_snap.current_rss_mib,
        hud_snap.active_profile,
        pressure_plan.level.as_str(),
    );

    Ok(())
}
