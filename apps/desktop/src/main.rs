//! Entry point and CLI/GUI launcher for ZeroLog Native Music Player
//! (`native-music-player`, 100% MIT License).
//!
//! Compile-time Edition Isolation:
//! - `edition-core`: Local files (+ optional `synthetic-mock`) ONLY — ZERO Spotify/YouTube/bridge.
//! - `edition-youtube-proposal`: Local + YouTube Data API v3 + visible IFrame ONLY — ZERO Spotify.
//! - `edition-spotify-proposal`: Local + Spotify Web API/Connect ONLY — ZERO YouTube/IFrame/Edge.
//! - `edition-multi-gated` (default): Local + Radio + gated UI; Spotify live API requires
//!   explicit `spotify-approved-combined` attestation per Spotify Policy III.5.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

// ============================================================================
// Compile-Time Mutual-Exclusion Guards (Auditable Edition Isolation)
// ============================================================================

#[cfg(all(
    feature = "edition-core",
    any(
        feature = "edition-youtube-proposal",
        feature = "edition-spotify-proposal",
        feature = "edition-multi-gated",
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live",
        feature = "spotify-approved-combined",
        feature = "transfer-cloud",
    )
))]
compile_error!(
    "edition-core prohibits all commercial providers and other edition features. Build with `--no-default-features --features edition-core`."
);

#[cfg(all(
    feature = "edition-youtube-proposal",
    any(
        feature = "edition-spotify-proposal",
        feature = "edition-multi-gated",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live",
        feature = "spotify-approved-combined",
    )
))]
compile_error!(
    "edition-youtube-proposal prohibits any Spotify feature or multi-service edition. Build with `--no-default-features --features edition-youtube-proposal`."
);

#[cfg(all(
    feature = "edition-spotify-proposal",
    any(
        feature = "edition-youtube-proposal",
        feature = "edition-multi-gated",
        feature = "provider-youtube",
        feature = "multi-service",
    )
))]
compile_error!(
    "edition-spotify-proposal prohibits YouTube/IFrame and multi-service features (Spotify Policy III.5). Build with `--no-default-features --features edition-spotify-proposal`."
);

#[cfg(all(
    feature = "provider-spotify-live",
    any(
        feature = "provider-youtube",
        feature = "multi-service",
        feature = "edition-multi-gated"
    ),
    not(feature = "spotify-approved-combined")
))]
compile_error!(
    "Spotify live Web API/Connect cannot be combined with multi-service or YouTube without explicit written approval (`spotify-approved-combined`)."
);

mod app;
mod artwork;
mod benchmarks;
mod connectors;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
mod local_bridge;
mod offline_ui;
mod theme;
mod transfer_ui;
mod ui_desktop;
mod widgets;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use clap::Parser;
use nmp_audio::{supported_codecs, AudioDeviceInfo, AudioOutputBackend};
use nmp_core::{
    AccountStatus, CapabilitySet, MultiServicePolicy, PlaybackBackend, PolicyGate, PolicyStatus,
    ProviderId,
};
use nmp_gpu::{
    enumerate_wgpu_adapters, select_best_adapter, AdapterInfoSummary, GpuDiagnostics,
    GpuPreference, RepaintPolicy, TextureCache,
};
use nmp_platform::{PlatformError, SingleInstanceGuard};
use nmp_providers::ProviderRegistry;
use nmp_storage::{AppSettings, Storage};
use serde::Serialize;

use crate::app::{
    current_edition_name, parse_gpu_preference, DesktopAudioOutput, NativeMusicPlayerApp,
};

const APP_NAME: &str = "ZeroLog Native Music Player";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Command-line options for ZeroLog Native Music Player.
#[derive(Parser, Debug)]
#[command(
    name = "native-music-player",
    version,
    about = "Fast, native, MIT-licensed desktop music player (egui/eframe, wgpu iGPU-preferred, Symphonia). Zero telemetry."
)]
struct Cli {
    /// Print structured JSON runtime diagnostics (GPU, audio, storage, edition, features) and exit.
    #[arg(long)]
    diagnostics: bool,

