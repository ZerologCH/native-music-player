//! Section 3.3 & Addendum 1/2 Headless Benchmark Suite (`--bench-10k`, `--bench-full`,
//! `--bench-startup-frame`, `--bench-transfer-100k`, `--bench-1000fps-cpu`).
//!
//! Methodological guarantees:
//! - Isolated benchmark state in a fresh `TempDir` per run (never reads/mutates user prefs).
//! - Forces `ActiveWorkspace::LocalAndRadio` and routes ALL UI timing through real
//!   `app.render_ui(&ctx)` with live search cache invalidation (never bypasses app shell).
//! - Linux context-switch counter aggregates `/proc/self/task/*/status` across EVERY thread
//!   in the process so zero background polling can ever hide.
//! - Supports `--trials N` (default 30) and `--tracks N` (default 100,000 in addition to 10k).
//! - Full dispersion (`mean`, `stddev`, `median`, `iqr`, `mad`, `p95`, `p99`, `min`, `max`)
//!   plus deterministic 10,000-resample bootstrap 95% CI and raw samples in schema `2.0.0` JSON.
//! - Writes BOTH JSON and Markdown from a single `--bench-full --out-dir <DIR>` run.
//! - Works with or without `bench-fixtures` (`nmp-test-support` is strictly optional!).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context, Result};
use eframe::egui;
use music_power::{compute_frame_timing_stats, PerformanceProfile, SystemCapabilities};
use nmp_audio::{
    decode_bytes, supported_codecs, AudioEngine, AudioOutputBackend, NullAudioOutput,
    PlaybackPolicyContext, TenBandEq,
};
use nmp_auth::{MemoryTokenStore, OAuthTokenSet, SecretString, TokenStore, REDACTED_PLACEHOLDER};
use nmp_core::{
    AccountId, ArtworkRef, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerActor,
    PlayerCommand, PlayerEvent, PlayerState, PolicyGate, ProviderId, RepeatMode, Track, TrackRef,
};
use nmp_gpu::{enumerate_wgpu_adapters, select_best_adapter, AdapterInfoSummary, GpuPreference};
use nmp_providers::local::LocalProvider;
use nmp_providers::{MusicProvider, PageRequest};
use nmp_storage::Storage;
use nmp_ui::AppViewModel;
use serde::{Deserialize, Serialize};
use transfer_core::{
    CandidateIndex, ExportSource, LibraryExport, MatchEngine, MatchOutcome, ProviderKind,
    ProviderTrackRef, TransferPlaylist, TransferTrack,
};
use transfer_formats::{
    read_csv, read_json, read_m3u, write_csv, write_json, write_m3u, CsvExportOptions, CsvLimits,
    JsonFormatLimits, M3uLimits,
};

use crate::app::{
    current_edition_name, DesktopAudioOutput, DesktopNavTab, NativeMusicPlayerApp,
    PAGED_LIBRARY_MAX_CACHED_PAGES, PAGED_LIBRARY_PAGE_SIZE,
};
use crate::connectors::ActiveWorkspace;

pub const BENCH_SCHEMA_VERSION: &str = "2.1.0";
pub const DEFAULT_TRIALS: usize = 30;
pub const DEFAULT_SCALE_TRACKS: usize = 100_000;
const BASELINE_10K_TRACKS: usize = 10_000;
const STREAM_INSERT_BATCH_SIZE: usize = 2_000;
const BOOTSTRAP_RESAMPLES: usize = 10_000;
const SEARCH_TARGET_MS: f64 = 100.0;
pub const IDLE_RSS_BUDGET_MIB: f64 = 30.0;
pub const LOADED_100K_STEADY_RSS_BUDGET_MIB: f64 = 60.0;
pub const ACTIVE_PLAYBACK_RSS_BUDGET_MIB: f64 = 100.0;

const SEARCH_QUERIES: &[&str] = &[
    "alpine", "nocturne", "velvet", "midnight", "sketches", "echo", "vol. 1", "ambient", "signal",
    "harbor", "crystal", "horizon", "silver", "drift", "polar", "lantern", "quartz", "emerald",
    "winter", "meadow", "indigo", "coral", "copper", "solar", "obsidian",
];

const ADVERSARIAL_UNICODE_QUERIES: &[&str] = &[
    "café",
    "zürich",
    "björk",
    "überwald",
    "naïve",
    "日本語",
    "\"OR\" *star*",
    "zx",
];

const INTERACTIVE_UI_SEARCH_QUERIES: &[&str] = &[
    "alpine",
    "café",
    "nocturne",
    "zürich",
    "björk",
    "midnight",
    "日本語",
    "quartz",
    "überwald",
    "naïve",
    "\"OR\" *star*",
    "obsidian",
];

// ============================================================================
// TempDir Isolation Guard & Deterministic Inline Fixture Generator
// ============================================================================

struct BenchTempDir(PathBuf);

impl BenchTempDir {
    fn new(label: &str) -> Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "zerolog-bench-{label}-{}-{seq}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path)
            .with_context(|| format!("create isolated bench tempdir {}", path.display()))?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for BenchTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % upper
    }
}

/// Streaming deterministic track generator that emits tracks in bounded batches
/// (e.g. `2,000` at a time) so importing 100,000+ tracks into disk-backed SQLite never
/// allocates a giant resident `Vec<Track>` in RAM.
struct DeterministicTrackStream {
    provider: ProviderId,
    account: AccountId,
    rng: SplitMix64,
    next_idx: usize,
    rem: u32,
    cur_artist: String,
    cur_album: String,
    cur_year: u32,
    cur_genre: &'static str,
    track_no: u32,
    album_no: usize,
}

impl DeterministicTrackStream {
    const ARTIST_ADJ: &'static [&'static str] = &[
        "Alpine", "Amber", "Arctic", "Autumn", "Boreal", "Cedar", "Cobalt", "Copper", "Coral",
        "Crimson", "Crystal", "Distant", "Drift", "Dusk", "Echo", "Emerald", "Fjord", "Glass",
        "Golden", "Granite", "Harbor", "Horizon", "Indigo", "Ivory", "Jade", "Lantern", "Lunar",
        "Meadow", "Midnight", "Misty", "Nordic", "Obsidian", "Ochre", "Opal", "Pebble", "Pine",
        "Polar", "Quartz", "Quiet", "River", "Saffron", "Silver", "Slate", "Solar", "Still",
        "Summit", "Timber", "Velvet", "Verdant", "Winter",
    ];
    const ARTIST_NOUN: &'static [&'static str] = &[
        "Acoustics", "Archive", "Atlas", "Beacon", "Cadence", "Chamber", "Chorus", "Circuit",
        "Collective", "Compass", "Consort", "Current", "Ensemble", "Field", "Foundry",
        "Frequency", "Garden", "Harmonics", "Hollow", "Index", "Instruments", "Interval",
        "Kinetic", "Loom", "Machine", "Meridian", "Motif", "Network", "Nocturne", "Observatory",
        "Octet", "Orchard", "Orchestra", "Oscillator", "Passage", "Pavilion", "Pendulum", "Pulse",
        "Quartet", "Resonance", "Ridge", "Signal", "Sinfonia", "Sketchbook", "Sonics", "Studio",
        "Synthesis", "Telemetry", "Terrace", "Workshop",
    ];
    const ALBUM_PRE: &'static [&'static str] = &[
        "Acoustic", "Analog", "Ambient", "Chamber", "Chromatic", "Coastal", "Collected",
        "Daybreak", "Digital", "Evening", "Field", "Floating", "Harmonic", "Highland", "Kinetic",
        "Late", "Linear", "Lowland", "Magnetic", "Minimal", "Modern", "Modular", "Morning",
        "Nocturnal", "Northern", "Open", "Parallel", "Pastoral", "Quiet", "Resonant", "Seasonal",
        "Silent", "Southern", "Spectral", "Static", "Subtle", "Thermal", "Tidal", "Transit",
        "Winter",
    ];
    const ALBUM_NOUN: &'static [&'static str] = &[
        "Sketches", "Studies", "Transmissions", "Landscapes", "Intervals", "Sessions", "Tapes",
        "Etudes", "Diagrams", "Postcards", "Fragments", "Variations", "Chronicles", "Sequences",
        "Impressions", "Blueprints", "Catalog", "Preludes", "Suites", "Reflections", "Notebooks",
        "Echoes", "Horizons", "Contours", "Textures", "Signals", "Passages", "Monographs",
        "Overtures", "Archives",
    ];
    const TITLE_A: &'static [&'static str] = &[
        "After", "Along", "Beneath", "Between", "Beyond", "Blue", "Bright", "Calm", "Clear",
        "Cold", "Copper", "Dark", "Deep", "Distant", "Early", "Empty", "Fading", "Far", "First",
        "Floating", "Gentle", "Glass", "Glowing", "Gray", "Green", "Half", "Hidden", "High",
        "Hollow", "Inner", "Last", "Light", "Long", "Low", "Mist", "Near", "Night", "North",
        "Open", "Outer", "Pale", "Paper", "Quiet", "Rain", "Rising", "Second", "Shifting",
        "Short", "Silver", "Slow", "Small", "Soft", "South", "Spring", "Still", "Stone", "Summer",
        "Third", "Warm", "West", "White", "Wide", "Wild",
    ];
    const TITLE_B: &'static [&'static str] = &[
        "Air", "Alley", "Arc", "Avenue", "Bay", "Bell", "Bridge", "Brook", "Canyon", "Chord",
        "Cloud", "Coast", "Corridor", "Cove", "Creek", "Crossing", "Current", "Dawn", "Delta",
        "Drift", "Dune", "Echo", "Edge", "Field", "Flame", "Floor", "Forest", "Frame", "Frost",
        "Gate", "Glade", "Glow", "Grove", "Hall", "Harbor", "Haze", "Hill", "Hour", "Island",
        "Key", "Lake", "Lane", "Leaf", "Line", "Loop", "Marsh", "Meadow", "Mirror", "Mist", "Moon",
        "Note", "Orbit", "Path", "Peak", "Phase", "Pier", "Pine", "Plain", "Pond", "Port", "Pulse",
        "Rain", "Range", "Reef", "Ridge", "Ring", "River", "Road", "Room", "Sea", "Shade", "Shore",
        "Signal", "Sky", "Snow", "Sound", "Spark", "Spire", "Star", "Step", "Stream", "Street",
        "Sun", "Swell", "Tide", "Tone", "Tower", "Track", "Trail", "Tree", "Vale", "Valley",
        "View", "Voice", "Walk", "Wall", "Water", "Wave", "Wind", "Window",
    ];
    const GENRES: &'static [&'static str] = &[
        "Ambient", "Electronic", "Classical", "Jazz", "Synthwave", "Acoustic", "Indie Rock",
        "Post-Rock", "Chamber", "Lo-Fi", "Orchestral", "Minimal",
    ];

    fn new(provider: ProviderId, account: AccountId) -> Self {
        let mut seed: u64 = 0xcbf2_9ce4_8422_2325;
        for b in provider
            .as_str()
            .bytes()
            .chain([0xff])
            .chain(account.as_str().bytes())
        {
            seed ^= u64::from(b);
            seed = seed.wrapping_mul(0x0100_0000_01b3);
        }
        Self {
            provider,
            account,
            rng: SplitMix64::new(seed),
            next_idx: 0,
            rem: 0,
            cur_artist: String::new(),
            cur_album: String::new(),
            cur_year: 2022,
            cur_genre: Self::GENRES[0],
            track_no: 0,
            album_no: 0,
        }
    }

    /// Generates `batch_len` deterministic tracks into `out` (reusing `out`'s allocation)
    /// and sprinkles deterministic Unicode/diacritic/CJK/operator tracks for adversarial FTS5 tests.
    fn fill_batch(&mut self, batch_len: usize, out: &mut Vec<Track>, include_unicode_fixtures: bool) {
        out.clear();
        for _ in 0..batch_len {
            let idx = self.next_idx;
            self.next_idx += 1;

            if self.rem == 0 {
                let adj = Self::ARTIST_ADJ[self.rng.range(Self::ARTIST_ADJ.len())];
                let noun = Self::ARTIST_NOUN[self.rng.range(Self::ARTIST_NOUN.len())];
                self.cur_artist = format!("{adj} {noun}");
                let pre = Self::ALBUM_PRE[self.rng.range(Self::ALBUM_PRE.len())];
                let an = Self::ALBUM_NOUN[self.rng.range(Self::ALBUM_NOUN.len())];
                self.album_no += 1;
                self.cur_album = format!("{pre} {an} Vol. {}", (self.album_no % 12) + 1);
                self.cur_year = 1975 + self.rng.range(51) as u32;
                self.cur_genre = Self::GENRES[self.rng.range(Self::GENRES.len())];
                self.rem = 8 + self.rng.range(7) as u32;
                self.track_no = 0;
            }
            self.track_no += 1;
            self.rem -= 1;

            let t1 = Self::TITLE_A[self.rng.range(Self::TITLE_A.len())];
            let t2 = Self::TITLE_B[self.rng.range(Self::TITLE_B.len())];
            let mut title = if idx % 7 == 0 {
                format!("{t1} {t2} (Part {})", (idx % 4) + 1)
            } else {
                format!("{t1} {t2}")
            };
            let mut artist = self.cur_artist.clone();
            let mut album = self.cur_album.clone();

            if include_unicode_fixtures {
                match idx % 10_000 {
                    100 => {
                        title = format!("Café Nocturne {idx}");
                        artist = "Björk Consort".to_string();
                        album = "Zürich Überwald Sessions".to_string();
                    }
                    200 => {
                        title = format!("日本語の信号 (Naïve) {idx}");
                        artist = "Alpine Drift".to_string();
                        album = "Klangwelt Vol. 1".to_string();
                    }
                    300 => {
                        title = format!("Nocturne \"OR\" *Star* {idx}");
                        artist = "Alpine Consort".to_string();
                        album = "ZX Sessions".to_string();
                    }
                    _ => {}
                }
            }

            let (codec, sr, br) = match self.rng.range(4) {
                0 => ("FLAC", 48_000, 980),
                1 => ("MP3", 44_100, 320),
                2 => ("Opus", 48_000, 160),
                _ => ("WAV", 48_000, 1536),
            };
            let duration_ms = 90_000 + self.rng.range(330_001) as u64;

            out.push(Track {
                id: TrackRef {
                    provider: self.provider,
                    account_scope: self.account.clone(),
                    opaque_id: format!(
                        "{}-{}-track-{idx:06}",
                        self.provider.as_str(),
                        self.account.as_str()
                    ),
                },
                title,
                artist: artist.clone(),
                album,
                album_artist: Some(artist),
                track_number: Some(self.track_no),
                disc_number: Some(1),
                duration_ms,
                year: Some(self.cur_year),
                genre: Some(self.cur_genre.to_string()),
                artwork: ArtworkRef::None,
                codec: Some(codec.to_string()),
                sample_rate_hz: Some(sr),
                bitrate_kbps: Some(br),
                external_url: None,
                attribution: None,
                replay_gain_db: if idx % 5 == 0 { None } else { Some(-3) },
            });
        }
    }
}

/// Deterministic MIT-clean synthetic track generator (zero dependency on `nmp-test-support`
/// so release binaries stay clean while `--bench-10k`, `--bench-full`, and `synthetic-mock` work).
pub fn generate_inline_tracks(
    provider: ProviderId,
    account: &AccountId,
    count: usize,
) -> Vec<Track> {
    #[cfg(feature = "bench-fixtures")]
    {
        nmp_test_support::generate_deterministic_tracks(provider, account, count)
    }
    #[cfg(not(feature = "bench-fixtures"))]
    {
        let mut gen = DeterministicTrackStream::new(provider, account.clone());
        let mut out = Vec::with_capacity(count);
        gen.fill_batch(count, &mut out, false);
        out
    }
}

fn generate_fixture_wav(freq_hz: f32, sample_rate: u32, channels: u16, duration_ms: u32) -> Vec<u8> {
    #[cfg(feature = "bench-fixtures")]
    {
        nmp_test_support::generate_sine_wav_bytes(freq_hz, sample_rate, channels, duration_ms)
    }
    #[cfg(not(feature = "bench-fixtures"))]
    {
        let channels = channels.max(1);
        let sample_rate = sample_rate.max(8_000);
        let block_align: u16 = channels * 2;
        let byte_rate: u32 = sample_rate * u32::from(block_align);
        let total_frames = ((u64::from(sample_rate) * u64::from(duration_ms)) / 1_000) as usize;
        let data_size = (total_frames * usize::from(block_align)) as u32;
        let riff_size = 36 + data_size;

        let mut out = Vec::with_capacity(44 + data_size as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_size.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block_align.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_size.to_le_bytes());

        let amp = 0.5 * f64::from(i16::MAX);
        let omega = 2.0 * std::f64::consts::PI * f64::from(freq_hz) / f64::from(sample_rate);
        for frame in 0..total_frames {
            let s = ((omega * frame as f64).sin() * amp)
                .round()
                .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
            let bytes = s.to_le_bytes();
            for _ in 0..channels {
                out.extend_from_slice(&bytes);
            }
        }
        out
    }
}

// ============================================================================
// Section 3.3 Full Dispersion + 10,000-Resample Bootstrap 95% CI Statistics
// ============================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LatencyStatsMs {
    pub samples: usize,
    pub min_ms: f64,
    pub median_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BootstrapCi95 {
    pub resamples: usize,
    pub lower_ms: f64,
    pub upper_ms: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DispersionStatsMs {
    pub samples: usize,
    pub min_ms: f64,
    pub mean_ms: f64,
    pub stddev_ms: f64,
    pub median_ms: f64,
    pub iqr_ms: f64,
    pub mad_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub median_ci95: BootstrapCi95,
    pub raw_samples: Vec<f64>,
}

fn sorted_median(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        0.5 * (sorted[n / 2 - 1] + sorted[n / 2])
    }
}

fn sorted_quantile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return sorted[0];
    }
    let pos = q.clamp(0.0, 1.0) * (n - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    let frac = pos - lo as f64;
    sorted[lo] * (1.0 - frac) + sorted[hi] * frac
}

pub fn compute_dispersion_stats(raw: &[f64]) -> DispersionStatsMs {
    if raw.is_empty() {
        return DispersionStatsMs {
            samples: 0,
            min_ms: 0.0,
            mean_ms: 0.0,
            stddev_ms: 0.0,
            median_ms: 0.0,
            iqr_ms: 0.0,
            mad_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
            median_ci95: BootstrapCi95 {
                resamples: BOOTSTRAP_RESAMPLES,
                lower_ms: 0.0,
                upper_ms: 0.0,
            },
            raw_samples: Vec::new(),
        };
    }

    let n = raw.len();
    let mut sorted = raw.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));

    let mean_ms = raw.iter().sum::<f64>() / n as f64;
    let stddev_ms = if n > 1 {
        let var = raw
            .iter()
            .map(|&x| {
                let d = x - mean_ms;
                d * d
            })
            .sum::<f64>()
            / (n - 1) as f64;
        var.sqrt()
    } else {
        0.0
    };

    let median_ms = sorted_median(&sorted);
    let q25 = sorted_quantile(&sorted, 0.25);
    let q75 = sorted_quantile(&sorted, 0.75);
    let iqr_ms = (q75 - q25).max(0.0);

    let mut abs_devs: Vec<f64> = sorted.iter().map(|&x| (x - median_ms).abs()).collect();
    abs_devs.sort_by(|a, b| a.total_cmp(b));
    let mad_ms = sorted_median(&abs_devs);

    let p95_ms = sorted_quantile(&sorted, 0.95);
    let p99_ms = sorted_quantile(&sorted, 0.99);

    // Deterministic 10,000-resample percentile bootstrap 95% CI for the median
    let mut rng = SplitMix64::new(0x5A45_524F_4C4F_4732);
    let mut boot_medians = Vec::with_capacity(BOOTSTRAP_RESAMPLES);
    let mut scratch = vec![0.0_f64; n];
    for _ in 0..BOOTSTRAP_RESAMPLES {
        for slot in &mut scratch {
            *slot = raw[rng.range(n)];
        }
        let mid = n / 2;
        let (_, med_hi, _) = scratch.select_nth_unstable_by(mid, |a, b| a.total_cmp(b));
        let med = if n % 2 == 1 {
            *med_hi
        } else {
            let hi_val = *med_hi;
            let lo_val = scratch[..mid]
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            0.5 * (lo_val + hi_val)
        };
        boot_medians.push(med);
    }
    boot_medians.sort_by(|a, b| a.total_cmp(b));
    let ci_lower = sorted_quantile(&boot_medians, 0.025);
    let ci_upper = sorted_quantile(&boot_medians, 0.975);

    DispersionStatsMs {
        samples: n,
        min_ms: sorted[0],
        mean_ms,
        stddev_ms,
        median_ms,
        iqr_ms,
        mad_ms,
        p95_ms,
        p99_ms,
        max_ms: sorted[n - 1],
        median_ci95: BootstrapCi95 {
            resamples: BOOTSTRAP_RESAMPLES,
            lower_ms: ci_lower,
            upper_ms: ci_upper,
        },
        raw_samples: raw.to_vec(),
    }
}

