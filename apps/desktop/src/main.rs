//! Entry point and CLI/GUI launcher for ZeroLog Native Music Player
//! (`native-music-player`, 100% MIT License).
//!
//! Supported headless CLI modes (zero display server, zero telemetry, zero startup network):
//! - `--diagnostics`: Print structured JSON diagnostics (version, iGPU-preferred `wgpu`
//!   adapter selection via `nmp-gpu`, audio backend, SQLite storage, provider count,
//!   feature flags, telemetry disabled).
//! - `--print-capabilities`: Print the complete 14-provider static capability and
//!   compliance policy matrix as structured JSON.
//! - `--bench-10k`: Run the deterministic 10,000-track SQLite, local search, audio DSP,
//!   provider-switch, and layout-switch benchmark suite from [`benchmarks`] and print real
//!   measured timings (JSON + Markdown summary).
//! - `--help` / `-h` and `--version` / `-V`: Standard CLI help and version output.
//!
//! Default invocation (no headless flags) launches the native `eframe` + `wgpu` desktop
//! shell ([`app::NativeMusicPlayerApp`]) configured for low-power integrated GPU
//! preference with safe hardware/software fallback.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod app;
mod artwork;
mod benchmarks;
mod connectors;
mod local_bridge;
mod theme;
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

use crate::app::{parse_gpu_preference, DesktopAudioOutput, NativeMusicPlayerApp};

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
    /// Print structured JSON runtime diagnostics (GPU, audio, storage, providers, features) and exit.
    #[arg(long)]
    diagnostics: bool,

    /// Print the full 14-provider static capability and compliance policy matrix as JSON and exit.
    #[arg(long)]
    print_capabilities: bool,

    /// Execute the real 10,000-track headless benchmark suite and print measured timings.
    #[arg(long = "bench-10k")]
    bench_10k: bool,

    /// Execute the comprehensive 7-metric reproducible benchmark suite (startup, input-to-render, RAM, CPU/GPU, power, 10k load, low-end readiness).
    #[arg(long = "bench-full")]
    bench_full: bool,

    /// Internal/harness fast probe: initialize app + fonts + render Frame 0, print JSON and exit.
    #[arg(long = "bench-startup-frame")]
    bench_startup_frame: bool,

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
    os: &'static str,
    arch: &'static str,
    telemetry: &'static str,
    telemetry_enabled: bool,
    startup_network_calls: u32,
    feature_flags: FeatureFlagsReport,
    gpu: GpuDiagnosticsReport,
    audio: AudioDiagnosticsReport,
    storage: StorageDiagnosticsReport,
    providers: ProvidersDiagnosticsReport,
}

#[derive(Debug, Serialize)]
struct FeatureFlagsReport {
    multi_service: bool,
    spotify_standalone: bool,
    spotify_approved_combined: bool,
    cpal_output: bool,
    os_keyring: bool,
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
        let report = benchmarks::run_bench_full(&cli.profile_label)?;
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

/// Builds the complete headless JSON diagnostics snapshot without requiring a display server
/// or making any network calls.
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

    let registry = ProviderRegistry::with_default_providers();
    let registered: Vec<&'static str> = registry
        .provider_ids()
        .into_iter()
        .map(|id| id.as_str())
        .collect();