    /// Print the static capability and compliance policy matrix for this edition as JSON and exit.
    #[arg(long)]
    print_capabilities: bool,

    /// Execute the deterministic 10,000-track headless benchmark suite and print measured timings.
    #[arg(long = "bench-10k")]
    bench_10k: bool,

    /// Execute the Section 3.3 reproducible benchmark suite (startup, 100k UI, RAM, all-thread wakeups, bootstrap CI).
    #[arg(long = "bench-full")]
    bench_full: bool,

    /// Execute the 100,000-track native transfer format (JSON/CSV/M3U8), local matcher, and 250-item precision benchmark.
    #[arg(long = "bench-transfer-100k")]
    bench_transfer_100k: bool,

    /// Execute the sustained 5,000-frame uncapped CPU scene throughput benchmark @ 1920x1080 with 100k tracks loaded.
    #[arg(long = "bench-1000fps-cpu")]
    bench_1000fps_cpu: bool,

    /// Execute the offline playback & encrypted ZLOF vault benchmark suite (lazy startup vs 100k manifest, AES-256-GCM throughput, first playable frame, cancel/crash recovery).
    #[arg(long = "bench-offline")]
    bench_offline: bool,

    /// Execute the laptop/device validation package (redacted device-info.json, benchmark-summary.md, raw-timings.json, validation-status.json).
    #[arg(long = "validate-device")]
    validate_device: bool,

    /// Internal/harness fast probe: initialize app + fonts + render Frame 0, print JSON and exit.
    #[arg(long = "bench-startup-frame")]
    bench_startup_frame: bool,

    /// Number of warm startup trials for `--bench-full` (default: 30).
    #[arg(long = "trials", default_value_t = benchmarks::DEFAULT_TRIALS)]
    trials: usize,

    /// Scale library track count for `--bench-full` (default: 100000, in addition to 10k baseline).
    #[arg(long = "tracks", default_value_t = benchmarks::DEFAULT_SCALE_TRACKS)]
    tracks: usize,

    /// Optional directory to write BOTH JSON and Markdown artifacts from a single `--bench-full` run.
    #[arg(long = "out-dir", value_name = "DIR")]
    out_dir: Option<PathBuf>,

    /// Profile label recorded in `--bench-full` output (e.g. `standard`, `low-end-2core`).
    #[arg(long = "profile-label", default_value = "standard")]
    profile_label: String,

    /// Output format for `--bench-full`: `both`, `json`, or `markdown`.
    #[arg(long = "format", default_value = "both")]
    format: String,