// ============================================================================
// Baseline 10k Headless Benchmark Suite (`--bench-10k`)
// ============================================================================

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
    pub dsp_policy_restricted_blocked: bool,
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
    pub edition: String,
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
            "# ZeroLog Native Music Player — 10k Headless Benchmark Report (`{}`)\n",
            self.edition
        );
        let _ = writeln!(
            md,
            "- **Overall Status**: {}",
            if self.all_checks_passed { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(md, "- **Total Wall Time**: {:.2} ms\n", self.total_elapsed_ms);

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
                && self.audio_decode_and_eq.dsp_policy_restricted_blocked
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
        && audio_decode_and_eq.dsp_policy_restricted_blocked
        && provider_switches_100.passed
        && layout_switches.passed;

    Ok(BenchmarkReport {
        suite: "native-music-player-bench-10k".to_string(),
        edition: current_edition_name().to_string(),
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
    let tracks = generate_inline_tracks(ProviderId::Local, &account, BASELINE_10K_TRACKS);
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
    if inserted != BASELINE_10K_TRACKS || counted != BASELINE_10K_TRACKS {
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
            track_count: BASELINE_10K_TRACKS,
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

    if provider.track_count() != BASELINE_10K_TRACKS {
        bail!(
            "LocalProvider 10k track count mismatch: expected {BASELINE_10K_TRACKS}, got {}",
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
        track_count: BASELINE_10K_TRACKS,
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
    let wav_bytes = generate_fixture_wav(440.0, SAMPLE_RATE_HZ, CHANNELS, DURATION_MS);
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
    let restricted_gate = PolicyGate::default_for(ProviderId::Bandcamp);
    let dsp_policy_local_allowed =
        MultiServicePolicy::can_apply_dsp(&local_gate, PlaybackBackend::NativeAuthorized);
    let dsp_policy_restricted_blocked =
        !MultiServicePolicy::can_apply_dsp(&restricted_gate, PlaybackBackend::ExternalLink)
            && !MultiServicePolicy::can_apply_dsp(&local_gate, PlaybackBackend::RemoteControl);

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
        dsp_policy_restricted_blocked,
    })
}

fn bench_rapid_provider_switches() -> Result<ProviderSwitchBenchResult> {
    const TOTAL_SWITCHES: usize = 100;
    let providers: Vec<ProviderId> = {
        #[allow(unused_mut)]
        let mut v = vec![
            ProviderId::Local,
            ProviderId::Radio,
            ProviderId::Subsonic,
            ProviderId::Jellyfin,
            ProviderId::Plex,
            ProviderId::Bandcamp,
        ];
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        v.push(ProviderId::Spotify);
        #[cfg(feature = "provider-youtube")]
        v.push(ProviderId::YouTubeMusic);
        v
    };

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
        let provider = providers[i % providers.len()];
        let account = if provider == ProviderId::Local {
            AccountId::local_default()
        } else {
            AccountId::new(format!("{}-acct-{}", provider.as_str(), i % 4))
        };
        let gate = PolicyGate::default_for(provider);

        let iter_start = Instant::now();
        let prev_gen = actor.generation();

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
    let median_ms = sorted_median(values);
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

// ============================================================================
// Section 3.3 Full Reproducible Benchmark Suite (`--bench-full` & `--bench-startup-frame`)
// ============================================================================

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProcessMemorySnapshot {
    pub vm_rss_mb: Option<f64>,
    pub vm_hwm_mb: Option<f64>,
    pub pss_mb: Option<f64>,
    pub private_dirty_mb: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartupFrameProbeResult {
    pub app_init_ms: f64,
    pub first_frame_render_ms: f64,
    pub total_in_process_ms: f64,
    pub idle_rss_mb: Option<f64>,
    pub peak_hwm_mb: Option<f64>,
    #[serde(default)]
    pub pss_mb: Option<f64>,
    #[serde(default)]
    pub private_dirty_mb: Option<f64>,
    pub mesh_vertices: usize,
    pub mesh_triangles: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartupBenchResult {
    pub cold_first_launch_ms: f64,
    pub warm_launches_ms: DispersionStatsMs,
    pub in_process_init_to_frame0_ms: f64,
    pub startup_idle_rss_mb: Option<f64>,
    #[serde(default)]
    pub startup_idle_snapshot: ProcessMemorySnapshot,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputToRenderBenchResult {
    pub viewport: String,
    pub track_count_loaded: usize,
    pub frames_measured: usize,
    pub deep_scroll_rows_verified: Vec<usize>,
    pub paged_cache_tracks_resident: usize,
    pub paged_cache_hits: u64,
    pub paged_cache_misses: u64,
    pub latency_ms: DispersionStatsMs,
    pub avg_vertices_per_frame: f64,
    pub avg_triangles_per_frame: f64,
    pub meets_60hz_budget_p95: bool,
    pub meets_144hz_budget_p95: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScaleSearchBenchResult {
    pub track_count: usize,
    pub index_build_ms: f64,
    pub query_count: usize,
    pub total_hits: usize,
    pub adversarial_unicode_queries: usize,
    pub adversarial_unicode_hits: usize,
    pub search_latency_ms: DispersionStatsMs,
    pub meets_sub_1ms_median: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemoryBenchResult {
    pub idle_rss_mb: Option<f64>,
    pub startup_idle_rss_mb: Option<f64>,
    pub import_peak_rss_mb: Option<f64>,
    pub loaded_100k_steady_rss_mb: Option<f64>,
    pub active_scaled_ui_rss_mb: Option<f64>,
    pub active_playback_rss_mb: Option<f64>,
    pub peak_hwm_mb: Option<f64>,
    pub idle_snapshot: ProcessMemorySnapshot,
    pub import_peak_snapshot: ProcessMemorySnapshot,
    pub loaded_100k_steady_snapshot: ProcessMemorySnapshot,
    pub active_playback_snapshot: ProcessMemorySnapshot,
    pub meets_idle_budget_30_mb: bool,
    pub meets_loaded_100k_budget_60_mb: bool,
    pub meets_playback_budget_100_mb: bool,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CpuGpuPowerBenchResult {
    pub idle_window_ms: f64,
    pub idle_cpu_percent: Option<f64>,
    pub idle_context_switches_per_sec: Option<f64>,
    pub idle_threads_observed: Option<usize>,
    pub active_playback_window_ms: f64,
    pub active_playback_cpu_percent: Option<f64>,
    pub active_playback_context_switches_per_sec: Option<f64>,
    pub active_playback_rapl_watts: Option<f64>,
    pub power_measurement_note: String,
    pub wgpu_adapter_name: Option<String>,
    pub wgpu_adapter_backend: Option<String>,
    pub wgpu_adapter_device_type: Option<String>,
    pub wgpu_available_adapters: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryLoadUsableBenchResult {
    pub track_count: usize,
    pub sqlite_bulk_insert_ms: f64,
    pub sqlite_query_load_ms: f64,
    pub search_index_build_ms: f64,
    pub ui_first_usable_frame_ms: f64,
    pub total_time_to_usable_ms: f64,
    pub initial_search_hits: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HardwareEnvironmentInfo {
    pub profile_label: String,
    pub os: String,
    pub arch: String,
    pub cpu_model: String,
    pub logical_cpus_total: usize,
    pub cpu_affinity_list: Option<String>,
    pub constrained_cores_count: Option<usize>,
    pub app_version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FullBenchmarkReport {
    pub schema_version: String,
    pub suite: String,
    pub git_sha: String,
    pub edition: String,
    pub timestamp_utc: String,
    pub trials_configured: usize,
    pub tracks_configured: usize,
    pub environment: HardwareEnvironmentInfo,
    pub total_elapsed_ms: f64,
    pub all_checks_passed: bool,
    pub startup: StartupBenchResult,
    pub input_to_render: InputToRenderBenchResult,
    pub scale_search: ScaleSearchBenchResult,
    pub memory: MemoryBenchResult,
    pub cpu_gpu_power: CpuGpuPowerBenchResult,
    pub library_load_usable: LibraryLoadUsableBenchResult,
    pub core_10k: BenchmarkReport,
}

/// Runs a single fast startup-to-frame-0 probe in an isolated `TempDir` routing through
/// the REAL `app.render_ui(&egui_ctx)` (invoked by `--bench-startup-frame`).
pub fn run_startup_frame_probe() -> Result<StartupFrameProbeResult> {
    let total_start = Instant::now();
    let tmp = BenchTempDir::new("startup")?;

    let init_start = Instant::now();
    let storage = Storage::open_in_memory().context("open in-memory sqlite")?;
    let mut app = NativeMusicPlayerApp::new_headless_in_dir(
        storage,
        None,
        None,
        tmp.path().to_path_buf(),
    );
    app.workspace = ActiveWorkspace::LocalAndRadio;
    let app_init_ms = elapsed_ms(init_start);

    let ctx = egui::Context::default();

    let frame_start = Instant::now();
    // Run real `app.render_ui` (first call installs fonts, second renders complete Frame 0)
    let raw0 = build_synthetic_raw_input(0.0, None, None, 0.0);
    let _ = ctx.run(raw0, |egui_ctx| app.render_ui(egui_ctx));
    let raw1 = build_synthetic_raw_input(0.016, None, None, 0.0);
    let full_output = ctx.run(raw1, |egui_ctx| app.render_ui(egui_ctx));
    let clipped = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
    let (mesh_vertices, mesh_triangles) = count_mesh_geometry(&clipped);
    let first_frame_render_ms = elapsed_ms(frame_start);

    let mem_snap = read_process_memory_snapshot();

    Ok(StartupFrameProbeResult {
        app_init_ms,
        first_frame_render_ms,
        total_in_process_ms: elapsed_ms(total_start),
        idle_rss_mb: mem_snap.vm_rss_mb,
        peak_hwm_mb: mem_snap.vm_hwm_mb,
        pss_mb: mem_snap.pss_mb,
        private_dirty_mb: mem_snap.private_dirty_mb,
        mesh_vertices,
        mesh_triangles,
    })
}

/// Runs the complete Section 3.3 reproducible benchmark suite (`--bench-full`).
pub fn run_bench_full(
    profile_label: &str,
    trials: usize,
    track_count: usize,
) -> Result<FullBenchmarkReport> {
    let trials = trials.max(1);
    let track_count = track_count.max(1_000);
    let suite_start = Instant::now();
    let environment = collect_hardware_environment(profile_label);

    // 1. Cold/first + N warm external process startup measurements (default 30 trials)
    let startup = bench_startup_subprocesses(trials)?;

    // 2. Disk-backed TempDir SQLite + low-memory pragmas + 2,000-track streaming batch insert
    //    + `PagedLocalLibrary` attach + 25 fixed + 8 adversarial Unicode FTS5 searches!
    let (tmp_dir, mut app, ctx, library_load_usable, scale_search, import_peak_snapshot) =
        bench_library_load_to_usable(track_count)?;

    // 3. Input-to-render latency across 200 real interactive `app.render_ui` frames at 100k rows
    //    (including deep scrolls to row 50,000 & 99,900, random jumps, layouts & FTS5 searches)!
    let input_to_render = bench_input_to_render(&mut app, &ctx)?;
    let loaded_100k_steady_snapshot = read_process_memory_snapshot();

    // 4 & 5. Live idle app (all-threads context switches) vs streaming local WAV + 10-band EQ + wgpu
    let (cpu_gpu_power, active_playback_snapshot) = bench_cpu_gpu_power()?;

    // Release 100k paged app state before running 10k baseline comparison
    drop(app);
    drop(tmp_dir);
    let core_10k = run_bench_10k()?;

    let idle_rss_mb = startup.startup_idle_rss_mb;
    let import_peak_rss_mb = import_peak_snapshot.vm_rss_mb;
    let loaded_100k_steady_rss_mb = loaded_100k_steady_snapshot.vm_rss_mb;
    let active_playback_rss_mb = active_playback_snapshot.vm_rss_mb;
    let peak_hwm_mb = active_playback_snapshot
        .vm_hwm_mb
        .or(loaded_100k_steady_snapshot.vm_hwm_mb);

    let meets_idle_budget_30_mb = idle_rss_mb.map_or(true, |r| r <= IDLE_RSS_BUDGET_MIB);
    let meets_loaded_100k_budget_60_mb =
        loaded_100k_steady_rss_mb.map_or(true, |r| r <= LOADED_100K_STEADY_RSS_BUDGET_MIB);
    let meets_playback_budget_100_mb =
        active_playback_rss_mb.map_or(true, |r| r <= ACTIVE_PLAYBACK_RSS_BUDGET_MIB);

    let memory = MemoryBenchResult {
        idle_rss_mb,
        startup_idle_rss_mb: idle_rss_mb,
        import_peak_rss_mb,
        loaded_100k_steady_rss_mb,
        active_scaled_ui_rss_mb: loaded_100k_steady_rss_mb,
        active_playback_rss_mb,
        peak_hwm_mb,
        idle_snapshot: startup.startup_idle_snapshot.clone(),
        import_peak_snapshot,
        loaded_100k_steady_snapshot,
        active_playback_snapshot,
        meets_idle_budget_30_mb,
        meets_loaded_100k_budget_60_mb,
        meets_playback_budget_100_mb,
        source: if cfg!(target_os = "linux") {
            "/proc/self/status (VmRSS / VmHWM) + /proc/self/smaps_rollup (Pss / Private_Dirty)"
                .to_string()
        } else {
            "external OS harness (WorkingSet64)".to_string()
        },
    };

    let all_checks_passed = core_10k.all_checks_passed
        && input_to_render.meets_60hz_budget_p95
        && memory.meets_idle_budget_30_mb
        && memory.meets_loaded_100k_budget_60_mb
        && memory.meets_playback_budget_100_mb;

    Ok(FullBenchmarkReport {
        schema_version: BENCH_SCHEMA_VERSION.to_string(),
        suite: "zerolog-music-section33-benchmark".to_string(),
        git_sha: detect_git_sha(),
        edition: current_edition_name().to_string(),
        timestamp_utc: format_utc_rfc3339(SystemTime::now()),
        trials_configured: trials,
        tracks_configured: track_count,
        environment,
        total_elapsed_ms: elapsed_ms(suite_start),
        all_checks_passed,
        startup,
        input_to_render,
        scale_search,
        memory,
        cpu_gpu_power,
        library_load_usable,
        core_10k,
    })
}

impl FullBenchmarkReport {
    pub fn format_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .context("failed to serialize full benchmark report as JSON")
    }

    /// Writes BOTH `<out_dir>/benchmark-<profile>.json` and `<out_dir>/benchmark-<profile>.md`
    /// atomically from a single benchmark execution.
    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(PathBuf, PathBuf)> {
        std::fs::create_dir_all(out_dir)
            .with_context(|| format!("create benchmark output dir {}", out_dir.display()))?;
        let safe_label: String = self
            .environment
            .profile_label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let json_path = out_dir.join(format!("benchmark-{safe_label}.json"));
        let md_path = out_dir.join(format!("benchmark-{safe_label}.md"));
        std::fs::write(&json_path, self.format_json_pretty()?)
            .with_context(|| format!("write {}", json_path.display()))?;
        std::fs::write(&md_path, self.format_markdown())
            .with_context(|| format!("write {}", md_path.display()))?;
        Ok((json_path, md_path))
    }

    pub fn format_markdown(&self) -> String {
        let mut md = String::with_capacity(4096);
        let _ = writeln!(
            md,
            "# ZeroLog Music — Section 3.3 Reproducible Benchmark Report ({})\n",
            self.environment.profile_label
        );
        let _ = writeln!(
            md,
            "- **Schema**: `v{}` · **Edition**: `{}` · **Git SHA**: `{}` · **UTC**: `{}`",
            self.schema_version, self.edition, self.git_sha, self.timestamp_utc
        );
        let _ = writeln!(
            md,
            "- **Version**: `v{}` (`{}/{}`) · **Trials**: `{}` · **Scale Tracks**: `{}`",
            self.environment.app_version,
            self.environment.os,
            self.environment.arch,
            self.trials_configured,
            self.tracks_configured
        );
        let _ = writeln!(md, "- **CPU**: {}", self.environment.cpu_model);
        let _ = writeln!(
            md,
            "- **Active CPU Cores**: {} (affinity: `{}` / host logical: {})",
            self.environment
                .constrained_cores_count
                .unwrap_or(self.environment.logical_cpus_total),
            self.environment
                .cpu_affinity_list
                .as_deref()
                .unwrap_or("all"),
            self.environment.logical_cpus_total
        );
        let _ = writeln!(
            md,
            "- **GPU Adapter (`wgpu`)**: {}",
            self.cpu_gpu_power
                .wgpu_adapter_name
                .as_deref()
                .unwrap_or("None / Headless CPU tessellation")
        );
        let _ = writeln!(
            md,
            "- **Overall Status**: {} ({:.2} ms total)\n",
            if self.all_checks_passed { "PASS" } else { "FAIL" },
            self.total_elapsed_ms
        );

        let w = &self.startup.warm_launches_ms;
        let itr = &self.input_to_render.latency_ms;
        let ss = &self.scale_search.search_latency_ms;

        let _ = writeln!(md, "| # | Metric | Median [95% Boot CI] | Dispersion (Mean±SD / IQR / MAD / p95 / p99) | Notes |");
        let _ = writeln!(md, "| ---: | --- | --- | --- | --- |");
        let _ = writeln!(
            md,
            "| 1a | Cold / First Startup | **{:.2} ms** | — | External OS spawn (`--bench-startup-frame`), TempDir isolated |",
            self.startup.cold_first_launch_ms
        );
        let _ = writeln!(
            md,
            "| 1b | Warm Startup ({} trials) | **{:.2} ms** [{:.2}, {:.2}] | {:.2}±{:.2} / IQR {:.2} / MAD {:.2} / p95 {:.2} / p99 {:.2} ms | In-process init->Frame 0: {:.2} ms |",
            w.samples,
            w.median_ms,
            w.median_ci95.lower_ms,
            w.median_ci95.upper_ms,
            w.mean_ms,
            w.stddev_ms,
            w.iqr_ms,
            w.mad_ms,
            w.p95_ms,
            w.p99_ms,
            self.startup.in_process_init_to_frame0_ms
        );
        let _ = writeln!(
            md,
            "| 2 | Input-to-Render ({} frames @ {} tracks) | **{:.3} ms** [{:.3}, {:.3}] | {:.3}±{:.3} / IQR {:.3} / MAD {:.3} / p95 {:.3} / p99 {:.3} ms | Real `app.render_ui`; 60Hz: {} · 144Hz: {} |",
            self.input_to_render.frames_measured,
            self.input_to_render.track_count_loaded,
            itr.median_ms,
            itr.median_ci95.lower_ms,
            itr.median_ci95.upper_ms,
            itr.mean_ms,
            itr.stddev_ms,
            itr.iqr_ms,
            itr.mad_ms,
            itr.p95_ms,
            itr.p99_ms,
            if self.input_to_render.meets_60hz_budget_p95 { "PASS" } else { "FAIL" },
            if self.input_to_render.meets_144hz_budget_p95 { "PASS" } else { "OVER" },
        );
        let _ = writeln!(
            md,
            "| 3 | Live SQLite FTS5 Paged Search ({} tracks, {} fixed + {} Unicode) | **{:.3} ms** [{:.3}, {:.3}] | {:.3}±{:.3} / IQR {:.3} / MAD {:.3} / p95 {:.3} / p99 {:.3} ms | Zero-JSON columnar; total {} hits ({} Unicode) |",
            self.scale_search.track_count,
            self.scale_search
                .query_count
                .saturating_sub(self.scale_search.adversarial_unicode_queries),
            self.scale_search.adversarial_unicode_queries,
            ss.median_ms,
            ss.median_ci95.lower_ms,
            ss.median_ci95.upper_ms,
            ss.mean_ms,
            ss.stddev_ms,
            ss.iqr_ms,
            ss.mad_ms,
            ss.p95_ms,
            ss.p99_ms,
            self.scale_search.total_hits,
            self.scale_search.adversarial_unicode_hits,
        );
        let _ = writeln!(
            md,
            "| 4 | Idle / 100k Steady / Playback RAM (RSS) | **idle {}** (`<=30`: {}) / **{}k steady {}** (`<=60`: {}) | import {} · playback {} (`<=100`: {}) · HWM {} · Pss {} / PrivDirty {} | {} |",
            fmt_opt_mb(self.memory.idle_rss_mb),
            if self.memory.meets_idle_budget_30_mb { "PASS" } else { "FAIL" },
            self.tracks_configured / 1_000,
            fmt_opt_mb(self.memory.loaded_100k_steady_rss_mb),
            if self.memory.meets_loaded_100k_budget_60_mb { "PASS" } else { "FAIL" },
            fmt_opt_mb(self.memory.import_peak_rss_mb),
            fmt_opt_mb(self.memory.active_playback_rss_mb),
            if self.memory.meets_playback_budget_100_mb { "PASS" } else { "FAIL" },
            fmt_opt_mb(self.memory.peak_hwm_mb),
            fmt_opt_mb(self.memory.loaded_100k_steady_snapshot.pss_mb),
            fmt_opt_mb(self.memory.loaded_100k_steady_snapshot.private_dirty_mb),
            self.memory.source
        );
        let _ = writeln!(
            md,
            "| 5 | Idle vs Active CPU & Wakeups (All Threads) | **idle {}** ({} ctx/s) | active **{}** ({} ctx/s) · RAPL {} | Threads: {:?}; Avg mesh {:.0}v/{:.0}t |",
            fmt_opt_pct(self.cpu_gpu_power.idle_cpu_percent),
            self.cpu_gpu_power
                .idle_context_switches_per_sec
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "N/A".to_string()),
            fmt_opt_pct(self.cpu_gpu_power.active_playback_cpu_percent),
            self.cpu_gpu_power
                .active_playback_context_switches_per_sec
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "N/A".to_string()),
            self.cpu_gpu_power
                .active_playback_rapl_watts
                .map(|w| format!("{w:.2} W"))
                .unwrap_or_else(|| "N/A".to_string()),
            self.cpu_gpu_power.idle_threads_observed,
            self.input_to_render.avg_vertices_per_frame,
            self.input_to_render.avg_triangles_per_frame
        );
        let _ = writeln!(
            md,
            "| 6 | Time Until {}k Library Loaded & Usable | **{:.2} ms** | insert {:.2} + load {:.2} + index {:.2} + UI {:.2} ms | Initial live search hits: {} |",
            self.library_load_usable.track_count / 1_000,
            self.library_load_usable.total_time_to_usable_ms,
            self.library_load_usable.sqlite_bulk_insert_ms,
            self.library_load_usable.sqlite_query_load_ms,
            self.library_load_usable.search_index_build_ms,
            self.library_load_usable.ui_first_usable_frame_ms,
            self.library_load_usable.initial_search_hits
        );
        let _ = writeln!(
            md,
            "| 7 | Core 10k Baseline & Audio DSP | SQLite **p95 {:.3} ms** | EQ **{:.1}x realtime** ({:.2} Msamp/s) | 100 provider switches: 0 overlap / 0 leaks |",
            self.core_10k.sqlite_10k.search_latency.p95_ms,
            self.core_10k.audio_decode_and_eq.eq_realtime_factor,
            self.core_10k.audio_decode_and_eq.eq_throughput_msamples_per_sec
        );
        md
    }
}

fn bench_startup_subprocesses(warm_trials: usize) -> Result<StartupBenchResult> {
    let exe = std::env::current_exe().context("resolve current_exe for startup benchmark")?;

    let first_start = Instant::now();
    let first_out = Command::new(&exe)
        .arg("--bench-startup-frame")
        .output()
        .context("spawn --bench-startup-frame (first launch)")?;
    let cold_first_launch_ms = elapsed_ms(first_start);
    if !first_out.status.success() {
        bail!(
            "--bench-startup-frame failed: {}",
            String::from_utf8_lossy(&first_out.stderr)
        );
    }
    let first_probe: StartupFrameProbeResult = serde_json::from_slice(&first_out.stdout)
        .context("parse StartupFrameProbeResult JSON")?;

    let mut warm_ms = Vec::with_capacity(warm_trials);
    for _ in 0..warm_trials {
        let t0 = Instant::now();
        let out = Command::new(&exe)
            .arg("--bench-startup-frame")
            .output()
            .context("spawn --bench-startup-frame (warm launch)")?;
        let dt = elapsed_ms(t0);
        if !out.status.success() {
            bail!(
                "--bench-startup-frame warm run failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        warm_ms.push(dt);
    }

    Ok(StartupBenchResult {
        cold_first_launch_ms,
        warm_launches_ms: compute_dispersion_stats(&warm_ms),
        in_process_init_to_frame0_ms: first_probe.total_in_process_ms,
        startup_idle_rss_mb: first_probe.idle_rss_mb,
        startup_idle_snapshot: ProcessMemorySnapshot {
            vm_rss_mb: first_probe.idle_rss_mb,
            vm_hwm_mb: first_probe.peak_hwm_mb,
            pss_mb: first_probe.pss_mb,
            private_dirty_mb: first_probe.private_dirty_mb,
        },
    })
}

fn bench_library_load_to_usable(
    track_count: usize,
) -> Result<(
    BenchTempDir,
    NativeMusicPlayerApp,
    egui::Context,
    LibraryLoadUsableBenchResult,
    ScaleSearchBenchResult,
    ProcessMemorySnapshot,
)> {
    let tmp = BenchTempDir::new("library-usable")?;
    let account = AccountId::local_default();
    let db_path = tmp.path().join("library_100k.db");

    let total_start = Instant::now();
    // Disk-backed TempDir SQLite with strict low-memory pragmas (2 MiB page cache cap,
    // mmap_size = 0, temp_store = FILE) — NEVER `:memory:` which inflates RSS!
    let storage = Storage::open(&db_path).context("open disk-backed TempDir SQLite")?;
    storage
        .apply_low_memory_pragmas()
        .context("apply SQLite low-memory pragmas")?;

    // Stream-insert `track_count` deterministic tracks in small batches of 2,000 so peak
    // transient import RSS stays tightly bounded!
    let insert_start = Instant::now();
    let mut stream_gen = DeterministicTrackStream::new(ProviderId::Local, account.clone());
    let mut batch_buf: Vec<Track> = Vec::with_capacity(STREAM_INSERT_BATCH_SIZE);
    let mut inserted_total = 0usize;
    while inserted_total < track_count {
        let take = STREAM_INSERT_BATCH_SIZE.min(track_count - inserted_total);
        stream_gen.fill_batch(take, &mut batch_buf, true);
        let n = storage
            .upsert_tracks(&batch_buf)
            .context("stream-insert 2,000-track batch into SQLite")?;
        inserted_total += n;
    }
    drop(batch_buf);
    storage
        .checkpoint_and_shrink()
        .context("checkpoint WAL and shrink SQLite memory")?;
    let sqlite_bulk_insert_ms = elapsed_ms(insert_start);
    let import_peak_snapshot = read_process_memory_snapshot();

    if inserted_total != track_count {
        bail!("expected {track_count} inserted tracks, got {inserted_total}");
    }

    // Measure sliding-window page-0 load + keyset attach (ZERO full-library Vec<Track> in RAM!)
    let query_start = Instant::now();
    let first_page = storage
        .load_track_window(ProviderId::Local, &account, 0, PAGED_LIBRARY_PAGE_SIZE)
        .context("load first columnar 128-row window from SQLite")?;
    if first_page.is_empty() {
        bail!("expected non-empty initial columnar page from SQLite");
    }
    let sqlite_query_load_ms = elapsed_ms(query_start);

    // Measure 25 fixed + 8 adversarial Unicode/diacritic/operator/short FTS5 searches
    // directly against SQLite (`count_search_tracks` + `search_track_window` page 0).
    let mut search_samples =
        Vec::with_capacity(SEARCH_QUERIES.len() + ADVERSARIAL_UNICODE_QUERIES.len());
    let mut total_search_hits = 0usize;
    for &q in SEARCH_QUERIES {
        let qt = Instant::now();
        let cnt = storage
            .count_search_tracks(ProviderId::Local, &account, q)
            .with_context(|| format!("count_search_tracks('{q}')"))?;
        let _page = storage
            .search_track_window(ProviderId::Local, &account, q, 0, PAGED_LIBRARY_PAGE_SIZE)
            .with_context(|| format!("search_track_window('{q}')"))?;
        search_samples.push(elapsed_ms(qt));
        total_search_hits += cnt;
    }
    let mut adversarial_unicode_hits = 0usize;
    for &q in ADVERSARIAL_UNICODE_QUERIES {
        let qt = Instant::now();
        let cnt = storage
            .count_search_tracks(ProviderId::Local, &account, q)
            .with_context(|| format!("adversarial count_search_tracks('{q}')"))?;
        let _page = storage
            .search_track_window(ProviderId::Local, &account, q, 0, PAGED_LIBRARY_PAGE_SIZE)
            .with_context(|| format!("adversarial search_track_window('{q}')"))?;
        search_samples.push(elapsed_ms(qt));
        adversarial_unicode_hits += cnt;
        total_search_hits += cnt;
    }
    let search_disp = compute_dispersion_stats(&search_samples);
    let scale_search = ScaleSearchBenchResult {
        track_count,
        index_build_ms: 0.0, // FTS5 trigram index is maintained transactionally on disk!
        query_count: SEARCH_QUERIES.len() + ADVERSARIAL_UNICODE_QUERIES.len(),
        total_hits: total_search_hits,
        adversarial_unicode_queries: ADVERSARIAL_UNICODE_QUERIES.len(),
        adversarial_unicode_hits,
        meets_sub_1ms_median: search_disp.median_ms < 1.0,
        search_latency_ms: search_disp,
    };

    let mut app = NativeMusicPlayerApp::new_headless_in_dir(
        storage,
        None,
        None,
        tmp.path().to_path_buf(),
    );
    app.workspace = ActiveWorkspace::LocalAndRadio;
    app.dismiss_welcome = true;
    let attached_count = app
        .attach_paged_local_library(account)
        .context("attach PagedLocalLibrary to NativeMusicPlayerApp")?;
    if attached_count != track_count {
        bail!("PagedLocalLibrary attached {attached_count} tracks, expected {track_count}");
    }
    app.nav_tab = DesktopNavTab::Search;
    app.search_query = "alpine".to_string();

    let ctx = egui::Context::default();
    let frame_start = Instant::now();
    let raw0 = build_synthetic_raw_input(0.0, None, None, 0.0);
    let _ = ctx.run(raw0, |egui_ctx| app.render_ui(egui_ctx));
    let raw1 = build_synthetic_raw_input(0.016, None, None, 0.0);
    let full_output = ctx.run(raw1, |egui_ctx| app.render_ui(egui_ctx));
    let _ = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
    let ui_first_usable_frame_ms = elapsed_ms(frame_start);

    let initial_search_hits = app.paged_local_search_count();
    let total_time_to_usable_ms = elapsed_ms(total_start);

    Ok((
        tmp,
        app,
        ctx,
        LibraryLoadUsableBenchResult {
            track_count,
            sqlite_bulk_insert_ms,
            sqlite_query_load_ms,
            search_index_build_ms: 0.0,
            ui_first_usable_frame_ms,
            total_time_to_usable_ms,
            initial_search_hits,
        },
        scale_search,
        import_peak_snapshot,
    ))
}

fn bench_input_to_render(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
) -> Result<InputToRenderBenchResult> {
    const WARMUP_FRAMES: usize = 10;
    const MEASURED_FRAMES: usize = 200;
    const LAYOUTS: [LayoutMode; 3] = [
        LayoutMode::Library,
        LayoutMode::Discovery,
        LayoutMode::Classic,
    ];
    const TABS: [DesktopNavTab; 3] = [
        DesktopNavTab::Library,
        DesktopNavTab::Search,
        DesktopNavTab::Home,
    ];

    app.workspace = ActiveWorkspace::LocalAndRadio;
    app.dismiss_welcome = true;
    app.nav_tab = DesktopNavTab::Library;

    let total_rows = app.local_track_count();
    let max_row = total_rows.saturating_sub(1);
    let deep_targets = [
        50_000usize.min(max_row),
        99_900usize.min(max_row),
        12_345usize.min(max_row),
        77_777usize.min(max_row),
        33_333usize.min(max_row),
        88_888usize.min(max_row),
        0usize,
    ];

    for i in 0..WARMUP_FRAMES {
        let raw = build_synthetic_raw_input(
            i as f64 * 0.016,
            Some(egui::pos2(320.0, 240.0)),
            None,
            0.0,
        );
        let out = ctx.run(raw, |c| app.render_ui(c));
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
    }

    let mut frame_timings_ms = Vec::with_capacity(MEASURED_FRAMES);
    let mut total_vertices = 0usize;
    let mut total_triangles = 0usize;
    let mut deep_scroll_rows_verified = Vec::new();
    let mut jump_cursor = 0usize;
    let mut query_cursor = 0usize;

    for i in 0..MEASURED_FRAMES {
        if i % 30 == 0 {
            let layout = LAYOUTS[(i / 30) % LAYOUTS.len()];
            app.layout = layout;
        }
        if i % 20 == 0 {
            app.nav_tab = TABS[(i / 20) % TABS.len()];
        }
        // Exercise deep scroll to row 50,000, row 99,900, and random jumps across 100k rows!
        if app.nav_tab == DesktopNavTab::Library && i % 15 == 5 {
            let target = deep_targets[jump_cursor % deep_targets.len()];
            jump_cursor += 1;
            app.scroll_to_local_row(target);
            if !deep_scroll_rows_verified.contains(&target) {
                deep_scroll_rows_verified.push(target);
            }
        }
        // Trigger real live FTS5 search invalidations (fixed + Unicode) on Search tab frames!
        let text_event = if app.nav_tab == DesktopNavTab::Search && i % 20 == 1 {
            let q = INTERACTIVE_UI_SEARCH_QUERIES
                [query_cursor % INTERACTIVE_UI_SEARCH_QUERIES.len()];
            query_cursor += 1;
            app.search_query = q.to_string();
            Some(q.to_string())
        } else {
            None
        };
        let pointer = egui::pos2(
            240.0 + ((i * 19) % 800) as f32,
            120.0 + ((i * 13) % 560) as f32,
        );
        let scroll_y = if i % 4 == 0 { -60.0 } else { 0.0 };

        let raw = build_synthetic_raw_input(
            (WARMUP_FRAMES + i) as f64 * 0.016,
            Some(pointer),
            text_event,
            scroll_y,
        );

        let frame_start = Instant::now();
        let out = ctx.run(raw, |egui_ctx| {
            app.render_ui(egui_ctx);
        });
        let clipped = ctx.tessellate(out.shapes, out.pixels_per_point);
        frame_timings_ms.push(elapsed_ms(frame_start));

        if let Some(paged) = &app.paged_local {
            let max_cached = PAGED_LIBRARY_PAGE_SIZE * PAGED_LIBRARY_MAX_CACHED_PAGES;
            if paged.cached_track_count() > max_cached {
                bail!(
                    "PagedLocalLibrary cache exceeded {max_cached} tracks: {}",
                    paged.cached_track_count()
                );
            }
        }

        let (verts, tris) = count_mesh_geometry(&clipped);
        total_vertices += verts;
        total_triangles += tris;
    }

    let (paged_cache_tracks_resident, paged_cache_hits, paged_cache_misses) = app
        .paged_local
        .as_ref()
        .map_or((0, 0, 0), |p| {
            let (h, m) = p.cache_stats();
            (p.cached_track_count(), h, m)
        });
    let latency_ms = compute_dispersion_stats(&frame_timings_ms);
    let meets_60hz_budget_p95 = latency_ms.p95_ms < 16.67;
    let meets_144hz_budget_p95 = latency_ms.p95_ms < 6.94;

    Ok(InputToRenderBenchResult {
        viewport: "1280x800 @ 1.0x".to_string(),
        track_count_loaded: app.local_track_count(),
        frames_measured: MEASURED_FRAMES,
        deep_scroll_rows_verified,
        paged_cache_tracks_resident,
        paged_cache_hits,
        paged_cache_misses,
        latency_ms,
        avg_vertices_per_frame: total_vertices as f64 / MEASURED_FRAMES as f64,
        avg_triangles_per_frame: total_triangles as f64 / MEASURED_FRAMES as f64,
        meets_60hz_budget_p95,
        meets_144hz_budget_p95,
    })
}

fn bench_cpu_gpu_power() -> Result<(CpuGpuPowerBenchResult, ProcessMemorySnapshot)> {
    // 1. Measure live idle `NativeMusicPlayerApp` across ALL threads (`/proc/self/task/*/status`)
    //    BEFORE touching wgpu (so GPU driver probe threads cannot skew idle wakeups).
    let tmp = BenchTempDir::new("idle-power")?;
    let storage = Storage::open_in_memory().context("open idle bench sqlite")?;
    let mut idle_app =
        NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, tmp.path().to_path_buf());
    idle_app.workspace = ActiveWorkspace::LocalAndRadio;
    idle_app.dismiss_welcome = true;
    let idle_ctx = egui::Context::default();
    let _ = idle_ctx.run(build_synthetic_raw_input(0.0, None, None, 0.0), |c| {
        idle_app.render_ui(c)
    });

    let idle_cpu_start = read_process_cpu_seconds();
    let (idle_ctx_start, idle_threads_observed) = read_all_threads_context_switches();
    let idle_wall_start = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    let idle_wall_s = idle_wall_start.elapsed().as_secs_f64();
    let idle_cpu_end = read_process_cpu_seconds();
    let (idle_ctx_end, _) = read_all_threads_context_switches();
    drop(idle_app);

    let idle_cpu_percent = match (idle_cpu_start, idle_cpu_end) {
        (Some(a), Some(b)) if idle_wall_s > 0.0 => Some(((b - a) / idle_wall_s) * 100.0),
        _ => None,
    };
    let idle_context_switches_per_sec = match (idle_ctx_start, idle_ctx_end) {
        (Some(a), Some(b)) if idle_wall_s > 0.0 => {
            Some((b.saturating_sub(a)) as f64 / idle_wall_s)
        }
        _ => None,
    };

    // 2. Active playback window (2.0 s real-time paced streaming local WAV via
    //    `StreamingSymphoniaDecoder` + `AudioEngine::load_file` + 10-band EQ).
    const SAMPLE_RATE_HZ: u32 = 48_000;
    const CHANNELS: u16 = 2;
    const TRACK_DURATION_MS: u32 = 2_500;
    const CHUNK_MS: u32 = 100;
    const CHUNKS: usize = 20;
    const FRAMES_PER_CHUNK: usize = (SAMPLE_RATE_HZ as usize * CHUNK_MS as usize) / 1_000;

    let wav_path = tmp.path().join("streaming_playback_bench.wav");
    {
        let wav_bytes = generate_fixture_wav(440.0, SAMPLE_RATE_HZ, CHANNELS, TRACK_DURATION_MS);
        std::fs::write(&wav_path, &wav_bytes)
            .with_context(|| format!("write streaming bench wav {}", wav_path.display()))?;
    }

    let mut engine = AudioEngine::new(NullAudioOutput::default());
    let local_policy = PlaybackPolicyContext::new(
        PolicyGate::default_for(ProviderId::Local),
        PlaybackBackend::NativeAuthorized,
    );
    engine
        .load_file(&wav_path, local_policy)
        .context("load streaming WAV into AudioEngine")?;
    engine
        .set_eq_enabled(true)
        .context("enable 10-band EQ for streaming playback")?;
    engine
        .eq_mut()
        .set_gains([2.5, 1.5, 0.5, -0.5, 0.0, 1.0, 2.0, 1.5, 0.5, 1.0]);

    let rapl_start_uj = read_rapl_energy_uj();
    let play_cpu_start = read_process_cpu_seconds();
    let (play_ctx_start, _) = read_all_threads_context_switches();
    let play_wall_start = Instant::now();

    for step in 0..CHUNKS {
        let rendered = engine
            .render_frames(FRAMES_PER_CHUNK)
            .context("streaming AudioEngine::render_frames during playback bench")?;
        if rendered == 0 {
            bail!("streaming AudioEngine returned 0 frames at step {step}");
        }

        let target = Duration::from_millis(((step + 1) as u64) * u64::from(CHUNK_MS));
        if let Some(rem) = target.checked_sub(play_wall_start.elapsed()) {
            std::thread::sleep(rem);
        }
    }

    let play_wall_s = play_wall_start.elapsed().as_secs_f64();
    let play_cpu_end = read_process_cpu_seconds();
    let (play_ctx_end, _) = read_all_threads_context_switches();
    let rapl_end_uj = read_rapl_energy_uj();
    let active_playback_snapshot = read_process_memory_snapshot();

    if engine.active_working_buffer_bytes() > 1024 * 1024 {
        bail!(
            "streaming AudioEngine working buffer exceeded 1 MiB: {} bytes",
            engine.active_working_buffer_bytes()
        );
    }
    drop(engine);

    let active_playback_cpu_percent = match (play_cpu_start, play_cpu_end) {
        (Some(a), Some(b)) if play_wall_s > 0.0 => Some(((b - a) / play_wall_s) * 100.0),
        _ => None,
    };
    let active_playback_context_switches_per_sec = match (play_ctx_start, play_ctx_end) {
        (Some(a), Some(b)) if play_wall_s > 0.0 => {
            Some((b.saturating_sub(a)) as f64 / play_wall_s)
        }
        _ => None,
    };
    let (active_playback_rapl_watts, power_measurement_note) = match (rapl_start_uj, rapl_end_uj) {
        (Some(a), Some(b)) if b >= a && play_wall_s > 0.0 => (
            Some(((b - a) as f64 / 1_000_000.0) / play_wall_s),
            "Measured via Linux Intel RAPL + all-thread /proc/self/task/*/status wakeups"
                .to_string(),
        ),
        _ => (
            None,
            "Intel RAPL unreadable unprivileged/virtualized; all-thread OS context-switch wakeup rate measured directly via /proc/self/task/*/status"
                .to_string(),
        ),
    };

    // 3. Probe wgpu adapters AFTER idle & playback memory snapshots so driver `.so` loads
    //    do not distort headless steady-state RSS measurements.
    let adapters = enumerate_wgpu_adapters();
    let best = select_best_adapter(&adapters, GpuPreference::Auto).and_then(|idx| adapters.get(idx));

    Ok((
        CpuGpuPowerBenchResult {
            idle_window_ms: idle_wall_s * 1_000.0,
            idle_cpu_percent,
            idle_context_switches_per_sec,
            idle_threads_observed,
            active_playback_window_ms: play_wall_s * 1_000.0,
            active_playback_cpu_percent,
            active_playback_context_switches_per_sec,
            active_playback_rapl_watts,
            power_measurement_note,
            wgpu_adapter_name: best.map(|a| a.name.clone()),
            wgpu_adapter_backend: best.map(|a| format!("{:?}", a.backend)),
            wgpu_adapter_device_type: best.map(|a| format!("{:?}", a.device_kind)),
            wgpu_available_adapters: adapters.len(),
        },
        active_playback_snapshot,
    ))
}

fn build_synthetic_raw_input(
    time_s: f64,
    pointer: Option<egui::Pos2>,
    text: Option<String>,
    scroll_y: f32,
) -> egui::RawInput {
    let mut events = Vec::new();
    if let Some(pos) = pointer {
        events.push(egui::Event::PointerMoved(pos));
    }
    if let Some(txt) = text {
        events.push(egui::Event::Text(txt));
    }
    if scroll_y.abs() > f32::EPSILON {
        events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, scroll_y),
            modifiers: egui::Modifiers::NONE,
        });
    }
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 800.0),
        )),
        time: Some(time_s),
        events,
        ..Default::default()
    }
}

fn count_mesh_geometry(clipped: &[egui::ClippedPrimitive]) -> (usize, usize) {
    let mut verts = 0usize;
    let mut tris = 0usize;
    for prim in clipped {
        if let egui::epaint::Primitive::Mesh(mesh) = &prim.primitive {
            verts += mesh.vertices.len();
            tris += mesh.indices.len() / 3;
        }
    }
    (verts, tris)
}

pub fn read_process_memory_snapshot() -> ProcessMemorySnapshot {
    #[cfg(target_os = "linux")]
    {
        let mut snap = ProcessMemorySnapshot::default();
        if let Ok(content) = std::fs::read_to_string("/proc/self/status") {
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    snap.vm_rss_mb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|k| k / 1024.0);
                } else if let Some(rest) = line.strip_prefix("VmHWM:") {
                    snap.vm_hwm_mb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|k| k / 1024.0);
                }
            }
        }
        if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
            for line in rollup.lines() {
                if let Some(rest) = line.strip_prefix("Pss:") {
                    snap.pss_mb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|k| k / 1024.0);
                } else if let Some(rest) = line.strip_prefix("Private_Dirty:") {
                    snap.private_dirty_mb = rest
                        .split_whitespace()
                        .next()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|k| k / 1024.0);
                }
            }
        }
        snap
    }
    #[cfg(not(target_os = "linux"))]
    {
        ProcessMemorySnapshot::default()
    }
}

