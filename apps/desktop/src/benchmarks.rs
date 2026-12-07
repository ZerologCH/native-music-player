//! Real, deterministic, headless benchmark suite for ZeroLog Native Music Player (`--bench-10k`).
//!
//! Every reported timing and throughput metric is measured live with [`std::time::Instant`] —
//! zero fabricated or hard-coded benchmark numbers.

use std::fmt::Write as _;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use nmp_audio::{decode_bytes, TenBandEq};
use nmp_auth::{MemoryTokenStore, OAuthTokenSet, SecretString, TokenStore, REDACTED_PLACEHOLDER};
use nmp_core::{
    AccountId, ArtworkRef, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerActor,
    PlayerCommand, PlayerEvent, PlayerState, PolicyGate, ProviderId, RepeatMode, Track, TrackRef,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::{MusicProvider, PageRequest};
use nmp_storage::Storage;
use nmp_test_support::{generate_deterministic_tracks, generate_sine_wav_bytes};
use nmp_ui::AppViewModel;
use serde::{Deserialize, Serialize};

const TRACK_COUNT: usize = 10_000;
const SEARCH_TARGET_MS: f64 = 100.0;
const SEARCH_QUERIES: &[&str] = &[
    "alpine", "nocturne", "velvet", "midnight", "sketches", "echo", "vol. 1", "ambient", "signal",
    "harbor", "crystal", "horizon", "silver", "drift", "polar", "lantern", "quartz", "emerald",
    "winter", "meadow", "indigo", "coral", "copper", "solar", "obsidian",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LatencyStatsMs {
    pub samples: usize,
    pub min_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sqlite10kBenchResult {
    pub track_count: usize,
    pub fixture_generation_ms: f64,
    pub bulk_insert_ms: f64,
    pub query_count: usize,
    pub total_hits: usize,
    pub search_latency: LatencyStatsMs,
    pub target_ms: f64,
    pub meets_target: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LocalProvider10kBenchResult {
    pub track_count: usize,
    pub index_build_ms: f64,
    pub query_count: usize,
    pub total_hits: usize,
    pub search_latency: LatencyStatsMs,
    pub target_ms: f64,
    pub meets_target: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AudioDspBenchResult {
    pub wav_sample_rate_hz: u32,
    pub wav_channels: u16,
    pub wav_duration_ms: u64,
    pub wav_size_bytes: usize,
    pub wav_generation_ms: f64,
    pub decoded_samples: usize,
    pub decode_latency: LatencyStatsMs,
    pub eq_passes: usize,
    pub eq_latency: LatencyStatsMs,
    pub eq_throughput_msamples_per_sec: f64,
    pub eq_realtime_factor: f64,
    pub dsp_policy_local_allowed: bool,
    pub dsp_policy_spotify_blocked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderSwitchBenchResult {
    pub switches_completed: usize,
    pub total_ms: f64,
    pub switch_latency: LatencyStatsMs,
    pub stale_callbacks_rejected: usize,
    pub simulated_errors_handled: usize,
    pub lease_overlaps_detected: usize,
    pub token_leaks_detected: usize,
    pub unexpected_autoplays: usize,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayoutSwitchBenchResult {
    pub switches_completed: usize,
    pub layouts_verified: Vec<String>,
    pub total_ms: f64,
    pub switch_latency_us: LatencyStatsMs,
    pub state_loss_incidents: usize,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BenchmarkReport {
    pub suite: String,
    pub total_elapsed_ms: f64,
    pub all_checks_passed: bool,
    pub sqlite_10k: Sqlite10kBenchResult,
    pub local_provider_10k: LocalProvider10kBenchResult,
    pub audio_decode_and_eq: AudioDspBenchResult,
    pub provider_switches_100: ProviderSwitchBenchResult,
    pub layout_switches: LayoutSwitchBenchResult,
}

impl BenchmarkReport {
    pub fn format_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self).context("failed to serialize benchmark report as JSON")
    }

    pub fn format_markdown(&self) -> String {
        let mut md = String::with_capacity(2048);
        let _ = writeln!(
            md,
            "# ZeroLog Native Music Player — 10k Headless Benchmark Report\n"
        );
        let _ = writeln!(
            md,
            "- **Overall Status**: {}",
            if self.all_checks_passed {
                "PASS"
            } else {
                "FAIL"
            }
        );
        let _ = writeln!(
            md,
            "- **Total Wall Time**: {:.2} ms\n",
            self.total_elapsed_ms
        );

        let _ = writeln!(
            md,
            "| Benchmark | Key Measurement | Median | p95 | Target / Invariant | Status |"
        );
        let _ = writeln!(md, "| --- | --- | ---: | ---: | --- | :---: |");
        let _ = writeln!(
            md,
            "| 1. SQLite 10k Bulk + Search | gen {:.2} ms, insert {:.2} ms ({} hits) | {:.3} ms | {:.3} ms | p95 < {:.0} ms | {} |",
            self.sqlite_10k.fixture_generation_ms,
            self.sqlite_10k.bulk_insert_ms,
            self.sqlite_10k.total_hits,
            self.sqlite_10k.search_latency.median_ms,
            self.sqlite_10k.search_latency.p95_ms,
            self.sqlite_10k.target_ms,
            if self.sqlite_10k.meets_target { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| 2. LocalProvider 10k In-Memory Search | index {:.2} ms ({} hits) | {:.3} ms | {:.3} ms | p95 < {:.0} ms | {} |",
            self.local_provider_10k.index_build_ms,
            self.local_provider_10k.total_hits,
            self.local_provider_10k.search_latency.median_ms,
            self.local_provider_10k.search_latency.p95_ms,
            self.local_provider_10k.target_ms,
            if self.local_provider_10k.meets_target { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| 3a. Symphonia WAV Decode ({} Hz {}ch {} ms) | {} samples ({} bytes WAV) | {:.3} ms | {:.3} ms | real PCM decode | PASS |",
            self.audio_decode_and_eq.wav_sample_rate_hz,
            self.audio_decode_and_eq.wav_channels,
            self.audio_decode_and_eq.wav_duration_ms,
            self.audio_decode_and_eq.decoded_samples,
            self.audio_decode_and_eq.wav_size_bytes,
            self.audio_decode_and_eq.decode_latency.median_ms,
            self.audio_decode_and_eq.decode_latency.p95_ms,
        );
        let _ = writeln!(
            md,
            "| 3b. 10-Band Biquad EQ Throughput | {:.2} Msamples/s ({:.1}x realtime) | {:.3} ms | {:.3} ms | DSP policy enforced | {} |",
            self.audio_decode_and_eq.eq_throughput_msamples_per_sec,
            self.audio_decode_and_eq.eq_realtime_factor,
            self.audio_decode_and_eq.eq_latency.median_ms,
            self.audio_decode_and_eq.eq_latency.p95_ms,
            if self.audio_decode_and_eq.dsp_policy_local_allowed
                && self.audio_decode_and_eq.dsp_policy_spotify_blocked
            {
                "PASS"
            } else {
                "FAIL"
            }
        );
        let _ = writeln!(
            md,
            "| 4. 100 Rapid Provider Switches | {} stale rejected, {} errors | {:.3} ms | {:.3} ms | 0 overlap / 0 leaks / 0 autoplay | {} |",
            self.provider_switches_100.stale_callbacks_rejected,
            self.provider_switches_100.simulated_errors_handled,
            self.provider_switches_100.switch_latency.median_ms,
            self.provider_switches_100.switch_latency.p95_ms,
            if self.provider_switches_100.passed { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| 5. All-3 Layout ViewModel Switches | {} switches ({}) | {:.3} us | {:.3} us | 0 state/queue/position loss | {} |",
            self.layout_switches.switches_completed,
            self.layout_switches.layouts_verified.join("/"),
            self.layout_switches.switch_latency_us.median_ms,
            self.layout_switches.switch_latency_us.p95_ms,
            if self.layout_switches.passed { "PASS" } else { "FAIL" }
        );

        md
    }
}

/// Runs the complete headless deterministic 10k benchmark suite.
pub fn run_bench_10k() -> Result<BenchmarkReport> {
    let suite_started = Instant::now();

    let (tracks, sqlite_10k) = bench_sqlite_10k()?;
    let local_provider_10k = bench_local_provider_10k(&tracks)?;
    let audio_decode_and_eq = bench_audio_decode_and_eq()?;
    let provider_switches_100 = bench_rapid_provider_switches()?;
    let layout_switches = bench_layout_switches(&tracks)?;

    let all_checks_passed = sqlite_10k.meets_target
        && local_provider_10k.meets_target
        && audio_decode_and_eq.dsp_policy_local_allowed
        && audio_decode_and_eq.dsp_policy_spotify_blocked
        && provider_switches_100.passed
        && layout_switches.passed;

    Ok(BenchmarkReport {
        suite: "native-music-player-bench-10k".to_string(),
        total_elapsed_ms: elapsed_ms(suite_started),
        all_checks_passed,
        sqlite_10k,
        local_provider_10k,
        audio_decode_and_eq,
        provider_switches_100,
        layout_switches,
    })
}

fn bench_sqlite_10k() -> Result<(Vec<Track>, Sqlite10kBenchResult)> {
    let account = AccountId::local_default();

    let gen_start = Instant::now();
    let tracks = generate_deterministic_tracks(ProviderId::Local, &account, TRACK_COUNT);
    let fixture_generation_ms = elapsed_ms(gen_start);

    let storage = Storage::open_in_memory().context("failed to open in-memory SQLite storage")?;

    let insert_start = Instant::now();
    let inserted = storage
        .upsert_tracks(&tracks)
        .context("failed to bulk insert 10k tracks into SQLite")?;
    let bulk_insert_ms = elapsed_ms(insert_start);

    let counted = storage
        .count_tracks(ProviderId::Local, &account)
        .context("failed to count tracks in SQLite")?;
    if inserted != TRACK_COUNT || counted != TRACK_COUNT {
        bail!("SQLite 10k track count mismatch: inserted={inserted}, counted={counted}");
    }

    let mut timings_ms = Vec::with_capacity(SEARCH_QUERIES.len());
    let mut total_hits = 0usize;
    for &query in SEARCH_QUERIES {
        let q_start = Instant::now();
        let hits = storage
            .search_tracks(ProviderId::Local, &account, query, 100)
            .with_context(|| format!("SQLite search failed for query '{query}'"))?;
        timings_ms.push(elapsed_ms(q_start));
        total_hits += hits.len();
    }

    let search_latency = compute_latency_stats(&mut timings_ms);
    let meets_target = search_latency.p95_ms < SEARCH_TARGET_MS;

    Ok((
        tracks,
        Sqlite10kBenchResult {
            track_count: TRACK_COUNT,
            fixture_generation_ms,
            bulk_insert_ms,
            query_count: SEARCH_QUERIES.len(),
            total_hits,
            search_latency,
            target_ms: SEARCH_TARGET_MS,
            meets_target,
        },
    ))
}

fn bench_local_provider_10k(tracks: &[Track]) -> Result<LocalProvider10kBenchResult> {
    let index_start = Instant::now();
    let provider = LocalProvider::with_tracks(tracks.to_vec());
    let index_build_ms = elapsed_ms(index_start);

    if provider.track_count() != TRACK_COUNT {
        bail!(
            "LocalProvider 10k track count mismatch: expected {TRACK_COUNT}, got {}",
            provider.track_count()
        );
    }

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to create tokio runtime for LocalProvider benchmark")?;

    let mut timings_ms = Vec::with_capacity(SEARCH_QUERIES.len());
    let mut total_hits = 0usize;

    rt.block_on(async {
        for &query in SEARCH_QUERIES {
            let q_start = Instant::now();
            let result = provider
                .search(query, PageRequest::new(100))
                .await
                .with_context(|| format!("LocalProvider search failed for query '{query}'"))?;
            timings_ms.push(elapsed_ms(q_start));
            total_hits += result.tracks.items.len();
        }
        Ok::<(), anyhow::Error>(())
    })?;

    let search_latency = compute_latency_stats(&mut timings_ms);
    let meets_target = search_latency.p95_ms < SEARCH_TARGET_MS;

    Ok(LocalProvider10kBenchResult {
        track_count: TRACK_COUNT,
        index_build_ms,
        query_count: SEARCH_QUERIES.len(),
        total_hits,
        search_latency,
        target_ms: SEARCH_TARGET_MS,
        meets_target,
    })
}

fn bench_audio_decode_and_eq() -> Result<AudioDspBenchResult> {
    const SAMPLE_RATE_HZ: u32 = 48_000;
    const CHANNELS: u16 = 2;
    const DURATION_MS: u32 = 5_000;
    const DECODE_RUNS: usize = 5;
    const EQ_PASSES: usize = 10;

    let wav_start = Instant::now();
    let wav_bytes = generate_sine_wav_bytes(440.0, SAMPLE_RATE_HZ, CHANNELS, DURATION_MS);
    let wav_generation_ms = elapsed_ms(wav_start);
    let wav_size_bytes = wav_bytes.len();

    let mut decode_timings_ms = Vec::with_capacity(DECODE_RUNS);
    let mut decoded_meta = None;
    let mut decoded_pcm = Vec::new();
    for _ in 0..DECODE_RUNS {
        let dec_start = Instant::now();
        let (meta, pcm) = decode_bytes(wav_bytes.clone(), Some("wav"))
            .context("Symphonia failed to decode generated WAV fixture")?;
        decode_timings_ms.push(elapsed_ms(dec_start));
        decoded_meta = Some(meta);
        decoded_pcm = pcm;
    }

    let meta = decoded_meta.context("missing decoded WAV metadata")?;
    let decode_latency = compute_latency_stats(&mut decode_timings_ms);

    let mut eq = TenBandEq::new(meta.sample_rate_hz);
    eq.enabled = true;
    eq.set_gains([3.0, 2.0, 1.0, -1.0, 0.5, 1.5, 2.5, 1.0, -0.5, 2.0]);

    let mut eq_timings_ms = Vec::with_capacity(EQ_PASSES);
    let channels_usize = usize::from(meta.channels);
    for _ in 0..EQ_PASSES {
        let mut work_buf = decoded_pcm.clone();
        eq.reset_state();
        let eq_start = Instant::now();
        eq.process_interleaved(&mut work_buf, channels_usize);
        eq_timings_ms.push(elapsed_ms(eq_start));
    }

    let eq_latency = compute_latency_stats(&mut eq_timings_ms);
    let eq_median_secs = (eq_latency.median_ms / 1_000.0).max(1e-9);
    let eq_throughput_msamples_per_sec = (decoded_pcm.len() as f64 / eq_median_secs) / 1_000_000.0;
    let eq_realtime_factor = (meta.duration_ms as f64) / eq_latency.median_ms.max(1e-6);

    let local_gate = PolicyGate::default_for(ProviderId::Local);
    let spotify_gate = PolicyGate::default_for(ProviderId::Spotify);
    let dsp_policy_local_allowed =
        MultiServicePolicy::can_apply_dsp(&local_gate, PlaybackBackend::NativeAuthorized);
    let dsp_policy_spotify_blocked =
        !MultiServicePolicy::can_apply_dsp(&spotify_gate, PlaybackBackend::RemoteControl)
            && !MultiServicePolicy::can_apply_dsp(&spotify_gate, PlaybackBackend::NativeAuthorized);

    Ok(AudioDspBenchResult {
        wav_sample_rate_hz: meta.sample_rate_hz,
        wav_channels: meta.channels,
        wav_duration_ms: meta.duration_ms,
        wav_size_bytes,
        wav_generation_ms,
        decoded_samples: decoded_pcm.len(),
        decode_latency,
        eq_passes: EQ_PASSES,
        eq_latency,
        eq_throughput_msamples_per_sec,
        eq_realtime_factor,
        dsp_policy_local_allowed,
        dsp_policy_spotify_blocked,
    })
}

fn bench_rapid_provider_switches() -> Result<ProviderSwitchBenchResult> {
    const TOTAL_SWITCHES: usize = 100;
    const PROVIDERS: &[ProviderId] = &[
        ProviderId::Local,
        ProviderId::Subsonic,
        ProviderId::Jellyfin,
        ProviderId::Plex,
        ProviderId::Radio,
        ProviderId::Spotify,
        ProviderId::Bandcamp,
        ProviderId::YouTubeMusic,
    ];

    let mut actor = PlayerActor::new();
    let token_store = MemoryTokenStore::new();

    let mut timings_ms = Vec::with_capacity(TOTAL_SWITCHES);
    let mut stale_callbacks_rejected = 0usize;
    let mut simulated_errors_handled = 0usize;
    let mut lease_overlaps_detected = 0usize;
    let mut token_leaks_detected = 0usize;
    let mut unexpected_autoplays = 0usize;

    let bench_start = Instant::now();

    for i in 0..TOTAL_SWITCHES {
        let provider = PROVIDERS[i % PROVIDERS.len()];
        let account = if provider == ProviderId::Local {
            AccountId::local_default()
        } else {
            AccountId::new(format!("{}-acct-{}", provider.as_str(), i % 4))
        };
        let gate = PolicyGate::default_for(provider);

        let iter_start = Instant::now();
        let prev_gen = actor.generation();

        // Store and inspect a synthetic token to verify redaction and zero leaks on disconnect.
        let secret_raw = format!("tok_bench_secret_{}_{i}", provider.as_str());
        let token_set = OAuthTokenSet {
            access_token: SecretString::new(secret_raw.clone()),
            refresh_token: Some(SecretString::new(format!("ref_bench_secret_{i}"))),
            expires_at_epoch_s: 1_900_000_000,
            scopes: vec!["library.read".to_string()],
        };
        let debug_repr = format!("{token_set:?}");
        if debug_repr.contains(&secret_raw) || !debug_repr.contains(REDACTED_PLACEHOLDER) {
            token_leaks_detected += 1;
        }
        token_store
            .save(provider, &account, &token_set)
            .context("MemoryTokenStore::save failed during switch benchmark")?;

        // 1. Switch provider: MUST revoke old lease, advance generation, and enter Idle.
        let _switch_events = actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider,
                account: account.clone(),
            },
            &gate,
        );

        if actor.lease().is_some() {
            lease_overlaps_detected += 1;
        }
        if actor.state() != &PlayerState::Idle {
            unexpected_autoplays += 1;
        }
        if actor.generation() <= prev_gen {
            lease_overlaps_detected += 1;
        }

        // 2. Inject a stale async callback from the previous generation -> MUST be rejected.
        let stale_events = actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: prev_gen,
                state: PlayerState::Playing,
                position_ms: 42_000,
            },
            &gate,
        );
        if stale_events.is_empty() && actor.state() == &PlayerState::Idle && actor.lease().is_none()
        {
            stale_callbacks_rejected += 1;
        } else {
            lease_overlaps_detected += 1;
        }

        // 3. Attempt playback on the newly selected provider to exercise lease creation + error/cancel path.
        let probe_track = Track {
            id: TrackRef::new(provider, account.clone(), format!("bench-track-{i}")),
            title: format!("Bench Track {i}"),
            artist: "Bench Artist".to_string(),
            album: "Bench Album".to_string(),
            album_artist: None,
            track_number: Some(1),
            disc_number: Some(1),
            duration_ms: 180_000,
            year: Some(2025),
            genre: Some("Electronic".to_string()),
            artwork: ArtworkRef::None,
            codec: Some("WAV".to_string()),
            sample_rate_hz: Some(48_000),
            bitrate_kbps: Some(1536),
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        };

        let play_events = actor.apply_command(PlayerCommand::PlayTrack(probe_track), &gate);
        if gate.is_blocked() || provider == ProviderId::Bandcamp {
            if actor.lease().is_some()
                || !play_events
                    .iter()
                    .any(|ev| matches!(ev, PlayerEvent::Error(_)))
            {
                lease_overlaps_detected += 1;
            }
        } else {
            let cur_gen = actor.generation();
            let lease_ok = actor.lease().is_some_and(|lease| {
                lease.provider == provider
                    && lease.account == account
                    && lease.generation == cur_gen
            });
            if !lease_ok || actor.state() != &PlayerState::Loading {
                lease_overlaps_detected += 1;
            }

            if i % 5 == 0 {
                let err_events = actor.apply_command(
                    PlayerCommand::ReconcileRemoteState {
                        generation: cur_gen,
                        state: PlayerState::Error("simulated upstream 503".to_string()),
                        position_ms: 0,
                    },
                    &gate,
                );
                if err_events
                    .iter()
                    .any(|ev| matches!(ev, PlayerEvent::Error(_)))
                {
                    simulated_errors_handled += 1;
                }
            }
        }

        // 4. Simulate disconnect token purge -> MUST leave zero residual credentials.
        token_store
            .delete(provider, &account)
            .context("MemoryTokenStore::delete failed during switch benchmark")?;
        if token_store
            .load(provider, &account)
            .context("MemoryTokenStore::load failed during switch benchmark")?
            .is_some()
        {
            token_leaks_detected += 1;
        }

        timings_ms.push(elapsed_ms(iter_start));
    }

    let total_ms = elapsed_ms(bench_start);
    let switch_latency = compute_latency_stats(&mut timings_ms);
    let passed = lease_overlaps_detected == 0
        && token_leaks_detected == 0
        && unexpected_autoplays == 0
        && stale_callbacks_rejected == TOTAL_SWITCHES;

    Ok(ProviderSwitchBenchResult {
        switches_completed: TOTAL_SWITCHES,
        total_ms,
        switch_latency,
        stale_callbacks_rejected,
        simulated_errors_handled,
        lease_overlaps_detected,
        token_leaks_detected,
        unexpected_autoplays,
        passed,
    })
}

fn bench_layout_switches(tracks: &[Track]) -> Result<LayoutSwitchBenchResult> {
    const TOTAL_SWITCHES: usize = 300;
    const LAYOUTS: [LayoutMode; 3] = [
        LayoutMode::Library,
        LayoutMode::Discovery,
        LayoutMode::Classic,
    ];

    let sample_tracks: Vec<Track> = tracks.iter().take(1_000).cloned().collect();
    let sample_queue: Vec<Track> = tracks.iter().take(25).cloned().collect();
    let active_track = sample_queue.get(7).cloned();
    let expected_duration = active_track.as_ref().map_or(0, |t| t.duration_ms);
    let expected_position = 84_320_u64;
    let expected_search = "alpine nocturne".to_string();

    let mut vm = AppViewModel {
        layout: LayoutMode::Library,
        tracks: sample_tracks,
        queue: sample_queue.clone(),
        current_track: active_track.clone(),
        player_state: PlayerState::Playing,
        position_ms: expected_position,
        duration_ms: expected_duration,
        search_query: expected_search.clone(),
        volume: 0.72,
        muted: false,
        shuffle: true,
        repeat: RepeatMode::All,
        ..AppViewModel::default()
    };

    let mut timings_us = Vec::with_capacity(TOTAL_SWITCHES);
    let mut state_loss_incidents = 0usize;
    let bench_start = Instant::now();

    for i in 0..TOTAL_SWITCHES {
        let target = LAYOUTS[(i + 1) % LAYOUTS.len()];
        let start = Instant::now();
        vm.switch_layout(target);
        timings_us.push(start.elapsed().as_secs_f64() * 1_000_000.0);

        let preserved = vm.layout == target
            && vm.current_track == active_track
            && vm.player_state == PlayerState::Playing
            && vm.position_ms == expected_position
            && vm.duration_ms == expected_duration
            && vm.queue == sample_queue
            && vm.search_query == expected_search
            && (vm.volume - 0.72).abs() < f32::EPSILON
            && vm.shuffle
            && vm.repeat == RepeatMode::All;

        if !preserved {
            state_loss_incidents += 1;
        }
    }

    let total_ms = elapsed_ms(bench_start);
    let switch_latency_us = compute_latency_stats(&mut timings_us);

    Ok(LayoutSwitchBenchResult {
        switches_completed: TOTAL_SWITCHES,
        layouts_verified: vec![
            "Library".to_string(),
            "Discovery".to_string(),
            "Classic".to_string(),
        ],
        total_ms,
        switch_latency_us,
        state_loss_incidents,
        passed: state_loss_incidents == 0,
    })
}

fn elapsed_ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

fn compute_latency_stats(values: &mut [f64]) -> LatencyStatsMs {
    if values.is_empty() {
        return LatencyStatsMs {
            samples: 0,
            min_ms: 0.0,
            median_ms: 0.0,
            p95_ms: 0.0,
            max_ms: 0.0,
        };
    }

    values.sort_by(|a, b| a.total_cmp(b));
    let n = values.len();
    let median_ms = if n % 2 == 1 {
        values[n / 2]
    } else {
        0.5 * (values[n / 2 - 1] + values[n / 2])
    };
    let p95_idx = ((n as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(n - 1);

    LatencyStatsMs {
        samples: n,
        min_ms: values[0],
        median_ms,
        p95_ms: values[p95_idx],
        max_ms: values[n - 1],
    }
}