    /// Optional local music directory to scan on desktop startup.
    #[arg(long, value_name = "DIR")]
    music_dir: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
struct DiagnosticsReport {
    app: &'static str,
    version: &'static str,
    edition: &'static str,
    os: &'static str,
    arch: &'static str,
    telemetry: &'static str,
    telemetry_enabled: bool,
    startup_network_calls: u32,
    feature_flags: FeatureFlagsReport,
    power: PowerDiagnosticsReport,
    gpu: GpuDiagnosticsReport,
    audio: AudioDiagnosticsReport,
    storage: StorageDiagnosticsReport,
    providers: ProvidersDiagnosticsReport,
}

#[derive(Debug, Serialize)]
struct FeatureFlagsReport {
    edition: &'static str,
    edition_core: bool,
    edition_youtube_proposal: bool,
    edition_spotify_proposal: bool,
    edition_multi_gated: bool,
    synthetic_mock: bool,
    bench_fixtures: bool,
    transfer_cloud: bool,
    multi_service: bool,
    spotify_standalone: bool,
    spotify_approved_combined: bool,
    cpal_output: bool,
    os_keyring: bool,
}

#[derive(Debug, Serialize)]
struct PowerDiagnosticsReport {
    default_profile: &'static str,
    effective_profile: &'static str,
    memory_tier: &'static str,
    power_source: &'static str,
    total_ram_mib: u64,
    available_ram_mib: u64,
    logical_cpu_cores: usize,
    artwork_gpu_cache_mib: u32,
    static_idle_wait: bool,
    perf_hud_default_enabled: bool,
}

#[derive(Debug, Serialize)]
struct GpuDiagnosticsReport {
    preference: &'static str,
    wgpu_power_preference: &'static str,
    low_power_igpu_preferred: bool,
    selected_adapter: Option<AdapterInfoSummary>,
    available_adapter_count: usize,
    diagnostics: GpuDiagnostics,
}

#[derive(Debug, Serialize)]
struct AudioDiagnosticsReport {
    backend: String,
    status: &'static str,
    device_count: usize,
    devices: Vec<AudioDeviceInfo>,
    supported_codecs: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct StorageDiagnosticsReport {
    engine: &'static str,
    status: &'static str,
    schema_version: Option<i64>,
    default_db_path: String,
    cover_cache_max_bytes: usize,
    cover_cache_max_item_bytes: usize,
}

#[derive(Debug, Serialize)]
struct ProvidersDiagnosticsReport {
    registered_count: usize,
    canonical_total: usize,
    registered: Vec<&'static str>,
    spotify_standalone_build: bool,
    spotify_approved_combined_build: bool,
}

#[derive(Debug, Serialize)]
struct CapabilityMatrixReport {
    app: &'static str,
    version: &'static str,
    edition: &'static str,
    telemetry_enabled: bool,
    total_providers: usize,
    compiled_providers: usize,
    spotify_standalone_build: bool,
    spotify_approved_combined_build: bool,
    providers: Vec<ProviderCapabilityEntry>,
}

#[derive(Debug, Serialize)]
struct ProviderCapabilityEntry {
    id: &'static str,
    display_name: &'static str,
    compiled_in: bool,
    account_status: AccountStatus,
    capabilities: CapabilitySet,
    policy_gate: PolicyGate,
    in_app_playback_allowed: bool,
    dsp_allowed: bool,
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    if cli.diagnostics {
        let report = build_diagnostics_report();
        let json = serde_json::to_string_pretty(&report)
            .context("failed to serialize diagnostics JSON")?;
        println!("{json}");
        return Ok(());
    }

    if cli.print_capabilities {
        let matrix = build_capabilities_matrix();
        let json = serde_json::to_string_pretty(&matrix)
            .context("failed to serialize capabilities matrix JSON")?;
        println!("{json}");
        return Ok(());
    }

    if cli.bench_startup_frame {
        let probe = benchmarks::run_startup_frame_probe()?;
        println!(
            "{}",
            serde_json::to_string(&probe).context("serialize startup probe JSON")?
        );
        return Ok(());
    }

    if cli.bench_full {
        let report = benchmarks::run_bench_full(&cli.profile_label, cli.trials, cli.tracks)?;
        if let Some(out_dir) = &cli.out_dir {
            let (json_path, md_path) = report.write_artifacts(out_dir)?;
            eprintln!(
                "Wrote single-run Section 3.3 artifacts:\n  JSON: {}\n  MD:   {}",
                json_path.display(),
                md_path.display()
            );
        }
        match cli.format.as_str() {
            "json" => println!("{}", report.format_json_pretty()?),
            "markdown" => println!("{}", report.format_markdown()),
            _ => {
                println!("{}", report.format_json_pretty()?);
                println!();
                println!("{}", report.format_markdown());
            }
        }
        if !report.all_checks_passed {
            bail!("one or more full benchmark checks failed");
        }
        return Ok(());
    }

    if cli.bench_10k {
        let report = benchmarks::run_bench_10k()?;
        let json = report.format_json_pretty()?;
        println!("{json}");
        println!();
        println!("{}", report.format_markdown());
        if !report.all_checks_passed {
            bail!("one or more 10k benchmark invariants failed");
        }
        return Ok(());
    }