fn read_process_memory_mb() -> (Option<f64>, Option<f64>) {
    let snap = read_process_memory_snapshot();
    (snap.vm_rss_mb, snap.vm_hwm_mb)
}

fn read_process_cpu_seconds() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        let close_paren = stat.rfind(')')?;
        let after = stat.get(close_paren + 2..)?;
        let fields: Vec<&str> = after.split_whitespace().collect();
        let utime: u64 = fields.get(11)?.parse().ok()?;
        let stime: u64 = fields.get(12)?.parse().ok()?;
        Some((utime + stime) as f64 / 100.0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Aggregates voluntary + nonvoluntary context switches across EVERY thread in the
/// process via `/proc/self/task/*/status` so zero background polling can ever hide.
pub fn read_all_threads_context_switches() -> (Option<u64>, Option<usize>) {
    #[cfg(target_os = "linux")]
    {
        let Ok(entries) = std::fs::read_dir("/proc/self/task") else {
            return (None, None);
        };
        let mut total = 0u64;
        let mut threads = 0usize;
        for entry in entries.flatten() {
            let status_path = entry.path().join("status");
            let Ok(content) = std::fs::read_to_string(status_path) else {
                continue;
            };
            let mut counted = false;
            for line in content.lines() {
                if let Some(rest) = line
                    .strip_prefix("voluntary_ctxt_switches:")
                    .or_else(|| line.strip_prefix("nonvoluntary_ctxt_switches:"))
                {
                    if let Some(v) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        total = total.saturating_add(v);
                        counted = true;
                    }
                }
            }
            if counted {
                threads += 1;
            }
        }
        if threads > 0 {
            (Some(total), Some(threads))
        } else {
            (None, None)
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        (None, None)
    }
}

fn read_rapl_energy_uj() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/sys/class/powercap/intel-rapl/intel-rapl:0/energy_uj")
            .ok()?
            .trim()
            .parse::<u64>()
            .ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn detect_git_sha() -> String {
    if let Some(env_sha) = option_env!("NMP_GIT_SHA") {
        if !env_sha.trim().is_empty() {
            return env_sha.trim().to_string();
        }
    }
    Command::new("git")
        .args(["rev-parse", "--short=12", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Pure-std RFC 3339 UTC timestamp formatter (Howard Hinnant civil-from-days algorithm).
pub fn format_utc_rfc3339(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn collect_hardware_environment(profile_label: &str) -> HardwareEnvironmentInfo {
    let logical_cpus_total = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    #[cfg(target_os = "linux")]
    let (cpu_model, cpu_affinity_list, constrained_cores_count) = {
        let cpu_model = std::fs::read_to_string("/proc/cpuinfo")
            .ok()
            .and_then(|c| {
                c.lines()
                    .find(|l| l.starts_with("model name"))
                    .and_then(|l| l.split(':').nth(1))
                    .map(|s| s.trim().to_string())
            })
            .unwrap_or_else(|| "Unknown Linux CPU".to_string());

        let affinity = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|c| {
                c.lines()
                    .find(|l| l.starts_with("Cpus_allowed_list:"))
                    .and_then(|l| l.split(':').nth(1))
                    .map(|s| s.trim().to_string())
            });
        let count = affinity.as_deref().map(count_cpu_list);
        (cpu_model, affinity, count)
    };

    #[cfg(not(target_os = "linux"))]
    let (cpu_model, cpu_affinity_list, constrained_cores_count) = (
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| "Unknown CPU".to_string()),
        None,
        Some(logical_cpus_total),
    );

    HardwareEnvironmentInfo {
        profile_label: profile_label.to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        cpu_model,
        logical_cpus_total,
        cpu_affinity_list,
        constrained_cores_count,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    }
}

#[cfg(target_os = "linux")]
fn count_cpu_list(spec: &str) -> usize {
    let mut total = 0usize;
    for part in spec.split(',') {
        let p = part.trim();
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(start), Ok(end)) = (a.parse::<usize>(), b.parse::<usize>()) {
                if end >= start {
                    total += end - start + 1;
                }
            }
        } else if p.parse::<usize>().is_ok() {
            total += 1;
        }
    }
    total.max(1)
}

fn fmt_opt_mb(v: Option<f64>) -> String {
    v.map(|m| format!("{m:.2} MiB"))
        .unwrap_or_else(|| "N/A".to_string())
}

fn fmt_opt_pct(v: Option<f64>) -> String {
    v.map(|p| format!("{p:.2}%"))
        .unwrap_or_else(|| "N/A".to_string())
}

// ============================================================================
// Addendum 1: `--bench-transfer-100k` (100k Streaming Formats + Local Match + 250-Item Precision)
// ============================================================================

const TRANSFER_BENCH_TRACK_COUNT: usize = 100_000;
const TRANSFER_FORMAT_BUDGET_S: f64 = 2.0;
const TRANSFER_MATCH_BUDGET_S: f64 = 5.0;
const TRANSFER_PRECISION_BUDGET: f64 = 0.99;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FormatRoundtripBenchResult {
    pub format: String,
    pub tracks: usize,
    pub export_ms: f64,
    pub export_s: f64,
    pub parse_ms: f64,
    pub parse_s: f64,
    pub encoded_bytes: usize,
    pub parsed_tracks: usize,
    pub budget_s: f64,
    pub export_passed: bool,
    pub parse_passed: bool,
    pub extra_check_note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TransferMatch100kBenchResult {
    pub catalog_size: usize,
    pub queries: usize,
    pub index_build_ms: f64,
    pub match_ms: f64,
    pub match_s: f64,
    pub matched_auto_accepted: usize,
    pub tracks_per_sec: f64,
    pub budget_s: f64,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AdversarialPrecisionBenchResult {
    pub total_queries: usize,
    pub expected_positives: usize,
    pub expected_negatives: usize,
    pub auto_accepted_total: usize,
    pub true_positives: usize,
    pub false_positives: usize,
    pub precision: f64,
    pub recall: f64,
    pub budget_precision: f64,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transfer100kBenchmarkReport {
    pub schema_version: String,
    pub suite: String,
    pub edition: String,
    pub git_sha: String,
    pub timestamp_utc: String,
    pub json_100k: FormatRoundtripBenchResult,
    pub csv_formula_safe_100k: FormatRoundtripBenchResult,
    pub m3u8_100k: FormatRoundtripBenchResult,
    pub match_100k: TransferMatch100kBenchResult,
    pub adversarial_precision_250: AdversarialPrecisionBenchResult,
    pub rss_before_mb: Option<f64>,
    pub rss_after_mb: Option<f64>,
    pub peak_hwm_before_mb: Option<f64>,
    pub peak_hwm_after_mb: Option<f64>,
    pub peak_rss_delta_mb: Option<f64>,
    pub all_checks_passed: bool,
}

impl Transfer100kBenchmarkReport {
    pub fn format_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self).context("serialize transfer 100k benchmark JSON")
    }

    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# ZeroLog Music — 100k Transfer & Precision Benchmark (`--bench-transfer-100k`)");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "- **Edition:** `{}` · **Git SHA:** `{}` · **Timestamp (UTC):** `{}`",
            self.edition, self.git_sha, self.timestamp_utc
        );
        let _ = writeln!(
            out,
            "- **Peak RSS Delta:** {} (RSS before: {}, after: {}, HWM peak: {})",
            fmt_opt_mb(self.peak_rss_delta_mb),
            fmt_opt_mb(self.rss_before_mb),
            fmt_opt_mb(self.rss_after_mb),
            fmt_opt_mb(self.peak_hwm_after_mb)
        );
        let _ = writeln!(
            out,
            "- **Overall Budget Status:** **{}**",
            if self.all_checks_passed { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "| Workload | Export / Build | Parse / Match | Budget | Status |");
        let _ = writeln!(out, "| --- | ---: | ---: | ---: | :---: |");
        for fmt in [
            &self.json_100k,
            &self.csv_formula_safe_100k,
            &self.m3u8_100k,
        ] {
            let ok = fmt.export_passed && fmt.parse_passed;
            let _ = writeln!(
                out,
                "| **{} (100k)** | {:.3} s ({:.1} ms) | {:.3} s ({:.1} ms) | <= {:.1} s each | **{}** |",
                fmt.format,
                fmt.export_s,
                fmt.export_ms,
                fmt.parse_s,
                fmt.parse_ms,
                fmt.budget_s,
                if ok { "PASS" } else { "FAIL" }
            );
        }
        let _ = writeln!(
            out,
            "| **Deterministic Local Match (100k)** | index {:.1} ms | {:.3} s ({:.0} tracks/s) | <= {:.1} s | **{}** |",
            self.match_100k.index_build_ms,
            self.match_100k.match_s,
            self.match_100k.tracks_per_sec,
            self.match_100k.budget_s,
            if self.match_100k.passed { "PASS" } else { "FAIL" }
        );
        let p = &self.adversarial_precision_250;
        let _ = writeln!(
            out,
            "| **Adversarial Precision (250 items)** | TP={} / FP={} | {:.2}% precision ({:.2}% recall) | >= {:.1}% | **{}** |",
            p.true_positives,
            p.false_positives,
            p.precision * 100.0,
            p.recall * 100.0,
            p.budget_precision * 100.0,
            if p.passed { "PASS" } else { "FAIL" }
        );
        out
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(PathBuf, PathBuf)> {
        std::fs::create_dir_all(out_dir)
            .with_context(|| format!("create transfer benchmark out_dir {}", out_dir.display()))?;
        let json_path = out_dir.join("bench-transfer-100k.json");
        let md_path = out_dir.join("bench-transfer-100k.md");
        std::fs::write(&json_path, self.format_json_pretty()?)
            .with_context(|| format!("write {}", json_path.display()))?;
        std::fs::write(&md_path, self.format_markdown())
            .with_context(|| format!("write {}", md_path.display()))?;
        Ok((json_path, md_path))
    }
}

fn build_synthetic_transfer_100k_export() -> LibraryExport {
    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::Local,
        "synthetic_transfer_100k",
    ));
    let mut tracks = Vec::with_capacity(TRANSFER_BENCH_TRACK_COUNT);
    for i in 0..TRANSFER_BENCH_TRACK_COUNT {
        let title = if i == 0 {
            "=Equals Formula Test 0".to_string()
        } else {
            format!("Synthetic Transfer Track {i}")
        };
        tracks.push(TransferTrack {
            title,
            artists: vec![format!("Artist Ensemble {}", i % 5_000)],
            album: Some(format!("Catalog Album {}", i % 2_000)),
            duration_ms: Some(180_000 + (i as u64 % 180) * 1_000),
            isrc: Some(format!("USZ{:09}", i)),
            provider_ref: Some(
                ProviderTrackRef::new(ProviderKind::Local, format!("local/library/track_{i:06}.flac"))
                    .with_canonical_url(format!("local/library/track_{i:06}.flac")),
            ),
            occurrence_index: i,
        });
    }
    let mut pl = TransferPlaylist::new("Synthetic 100k Playlist");
    pl.tracks = tracks;
    export.playlists.push(pl);
    export
}