    DiagnosticsReport {
        app: APP_NAME,
        version: APP_VERSION,
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        telemetry: "disabled",
        telemetry_enabled: false,
        startup_network_calls: 0,
        feature_flags: FeatureFlagsReport {
            multi_service: cfg!(feature = "multi-service"),
            spotify_standalone: cfg!(feature = "spotify-standalone"),
            spotify_approved_combined: cfg!(feature = "spotify-approved-combined"),
            cpal_output: cfg!(feature = "cpal-output"),
            os_keyring: cfg!(feature = "os-keyring"),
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

/// Builds the full 14-provider static capability and compliance policy matrix.
///
/// Honestly reports blocked providers (e.g., `YouTubeMusic` as `PolicyStatus::Blocked` /
/// `PlaybackBackend::Unavailable`) and approval-gated / isolated providers (e.g., `Spotify`
/// as `PolicyStatus::RequiresApproval` with multi-service mixing and DSP disabled under
/// the default `multi-service` build).
fn build_capabilities_matrix() -> CapabilityMatrixReport {
    let registry = ProviderRegistry::with_default_providers();
    let mut providers = Vec::with_capacity(ProviderId::all().len());

    for &id in ProviderId::all() {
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
        telemetry_enabled: false,
        total_providers: ProviderId::all().len(),
        compiled_providers: registry.len(),
        spotify_standalone_build: ProviderRegistry::is_spotify_standalone_build(),
        spotify_approved_combined_build: ProviderRegistry::is_spotify_approved_combined_build(),
        providers,
    }
}

/// Builds an [`egui_wgpu::NativeAdapterSelectorMethod`] that uses [`nmp_gpu::select_best_adapter`]
/// to prefer low-power integrated GPUs on native backends (DX12 / Vulkan / Metal) while
/// gracefully falling back to discrete, virtual, or software adapters when no iGPU is present.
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

/// Builds the `eframe` `wgpu` configuration using `nmp-gpu`'s low-power iGPU-first policy.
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
            .with_min_inner_size([840.0, 560.0]),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_configuration(gpu_pref),
        ..Default::default()
    };

    tracing::info!(
        version = APP_VERSION,
        gpu_preference = gpu_pref.as_str(),
        power_preference = ?gpu_pref.wgpu_power_preference(),
        db_path = %db_path.display(),
        "launching ZeroLog Native Music Player desktop shell (zero telemetry, zero startup network)"
    );

    eframe::run_native(
        APP_NAME,
        native_options,
        Box::new(move |cc| {
            theme::install_mobile_fonts(&cc.egui_ctx);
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
    fn cli_parses_headless_flags_and_music_dir() {
        let diag = Cli::try_parse_from(["native-music-player", "--diagnostics"])
            .expect("parse --diagnostics");
        assert!(diag.diagnostics);
        assert!(!diag.print_capabilities);
        assert!(!diag.bench_10k);

        let caps = Cli::try_parse_from(["native-music-player", "--print-capabilities"])
            .expect("parse --print-capabilities");
        assert!(caps.print_capabilities);

        let bench =
            Cli::try_parse_from(["native-music-player", "--bench-10k"]).expect("parse --bench-10k");
        assert!(bench.bench_10k);

        let gui = Cli::try_parse_from(["native-music-player", "--music-dir", "/tmp/music"])
            .expect("parse --music-dir");
        assert_eq!(gui.music_dir, Some(PathBuf::from("/tmp/music")));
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
        assert_eq!(report.providers.canonical_total, 14);

        let json = serde_json::to_string_pretty(&report).expect("serialize diagnostics");
        assert!(json.contains("\"telemetry\": \"disabled\""));
        assert!(json.contains("\"LowPower\""));
    }

    #[test]
    fn capabilities_matrix_covers_all_14_providers_honestly() {
        let matrix = build_capabilities_matrix();
        assert_eq!(matrix.total_providers, 14);
        assert_eq!(matrix.providers.len(), 14);
        assert!(!matrix.telemetry_enabled);

        let ytm = matrix
            .providers
            .iter()
            .find(|p| p.id == "youtube_music")
            .expect("youtube_music entry");
        assert_eq!(ytm.policy_gate.status, PolicyStatus::Blocked);
        assert_eq!(
            ytm.capabilities.playback_backend,
            PlaybackBackend::Unavailable
        );
        assert!(!ytm.in_app_playback_allowed);
        assert!(!ytm.dsp_allowed);

        let spotify = matrix
            .providers
            .iter()
            .find(|p| p.id == "spotify")
            .expect("spotify entry");
        assert_eq!(spotify.policy_gate.status, PolicyStatus::RequiresApproval);
        assert!(!spotify.dsp_allowed);
        if !ProviderRegistry::is_spotify_approved_combined_build() {
            assert!(!spotify.policy_gate.allows_multi_service_queue);
            assert!(!spotify.policy_gate.allows_multi_service_search);
        }

        let json = serde_json::to_string_pretty(&matrix).expect("serialize capabilities");
        assert!(json.contains("\"youtube_music\""));
        assert!(json.contains("\"spotify\""));
    }
}