    if cli.bench_transfer_100k {
        let report = benchmarks::run_bench_transfer_100k()?;
        if let Some(out_dir) = &cli.out_dir {
            let (json_path, md_path) = report.write_artifacts(out_dir)?;
            eprintln!(
                "Wrote 100k transfer benchmark artifacts:\n  JSON: {}\n  MD:   {}",
                json_path.display(),
                md_path.display()
            );
        }
        match cli.format.as_str() {
            "json" => println!("{}", report.format_json_pretty()?),
            "markdown" => println!("{}", report.format_markdown()),
            _ => {
                println!("{}", report.format_json_pretty()?);
                println!();
                println!("{}", report.format_markdown());
            }
        }
        if !report.all_checks_passed {
            bail!("one or more 100k transfer benchmark budgets failed");
        }
        return Ok(());
    }

    if cli.validate_device {
        let out_dir = cli
            .out_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("device-validation-output"));
        let bundle = benchmarks::run_validate_device(&out_dir, cli.trials, cli.tracks)?;
        eprintln!(
            "Wrote device validation package to {} ({} files):\n{}",
            out_dir.display(),
            bundle.written_files.len(),
            bundle
                .written_files
                .iter()
                .map(|p| format!("  - {}", p.display()))
                .collect::<Vec<_>>()
                .join("\n")
        );
        match cli.format.as_str() {
            "json" => println!(
                "{}",
                serde_json::to_string_pretty(&bundle.status)
                    .context("serialize validation-status JSON")?
            ),
            "markdown" => println!("{}", bundle.summary_markdown),
            _ => {
                println!("{}", bundle.summary_markdown);
                println!();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&bundle.status)
                        .context("serialize validation-status JSON")?
                );
            }
        }
        if !bundle.status.all_checks_passed {
            bail!("one or more device validation checks failed");
        }
        return Ok(());
    }

    if cli.bench_1000fps_cpu {
        let report = benchmarks::run_bench_1000fps_cpu()?;
        if let Some(out_dir) = &cli.out_dir {
            let (json_path, md_path) = report.write_artifacts(out_dir)?;
            eprintln!(
                "Wrote 1000fps CPU throughput benchmark artifacts:\n  JSON: {}\n  MD:   {}",
                json_path.display(),
                md_path.display()
            );
        }
        match cli.format.as_str() {
            "json" => println!("{}", report.format_json_pretty()?),
            "markdown" => println!("{}", report.format_markdown()),
            _ => {
                println!("{}", report.format_json_pretty()?);
                println!();
                println!("{}", report.format_markdown());
            }
        }
        return Ok(());
    }

    if cli.bench_offline {
        let report = benchmarks::run_bench_offline(&cli.profile_label, cli.trials)?;
        if let Some(out_dir) = &cli.out_dir {
            let (json_path, md_path) = report.write_artifacts(out_dir)?;
            eprintln!(
                "Wrote offline benchmark artifacts:\n  JSON: {}\n  MD:   {}",
                json_path.display(),
                md_path.display()
            );
        }
        match cli.format.as_str() {
            "json" => println!("{}", report.format_json_pretty()?),
            "markdown" => println!("{}", report.format_markdown()),
            _ => {
                println!("{}", report.format_json_pretty()?);
                println!();
                println!("{}", report.format_markdown());
            }
        }
        if !report.all_checks_passed {
            bail!("one or more offline benchmark checks failed");
        }
        return Ok(());
    }

    launch_desktop_gui(cli.music_dir)
}

fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Builds the edition-accurate static `ProviderRegistry` so stripped editions
/// never link or register excluded commercial providers.
fn build_edition_provider_registry() -> ProviderRegistry {
    #[cfg(feature = "edition-multi-gated")]
    {
        ProviderRegistry::with_default_providers()
    }
    #[cfg(not(feature = "edition-multi-gated"))]
    {
        let mut reg = ProviderRegistry::new();
        reg.register(Arc::new(nmp_providers::local::LocalProvider::new_default()));
        reg.register(Arc::new(nmp_providers::radio::RadioProvider::new_default()));
        #[cfg(feature = "provider-youtube")]
        reg.register(Arc::new(
            nmp_providers::youtube::YouTubeMusicProvider::new_default(),
        ));
        #[cfg(feature = "provider-spotify-live")]
        reg.register(Arc::new(
            nmp_providers::spotify::SpotifyProvider::new_default(),
        ));
        reg
    }
}

/// Resolves the OS-appropriate persistent SQLite database path without creating files.
fn default_database_path() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(xdg_data) = std::env::var_os("XDG_DATA_HOME") {
            if !xdg_data.is_empty() {
                return PathBuf::from(xdg_data)
                    .join("zerolog-native-music-player")
                    .join("library.db");
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("zerolog-native-music-player")
                    .join("library.db");
            }
        }
    }

    #[cfg(windows)]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
            if !local_app_data.is_empty() {
                return PathBuf::from(local_app_data)
                    .join("ZeroLog")
                    .join("NativeMusicPlayer")
                    .join("library.db");
            }
        }
    }

    std::env::temp_dir()
        .join("zerolog-native-music-player")
        .join("library.db")
}