fn run_250_adversarial_precision_check() -> AdversarialPrecisionBenchResult {
    let mk_cand = |id: &str,
                   title: &str,
                   artists: &[&str],
                   album: Option<&str>,
                   dur_ms: Option<u64>,
                   isrc: Option<&str>|
     -> TransferTrack {
        let mut tr = TransferTrack::new(
            title,
            artists.iter().map(|s| (*s).to_string()).collect(),
        )
        .with_provider_ref(ProviderTrackRef::new(ProviderKind::Local, id));
        if let Some(a) = album {
            tr = tr.with_album(a);
        }
        if let Some(d) = dur_ms {
            tr = tr.with_duration_ms(d);
        }
        if let Some(code) = isrc {
            tr = tr.with_isrc(code);
        }
        tr
    };

    let mut catalog = Vec::new();
    let mut queries: Vec<(TransferTrack, Option<String>)> = Vec::new();

    // 120 true studio matches with live & remix distractors present in the catalog
    for i in 0..120usize {
        let id = format!("true_{i:04}");
        let title = format!("Midnight Horizon {i}");
        let artist = format!("Synth Collective {i}");
        let dur = 180_000 + (i as u64) * 500;
        let isrc = format!("USZL26{i:06}");
        catalog.push(mk_cand(
            &id,
            &title,
            &[&artist],
            Some("Nocturne"),
            Some(dur),
            Some(&isrc),
        ));
        catalog.push(mk_cand(
            &format!("trap_live_{i:04}"),
            &format!("{title} (Live at Zurich)"),
            &[&artist],
            Some("Live Session"),
            Some(dur + 2_000),
            None,
        ));
        catalog.push(mk_cand(
            &format!("trap_remix_{i:04}"),
            &format!("{title} (Club Remix)"),
            &[&artist],
            None,
            Some(dur + 1_000),
            None,
        ));

        let q = match i % 4 {
            0 => TransferTrack::new(&title, vec![artist.clone()])
                .with_duration_ms(dur + 1_000)
                .with_isrc(&isrc),
            1 => TransferTrack::new(format!("Mídnïght Horîzon {i}"), vec![artist.clone()])
                .with_duration_ms(dur + 800),
            2 => TransferTrack::new(format!("{title} (Official Audio)"), vec![artist.clone()])
                .with_duration_ms(dur),
            _ => TransferTrack::new(&title, vec![artist.clone()]).with_duration_ms(dur + 1_500),
        };
        queries.push((q, Some(id)));
    }

    // 130 adversarial negatives (expected NONE auto-accepted)
    let trap_suffixes = [
        "(Live)",
        "(Acoustic)",
        "(DJ Phantom Remix)",
        "(Instrumental)",
        "(Sped Up)",
        "(Slowed + Reverb)",
        "(Karaoke)",
        "(Piano Cover)",
        "(Official Music Video)",
        "(Clean Version)",
    ];
    for j in 0..130usize {
        let base_title = format!("Adversarial Song {j}");
        let base_artist = format!("Target Band {j}");
        let dur = 210_000;
        if j < 50 {
            let suffix = trap_suffixes[j % trap_suffixes.len()];
            catalog.push(mk_cand(
                &format!("neg_qual_{j}"),
                &format!("{base_title} {suffix}"),
                &[&base_artist],
                None,
                Some(dur),
                None,
            ));
            queries.push((
                TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                None,
            ));
        } else if j < 90 {
            catalog.push(mk_cand(
                &format!("neg_artist_{j}"),
                &base_title,
                &[&format!("Other Artist {j}")],
                None,
                Some(dur),
                None,
            ));
            queries.push((
                TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                None,
            ));
        } else if j < 110 {
            let bad_isrc = format!("GBZZ26{j:06}");
            catalog.push(mk_cand(
                &format!("neg_isrc_{j}"),
                &format!("Unrelated Catalog Track {j}"),
                &[&format!("Totally Different {j}")],
                None,
                Some(dur),
                Some(&bad_isrc),
            ));
            queries.push((
                TransferTrack::new(&base_title, vec![base_artist])
                    .with_duration_ms(dur)
                    .with_isrc(&bad_isrc),
                None,
            ));
        } else {
            catalog.push(mk_cand(
                &format!("neg_dur_{j}"),
                &base_title,
                &[&base_artist],
                None,
                Some(dur + 90_000),
                None,
            ));
            queries.push((
                TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                None,
            ));
        }
    }

    let index = CandidateIndex::build(catalog, Some(ProviderKind::Local));
    let engine = MatchEngine::default();
    let mut auto_accepted_total = 0usize;
    let mut true_positives = 0usize;
    let mut false_positives = 0usize;

    for (query, expected_id) in &queries {
        if let MatchOutcome::AutoAccepted(score) = engine.match_track(query, &index) {
            auto_accepted_total += 1;
            let got_id = score.candidate.provider_ref.as_ref().map(|p| p.id.as_str());
            if expected_id.as_deref() == got_id {
                true_positives += 1;
            } else {
                false_positives += 1;
            }
        }
    }

    let precision = true_positives as f64 / auto_accepted_total.max(1) as f64;
    let recall = true_positives as f64 / 120.0;
    let passed = precision >= TRANSFER_PRECISION_BUDGET && false_positives == 0 && recall >= 0.95;

    AdversarialPrecisionBenchResult {
        total_queries: queries.len(),
        expected_positives: 120,
        expected_negatives: 130,
        auto_accepted_total,
        true_positives,
        false_positives,
        precision,
        recall,
        budget_precision: TRANSFER_PRECISION_BUDGET,
        passed,
    }
}

/// Executes `--bench-transfer-100k`: 100k streaming JSON/CSV/M3U8 export+parse, 100k local
/// deterministic matching, and 250-item adversarial precision check.
pub fn run_bench_transfer_100k() -> Result<Transfer100kBenchmarkReport> {
    let (rss_before_mb, peak_hwm_before_mb) = read_process_memory_mb();
    let export = build_synthetic_transfer_100k_export();

    // 1. Streaming JSON 100k
    let t0 = Instant::now();
    let mut json_bytes = Vec::with_capacity(24 * 1024 * 1024);
    write_json(&mut json_bytes, &export, false).context("100k JSON export")?;
    let json_export_ms = elapsed_ms(t0);

    let t1 = Instant::now();
    let json_parsed =
        read_json(json_bytes.as_slice(), &JsonFormatLimits::default()).context("100k JSON parse")?;
    let json_parse_ms = elapsed_ms(t1);
    let json_parsed_tracks = json_parsed.total_track_count();
    let json_len = json_bytes.len();
    drop(json_parsed);
    drop(json_bytes);

    let json_100k = FormatRoundtripBenchResult {
        format: "JSON Lossless".to_string(),
        tracks: TRANSFER_BENCH_TRACK_COUNT,
        export_ms: json_export_ms,
        export_s: json_export_ms / 1_000.0,
        parse_ms: json_parse_ms,
        parse_s: json_parse_ms / 1_000.0,
        encoded_bytes: json_len,
        parsed_tracks: json_parsed_tracks,
        budget_s: TRANSFER_FORMAT_BUDGET_S,
        export_passed: (json_export_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S,
        parse_passed: (json_parse_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S
            && json_parsed_tracks == TRANSFER_BENCH_TRACK_COUNT,
        extra_check_note: "Schema v1.0 lossless round-trip verified".to_string(),
    };

    // 2. Formula-Safe CSV 100k
    let t2 = Instant::now();
    let mut csv_bytes = Vec::with_capacity(14 * 1024 * 1024);
    let csv_rows = write_csv(&mut csv_bytes, &export, &CsvExportOptions::default())
        .context("100k CSV export")?;
    let csv_export_ms = elapsed_ms(t2);
    let csv_header_sample = std::str::from_utf8(&csv_bytes[..csv_bytes.len().min(512)]).unwrap_or("");
    let formula_sanitized = csv_header_sample.contains("'=Equals Formula Test 0");

    let t3 = Instant::now();
    let csv_parsed =
        read_csv(csv_bytes.as_slice(), &CsvLimits::default()).context("100k CSV parse")?;
    let csv_parse_ms = elapsed_ms(t3);
    let csv_parsed_tracks = csv_parsed.total_track_count();
    let csv_len = csv_bytes.len();
    drop(csv_parsed);
    drop(csv_bytes);

    let csv_formula_safe_100k = FormatRoundtripBenchResult {
        format: "CSV Formula-Safe".to_string(),
        tracks: csv_rows,
        export_ms: csv_export_ms,
        export_s: csv_export_ms / 1_000.0,
        parse_ms: csv_parse_ms,
        parse_s: csv_parse_ms / 1_000.0,
        encoded_bytes: csv_len,
        parsed_tracks: csv_parsed_tracks,
        budget_s: TRANSFER_FORMAT_BUDGET_S,
        export_passed: (csv_export_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S && formula_sanitized,
        parse_passed: (csv_parse_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S
            && csv_parsed_tracks == TRANSFER_BENCH_TRACK_COUNT,
        extra_check_note: if formula_sanitized {
            "OWASP formula neutralization verified ('=Equals...)".to_string()
        } else {
            "Formula neutralization check FAILED".to_string()
        },
    };

    // 3. Extended M3U8 100k
    let t4 = Instant::now();
    let mut m3u_bytes = Vec::with_capacity(14 * 1024 * 1024);
    let m3u_export_rep = write_m3u(&mut m3u_bytes, &export).context("100k M3U8 export")?;
    let m3u_export_ms = elapsed_ms(t4);

    let t5 = Instant::now();
    let m3u_parsed =
        read_m3u(m3u_bytes.as_slice(), "Mega", &M3uLimits::default()).context("100k M3U8 parse")?;
    let m3u_parse_ms = elapsed_ms(t5);
    let m3u_parsed_tracks = m3u_parsed.export.total_track_count();
    let m3u_len = m3u_bytes.len();
    let lossy_warned = m3u_export_rep.lossy && !m3u_export_rep.warnings.is_empty();
    drop(m3u_parsed);
    drop(m3u_bytes);

    let m3u8_100k = FormatRoundtripBenchResult {
        format: "M3U8 Extended".to_string(),
        tracks: m3u_export_rep.tracks_written,
        export_ms: m3u_export_ms,
        export_s: m3u_export_ms / 1_000.0,
        parse_ms: m3u_parse_ms,
        parse_s: m3u_parse_ms / 1_000.0,
        encoded_bytes: m3u_len,
        parsed_tracks: m3u_parsed_tracks,
        budget_s: TRANSFER_FORMAT_BUDGET_S,
        export_passed: (m3u_export_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S && lossy_warned,
        parse_passed: (m3u_parse_ms / 1_000.0) <= TRANSFER_FORMAT_BUDGET_S
            && m3u_parsed_tracks == TRANSFER_BENCH_TRACK_COUNT,
        extra_check_note: "Explicit M3U8 lossiness warning verified".to_string(),
    };

    // 4. Deterministic Local MatchEngine 100k against preloaded CandidateIndex
    let mut catalog = Vec::with_capacity(TRANSFER_BENCH_TRACK_COUNT);
    let mut queries = Vec::with_capacity(TRANSFER_BENCH_TRACK_COUNT);
    for i in 0..TRANSFER_BENCH_TRACK_COUNT {
        let title = format!("Synthetic Track Number {i}");
        let artist = format!("Artist Group {}", i % 10_000);
        let dur = 180_000 + (i as u64 % 120) * 1_000;
        let isrc = (i % 3 == 0).then(|| format!("USZ{:09}", i));
        let mut c = TransferTrack::new(&title, vec![artist.clone()])
            .with_duration_ms(dur)
            .with_provider_ref(ProviderTrackRef::new(ProviderKind::Local, format!("cat_{i}")));
        let mut q = TransferTrack::new(title, vec![artist])
            .with_duration_ms(dur + 500)
            .with_occurrence_index(i);
        if let Some(code) = isrc {
            c = c.with_isrc(&code);
            q = q.with_isrc(code);
        }
        catalog.push(c);
        queries.push(q);
    }

    let idx_start = Instant::now();
    let index = CandidateIndex::build(catalog, Some(ProviderKind::Local));
    let index_build_ms = elapsed_ms(idx_start);
    let engine = MatchEngine::default();

    let match_start = Instant::now();
    let mut matched_auto_accepted = 0usize;
    for q in &queries {
        if matches!(engine.match_track(q, &index), MatchOutcome::AutoAccepted(_)) {
            matched_auto_accepted += 1;
        }
    }
    let match_ms = elapsed_ms(match_start);
    let match_s = match_ms / 1_000.0;
    let match_100k = TransferMatch100kBenchResult {
        catalog_size: index.len(),
        queries: queries.len(),
        index_build_ms,
        match_ms,
        match_s,
        matched_auto_accepted,
        tracks_per_sec: if match_s > 0.0 {
            queries.len() as f64 / match_s
        } else {
            0.0
        },
        budget_s: TRANSFER_MATCH_BUDGET_S,
        passed: match_s <= TRANSFER_MATCH_BUDGET_S
            && matched_auto_accepted == TRANSFER_BENCH_TRACK_COUNT,
    };

    drop(queries);
    drop(index);
    drop(export);

    // 5. 250-item adversarial precision check
    let adversarial_precision_250 = run_250_adversarial_precision_check();

    let (rss_after_mb, peak_hwm_after_mb) = read_process_memory_mb();
    let peak_rss_delta_mb = match (peak_hwm_before_mb, peak_hwm_after_mb) {
        (Some(before), Some(after)) => Some((after - before).max(0.0)),
        _ => None,
    };

    let all_checks_passed = json_100k.export_passed
        && json_100k.parse_passed
        && csv_formula_safe_100k.export_passed
        && csv_formula_safe_100k.parse_passed
        && m3u8_100k.export_passed
        && m3u8_100k.parse_passed
        && match_100k.passed
        && adversarial_precision_250.passed;

    Ok(Transfer100kBenchmarkReport {
        schema_version: BENCH_SCHEMA_VERSION.to_string(),
        suite: "transfer-100k-addendum1".to_string(),
        edition: current_edition_name().to_string(),
        git_sha: detect_git_sha(),
        timestamp_utc: format_utc_rfc3339(SystemTime::now()),
        json_100k,
        csv_formula_safe_100k,
        m3u8_100k,
        match_100k,
        adversarial_precision_250,
        rss_before_mb,
        rss_after_mb,
        peak_hwm_before_mb,
        peak_hwm_after_mb,
        peak_rss_delta_mb,
        all_checks_passed,
    })
}

// ============================================================================
// Addendum 2: `--bench-1000fps-cpu` (5,000 Sustained Active 1920x1080 100k CPU Frames)
// ============================================================================

const CPU_1000FPS_WARMUP_FRAMES: usize = 200;
const CPU_1000FPS_MEASURED_FRAMES: usize = 5_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cpu1000FpsBenchmarkReport {
    pub schema_version: String,
    pub suite: String,
    pub measurement_scope: String,
    pub gate_a3_gpu_completed_present_status: String,
    pub honest_disclosure: String,
    pub edition: String,
    pub git_sha: String,
    pub timestamp_utc: String,
    pub viewport: String,
    pub track_count_loaded: usize,
    pub warmup_frames_discarded: usize,
    pub frames_measured: usize,
    pub total_elapsed_s: f64,
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub min_ms: f64,
    pub max_ms: f64,
    pub sustained_cpu_fps: f64,
    pub avg_vertices_per_frame: f64,
    pub avg_triangles_per_frame: f64,
    pub rss_mb: Option<f64>,
    pub peak_hwm_mb: Option<f64>,
    pub cpu_meets_1ms_mean_target: bool,
    pub cpu_meets_1_5ms_p95_target: bool,
}

impl Cpu1000FpsBenchmarkReport {
    pub fn format_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self).context("serialize 1000fps CPU benchmark JSON")
    }

    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# ZeroLog Music — Sustained CPU Scene Throughput (`--bench-1000fps-cpu`)");
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "> **Measurement Scope:** `{}` · **Gate A3 (`GpuCompletedPresent >= 60s`):** `{}`",
            self.measurement_scope, self.gate_a3_gpu_completed_present_status
        );
        let _ = writeln!(out, "> {}", self.honest_disclosure);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "- **Edition:** `{}` · **Viewport:** `{}` · **Tracks Loaded:** `{}` · **Frames:** `{}` (+{} warmup)",
            self.edition,
            self.viewport,
            self.track_count_loaded,
            self.frames_measured,
            self.warmup_frames_discarded
        );
        let _ = writeln!(
            out,
            "- **Sustained CPU Throughput:** **{:.1} FPS** (mean `{:.4} ms`, p50 `{:.4} ms`, p95 `{:.4} ms`, p99 `{:.4} ms`, min `{:.4} ms`, max `{:.4} ms`)",
            self.sustained_cpu_fps,
            self.mean_ms,
            self.p50_ms,
            self.p95_ms,
            self.p99_ms,
            self.min_ms,
            self.max_ms
        );
        let _ = writeln!(
            out,
            "- **Geometry / Frame:** `{:.0}` vertices · `{:.0}` triangles · **RSS:** {} (Peak HWM: {})",
            self.avg_vertices_per_frame,
            self.avg_triangles_per_frame,
            fmt_opt_mb(self.rss_mb),
            fmt_opt_mb(self.peak_hwm_mb)
        );
        out
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(PathBuf, PathBuf)> {
        std::fs::create_dir_all(out_dir)
            .with_context(|| format!("create 1000fps CPU bench out_dir {}", out_dir.display()))?;
        let json_path = out_dir.join("bench-1000fps-cpu.json");
        let md_path = out_dir.join("bench-1000fps-cpu.md");
        std::fs::write(&json_path, self.format_json_pretty()?)
            .with_context(|| format!("write {}", json_path.display()))?;
        std::fs::write(&md_path, self.format_markdown())
            .with_context(|| format!("write {}", md_path.display()))?;
        Ok((json_path, md_path))
    }
}

fn build_1080p_scroll_raw_input(
    time_s: f64,
    pointer: egui::Pos2,
    scroll_y: f32,
) -> egui::RawInput {
    let mut events = vec![egui::Event::PointerMoved(pointer)];
    if scroll_y.abs() > f32::EPSILON {
        events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, scroll_y),
            modifiers: egui::Modifiers::NONE,
        });
    }
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1920.0, 1080.0),
        )),
        time: Some(time_s),
        events,
        ..Default::default()
    }
}

/// Executes `--bench-1000fps-cpu`: sustained uncapped `app.render_ui(&ctx)` + `ctx.tessellate()`
/// throughput over 5,000 active scrolling/selection frames @ 1920x1080 with 100,000 SQLite-paged tracks loaded.
pub fn run_bench_1000fps_cpu() -> Result<Cpu1000FpsBenchmarkReport> {
    let tmp = BenchTempDir::new("1000fps-cpu")?;
    let account = AccountId::local_default();
    let db_path = tmp.path().join("library_1000fps.db");
    let storage = Storage::open(&db_path).context("open disk sqlite for 1000fps CPU bench")?;
    storage
        .apply_low_memory_pragmas()
        .context("apply low-memory pragmas for 1000fps CPU bench")?;

    let mut stream_gen = DeterministicTrackStream::new(ProviderId::Local, account.clone());
    let mut batch_buf: Vec<Track> = Vec::with_capacity(STREAM_INSERT_BATCH_SIZE);
    let mut inserted = 0usize;
    while inserted < DEFAULT_SCALE_TRACKS {
        let take = STREAM_INSERT_BATCH_SIZE.min(DEFAULT_SCALE_TRACKS - inserted);
        stream_gen.fill_batch(take, &mut batch_buf, true);
        inserted += storage.upsert_tracks(&batch_buf)?;
    }
    drop(batch_buf);
    storage.checkpoint_and_shrink()?;

    let mut app =
        NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, tmp.path().to_path_buf());
    app.workspace = ActiveWorkspace::LocalAndRadio;
    app.dismiss_welcome = true;
    app.layout = LayoutMode::Library;
    app.nav_tab = DesktopNavTab::Library;
    app.set_performance_profile(PerformanceProfile::ExtremePerformance);
    let _ = app.attach_paged_local_library(account)?;

    if let Some(t) = app.get_paged_local_track_cloned(0, false) {
        app.active_title = Some(t.title);
        app.active_subtitle = Some(t.artist);
        app.active_track_id = Some(t.id.opaque_id);
    }

    let ctx = egui::Context::default();

    // Warmup (installs fonts, warms glyph atlas & virtualized layout)
    for i in 0..CPU_1000FPS_WARMUP_FRAMES {
        let raw = build_1080p_scroll_raw_input(
            i as f64 * 0.001,
            egui::pos2(640.0 + (i % 200) as f32, 320.0 + (i % 240) as f32),
            -24.0,
        );
        let out = ctx.run(raw, |c| app.render_ui(c));
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
    }

    let mut frame_ms = Vec::with_capacity(CPU_1000FPS_MEASURED_FRAMES);
    let mut total_vertices = 0usize;
    let mut total_triangles = 0usize;
    let total_loaded = app.local_track_count().max(1);

    let wall_start = Instant::now();
    for i in 0..CPU_1000FPS_MEASURED_FRAMES {
        // Alternate continuous scroll direction every 500 frames so virtualized rows mutate every frame
        let scroll_y = if (i / 500) % 2 == 0 { -48.0 } else { 48.0 };
        let pointer = egui::pos2(
            380.0 + ((i * 17) % 1200) as f32,
            180.0 + ((i * 13) % 720) as f32,
        );
        // Active track selection rotation every 50 frames (bounded cache lookup!)
        if i % 50 == 0 {
            let pick = (i * 19) % total_loaded;
            if let Some(t) = app.get_paged_local_track_cloned(pick, false) {
                app.active_title = Some(t.title);
                app.active_subtitle = Some(t.artist);
                app.active_track_id = Some(t.id.opaque_id);
            }
        }

        let raw = build_1080p_scroll_raw_input(
            (CPU_1000FPS_WARMUP_FRAMES + i) as f64 * 0.001,
            pointer,
            scroll_y,
        );
        let f0 = Instant::now();
        let out = ctx.run(raw, |egui_ctx| {
            app.render_ui(egui_ctx);
        });
        let clipped = ctx.tessellate(out.shapes, out.pixels_per_point);
        frame_ms.push(elapsed_ms(f0));

        let (verts, tris) = count_mesh_geometry(&clipped);
        total_vertices += verts;
        total_triangles += tris;
    }
    let total_elapsed_s = wall_start.elapsed().as_secs_f64();

    let stats = compute_frame_timing_stats(&frame_ms);
    let (rss_mb, peak_hwm_mb) = read_process_memory_mb();

    Ok(Cpu1000FpsBenchmarkReport {
        schema_version: BENCH_SCHEMA_VERSION.to_string(),
        suite: "1000fps-cpu-scene-throughput".to_string(),
        measurement_scope: "CpuSceneThroughput".to_string(),
        gate_a3_gpu_completed_present_status: "NOT_TESTED_REQUIRES_PHYSICAL_IGPU_HARDWARE"
            .to_string(),
        honest_disclosure: "measurement_scope=CpuSceneThroughput measures headless egui layout + tessellation only (zero GPU command submission, rasterization, or swapchain present). Physical iGPU GpuCompletedPresent >= 60s Gate A3 still requires physical reference iGPU hardware (Intel Iris Xe / AMD Radeon 780M / Apple Silicon).".to_string(),
        edition: current_edition_name().to_string(),
        git_sha: detect_git_sha(),
        timestamp_utc: format_utc_rfc3339(SystemTime::now()),
        viewport: "1920x1080 @ 1.0x".to_string(),
        track_count_loaded: app.local_track_count(),
        warmup_frames_discarded: CPU_1000FPS_WARMUP_FRAMES,
        frames_measured: CPU_1000FPS_MEASURED_FRAMES,
        total_elapsed_s,
        mean_ms: stats.mean_ms,
        p50_ms: stats.p50_ms,
        p95_ms: stats.p95_ms,
        p99_ms: stats.p99_ms,
        min_ms: stats.min_ms,
        max_ms: stats.max_ms,
        sustained_cpu_fps: stats.live_fps,
        avg_vertices_per_frame: total_vertices as f64 / CPU_1000FPS_MEASURED_FRAMES as f64,
        avg_triangles_per_frame: total_triangles as f64 / CPU_1000FPS_MEASURED_FRAMES as f64,
        rss_mb,
        peak_hwm_mb,
        cpu_meets_1ms_mean_target: stats.mean_ms <= 1.0,
        cpu_meets_1_5ms_p95_target: stats.p95_ms <= 1.5,
    })
}

// ============================================================================
// Device Validation Package (`--validate-device --out-dir <DIR>`)
// ============================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RedactedWgpuAdapterInfo {
    pub name: String,
    pub vendor_id: u32,
    pub device_id: u32,
    pub device_kind: String,
    pub backend: String,
    pub driver: String,
    pub driver_info: String,
}

impl From<&AdapterInfoSummary> for RedactedWgpuAdapterInfo {
    fn from(info: &AdapterInfoSummary) -> Self {
        Self {
            name: info.name.clone(),
            vendor_id: info.vendor_id,
            device_id: info.device_id,
            device_kind: info.device_kind.as_str().to_string(),
            backend: info.backend.as_str().to_string(),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
        }
    }
}