fn build_diagnostics_report() -> DiagnosticsReport {
    let gpu_pref = GpuPreference::Auto;
    let adapters = enumerate_wgpu_adapters();
    let texture_cache = TextureCache::default();
    let repaint_policy = RepaintPolicy::new();
    let gpu_diag =
        GpuDiagnostics::from_components(gpu_pref, adapters, &texture_cache, &repaint_policy);

    let power_pref_label = match gpu_pref.wgpu_power_preference() {
        wgpu::PowerPreference::LowPower => "LowPower",
        wgpu::PowerPreference::HighPerformance => "HighPerformance",
        wgpu::PowerPreference::None => "None",
    };

    let audio_output = DesktopAudioOutput::default_for_desktop();
    let (audio_status, devices) = match audio_output.list_devices() {
        Ok(list) => ("ok", list),
        Err(_) => ("degraded", Vec::new()),
    };

    let db_path = default_database_path();
    let (storage_status, schema_version, cover_max_bytes, cover_max_item_bytes) =
        match Storage::open_in_memory() {
            Ok(store) => {
                let policy = store.cover_policy();
                let version = store.schema_version().ok();
                ("ok", version, policy.max_total_bytes, policy.max_item_bytes)
            }
            Err(_) => ("error", None, 0, 0),
        };

    let registry = build_edition_provider_registry();
    let registered: Vec<&'static str> = registry
        .provider_ids()
        .into_iter()
        .map(|id| id.as_str())
        .collect();

    let sys_caps = music_power::SystemCapabilities::detect();
    let power_budget =
        music_power::ResourceBudget::compute(music_power::PerformanceProfile::Automatic, &sys_caps);

    DiagnosticsReport {
        app: APP_NAME,
        version: APP_VERSION,
        edition: current_edition_name(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        telemetry: "disabled",
        telemetry_enabled: false,
        startup_network_calls: 0,
        feature_flags: FeatureFlagsReport {
            edition: current_edition_name(),
            edition_core: cfg!(feature = "edition-core"),
            edition_youtube_proposal: cfg!(feature = "edition-youtube-proposal"),
            edition_spotify_proposal: cfg!(feature = "edition-spotify-proposal"),
            edition_multi_gated: cfg!(feature = "edition-multi-gated"),
            synthetic_mock: cfg!(feature = "synthetic-mock"),
            bench_fixtures: cfg!(feature = "bench-fixtures"),
            transfer_cloud: cfg!(feature = "transfer-cloud"),
            multi_service: cfg!(feature = "multi-service"),
            spotify_standalone: cfg!(feature = "spotify-standalone"),
            spotify_approved_combined: cfg!(feature = "spotify-approved-combined"),
            cpal_output: cfg!(feature = "cpal-output"),
            os_keyring: cfg!(feature = "os-keyring"),
        },
        power: PowerDiagnosticsReport {
            default_profile: music_power::PerformanceProfile::Automatic.as_str(),
            effective_profile: power_budget.effective_profile.as_str(),
            memory_tier: sys_caps.memory_tier.as_str(),
            power_source: sys_caps.power_source.as_str(),
            total_ram_mib: sys_caps.total_ram_mib,
            available_ram_mib: sys_caps.available_ram_mib,
            logical_cpu_cores: sys_caps.logical_cpu_cores,
            artwork_gpu_cache_mib: power_budget.artwork_gpu_cache_mib,
            static_idle_wait: power_budget.static_idle_wait,
            perf_hud_default_enabled: false,
        },
        gpu: GpuDiagnosticsReport {
            preference: gpu_pref.as_str(),
            wgpu_power_preference: power_pref_label,
            low_power_igpu_preferred: matches!(
                gpu_pref.wgpu_power_preference(),
                wgpu::PowerPreference::LowPower
            ),
            selected_adapter: gpu_diag.selected_adapter.clone(),
            available_adapter_count: gpu_diag.available_adapters.len(),
            diagnostics: gpu_diag,
        },
        audio: AudioDiagnosticsReport {
            backend: audio_output.name().to_string(),
            status: audio_status,
            device_count: devices.len(),
            devices,
            supported_codecs: supported_codecs().to_vec(),
        },
        storage: StorageDiagnosticsReport {
            engine: "sqlite",
            status: storage_status,
            schema_version,
            default_db_path: db_path.display().to_string(),
            cover_cache_max_bytes: cover_max_bytes,
            cover_cache_max_item_bytes: cover_max_item_bytes,
        },
        providers: ProvidersDiagnosticsReport {
            registered_count: registry.len(),
            canonical_total: ProviderId::all().len(),
            registered,
            spotify_standalone_build: ProviderRegistry::is_spotify_standalone_build(),
            spotify_approved_combined_build: ProviderRegistry::is_spotify_approved_combined_build(),
        },
    }
}

fn build_capabilities_matrix() -> CapabilityMatrixReport {
    let registry = build_edition_provider_registry();
    let ids: Vec<ProviderId> = {
        #[cfg(feature = "edition-multi-gated")]
        {
            ProviderId::all().to_vec()
        }
        #[cfg(not(feature = "edition-multi-gated"))]
        {
            registry.provider_ids()
        }
    };
    let mut providers = Vec::with_capacity(ids.len());

    for id in ids {
        if let Some(provider) = registry.get(id) {
            let capabilities = provider.capabilities();
            let policy_gate = provider.policy_gate();
            let account_status = provider.account_status();
            let in_app_playback_allowed = !policy_gate.is_blocked()
                && policy_gate.status != PolicyStatus::ExternalOnly
                && !matches!(
                    capabilities.playback_backend,
                    PlaybackBackend::Unavailable | PlaybackBackend::ExternalLink
                );
            let dsp_allowed = capabilities.dsp_allowed
                && MultiServicePolicy::can_apply_dsp(&policy_gate, capabilities.playback_backend);

            providers.push(ProviderCapabilityEntry {
                id: id.as_str(),
                display_name: id.display_name(),
                compiled_in: true,
                account_status,
                capabilities,
                policy_gate,
                in_app_playback_allowed,
                dsp_allowed,
            });
        } else {
            let policy_gate = PolicyGate::default_for(id);
            let capabilities = CapabilitySet::default();
            providers.push(ProviderCapabilityEntry {
                id: id.as_str(),
                display_name: id.display_name(),
                compiled_in: false,
                account_status: AccountStatus::Disconnected,
                capabilities,
                policy_gate,
                in_app_playback_allowed: false,
                dsp_allowed: false,
            });
        }
    }

    CapabilityMatrixReport {
        app: APP_NAME,
        version: APP_VERSION,
        edition: current_edition_name(),
        telemetry_enabled: false,
        total_providers: providers.len(),
        compiled_providers: registry.len(),
        spotify_standalone_build: ProviderRegistry::is_spotify_standalone_build(),
        spotify_approved_combined_build: ProviderRegistry::is_spotify_approved_combined_build(),
        providers,
    }
}

fn build_igpu_adapter_selector(pref: GpuPreference) -> egui_wgpu::NativeAdapterSelectorMethod {
    Arc::new(
        move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
            if adapters.is_empty() {
                return Err("no wgpu graphics adapters discovered on this system".to_string());
            }

            let compatible: Vec<&wgpu::Adapter> = if let Some(surf) = surface {
                let supported: Vec<&wgpu::Adapter> = adapters
                    .iter()
                    .filter(|adapter| !surf.get_capabilities(adapter).formats.is_empty())
                    .collect();
                if supported.is_empty() {
                    adapters.iter().collect()
                } else {
                    supported
                }
            } else {
                adapters.iter().collect()
            };

            let summaries: Vec<AdapterInfoSummary> = compatible
                .iter()
                .map(|adapter| AdapterInfoSummary::from(adapter.get_info()))
                .collect();

            let selected_idx = select_best_adapter(&summaries, pref).unwrap_or(0);
            compatible
                .get(selected_idx)
                .map(|adapter| (*adapter).clone())
                .ok_or_else(|| "failed to select compatible wgpu adapter".to_string())
        },
    )
}