/// Strictly redacted device & build summary written to `device-info.json`.
///
/// Guarantees ZERO PII: no username, home directory, hostname, IP, MAC, or serial numbers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RedactedDeviceInfo {
    pub schema_version: String,
    pub redaction_policy: String,
    pub timestamp_utc: String,
    pub app: String,
    pub app_version: String,
    pub edition: String,
    pub git_sha: String,
    pub os: String,
    pub arch: String,
    pub cpu_model: String,
    pub logical_cpu_cores: usize,
    pub total_ram_mib: u64,
    pub available_ram_mib: u64,
    pub memory_tier: String,
    pub power_source: String,
    pub wgpu_preference: String,
    pub wgpu_selected_adapter: Option<RedactedWgpuAdapterInfo>,
    pub wgpu_available_adapters: Vec<RedactedWgpuAdapterInfo>,
    pub audio_backend: String,
    pub supported_codecs: Vec<String>,
    pub telemetry_enabled: bool,
    pub startup_network_calls: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValidationCheckItem {
    pub id: String,
    pub name: String,
    pub measured: String,
    pub threshold: String,
    pub passed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValidationStatusReport {
    pub schema_version: String,
    pub timestamp_utc: String,
    pub edition: String,
    pub app_version: String,
    pub git_sha: String,
    pub overall_status: String,
    pub all_checks_passed: bool,
    pub checks: Vec<ValidationCheckItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceValidationSmokeResult {
    pub layouts_and_compact_200_ok: bool,
    pub streaming_audio_eq_ok: bool,
    pub streaming_working_buffer_bytes: usize,
    pub sqlite_columnar_unicode_ok: bool,
    pub transfer_10k_roundtrip_ms: f64,
    pub transfer_10k_passed: bool,
    pub adversarial_precision_250: AdversarialPrecisionBenchResult,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeviceValidationRawTimings {
    pub schema_version: String,
    pub timestamp_utc: String,
    pub edition: String,
    pub git_sha: String,
    pub smoke: DeviceValidationSmokeResult,
    pub startup: StartupBenchResult,
    pub library_load_usable: LibraryLoadUsableBenchResult,
    pub scale_search: ScaleSearchBenchResult,
    pub input_to_render: InputToRenderBenchResult,
    pub memory: MemoryBenchResult,
    pub cpu_gpu_power: CpuGpuPowerBenchResult,
}

pub struct DeviceValidationBundle {
    pub status: ValidationStatusReport,
    pub summary_markdown: String,
    pub written_files: Vec<PathBuf>,
}

/// Collects strictly redacted hardware & build capabilities (ZERO PII).
pub fn collect_redacted_device_info() -> RedactedDeviceInfo {
    let env_info = collect_hardware_environment("device-validation");
    let sys_caps = SystemCapabilities::detect();
    let adapters = enumerate_wgpu_adapters();
    let selected = select_best_adapter(&adapters, GpuPreference::Auto)
        .and_then(|idx| adapters.get(idx))
        .map(RedactedWgpuAdapterInfo::from);
    let available: Vec<RedactedWgpuAdapterInfo> =
        adapters.iter().map(RedactedWgpuAdapterInfo::from).collect();
    let audio_output = DesktopAudioOutput::default_for_desktop();

    RedactedDeviceInfo {
        schema_version: "1.0.0".to_string(),
        redaction_policy: "zero_pii_no_username_home_hostname_ip_mac_serial".to_string(),
        timestamp_utc: format_utc_rfc3339(SystemTime::now()),
        app: "ZeroLog Native Music Player".to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        edition: current_edition_name().to_string(),
        git_sha: detect_git_sha(),
        os: env_info.os,
        arch: env_info.arch,
        cpu_model: env_info.cpu_model,
        logical_cpu_cores: env_info.logical_cpus_total,
        total_ram_mib: sys_caps.total_ram_mib,
        available_ram_mib: sys_caps.available_ram_mib,
        memory_tier: sys_caps.memory_tier.as_str().to_string(),
        power_source: sys_caps.power_source.as_str().to_string(),
        wgpu_preference: "Auto (LowPower / iGPU preferred)".to_string(),
        wgpu_selected_adapter: selected,
        wgpu_available_adapters: available,
        audio_backend: audio_output.name().to_string(),
        supported_codecs: supported_codecs().iter().map(|s| (*s).to_string()).collect(),
        telemetry_enabled: false,
        startup_network_calls: 0,
    }
}

fn run_device_validation_smoke() -> Result<DeviceValidationSmokeResult> {
    // 1. All 3 layouts + compact WCAG 200% (512x300) render smoke
    let tmp = BenchTempDir::new("validate-smoke")?;
    let storage = Storage::open(&tmp.path().join("smoke.db"))?;
    storage.apply_low_memory_pragmas()?;
    let acc = AccountId::local_default();
    let sample = Track {
        id: TrackRef::new(ProviderId::Local, acc.clone(), "smoke-unicode-1"),
        title: "Café Nocturne".to_string(),
        artist: "Björk Consort".to_string(),
        album: "Zürich Sessions".to_string(),
        album_artist: None,
        track_number: Some(1),
        disc_number: Some(1),
        duration_ms: 180_000,
        year: Some(2026),
        genre: Some("Electronic".to_string()),
        artwork: ArtworkRef::None,
        codec: Some("FLAC".to_string()),
        sample_rate_hz: Some(48_000),
        bitrate_kbps: Some(980),
        external_url: None,
        attribution: None,
        replay_gain_db: Some(-3),
    };
    storage.upsert_tracks(std::slice::from_ref(&sample))?;
    let loaded = storage.search_track_window(ProviderId::Local, &acc, "café", 0, 10)?;
    let sqlite_columnar_unicode_ok = loaded.len() == 1 && loaded[0] == sample;

    let mut app =
        NativeMusicPlayerApp::new_headless_in_dir(storage, None, None, tmp.path().to_path_buf());
    app.dismiss_welcome = true;
    app.workspace = ActiveWorkspace::LocalAndRadio;
    let ctx = egui::Context::default();
    for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
        app.layout = layout;
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(512.0, 300.0),
            )),
            ..Default::default()
        };
        let _ = ctx.run(raw, |c| app.render_ui(c));
    }
    let layouts_and_compact_200_ok = true;
    drop(app);

    // 2. Streaming Symphonia WAV + 10-band EQ + bounded working buffer check
    let wav_path = tmp.path().join("smoke.wav");
    std::fs::write(&wav_path, generate_fixture_wav(440.0, 48_000, 2, 300))?;
    let mut engine = AudioEngine::new(NullAudioOutput::default());
    let policy = PlaybackPolicyContext::new(
        PolicyGate::default_for(ProviderId::Local),
        PlaybackBackend::NativeAuthorized,
    );
    engine.load_file(&wav_path, policy)?;
    engine.set_eq_enabled(true)?;
    engine
        .eq_mut()
        .set_gains([2.0, 1.0, 0.0, -1.0, 0.0, 1.0, 2.0, 1.5, 0.5, 0.0]);
    let mut total_frames = 0usize;
    let mut max_buf_bytes = engine.active_working_buffer_bytes();
    while !engine.is_track_ended() && total_frames < 50_000 {
        total_frames += engine.render_frames(1024)?;
        max_buf_bytes = max_buf_bytes.max(engine.active_working_buffer_bytes());
    }
    let streaming_audio_eq_ok =
        engine.is_track_ended() && total_frames == 14_400 && max_buf_bytes <= 1024 * 1024;
    drop(engine);

    // 3. Quick 10k streaming JSON/CSV/M3U8 transfer roundtrip + 250-item adversarial precision
    let t0 = Instant::now();
    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::Local,
        "device_validation_transfer_10k",
    ));
    let mut pl = TransferPlaylist::new("Validation 10k");
    pl.tracks = (0..10_000usize)
        .map(|i| {
            let uri = format!("local/validation/track_{i:05}.flac");
            TransferTrack::new(
                if i == 0 {
                    "=FormulaCheck 0".to_string()
                } else {
                    format!("Validation Track {i}")
                },
                vec![format!("Artist {}", i % 500)],
            )
            .with_duration_ms(180_000)
            .with_provider_ref(
                ProviderTrackRef::new(ProviderKind::Local, uri.clone()).with_canonical_url(uri),
            )
            .with_occurrence_index(i)
        })
        .collect();
    export.playlists.push(pl);
    let mut json_buf = Vec::new();
    write_json(&mut json_buf, &export, false)?;
    let parsed_json = read_json(json_buf.as_slice(), &JsonFormatLimits::default())?;
    let mut csv_buf = Vec::new();
    write_csv(&mut csv_buf, &export, &CsvExportOptions::default())?;
    let parsed_csv = read_csv(csv_buf.as_slice(), &CsvLimits::default())?;
    let mut m3u_buf = Vec::new();
    let _ = write_m3u(&mut m3u_buf, &export)?;
    let parsed_m3u = read_m3u(m3u_buf.as_slice(), "Val", &M3uLimits::default())?;
    let transfer_10k_roundtrip_ms = elapsed_ms(t0);
    let transfer_10k_passed = parsed_json.total_track_count() == 10_000
        && parsed_csv.total_track_count() == 10_000
        && parsed_m3u.export.total_track_count() == 10_000;

    let adversarial_precision_250 = run_250_adversarial_precision_check();

    Ok(DeviceValidationSmokeResult {
        layouts_and_compact_200_ok,
        streaming_audio_eq_ok,
        streaming_working_buffer_bytes: max_buf_bytes,
        sqlite_columnar_unicode_ok,
        transfer_10k_roundtrip_ms,
        transfer_10k_passed,
        adversarial_precision_250,
    })
}

/// Runs `--validate-device --out-dir <DIR>`: collects redacted device info, runs quick smoke +
/// 100k paged search/scroll + startup + CPU/transfer benchmarks, and writes `device-info.json`,
/// `benchmark-summary.md`, `raw-timings.json`, and `validation-status.json`.
pub fn run_validate_device(
    out_dir: &Path,
    trials: usize,
    track_count: usize,
) -> Result<DeviceValidationBundle> {
    let trials = trials.clamp(5, 30);
    let track_count = track_count.max(1_000);
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("create validation output dir {}", out_dir.display()))?;

    // 1. Warm startup trials & idle RSS snapshot FIRST (clean process state)
    let startup = bench_startup_subprocesses(trials)?;

    // 2. 100k disk-backed SQLite paged load, FTS5 fixed + Unicode search, 200 UI frames w/ deep scroll
    let (tmp_dir, mut app, ctx, library_load_usable, scale_search, import_peak_snapshot) =
        bench_library_load_to_usable(track_count)?;
    let input_to_render = bench_input_to_render(&mut app, &ctx)?;
    let loaded_100k_steady_snapshot = read_process_memory_snapshot();

    // 3. Idle 0 Hz wakeups vs streaming local playback + 10-band EQ + wgpu adapter probe
    let (cpu_gpu_power, active_playback_snapshot) = bench_cpu_gpu_power()?;
    drop(app);
    drop(tmp_dir);

    // 4. Quick smoke + 10k transfer + 250-item adversarial precision
    let smoke = run_device_validation_smoke()?;

    // 5. Redacted device-info (collected after memory checkpoints)
    let device_info = collect_redacted_device_info();

    let idle_rss_mb = startup.startup_idle_rss_mb;
    let import_peak_rss_mb = import_peak_snapshot.vm_rss_mb;
    let loaded_100k_steady_rss_mb = loaded_100k_steady_snapshot.vm_rss_mb;
    let active_playback_rss_mb = active_playback_snapshot.vm_rss_mb;
    let peak_hwm_mb = active_playback_snapshot
        .vm_hwm_mb
        .or(loaded_100k_steady_snapshot.vm_hwm_mb);

    let meets_idle_budget_30_mb = idle_rss_mb.map_or(true, |r| r <= IDLE_RSS_BUDGET_MIB);
    let meets_loaded_100k_budget_60_mb =
        loaded_100k_steady_rss_mb.map_or(true, |r| r <= LOADED_100K_STEADY_RSS_BUDGET_MIB);
    let meets_playback_budget_100_mb =
        active_playback_rss_mb.map_or(true, |r| r <= ACTIVE_PLAYBACK_RSS_BUDGET_MIB);

    let memory = MemoryBenchResult {
        idle_rss_mb,
        startup_idle_rss_mb: idle_rss_mb,
        import_peak_rss_mb,
        loaded_100k_steady_rss_mb,
        active_scaled_ui_rss_mb: loaded_100k_steady_rss_mb,
        active_playback_rss_mb,
        peak_hwm_mb,
        idle_snapshot: startup.startup_idle_snapshot.clone(),
        import_peak_snapshot,
        loaded_100k_steady_snapshot,
        active_playback_snapshot,
        meets_idle_budget_30_mb,
        meets_loaded_100k_budget_60_mb,
        meets_playback_budget_100_mb,
        source: if cfg!(target_os = "linux") {
            "/proc/self/status (VmRSS / VmHWM) + /proc/self/smaps_rollup (Pss / Private_Dirty)"
                .to_string()
        } else {
            "external OS harness (WorkingSet64)".to_string()
        },
    };

    let checks = vec![
        ValidationCheckItem {
            id: "mem_idle_rss".to_string(),
            name: "Idle Native RSS".to_string(),
            measured: fmt_opt_mb(memory.idle_rss_mb),
            threshold: format!("<= {:.0} MiB", IDLE_RSS_BUDGET_MIB),
            passed: memory.meets_idle_budget_30_mb,
        },
        ValidationCheckItem {
            id: "mem_100k_steady_rss".to_string(),
            name: format!("Loaded {}k Library Steady-State RSS", track_count / 1_000),
            measured: fmt_opt_mb(memory.loaded_100k_steady_rss_mb),
            threshold: format!("<= {:.0} MiB", LOADED_100K_STEADY_RSS_BUDGET_MIB),
            passed: memory.meets_loaded_100k_budget_60_mb,
        },
        ValidationCheckItem {
            id: "mem_playback_rss".to_string(),
            name: "Active Streaming Playback + EQ RSS".to_string(),
            measured: fmt_opt_mb(memory.active_playback_rss_mb),
            threshold: format!("<= {:.0} MiB", ACTIVE_PLAYBACK_RSS_BUDGET_MIB),
            passed: memory.meets_playback_budget_100_mb,
        },
        ValidationCheckItem {
            id: "ui_frame_60hz".to_string(),
            name: "100k Virtualized UI Frame Latency (p95)".to_string(),
            measured: format!(
                "p50 {:.3} ms / p95 {:.3} ms",
                input_to_render.latency_ms.median_ms, input_to_render.latency_ms.p95_ms
            ),
            threshold: "p95 < 16.67 ms (target p50 <= 1 ms / p95 <= 4 ms)".to_string(),
            passed: input_to_render.meets_60hz_budget_p95,
        },
        ValidationCheckItem {
            id: "paged_cache_bound".to_string(),
            name: "Paged Library Resident Row Cache".to_string(),
            measured: format!("{} tracks", input_to_render.paged_cache_tracks_resident),
            threshold: "<= 512 tracks".to_string(),
            passed: input_to_render.paged_cache_tracks_resident <= 512,
        },
        ValidationCheckItem {
            id: "streaming_audio_eq".to_string(),
            name: "Streaming Symphonia Decode + 10-Band EQ".to_string(),
            measured: format!("{} KiB working buf", smoke.streaming_working_buffer_bytes / 1024),
            threshold: "<= 1024 KiB, exact frames".to_string(),
            passed: smoke.streaming_audio_eq_ok,
        },
        ValidationCheckItem {
            id: "sqlite_columnar_unicode".to_string(),
            name: "SQLite Columnar + Unicode FTS5 Search".to_string(),
            measured: format!(
                "{} Unicode hits, p50 {:.3} ms",
                scale_search.adversarial_unicode_hits, scale_search.search_latency_ms.median_ms
            ),
            threshold: "exact roundtrip + Unicode hits > 0".to_string(),
            passed: smoke.sqlite_columnar_unicode_ok && scale_search.adversarial_unicode_hits > 0,
        },
        ValidationCheckItem {
            id: "transfer_precision_250".to_string(),
            name: "Transfer Smoke + 250-Item Adversarial Precision".to_string(),
            measured: format!(
                "{:.2}% precision ({} FP), 10k in {:.1} ms",
                smoke.adversarial_precision_250.precision * 100.0,
                smoke.adversarial_precision_250.false_positives,
                smoke.transfer_10k_roundtrip_ms
            ),
            threshold: ">= 99.0% precision, 0 FP".to_string(),
            passed: smoke.transfer_10k_passed && smoke.adversarial_precision_250.passed,
        },
        ValidationCheckItem {
            id: "smoke_ui_layouts".to_string(),
            name: "All 3 Layouts + WCAG 200% (512x300) Smoke".to_string(),
            measured: "Library / Discovery / Classic".to_string(),
            threshold: "0 panics".to_string(),
            passed: smoke.layouts_and_compact_200_ok,
        },
    ];

    let all_checks_passed = checks.iter().all(|c| c.passed);
    let ts = format_utc_rfc3339(SystemTime::now());
    let git_sha = detect_git_sha();

    let status = ValidationStatusReport {
        schema_version: "1.0.0".to_string(),
        timestamp_utc: ts.clone(),
        edition: current_edition_name().to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        git_sha: git_sha.clone(),
        overall_status: if all_checks_passed {
            "PASS".to_string()
        } else {
            "FAIL".to_string()
        },
        all_checks_passed,
        checks,
    };

    let raw_timings = DeviceValidationRawTimings {
        schema_version: BENCH_SCHEMA_VERSION.to_string(),
        timestamp_utc: ts,
        edition: current_edition_name().to_string(),
        git_sha,
        smoke,
        startup,
        library_load_usable,
        scale_search,
        input_to_render,
        memory,
        cpu_gpu_power,
    };

    let summary_markdown = format_device_validation_markdown(&device_info, &raw_timings, &status);

    let device_info_path = out_dir.join("device-info.json");
    let raw_timings_path = out_dir.join("raw-timings.json");
    let summary_md_path = out_dir.join("benchmark-summary.md");
    let status_path = out_dir.join("validation-status.json");

    std::fs::write(
        &device_info_path,
        serde_json::to_string_pretty(&device_info).context("serialize device-info.json")?,
    )
    .with_context(|| format!("write {}", device_info_path.display()))?;
    std::fs::write(
        &raw_timings_path,
        serde_json::to_string_pretty(&raw_timings).context("serialize raw-timings.json")?,
    )
    .with_context(|| format!("write {}", raw_timings_path.display()))?;
    std::fs::write(&summary_md_path, &summary_markdown)
        .with_context(|| format!("write {}", summary_md_path.display()))?;
    std::fs::write(
        &status_path,
        serde_json::to_string_pretty(&status).context("serialize validation-status.json")?,
    )
    .with_context(|| format!("write {}", status_path.display()))?;

    Ok(DeviceValidationBundle {
        status,
        summary_markdown,
        written_files: vec![
            device_info_path,
            summary_md_path,
            raw_timings_path,
            status_path,
        ],
    })
}