fn build_wgpu_configuration(pref: GpuPreference) -> egui_wgpu::WgpuConfiguration {
    egui_wgpu::WgpuConfiguration {
        wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(egui_wgpu::WgpuSetupCreateNew {
            power_preference: pref.wgpu_power_preference(),
            native_adapter_selector: Some(build_igpu_adapter_selector(pref)),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn launch_desktop_gui(initial_music_dir: Option<PathBuf>) -> Result<()> {
    init_logging();

    let single_instance = match SingleInstanceGuard::acquire_default() {
        Ok(guard) => Some(guard),
        Err(PlatformError::AlreadyRunning { path, pid }) => {
            bail!(
                "ZeroLog Native Music Player is already running (pid: {pid:?}, lockfile: {})",
                path.display()
            );
        }
        Err(err) => {
            tracing::warn!(
                error = %err,
                "single-instance lockfile unavailable; continuing startup"
            );
            None
        }
    };

    let db_path = default_database_path();
    let storage = match Storage::open(&db_path) {
        Ok(store) => store,
        Err(err) => {
            tracing::warn!(
                path = %db_path.display(),
                error = %err,
                "failed to open persistent SQLite storage; falling back to in-memory database"
            );
            Storage::open_in_memory().context("failed to initialize fallback SQLite storage")?
        }
    };

    let settings = storage
        .load_settings()
        .unwrap_or_else(|_| AppSettings::default());
    let gpu_pref = parse_gpu_preference(&settings.gpu_preference);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_inner_size([settings.window_width, settings.window_height])
            .with_min_inner_size([512.0, 300.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_configuration(gpu_pref),
        ..Default::default()
    };

    tracing::info!(
        version = APP_VERSION,
        edition = current_edition_name(),
        gpu_preference = gpu_pref.as_str(),
        power_preference = ?gpu_pref.wgpu_power_preference(),
        db_path = %db_path.display(),
        "launching ZeroLog Native Music Player desktop shell (zero telemetry, zero startup network)"
    );

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| {
            // Fonts are installed once inside `NativeMusicPlayerApp::new` (no duplicate install!)
            let app = NativeMusicPlayerApp::new(cc, storage, single_instance, initial_music_dir)
                .map_err(|err| -> Box<dyn std::error::Error + Send + Sync> { err.into() })?;
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| anyhow!("failed to run desktop GUI shell: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_parses_headless_and_section33_benchmark_flags() {
        let diag = Cli::try_parse_from(["native-music-player", "--diagnostics"])
            .expect("parse --diagnostics");
        assert!(diag.diagnostics);
        assert!(!diag.print_capabilities);
        assert!(!diag.bench_10k);

        let caps = Cli::try_parse_from(["native-music-player", "--print-capabilities"])
            .expect("parse --print-capabilities");
        assert!(caps.print_capabilities);

        let bench = Cli::try_parse_from([
            "native-music-player",
            "--bench-full",
            "--trials",
            "30",
            "--tracks",
            "100000",
            "--out-dir",
            "/tmp/bench-out",
        ])
        .expect("parse --bench-full flags");
        assert!(bench.bench_full);
        assert_eq!(bench.trials, 30);
        assert_eq!(bench.tracks, 100_000);
        assert_eq!(bench.out_dir, Some(PathBuf::from("/tmp/bench-out")));

        let gui = Cli::try_parse_from(["native-music-player", "--music-dir", "/tmp/music"])
            .expect("parse --music-dir");
        assert_eq!(gui.music_dir, Some(PathBuf::from("/tmp/music")));

        let transfer_bench = Cli::try_parse_from(["native-music-player", "--bench-transfer-100k"])
            .expect("parse --bench-transfer-100k");
        assert!(transfer_bench.bench_transfer_100k);

        let fps_bench = Cli::try_parse_from(["native-music-player", "--bench-1000fps-cpu"])
            .expect("parse --bench-1000fps-cpu");
        assert!(fps_bench.bench_1000fps_cpu);

        let val_dev = Cli::try_parse_from([
            "native-music-player",
            "--validate-device",
            "--out-dir",
            "/tmp/device-val",
        ])
        .expect("parse --validate-device --out-dir");
        assert!(val_dev.validate_device);
        assert_eq!(val_dev.out_dir, Some(PathBuf::from("/tmp/device-val")));
    }

    #[test]
    fn diagnostics_report_is_valid_json_with_telemetry_disabled_and_igpu_preferred() {
        let report = build_diagnostics_report();
        assert_eq!(report.telemetry, "disabled");
        assert!(!report.telemetry_enabled);
        assert_eq!(report.startup_network_calls, 0);
        assert!(report.gpu.low_power_igpu_preferred);
        assert_eq!(report.gpu.wgpu_power_preference, "LowPower");
        assert_eq!(report.storage.engine, "sqlite");
        assert_eq!(report.storage.status, "ok");

        let json = serde_json::to_string_pretty(&report).expect("serialize diagnostics");
        assert!(json.contains("\"telemetry\": \"disabled\""));
        assert!(json.contains("\"LowPower\""));
    }

    #[test]
    fn capabilities_matrix_honestly_reflects_compiled_edition() {
        let matrix = build_capabilities_matrix();
        assert!(!matrix.telemetry_enabled);
        assert!(matrix.providers.iter().any(|p| p.id == "local"));

        #[cfg(feature = "edition-multi-gated")]
        {
            assert_eq!(matrix.total_providers, 14);
            let ytm = matrix
                .providers
                .iter()
                .find(|p| p.id == "youtube_music")
                .expect("youtube_music entry");
            assert_eq!(ytm.policy_gate.status, PolicyStatus::Blocked);
            assert!(!ytm.in_app_playback_allowed);
            assert!(!ytm.dsp_allowed);

            let spotify = matrix
                .providers
                .iter()
                .find(|p| p.id == "spotify")
                .expect("spotify entry");
            assert_eq!(spotify.policy_gate.status, PolicyStatus::RequiresApproval);
            assert!(!spotify.dsp_allowed);
        }

        #[cfg(feature = "edition-core")]
        {
            assert_eq!(matrix.compiled_providers, 2);
            assert!(matrix
                .providers
                .iter()
                .all(|p| p.id == "local" || p.id == "radio"));
        }
    }
}