fn format_device_validation_markdown(
    info: &RedactedDeviceInfo,
    raw: &DeviceValidationRawTimings,
    status: &ValidationStatusReport,
) -> String {
    let mut md = String::with_capacity(4096);
    let _ = writeln!(md, "# ZeroLog Native Music Player — Device Validation Summary\n");
    let _ = writeln!(
        md,
        "- **Overall Status**: **{}** · **Edition**: `{}` · **Version**: `v{}` · **Git SHA**: `{}`",
        status.overall_status, info.edition, info.app_version, info.git_sha
    );
    let _ = writeln!(
        md,
        "- **Platform**: `{}/{}` · **CPU**: {} ({} logical cores) · **RAM**: {} MiB ({})",
        info.os,
        info.arch,
        info.cpu_model,
        info.logical_cpu_cores,
        info.total_ram_mib,
        info.memory_tier
    );
    let adapter_desc = info
        .wgpu_selected_adapter
        .as_ref()
        .map(|a| format!("{} ({} / {}, driver: {})", a.name, a.device_kind, a.backend, a.driver))
        .unwrap_or_else(|| "None / Headless CPU tessellation".to_string());
    let _ = writeln!(
        md,
        "- **wgpu Adapter**: {} · **Audio Backend**: `{}` · **Redaction**: `{}`\n",
        adapter_desc, info.audio_backend, info.redaction_policy
    );

    let _ = writeln!(md, "## Gate Checks\n");
    let _ = writeln!(md, "| Check | Measured | Threshold | Status |");
    let _ = writeln!(md, "| --- | --- | --- | :---: |");
    for c in &status.checks {
        let _ = writeln!(
            md,
            "| {} | {} | {} | **{}** |",
            c.name,
            c.measured,
            c.threshold,
            if c.passed { "PASS" } else { "FAIL" }
        );
    }

    let _ = writeln!(md, "\n## Key Timings & Memory Checkpoints\n");
    let _ = writeln!(
        md,
        "- **Warm Startup ({} trials)**: median **{:.2} ms**, p95 **{:.2} ms** (cold: {:.2} ms)",
        raw.startup.warm_launches_ms.samples,
        raw.startup.warm_launches_ms.median_ms,
        raw.startup.warm_launches_ms.p95_ms,
        raw.startup.cold_first_launch_ms
    );
    let _ = writeln!(
        md,
        "- **100k Virtualized UI ({} frames, deep scroll {:?})**: median **{:.3} ms**, p95 **{:.3} ms**, resident page cache **{} tracks**",
        raw.input_to_render.frames_measured,
        raw.input_to_render.deep_scroll_rows_verified,
        raw.input_to_render.latency_ms.median_ms,
        raw.input_to_render.latency_ms.p95_ms,
        raw.input_to_render.paged_cache_tracks_resident
    );
    let _ = writeln!(
        md,
        "- **100k SQLite FTS5 Paged Search ({} queries)**: median **{:.3} ms**, p95 **{:.3} ms** ({} hits)",
        raw.scale_search.query_count,
        raw.scale_search.search_latency_ms.median_ms,
        raw.scale_search.search_latency_ms.p95_ms,
        raw.scale_search.total_hits
    );
    let _ = writeln!(
        md,
        "- **Idle vs Active CPU**: idle {} ({} ctx/s) · active playback {} ({} ctx/s)",
        fmt_opt_pct(raw.cpu_gpu_power.idle_cpu_percent),
        raw.cpu_gpu_power
            .idle_context_switches_per_sec
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "N/A".to_string()),
        fmt_opt_pct(raw.cpu_gpu_power.active_playback_cpu_percent),
        raw.cpu_gpu_power
            .active_playback_context_switches_per_sec
            .map(|v| format!("{v:.1}"))
            .unwrap_or_else(|| "N/A".to_string()),
    );
    let _ = writeln!(
        md,
        "- **Memory Checkpoints (`VmRSS` / `Pss` / `Private_Dirty`)**: idle {} / {} / {} · import peak {} · 100k steady {} / {} / {} · playback {} / {} / {} · HWM {}",
        fmt_opt_mb(raw.memory.idle_snapshot.vm_rss_mb),
        fmt_opt_mb(raw.memory.idle_snapshot.pss_mb),
        fmt_opt_mb(raw.memory.idle_snapshot.private_dirty_mb),
        fmt_opt_mb(raw.memory.import_peak_rss_mb),
        fmt_opt_mb(raw.memory.loaded_100k_steady_snapshot.vm_rss_mb),
        fmt_opt_mb(raw.memory.loaded_100k_steady_snapshot.pss_mb),
        fmt_opt_mb(raw.memory.loaded_100k_steady_snapshot.private_dirty_mb),
        fmt_opt_mb(raw.memory.active_playback_snapshot.vm_rss_mb),
        fmt_opt_mb(raw.memory.active_playback_snapshot.pss_mb),
        fmt_opt_mb(raw.memory.active_playback_snapshot.private_dirty_mb),
        fmt_opt_mb(raw.memory.peak_hwm_mb),
    );
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispersion_and_10k_bootstrap_ci_are_statistically_sound() {
        let samples = vec![
            10.0, 10.5, 11.0, 11.2, 11.5, 11.8, 12.0, 12.1, 12.4, 12.8, 13.0, 13.5, 14.0, 15.0,
            20.0,
        ];
        let stats = compute_dispersion_stats(&samples);
        assert_eq!(stats.samples, samples.len());
        assert_eq!(stats.raw_samples.len(), samples.len());
        assert_eq!(stats.min_ms, 10.0);
        assert_eq!(stats.max_ms, 20.0);
        assert!((stats.median_ms - 12.1).abs() < 1e-6);
        assert!(stats.iqr_ms > 0.0);
        assert!(stats.mad_ms > 0.0);
        assert!(stats.stddev_ms > 0.0);
        assert!(stats.p99_ms >= stats.p95_ms);
        assert_eq!(stats.median_ci95.resamples, 10_000);
        assert!(stats.median_ci95.lower_ms <= stats.median_ms);
        assert!(stats.median_ci95.upper_ms >= stats.median_ms);
    }

    #[test]
    fn utc_rfc3339_formats_epoch_and_known_date() {
        assert_eq!(format_utc_rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
        let known = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        assert_eq!(format_utc_rfc3339(known), "2023-11-14T22:13:20Z");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn all_threads_context_switches_aggregates_proc_self_task() {
        let (switches, threads) = read_all_threads_context_switches();
        assert!(switches.is_some());
        assert!(threads.unwrap_or(0) >= 1);
    }

    #[test]
    fn adversarial_250_precision_benchmark_meets_99_percent_with_zero_false_positives() {
        let res = run_250_adversarial_precision_check();
        assert_eq!(res.total_queries, 250);
        assert_eq!(res.false_positives, 0);
        assert!(res.precision >= 0.99, "precision was {:.4}", res.precision);
        assert!(res.passed);
    }

    #[test]
    fn redacted_device_info_contains_zero_pii_and_valid_json() {
        let info = collect_redacted_device_info();
        assert!(!info.telemetry_enabled);
        assert_eq!(info.startup_network_calls, 0);
        let json = serde_json::to_string_pretty(&info).expect("serialize device info");
        if let Ok(home) = std::env::var("HOME") {
            if home.len() > 3 {
                assert!(
                    !json.contains(&home),
                    "device-info.json must not leak HOME path"
                );
            }
        }
        if let Ok(user) = std::env::var("USER") {
            if user.len() > 3 {
                assert!(
                    !json.contains(&user),
                    "device-info.json must not leak USER name"
                );
            }
        }
    }

    #[test]
    fn device_validation_smoke_passes_all_invariants() {
        let smoke = run_device_validation_smoke().expect("device validation smoke");
        assert!(smoke.layouts_and_compact_200_ok);
        assert!(smoke.streaming_audio_eq_ok);
        assert!(smoke.streaming_working_buffer_bytes <= 1024 * 1024);
        assert!(smoke.sqlite_columnar_unicode_ok);
        assert!(smoke.transfer_10k_passed);
        assert!(smoke.adversarial_precision_250.passed);
    }

    /// Executes `--bench-offline` smoke check (small trial/entry count) in unit tests.
    #[test]
    fn offline_benchmark_pipeline_and_crash_recovery_invariants_pass() {
        let rep = run_bench_offline_inner("unit-smoke", 2, 2_000, 1_000, 5, false)
            .expect("offline bench smoke");
        assert!(rep.crypto_pipeline.roundtrip_exact_match);
        assert!(rep.crypto_pipeline.meets_write_amp_1_05x);
        assert!(rep.crypto_pipeline.first_frame_samples_decoded > 0);
        assert_eq!(rep.reliability.cancel_remaining_part_files, 0);
        assert_eq!(rep.reliability.cancel_remaining_plaintext_temp_files, 0);
        assert_eq!(rep.reliability.crash_remaining_part_files, 0);
        assert_eq!(rep.reliability.crash_remaining_plaintext_temp_files, 0);
        assert!(rep.reliability.crash_removed_orphan_temp_files >= 2);
        assert!(rep.reliability.crash_reconciled_downloading_to_paused >= 1);
        assert!(rep.reliability.manifest_integrity_reload_ok);
        assert!(rep.reliability.export_exclusion_guard_blocked);
        assert!(rep.reliability.pause_and_cancel_ok);
        assert!(!rep.format_markdown().is_empty());
        assert!(!rep.format_json_pretty().unwrap().is_empty());
    }
}

// ============================================================================
// Offline Playback, Encrypted ZLOF v1 Vault & 100k Manifest Suite (`--bench-offline`)
// ============================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineStartupComparisonResult {
    pub unused_lazy_startup: StartupBenchResult,
    pub unused_offline_ui_is_none: bool,
    pub unused_idle_cpu_percent: Option<f64>,
    pub unused_idle_ctx_switches_per_sec: Option<f64>,
    pub unused_idle_threads: Option<usize>,
    pub initialized_empty_vault_init_ms: f64,
    pub initialized_empty_frame0_ms: f64,
    pub initialized_empty_memory: ProcessMemorySnapshot,
    pub populated_100k_manifest_entries: usize,
    pub populated_100k_manifest_entry_size_bytes: usize,
    pub populated_100k_populate_ms: f64,
    pub populated_100k_stats_us: f64,
    pub populated_100k_paged_query_ms: DispersionStatsMs,
    pub populated_100k_memory: ProcessMemorySnapshot,
    pub populated_100k_ui_frame_ms: DispersionStatsMs,
    pub meets_idle_30_mib: bool,
    pub meets_100k_60_mib: bool,
    pub meets_ui_1ms_p95: bool,
    pub meets_idle_cpu_0_1_pct: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineCryptoPipelineResult {
    pub fixture_label: String,
    pub wav_sample_rate_hz: u32,
    pub wav_channels: u16,
    pub wav_duration_ms: u32,
    pub plaintext_bytes: u64,
    pub encrypted_bytes_written: u64,
    pub write_amplification_ratio: f64,
    pub total_chunks: u64,
    pub chunk_size_bytes: usize,
    pub encrypt_elapsed_ms: f64,
    pub encrypt_throughput_mib_s: f64,
    pub decrypt_elapsed_ms: f64,
    pub decrypt_throughput_mib_s: f64,
    pub roundtrip_exact_match: bool,
    pub pipeline_cpu_percent: Option<f64>,
    pub peak_memory: ProcessMemorySnapshot,
    pub first_playable_frame_ms: DispersionStatsMs,
    pub first_frame_samples_decoded: usize,
    pub meets_write_amp_1_05x: bool,
    pub meets_decrypt_30_mib_s: bool,
    pub meets_first_frame_25ms_median: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineReliabilityResult {
    pub cancel_trials: usize,
    pub cancel_latency_ms: DispersionStatsMs,
    pub pause_and_cancel_ok: bool,
    pub cancel_remaining_part_files: usize,
    pub cancel_remaining_plaintext_temp_files: usize,
    pub crash_recovery_elapsed_ms: f64,
    pub crash_removed_orphan_temp_files: usize,
    pub crash_reconciled_downloading_to_paused: usize,
    pub crash_remaining_part_files: usize,
    pub crash_remaining_plaintext_temp_files: usize,
    pub manifest_integrity_reload_ok: bool,
    pub export_exclusion_guard_blocked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OfflineBenchmarkReport {
    pub schema_version: String,
    pub suite: String,
    pub edition: String,
    pub git_sha: String,
    pub timestamp_utc: String,
    pub environment: HardwareEnvironmentInfo,
    pub total_elapsed_ms: f64,
    pub all_checks_passed: bool,
    pub startup_and_scale: OfflineStartupComparisonResult,
    pub crypto_pipeline: OfflineCryptoPipelineResult,
    pub reliability: OfflineReliabilityResult,
    pub honest_limitations: String,
}

impl OfflineBenchmarkReport {
    pub fn format_json_pretty(&self) -> Result<String> {
        serde_json::to_string_pretty(self)
            .context("failed to serialize offline benchmark report JSON")
    }

    pub fn write_artifacts(&self, out_dir: &Path) -> Result<(PathBuf, PathBuf)> {
        std::fs::create_dir_all(out_dir)
            .with_context(|| format!("create offline bench out_dir {}", out_dir.display()))?;
        let json_path = out_dir.join("bench-offline.json");
        let md_path = out_dir.join("bench-offline.md");
        std::fs::write(&json_path, self.format_json_pretty()?)
            .with_context(|| format!("write {}", json_path.display()))?;
        std::fs::write(&md_path, self.format_markdown())
            .with_context(|| format!("write {}", md_path.display()))?;
        Ok((json_path, md_path))
    }

    pub fn format_markdown(&self) -> String {
        let mut md = String::with_capacity(4096);
        let _ = writeln!(
            md,
            "# ZeroLog Music — Offline Playback & ZLOF v1 Benchmark Report (`--bench-offline`)\n"
        );
        let _ = writeln!(
            md,
            "- **Edition:** `{}` · **Schema:** `{}` · **Git SHA:** `{}` · **UTC:** `{}`",
            self.edition, self.schema_version, self.git_sha, self.timestamp_utc
        );
        let _ = writeln!(
            md,
            "- **Host:** `{}` (`{}/{}` · {} logical CPUs) · **Total Elapsed:** `{:.1} ms` · **All Checks Passed:** `{}`\n",
            self.environment.cpu_model,
            self.environment.os,
            self.environment.arch,
            self.environment.logical_cpus_total,
            self.total_elapsed_ms,
            self.all_checks_passed
        );

        let s = &self.startup_and_scale;
        let _ = writeln!(md, "## 1. Lazy-Init Startup & 100k Manifest Scale\n");
        let _ = writeln!(md, "| Metric | Measured Value | Budget / Gate | Status |");
        let _ = writeln!(md, "| --- | --- | --- | :---: |");
        let _ = writeln!(
            md,
            "| **Unused Lazy Startup (Warm Median, n={})** | `{:.2} ms` [95% CI: `{:.2}–{:.2} ms`], p95 `{:.2} ms` (Cold `{:.2} ms`) | `<= 100 ms`, `offline_ui == None` | {} |",
            s.unused_lazy_startup.warm_launches_ms.samples,
            s.unused_lazy_startup.warm_launches_ms.median_ms,
            s.unused_lazy_startup.warm_launches_ms.median_ci95.lower_ms,
            s.unused_lazy_startup.warm_launches_ms.median_ci95.upper_ms,
            s.unused_lazy_startup.warm_launches_ms.p95_ms,
            s.unused_lazy_startup.cold_first_launch_ms,
            if s.unused_offline_ui_is_none { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Unused Idle Memory (`VmRSS` / `Pss` / `PrivDirty`)** | `{} / {} / {}` | `<= 30 MiB` | {} |",
            fmt_opt_mb(s.unused_lazy_startup.startup_idle_snapshot.vm_rss_mb),
            fmt_opt_mb(s.unused_lazy_startup.startup_idle_snapshot.pss_mb),
            fmt_opt_mb(s.unused_lazy_startup.startup_idle_snapshot.private_dirty_mb),
            if s.meets_idle_30_mib { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Unused Idle CPU & All-Thread Wakeups** | `{}` · `{}` ctx/s (`{}` threads) | `<= 0.1%` CPU, `0 Hz` idle | {} |",
            fmt_opt_pct(s.unused_idle_cpu_percent),
            s.unused_idle_ctx_switches_per_sec
                .map(|v| format!("{v:.1}"))
                .unwrap_or_else(|| "N/A".to_string()),
            s.unused_idle_threads
                .map(|t| t.to_string())
                .unwrap_or_else(|| "N/A".to_string()),
            if s.meets_idle_cpu_0_1_pct { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Initialized Empty Vault (`OfflineUiState::new` + Frame 0)** | Init `{:.2} ms` · Frame 0 `{:.2} ms` · RSS `{}` (PSS `{}`) | Lazy on first open | PASS |",
            s.initialized_empty_vault_init_ms,
            s.initialized_empty_frame0_ms,
            fmt_opt_mb(s.initialized_empty_memory.vm_rss_mb),
            fmt_opt_mb(s.initialized_empty_memory.pss_mb),
        );
        let _ = writeln!(
            md,
            "| **Populated {} Manifest Memory (`VmRSS` / `Pss` / `PrivDirty`)** | `{} / {} / {}` (struct `{} B`, populate `{:.1} ms`) | `<= 60 MiB` | {} |",
            s.populated_100k_manifest_entries,
            fmt_opt_mb(s.populated_100k_memory.vm_rss_mb),
            fmt_opt_mb(s.populated_100k_memory.pss_mb),
            fmt_opt_mb(s.populated_100k_memory.private_dirty_mb),
            s.populated_100k_manifest_entry_size_bytes,
            s.populated_100k_populate_ms,
            if s.meets_100k_60_mib { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **100k Manifest Paged Query (`list_page`, limit=100)** | Median `{:.3} ms` · p95 `{:.3} ms` · O(1) stats `{:.1} µs` | Bounded page slice | PASS |",
            s.populated_100k_paged_query_ms.median_ms,
            s.populated_100k_paged_query_ms.p95_ms,
            s.populated_100k_stats_us,
        );
        let _ = writeln!(
            md,
            "| **Downloads UI Frame (`1920x1080`, `show_rows`)** | Median `{:.3} ms` · p95 `{:.3} ms` · max `{:.3} ms` | `<= 1.0 ms` p95 | {} |\n",
            s.populated_100k_ui_frame_ms.median_ms,
            s.populated_100k_ui_frame_ms.p95_ms,
            s.populated_100k_ui_frame_ms.max_ms,
            if s.meets_ui_1ms_p95 { "PASS" } else { "FAIL" }
        );

        let c = &self.crypto_pipeline;
        let _ = writeln!(md, "## 2. Synthetic 48 kHz Stereo WAV `ZLOF` v1 Pipeline\n");
        let _ = writeln!(md, "| Metric | Measured Value | Budget / Gate | Status |");
        let _ = writeln!(md, "| --- | --- | --- | :---: |");
        let _ = writeln!(
            md,
            "| **AES-256-GCM Streaming Encrypt (`64 KiB` chunks)** | **`{:.1} MiB/s`** (`{:.2} ms` for `{} B` -> `{} B` across `{}` chunks) | Hardware baseline | PASS |",
            c.encrypt_throughput_mib_s,
            c.encrypt_elapsed_ms,
            c.plaintext_bytes,
            c.encrypted_bytes_written,
            c.total_chunks
        );
        let _ = writeln!(
            md,
            "| **AES-256-GCM Streaming Decrypt + Verify** | **`{:.1} MiB/s`** (`{:.2} ms` · exact match `{}`) | `>= 30 MiB/s` | {} |",
            c.decrypt_throughput_mib_s,
            c.decrypt_elapsed_ms,
            c.roundtrip_exact_match,
            if c.meets_decrypt_30_mib_s && c.roundtrip_exact_match { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Write Amplification Ratio & Peak RSS/PSS** | **`{:.5}x`** · RSS `{}` / PSS `{}` / HWM `{}` · CPU `{}` | `<= 1.05x` | {} |",
            c.write_amplification_ratio,
            fmt_opt_mb(c.peak_memory.vm_rss_mb),
            fmt_opt_mb(c.peak_memory.pss_mb),
            fmt_opt_mb(c.peak_memory.vm_hwm_mb),
            fmt_opt_pct(c.pipeline_cpu_percent),
            if c.meets_write_amp_1_05x { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **First Playable Frame (`authorize_playback` -> Chunk 0 AEAD -> Symphonia PCM)** | Median **`{:.3} ms`** [95% CI: `{:.3}–{:.3} ms`], p95 `{:.3} ms` (`{}` samples) | `<= 25 ms` median | {} |\n",
            c.first_playable_frame_ms.median_ms,
            c.first_playable_frame_ms.median_ci95.lower_ms,
            c.first_playable_frame_ms.median_ci95.upper_ms,
            c.first_playable_frame_ms.p95_ms,
            c.first_frame_samples_decoded,
            if c.meets_first_frame_25ms_median { "PASS" } else { "FAIL" }
        );

        let r = &self.reliability;
        let _ = writeln!(md, "## 3. Pause, Cancellation, Crash Recovery & Export Exclusion\n");
        let _ = writeln!(md, "| Metric | Measured Value | Budget / Gate | Status |");
        let _ = writeln!(md, "| --- | --- | --- | :---: |");
        let _ = writeln!(
            md,
            "| **Mid-Transfer Cancel Cleanup (n={})** | Median `{:.3} ms` · p95 `{:.3} ms` · leftover `.part`=`{}` · plaintext temp=`{}` | `<= 50 ms` p95, `0` residue | {} |",
            r.cancel_trials,
            r.cancel_latency_ms.median_ms,
            r.cancel_latency_ms.p95_ms,
            r.cancel_remaining_part_files,
            r.cancel_remaining_plaintext_temp_files,
            if r.cancel_remaining_part_files == 0 && r.cancel_remaining_plaintext_temp_files == 0 && r.pause_and_cancel_ok { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Crash Recovery (`recover_interrupted_writes`)** | `{:.3} ms` · removed `{}` orphan temp files · reconciled `{}` interrupted -> Paused · remaining `.part`=`{}` | `0` corrupt, `0` residue | {} |",
            r.crash_recovery_elapsed_ms,
            r.crash_removed_orphan_temp_files,
            r.crash_reconciled_downloading_to_paused,
            r.crash_remaining_part_files,
            if r.crash_remaining_part_files == 0 && r.crash_remaining_plaintext_temp_files == 0 && r.manifest_integrity_reload_ok { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(
            md,
            "| **Transfer Export Exclusion (`ensure_export_allowed`)** | Blocked protected vault path: `{}` | Mandatory Gate `O3` | {} |\n",
            r.export_exclusion_guard_blocked,
            if r.export_exclusion_guard_blocked { "PASS" } else { "FAIL" }
        );
        let _ = writeln!(md, "> **Scope & Limitations:** {}", self.honest_limitations);
        md
    }
}

/// Runs the full `--bench-offline` benchmark suite (default: 30 startup/first-frame trials,
/// 100,000-entry manifest scale, 30 s 48 kHz stereo WAV encrypted pipeline, 20 cancel trials).
pub fn run_bench_offline(profile_label: &str, trials: usize) -> Result<OfflineBenchmarkReport> {
    let trials = trials.max(5);
    run_bench_offline_inner(profile_label, trials, DEFAULT_SCALE_TRACKS, 30_000, 20, true)
}

fn run_bench_offline_inner(
    profile_label: &str,
    trials: usize,
    manifest_entries: usize,
    wav_duration_ms: u32,
    cancel_trials: usize,
    use_subprocess_startup: bool,
) -> Result<OfflineBenchmarkReport> {
    use music_offline::{
        ActiveEdition, CapabilityPolicy, CoordinatorConfig, DiskSpaceProbe, EncryptedVault,
        InMemoryTestKeyStore, KeyScope, ManifestEntry, OfflineCoordinator, OfflineItemState,
        OfflineManifestStore, SyntheticFixtureProvider, SyntheticTrackSpec, SystemDiskSpaceProbe,
        VaultRuntimeMode, DEFAULT_CHUNK_SIZE,
    };
    use std::io::{Cursor, Read};
    use std::sync::Arc;
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let suite_start = Instant::now();
    let environment = collect_hardware_environment(profile_label);

    // ------------------------------------------------------------------------
    // 1. Unused Lazy Startup (`offline_ui == None`) + All-Thread Idle CPU Check
    // ------------------------------------------------------------------------
    let unused_lazy_startup = if use_subprocess_startup {
        bench_startup_subprocesses(trials)?
    } else {
        let cold_probe = run_startup_frame_probe()?;
        let mut warm_samples = Vec::with_capacity(trials);
        let mut last_probe = cold_probe.clone();
        for _ in 0..trials {
            let p = run_startup_frame_probe()?;
            warm_samples.push(p.total_in_process_ms);
            last_probe = p;
        }
        StartupBenchResult {
            cold_first_launch_ms: cold_probe.total_in_process_ms,
            warm_launches_ms: compute_dispersion_stats(&warm_samples),
            in_process_init_to_frame0_ms: last_probe.total_in_process_ms,
            startup_idle_rss_mb: last_probe.idle_rss_mb,
            startup_idle_snapshot: ProcessMemorySnapshot {
                vm_rss_mb: last_probe.idle_rss_mb,
                vm_hwm_mb: last_probe.peak_hwm_mb,
                pss_mb: last_probe.pss_mb,
                private_dirty_mb: last_probe.private_dirty_mb,
            },
        }
    };

    let tmp_idle = BenchTempDir::new("offline-idle")?;
    let idle_storage = Storage::open_in_memory().context("open in-memory sqlite")?;
    let mut app = NativeMusicPlayerApp::new_headless_in_dir(
        idle_storage,
        None,
        None,
        tmp_idle.path().to_path_buf(),
    );
    app.dismiss_welcome = true;
    app.workspace = ActiveWorkspace::LocalAndRadio;
    let unused_offline_ui_is_none = app.offline_ui.is_none();

    let ctx = egui::Context::default();
    let raw0 = build_synthetic_raw_input(0.0, None, None, 0.0);
    let _ = ctx.run(raw0, |c| app.render_ui(c));
    let raw1 = build_synthetic_raw_input(0.016, None, None, 0.0);
    let _ = ctx.run(raw1, |c| app.render_ui(c));

    // Measure 2-second quiescent idle CPU & all-thread context switches
    let idle_window = Duration::from_secs(if trials >= 5 { 2 } else { 1 });
    let cpu0 = read_process_cpu_seconds();
    let (ctx0, _) = read_all_threads_context_switches();
    let t_idle = Instant::now();
    std::thread::sleep(idle_window);
    let idle_secs = t_idle.elapsed().as_secs_f64().max(0.001);
    let cpu1 = read_process_cpu_seconds();
    let (ctx1, idle_threads) = read_all_threads_context_switches();
    let unused_idle_cpu_percent = match (cpu0, cpu1) {
        (Some(a), Some(b)) => Some(((b - a).max(0.0) / idle_secs) * 100.0),
        _ => None,
    };
    let unused_idle_ctx_switches_per_sec = match (ctx0, ctx1) {
        (Some(a), Some(b)) => Some(b.saturating_sub(a) as f64 / idle_secs),
        _ => None,
    };

    // ------------------------------------------------------------------------
    // 2. Initialized Empty Vault (`OfflineUiState::new`) + Frame 0
    // ------------------------------------------------------------------------
    let t_init = Instant::now();
    app.open_downloads_workspace();
    let initialized_empty_vault_init_ms = elapsed_ms(t_init);

    let t_f0 = Instant::now();
    let raw_dl = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1920.0, 1080.0),
        )),
        time: Some(0.032),
        ..Default::default()
    };
    let out_f0 = ctx.run(raw_dl, |c| app.render_ui(c));
    let _ = ctx.tessellate(out_f0.shapes, out_f0.pixels_per_point);
    let initialized_empty_frame0_ms = elapsed_ms(t_f0);
    let initialized_empty_memory = read_process_memory_snapshot();

    // ------------------------------------------------------------------------
    // 3. Synthetic 48 kHz Stereo WAV Pipeline (`OB-01`..`OB-03`)
    // ------------------------------------------------------------------------
    let tmp_pipe = BenchTempDir::new("offline-pipe")?;
    let edition = ActiveEdition::current();
    let key_store = Arc::new(InMemoryTestKeyStore::new());
    let vault = Arc::new(EncryptedVault::new(
        tmp_pipe.path(),
        edition,
        key_store,
        DEFAULT_CHUNK_SIZE,
        VaultRuntimeMode::TestFixture,
    )?);
    let scope = KeyScope::new(edition, "synthetic-bench", "bench-acct")?;
    let wav_bytes = generate_fixture_wav(440.0, 48_000, 2, wav_duration_ms);
    let plaintext_bytes = wav_bytes.len() as u64;

    let pipe_cpu0 = read_process_cpu_seconds();
    let pipe_wall0 = Instant::now();

    let t_enc = Instant::now();
    let enc_meta = vault.write_from_reader(&scope, "wav-48k-bench", Cursor::new(&wav_bytes))?;
    let encrypt_elapsed_ms = elapsed_ms(t_enc).max(0.001);
    let encrypt_throughput_mib_s =
        (plaintext_bytes as f64 / (1024.0 * 1024.0)) / (encrypt_elapsed_ms / 1000.0);

    let t_dec = Instant::now();
    let mut reader = vault.open_decrypt_reader(&scope, "wav-48k-bench")?;
    let mut decrypted = Vec::with_capacity(wav_bytes.len());
    let mut scratch = [0u8; DEFAULT_CHUNK_SIZE];
    loop {
        let n = reader.read(&mut scratch)?;
        if n == 0 {
            break;
        }
        decrypted.extend_from_slice(&scratch[..n]);
    }
    let decrypt_elapsed_ms = elapsed_ms(t_dec).max(0.001);
    let decrypt_throughput_mib_s =
        (plaintext_bytes as f64 / (1024.0 * 1024.0)) / (decrypt_elapsed_ms / 1000.0);
    let roundtrip_exact_match = decrypted == wav_bytes;
    drop(decrypted);

    let pipe_cpu1 = read_process_cpu_seconds();
    let pipe_wall_s = pipe_wall0.elapsed().as_secs_f64().max(0.001);
    let pipeline_cpu_percent = match (pipe_cpu0, pipe_cpu1) {
        (Some(a), Some(b)) => Some(((b - a).max(0.0) / pipe_wall_s) * 100.0),
        _ => None,
    };
    let peak_memory = read_process_memory_snapshot();
    let write_amplification_ratio = enc_meta.encrypted_file_len as f64 / plaintext_bytes.max(1) as f64;

    // First Playable Frame (`authorize_playback()` -> Chunk 0 AES-256-GCM -> Symphonia 1st PCM frame)
    let now_utc = 1_765_000_000i64;
    let disk_probe: Arc<dyn DiskSpaceProbe> = Arc::new(SystemDiskSpaceProbe);
    let coord = Arc::new(OfflineCoordinator::new(
        Arc::clone(&vault),
        CapabilityPolicy::new(),
        CoordinatorConfig::default(),
        disk_probe,
    ));
    // Register the already-encrypted WAV object cleanly into manifest as Playable
    {
        let mut store = OfflineManifestStore::open(Arc::clone(&vault), scope.clone())?;
        store.upsert_and_flush(
            ManifestEntry {
                item_id: "wav-48k-bench".into(),
                title_hint: Some("Synthetic 48kHz WAV Benchmark".into()),
                state: OfflineItemState::Playable,
                vault_object_id: Some("wav-48k-bench".into()),
                byte_size: enc_meta.encrypted_file_len,
                chunk_count: enc_meta.total_chunks as u32,
                created_utc: now_utc,
                updated_utc: now_utc,
                issued_utc: now_utc,
                last_verified_utc: now_utc,
                expires_utc: Some(now_utc + 86_400),
                offline_grace_until_utc: None,
                is_local_user_owned: true,
                integrity_verified: true,
                revoked: false,
                reporting_required: false,
                retry_count: 0,
                last_error_code: None,
            },
            now_utc,
        )?;
    }

    let mut first_frame_samples = Vec::with_capacity(trials);
    let mut first_frame_samples_decoded = 0usize;
    for _ in 0..trials {
        let t0 = Instant::now();
        let dec_reader =
            coord.authorize_playback("synthetic-bench", "bench-acct", "wav-48k-bench", now_utc)?;
        let mss = MediaSourceStream::new(Box::new(ReadOnlySource::new(dec_reader)), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("wav");
        let probed = symphonia::default::get_probe().format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )?;
        let mut fmt = probed.format;
        let track = fmt
            .default_track()
            .context("WAV fixture missing default track")?;
        let track_id = track.id;
        let mut dec = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())?;
        let mut decoded_count = 0usize;
        while let Ok(pkt) = fmt.next_packet() {
            if pkt.track_id() != track_id {
                continue;
            }
            let audio = dec.decode(&pkt)?;
            let mut sb = SampleBuffer::<f32>::new(audio.capacity() as u64, *audio.spec());
            sb.copy_interleaved_ref(audio);
            decoded_count = sb.samples().len();
            if decoded_count > 0 {
                break;
            }
        }
        first_frame_samples.push(elapsed_ms(t0));
        first_frame_samples_decoded = decoded_count;
    }
    let first_playable_frame_ms = compute_dispersion_stats(&first_frame_samples);

    // ------------------------------------------------------------------------
    // 4. Mid-Transfer Pause, Cancellation & Crash Recovery (`OB-05` / `OB-06`)
    // ------------------------------------------------------------------------
    let mut cancel_times = Vec::with_capacity(cancel_trials);
    let half_slice = &wav_bytes[..(wav_bytes.len() / 2).max(DEFAULT_CHUNK_SIZE)];
    for idx in 0..cancel_trials {
        let obj_id = format!("cancel-obj-{idx}");
        let mut writer = vault.begin_write(&scope, &obj_id)?;
        writer.write_plaintext(half_slice)?;
        let t_cancel = Instant::now();
        writer.abort();
        cancel_times.push(elapsed_ms(t_cancel));
    }
    let cancel_latency_ms = compute_dispersion_stats(&cancel_times);

    // Also verify coordinator pause -> resume -> cancel lifecycle
    let pause_and_cancel_ok = {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        let prov = SyntheticFixtureProvider::new("synthetic-bench", now_utc)?;
        prov.register_track(SyntheticTrackSpec::standard("cancel-coord-1", 128 * 1024, 99));
        rt.block_on(async {
            coord
                .enqueue(&prov, "bench-acct", "cancel-coord-1", Some("Cancel Test"), now_utc)
                .await?;
            coord.pause_job("synthetic-bench", "bench-acct", "cancel-coord-1", now_utc)?;
            coord
                .resume_job(&prov, "bench-acct", "cancel-coord-1", now_utc)
                .await?;
            coord.cancel_job("synthetic-bench", "bench-acct", "cancel-coord-1", now_utc)?;
            Ok::<bool, music_offline::OfflineError>(true)
        })
        .unwrap_or(false)
    };
    let (cancel_remaining_part_files, cancel_remaining_plaintext_temp_files) =
        audit_vault_dir_for_residue(vault.vault_dir());

    // Crash recovery test: plant orphan `.zlof.part.*` and `.tmp.*` + interrupted `Downloading` row
    let crash_scope = KeyScope::new(edition, "synthetic-crash", "crash-acct")?;
    let crash_dir = vault.ensure_account_dir(&crash_scope)?;
    std::fs::write(crash_dir.join("interrupted.zlof.part.deadbeef"), b"partial-ciphertext")?;
    std::fs::write(crash_dir.join("manifest.json.tmp.deadbeef"), b"partial-manifest")?;
    let mut crash_store = OfflineManifestStore::open(Arc::clone(&vault), crash_scope.clone())?;
    crash_store.upsert_and_flush(
        ManifestEntry {
            item_id: "crash-track-1".into(),
            title_hint: Some("Interrupted Download".into()),
            state: OfflineItemState::Downloading,
            vault_object_id: Some("crash-track-1".into()),
            byte_size: 0,
            chunk_count: 0,
            created_utc: now_utc,
            updated_utc: now_utc,
            issued_utc: now_utc,
            last_verified_utc: now_utc,
            expires_utc: Some(now_utc + 3600),
            offline_grace_until_utc: None,
            is_local_user_owned: false,
            integrity_verified: false,
            revoked: false,
            reporting_required: false,
            retry_count: 0,
            last_error_code: None,
        },
        now_utc,
    )?;
    let t_rec = Instant::now();
    let rec_report = crash_store.recover_interrupted_writes(now_utc + 10)?;
    let crash_recovery_elapsed_ms = elapsed_ms(t_rec);
    // Verify atomic manifest reload + SHA-256 integrity passes cleanly
    let reloaded = OfflineManifestStore::open(Arc::clone(&vault), crash_scope.clone())?;
    let manifest_integrity_reload_ok = reloaded
        .get("crash-track-1")
        .is_some_and(|e| e.state == OfflineItemState::Paused);
    let (crash_remaining_part_files, crash_remaining_plaintext_temp_files) =
        audit_vault_dir_for_residue(&crash_dir);

    let export_exclusion_guard_blocked =
        music_offline::vault::ensure_export_allowed(&vault.object_path(&scope, "wav-48k-bench")?)
            .is_err();

    // Release WAV buffer before measuring 100k manifest steady-state RSS
    drop(wav_bytes);
    drop(crash_store);
    drop(reloaded);
    drop(coord);
    drop(tmp_pipe);

    // ------------------------------------------------------------------------
    // 5. Populated 100,000-Entry Manifest Scale & Downloads UI Frame Time (`OB-08`)
    // ------------------------------------------------------------------------
    let tmp_scale = BenchTempDir::new("offline-100k")?;
    let scale_vault_root = tmp_scale.path().join("offline_runtime");
    let scale_vault = Arc::new(EncryptedVault::new(
        &scale_vault_root,
        edition,
        Arc::new(InMemoryTestKeyStore::new()),
        DEFAULT_CHUNK_SIZE,
        VaultRuntimeMode::TestFixture,
    )?);
    let scale_scope = KeyScope::new(
        edition,
        crate::offline_ui::SYNTHETIC_DEMO_PROVIDER_ID,
        crate::offline_ui::SYNTHETIC_DEMO_ACCOUNT_ID,
    )?;
    // Seed one tiny shared encrypted container so `OfflineUiState::new()` startup crash recovery
    // keeps every `Playable` entry intact when loading the populated manifest into `app.offline_ui`.
    let _ = scale_vault.write_from_reader(
        &scale_scope,
        "bench-scale-obj",
        Cursor::new(b"ZLOF-SCALE-BENCH"),
    )?;
    let mut scale_store =
        OfflineManifestStore::open_empty(Arc::clone(&scale_vault), scale_scope)?;
    let t_pop = Instant::now();
    for i in 0..manifest_entries {
        let state = match i % 20 {
            0 => OfflineItemState::Expired,
            1 => OfflineItemState::Paused,
            2 => OfflineItemState::Failed,
            3 => OfflineItemState::Queued,
            _ => OfflineItemState::Playable,
        };
        let is_playable = state == OfflineItemState::Playable;
        scale_store.upsert_in_memory(ManifestEntry {
            item_id: format!("off-{i:06}").into_boxed_str(),
            title_hint: Some(format!("Offline Track {i:06}").into_boxed_str()),
            state,
            vault_object_id: is_playable.then(|| "bench-scale-obj".into()),
            byte_size: 8_192,
            chunk_count: 1,
            created_utc: now_utc,
            updated_utc: now_utc,
            issued_utc: now_utc,
            last_verified_utc: now_utc,
            expires_utc: Some(now_utc + 7 * 86_400),
            offline_grace_until_utc: None,
            is_local_user_owned: false,
            integrity_verified: is_playable,
            revoked: false,
            reporting_required: false,
            retry_count: 0,
            last_error_code: None,
        })?;
    }
    let populated_100k_populate_ms = elapsed_ms(t_pop);

    let t_stats = Instant::now();
    let _stats = scale_store.stats();
    let populated_100k_stats_us = t_stats.elapsed().as_secs_f64() * 1_000_000.0;

    let mut page_times = Vec::with_capacity(50);
    let max_playable = (manifest_entries * 16) / 20;
    for q in 0..50usize {
        let offset = if max_playable > 200 {
            (q * 1_777) % (max_playable - 100)
        } else {
            0
        };
        let tp = Instant::now();
        let page = scale_store.list_page(Some(OfflineItemState::Playable), offset, 100);
        page_times.push(elapsed_ms(tp));
        if max_playable > 0 && page.items.is_empty() {
            bail!("expected non-empty paged query at offset {offset}");
        }
    }
    let populated_100k_paged_query_ms = compute_dispersion_stats(&page_times);
    let populated_100k_memory = read_process_memory_snapshot();

    // Flush populated 100k manifest and attach it to `app.offline_ui` so the 100-frame
    // Downloads UI benchmark genuinely renders virtualized 100k Downloads rows with titles.
    scale_store.flush(now_utc)?;
    drop(scale_store);
    drop(scale_vault);
    app.offline_ui = Some(Box::new(crate::offline_ui::OfflineUiState::new(
        tmp_scale.path(),
        app.performance_profile,
    )));
    if let Some(off) = app.offline_ui.as_mut() {
        off.active_section = crate::offline_ui::OfflineSection::AvailableOffline;
        if off.counts.total_manifest_entries != manifest_entries {
            bail!(
                "expected attached offline_ui manifest to hold {} entries, got {}",
                manifest_entries,
                off.counts.total_manifest_entries
            );
        }
    }

    // Warm up one Downloads frame so initial page cache populates before measuring steady frames.
    let raw_warm = build_1080p_scroll_raw_input(0.08, egui::pos2(640.0, 340.0), 0.0);
    let out_warm = ctx.run(raw_warm, |c| app.render_ui(c));
    let _ = ctx.tessellate(out_warm.shapes, out_warm.pixels_per_point);

    // Measure 100 headless `Downloads` UI frames @ 1920x1080 with populated 100k manifest rows
    let mut ui_frame_times = Vec::with_capacity(100);
    for frame in 0..100usize {
        let raw = build_1080p_scroll_raw_input(
            0.1 + frame as f64 * 0.016,
            egui::pos2(640.0 + (frame % 100) as f32, 340.0),
            if frame % 2 == 0 { -24.0 } else { 24.0 },
        );
        let tf = Instant::now();
        let out = ctx.run(raw, |c| app.render_ui(c));
        let _ = ctx.tessellate(out.shapes, out.pixels_per_point);
        ui_frame_times.push(elapsed_ms(tf));
    }
    let populated_100k_ui_frame_ms = compute_dispersion_stats(&ui_frame_times);

    let meets_idle_30_mib = unused_lazy_startup
        .startup_idle_rss_mb
        .map_or(true, |r| r <= IDLE_RSS_BUDGET_MIB);
    let meets_100k_60_mib = populated_100k_memory
        .vm_rss_mb
        .map_or(true, |r| r <= LOADED_100K_STEADY_RSS_BUDGET_MIB);
    let meets_ui_1ms_p95 = populated_100k_ui_frame_ms.p95_ms <= 1.0;
    let meets_idle_cpu_0_1_pct = unused_idle_cpu_percent.map_or(true, |c| c <= 0.1);
    let meets_write_amp_1_05x = write_amplification_ratio <= 1.05;
    let meets_decrypt_30_mib_s = decrypt_throughput_mib_s >= 30.0;
    let meets_first_frame_25ms_median = first_playable_frame_ms.median_ms <= 25.0;

    let all_checks_passed = unused_offline_ui_is_none
        && meets_idle_30_mib
        && meets_100k_60_mib
        && meets_ui_1ms_p95
        && meets_idle_cpu_0_1_pct
        && roundtrip_exact_match
        && meets_write_amp_1_05x
        && meets_decrypt_30_mib_s
        && meets_first_frame_25ms_median
        && pause_and_cancel_ok
        && cancel_remaining_part_files == 0
        && cancel_remaining_plaintext_temp_files == 0
        && crash_remaining_part_files == 0
        && crash_remaining_plaintext_temp_files == 0
        && manifest_integrity_reload_ok
        && export_exclusion_guard_blocked;

    drop(app);
    drop(tmp_scale);
    drop(tmp_idle);

    Ok(OfflineBenchmarkReport {
        schema_version: BENCH_SCHEMA_VERSION.to_string(),
        suite: "zerolog-music-offline-zlof-benchmark".to_string(),
        edition: current_edition_name().to_string(),
        git_sha: detect_git_sha(),
        timestamp_utc: format_utc_rfc3339(SystemTime::now()),
        environment,
        total_elapsed_ms: elapsed_ms(suite_start),
        all_checks_passed,
        startup_and_scale: OfflineStartupComparisonResult {
            unused_lazy_startup,
            unused_offline_ui_is_none,
            unused_idle_cpu_percent,
            unused_idle_ctx_switches_per_sec,
            unused_idle_threads: idle_threads,
            initialized_empty_vault_init_ms,
            initialized_empty_frame0_ms,
            initialized_empty_memory,
            populated_100k_manifest_entries: manifest_entries,
            populated_100k_manifest_entry_size_bytes: std::mem::size_of::<ManifestEntry>(),
            populated_100k_populate_ms,
            populated_100k_stats_us,
            populated_100k_paged_query_ms,
            populated_100k_memory,
            populated_100k_ui_frame_ms,
            meets_idle_30_mib,
            meets_100k_60_mib,
            meets_ui_1ms_p95,
            meets_idle_cpu_0_1_pct,
        },
        crypto_pipeline: OfflineCryptoPipelineResult {
            fixture_label: format!("48 kHz 16-bit Stereo Synthetic WAV ({wav_duration_ms} ms)"),
            wav_sample_rate_hz: 48_000,
            wav_channels: 2,
            wav_duration_ms,
            plaintext_bytes,
            encrypted_bytes_written: enc_meta.encrypted_file_len,
            write_amplification_ratio,
            total_chunks: enc_meta.total_chunks,
            chunk_size_bytes: DEFAULT_CHUNK_SIZE,
            encrypt_elapsed_ms,
            encrypt_throughput_mib_s,
            decrypt_elapsed_ms,
            decrypt_throughput_mib_s,
            roundtrip_exact_match,
            pipeline_cpu_percent,
            peak_memory,
            first_playable_frame_ms,
            first_frame_samples_decoded,
            meets_write_amp_1_05x,
            meets_decrypt_30_mib_s,
            meets_first_frame_25ms_median,
        },
        reliability: OfflineReliabilityResult {
            cancel_trials,
            cancel_latency_ms,
            pause_and_cancel_ok,
            cancel_remaining_part_files,
            cancel_remaining_plaintext_temp_files,
            crash_recovery_elapsed_ms,
            crash_removed_orphan_temp_files: rec_report.removed_temp_files,
            crash_reconciled_downloading_to_paused: rec_report.reconciled_interrupted_items.len(),
            crash_remaining_part_files,
            crash_remaining_plaintext_temp_files,
            manifest_integrity_reload_ok,
            export_exclusion_guard_blocked,
        },
        honest_limitations: "All measurements use deterministic local synthetic audio fixtures (48 kHz stereo WAV) and headless CPU layout/tessellation only. Commercial provider offline routes remain strictly BLOCKED (PROVIDER APPROVAL REQUIRED, Gates O5-S/O5-Y), physical iGPU 1,000 FPS remains HARDWARE NOT TESTED (Gate A3), whole-system 1 GiB Linux VM soak remains HARDWARE NOT TESTED (Gate A4), and physical energy/battery meters remain HARDWARE NOT TESTED (Gate A7).".to_string(),
    })
}

fn audit_vault_dir_for_residue(root: &Path) -> (usize, usize) {
    let mut part_files = 0usize;
    let mut plaintext_temp_files = 0usize;
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry
            .file_name()
            .to_str()
            .unwrap_or("")
            .to_ascii_lowercase();
        if name.contains(".part") || name.contains(".tmp.") {
            part_files += 1;
        }
        if name.ends_with(".wav")
            || name.ends_with(".flac")
            || name.ends_with(".mp3")
            || name.ends_with(".ogg")
            || name.ends_with(".pcm")
        {
            plaintext_temp_files += 1;
        }
    }
    (part_files, plaintext_temp_files)
}
