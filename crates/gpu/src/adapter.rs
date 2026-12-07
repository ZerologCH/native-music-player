//! Graphics adapter enumeration, iGPU-preferred selection, and GPU diagnostics.
//!
//! ZeroLog Native Music Player deliberately avoids waking discrete GPUs on
//! hybrid-graphics laptops and desktops. By default (`GpuPreference::Auto`),
//! adapter selection explicitly prefers an integrated GPU on a modern native
//! backend (DX12, Vulkan, or Metal) over discrete GPUs or OpenGL, and falls
//! back cleanly when no integrated GPU is present.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::repaint::RepaintPolicy;
use crate::texture_cache::TextureCache;

/// User-configurable GPU adapter preference.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GpuPreference {
    /// Automatically prefer an integrated GPU on a native backend, falling back
    /// safely to discrete, virtual, or software adapters if unavailable.
    #[default]
    Auto,
    /// Explicitly prefer an integrated GPU (low-power shared-memory GPU).
    Integrated,
    /// Prefer a discrete/high-performance GPU when available.
    HighPerformance,
    /// Prefer CPU/software rendering fallback (e.g. WARP, llvmpipe, SwiftShader).
    SoftwareFallback,
}

impl GpuPreference {
    /// Returns a stable machine-readable identifier for settings persistence.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Integrated => "integrated",
            Self::HighPerformance => "high_performance",
            Self::SoftwareFallback => "software_fallback",
        }
    }

    /// Returns a human-readable label for UI display.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Auto => "Auto (Prefer Integrated GPU)",
            Self::Integrated => "Integrated GPU (Low Power)",
            Self::HighPerformance => "High Performance (Discrete GPU)",
            Self::SoftwareFallback => "Software Fallback (CPU)",
        }
    }

    /// Returns all supported [`GpuPreference`] variants in display order.
    pub fn all() -> &'static [GpuPreference] {
        &[
            Self::Auto,
            Self::Integrated,
            Self::HighPerformance,
            Self::SoftwareFallback,
        ]
    }

    /// Maps this preference to the closest [`wgpu::PowerPreference`].
    pub fn wgpu_power_preference(&self) -> wgpu::PowerPreference {
        match self {
            Self::Auto | Self::Integrated | Self::SoftwareFallback => {
                wgpu::PowerPreference::LowPower
            }
            Self::HighPerformance => wgpu::PowerPreference::HighPerformance,
        }
    }

    /// Returns `true` when `wgpu` should request a software fallback adapter.
    pub fn force_fallback_adapter(&self) -> bool {
        matches!(self, Self::SoftwareFallback)
    }
}

impl fmt::Display for GpuPreference {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Classification of a graphics adapter's hardware kind.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeviceKind {
    /// Integrated GPU sharing memory with the CPU.
    IntegratedGpu,
    /// Discrete GPU with dedicated VRAM.
    DiscreteGpu,
    /// Virtualized or paravirtualized GPU.
    VirtualGpu,
    /// Software/CPU rasterizer (e.g. llvmpipe, WARP).
    Cpu,
    /// Unknown or other device classification.
    Other,
}

impl DeviceKind {
    /// Returns a stable machine-readable identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::IntegratedGpu => "integrated_gpu",
            Self::DiscreteGpu => "discrete_gpu",
            Self::VirtualGpu => "virtual_gpu",
            Self::Cpu => "cpu",
            Self::Other => "other",
        }
    }

    /// Returns a human-readable label.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::IntegratedGpu => "Integrated GPU",
            Self::DiscreteGpu => "Discrete GPU",
            Self::VirtualGpu => "Virtual GPU",
            Self::Cpu => "CPU / Software",
            Self::Other => "Other",
        }
    }
}

impl fmt::Display for DeviceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

impl From<wgpu::DeviceType> for DeviceKind {
    fn from(value: wgpu::DeviceType) -> Self {
        match value {
            wgpu::DeviceType::IntegratedGpu => Self::IntegratedGpu,
            wgpu::DeviceType::DiscreteGpu => Self::DiscreteGpu,
            wgpu::DeviceType::VirtualGpu => Self::VirtualGpu,
            wgpu::DeviceType::Cpu => Self::Cpu,
            wgpu::DeviceType::Other => Self::Other,
        }
    }
}

/// Graphics API backend reported for an adapter.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GraphicsBackend {
    /// DirectX 12 (Windows).
    Dx12,
    /// Vulkan (Linux, Windows, Android, MoltenVK).
    Vulkan,
    /// Apple Metal (macOS, iOS).
    Metal,
    /// OpenGL / OpenGL ES.
    Gl,
    /// WebGPU browser backend.
    BrowserWebGpu,
    /// Empty or unrecognized backend.
    Other,
}

impl GraphicsBackend {
    /// Returns a stable machine-readable identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Dx12 => "dx12",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
            Self::Gl => "gl",
            Self::BrowserWebGpu => "browser_webgpu",
            Self::Other => "other",
        }
    }

    /// Returns a human-readable backend name.
    pub fn display_name(&self) -> &'static str {
        match self {
            Self::Dx12 => "DirectX 12",
            Self::Vulkan => "Vulkan",
            Self::Metal => "Metal",
            Self::Gl => "OpenGL",
            Self::BrowserWebGpu => "WebGPU",
            Self::Other => "Other",
        }
    }
}

impl fmt::Display for GraphicsBackend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

impl From<wgpu::Backend> for GraphicsBackend {
    fn from(value: wgpu::Backend) -> Self {
        match value {
            wgpu::Backend::Dx12 => Self::Dx12,
            wgpu::Backend::Vulkan => Self::Vulkan,
            wgpu::Backend::Metal => Self::Metal,
            wgpu::Backend::Gl => Self::Gl,
            wgpu::Backend::BrowserWebGpu => Self::BrowserWebGpu,
            wgpu::Backend::Empty => Self::Other,
        }
    }
}

/// Serializable, backend-agnostic summary of a `wgpu` graphics adapter.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AdapterInfoSummary {
    /// Human-readable adapter name reported by the driver.
    pub name: String,
    /// Backend-specific vendor ID (typically PCI vendor ID).
    pub vendor_id: u32,
    /// Backend-specific device ID (typically PCI device ID).
    pub device_id: u32,
    /// Hardware classification of the adapter.
    pub device_kind: DeviceKind,
    /// Graphics API backend backing this adapter.
    pub backend: GraphicsBackend,
    /// Driver name (may be empty on some backends).
    pub driver: String,
    /// Driver version or additional driver metadata.
    pub driver_info: String,
}

impl AdapterInfoSummary {
    /// Formats a concise single-line summary suitable for logs and diagnostics UI.
    pub fn summary_line(&self) -> String {
        format!("{} ({}, {})", self.name, self.device_kind, self.backend)
    }
}

impl From<&wgpu::AdapterInfo> for AdapterInfoSummary {
    fn from(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            vendor_id: info.vendor,
            device_id: info.device,
            device_kind: DeviceKind::from(info.device_type),
            backend: GraphicsBackend::from(info.backend),
            driver: info.driver.clone(),
            driver_info: info.driver_info.clone(),
        }
    }
}

impl From<wgpu::AdapterInfo> for AdapterInfoSummary {
    fn from(info: wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name,
            vendor_id: info.vendor,
            device_id: info.device,
            device_kind: DeviceKind::from(info.device_type),
            backend: GraphicsBackend::from(info.backend),
            driver: info.driver,
            driver_info: info.driver_info,
        }
    }
}

/// Computes the primary device-kind priority rank (lower is better).
fn device_rank(kind: DeviceKind, pref: GpuPreference) -> u8 {
    match pref {
        GpuPreference::Auto | GpuPreference::Integrated => match kind {
            DeviceKind::IntegratedGpu => 0,
            DeviceKind::DiscreteGpu => 1,
            DeviceKind::VirtualGpu => 2,
            DeviceKind::Cpu => 3,
            DeviceKind::Other => 4,
        },
        GpuPreference::HighPerformance => match kind {
            DeviceKind::DiscreteGpu => 0,
            DeviceKind::IntegratedGpu => 1,
            DeviceKind::VirtualGpu => 2,
            DeviceKind::Cpu => 3,
            DeviceKind::Other => 4,
        },
        GpuPreference::SoftwareFallback => match kind {
            DeviceKind::Cpu => 0,
            DeviceKind::VirtualGpu => 1,
            DeviceKind::IntegratedGpu => 2,
            DeviceKind::DiscreteGpu => 3,
            DeviceKind::Other => 4,
        },
    }
}

/// Computes the secondary graphics backend priority rank (lower is better).
///
/// Modern native APIs (DX12, Vulkan, Metal) are always ranked strictly ahead of
/// OpenGL, WebGPU, and `Other`, with platform-native API prioritized first.
fn backend_rank(backend: GraphicsBackend) -> u8 {
    #[cfg(target_os = "windows")]
    {
        match backend {
            GraphicsBackend::Dx12 => 0,
            GraphicsBackend::Vulkan => 1,
            GraphicsBackend::Metal => 2,
            GraphicsBackend::BrowserWebGpu => 3,
            GraphicsBackend::Gl => 4,
            GraphicsBackend::Other => 5,
        }
    }

    #[cfg(target_os = "macos")]
    {
        match backend {
            GraphicsBackend::Metal => 0,
            GraphicsBackend::Vulkan => 1,
            GraphicsBackend::Dx12 => 2,
            GraphicsBackend::BrowserWebGpu => 3,
            GraphicsBackend::Gl => 4,
            GraphicsBackend::Other => 5,
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match backend {
            GraphicsBackend::Vulkan => 0,
            GraphicsBackend::Dx12 => 1,
            GraphicsBackend::Metal => 2,
            GraphicsBackend::BrowserWebGpu => 3,
            GraphicsBackend::Gl => 4,
            GraphicsBackend::Other => 5,
        }
    }
}

/// Selects the best adapter index from `adapters` according to `pref`.
///
/// Never blindly trusts adapter index `0`: every candidate is scored by
/// `(device_rank, backend_rank)` with deterministic tie-breaking (earlier index
/// wins exact ties).
///
/// - [`GpuPreference::Auto`] and [`GpuPreference::Integrated`] explicitly
///   prefer [`DeviceKind::IntegratedGpu`] over [`DeviceKind::DiscreteGpu`],
///   preferring DX12/Vulkan/Metal over GL, and fall back safely through
///   `DiscreteGpu -> VirtualGpu -> Cpu -> Other` so systems without an iGPU
///   never fail or enter a crash loop.
/// - [`GpuPreference::HighPerformance`] prefers
///   `DiscreteGpu -> IntegratedGpu -> VirtualGpu -> Cpu -> Other`.
/// - [`GpuPreference::SoftwareFallback`] prefers
///   `Cpu -> VirtualGpu -> IntegratedGpu -> DiscreteGpu -> Other`.
///
/// Returns `None` only when `adapters` is empty.
pub fn select_best_adapter(adapters: &[AdapterInfoSummary], pref: GpuPreference) -> Option<usize> {
    let mut best: Option<(usize, (u8, u8))> = None;

    for (idx, adapter) in adapters.iter().enumerate() {
        let rank = (
            device_rank(adapter.device_kind, pref),
            backend_rank(adapter.backend),
        );
        match best {
            None => best = Some((idx, rank)),
            Some((_, best_rank)) if rank < best_rank => best = Some((idx, rank)),
            Some(_) => {}
        }
    }

    if let Some((idx, _)) = best {
        tracing::debug!(
            preference = pref.as_str(),
            selected_index = idx,
            selected_name = %adapters[idx].name,
            device_kind = adapters[idx].device_kind.as_str(),
            backend = adapters[idx].backend.as_str(),
            "selected graphics adapter"
        );
        Some(idx)
    } else {
        tracing::debug!(
            preference = pref.as_str(),
            "no graphics adapters available to select"
        );
        None
    }
}

/// Safely enumerates all available `wgpu` adapters on the host system.
///
/// Wraps `wgpu::Instance::new(&wgpu::InstanceDescriptor::default())` and
/// `enumerate_adapters(wgpu::Backends::all())` in panic protection so headless
/// environments, CI containers, or systems with broken/absent graphics drivers
/// return an empty or software-only list cleanly instead of crashing.
pub fn enumerate_wgpu_adapters() -> Vec<AdapterInfoSummary> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
            instance
                .enumerate_adapters(wgpu::Backends::all())
                .into_iter()
                .map(|adapter| AdapterInfoSummary::from(adapter.get_info()))
                .collect::<Vec<_>>()
        })) {
            Ok(adapters) => {
                tracing::debug!(count = adapters.len(), "enumerated wgpu graphics adapters");
                adapters
            }
            Err(_) => {
                tracing::warn!(
                    "wgpu adapter enumeration panicked (headless or missing GPU driver); returning empty list"
                );
                Vec::new()
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        Vec::new()
    }
}

/// Runtime GPU, texture-cache, and render-on-demand diagnostic snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GpuDiagnostics {
    /// Currently selected graphics adapter, if any.
    pub selected_adapter: Option<AdapterInfoSummary>,
    /// All adapters discovered on the system.
    pub available_adapters: Vec<AdapterInfoSummary>,
    /// Active user GPU preference.
    pub preference: GpuPreference,
    /// Current decoded RGBA8 artwork cache consumption in bytes.
    pub texture_cache_bytes: usize,
    /// Maximum allowed artwork cache capacity in bytes.
    pub texture_cache_max_bytes: usize,
    /// Number of decoded artwork entries currently resident in the cache.
    pub texture_cache_entries: usize,
    /// Whether render-on-demand throttling is active.
    pub render_on_demand_active: bool,
    /// Cumulative count of rendered UI frames.
    pub total_repaints: u64,
}

impl GpuDiagnostics {
    /// Builds a [`GpuDiagnostics`] snapshot from discovered adapters, cache
    /// state, and repaint policy state.
    pub fn from_components(
        preference: GpuPreference,
        available_adapters: Vec<AdapterInfoSummary>,
        cache: &TextureCache,
        repaint_policy: &RepaintPolicy,
    ) -> Self {
        let selected_adapter = select_best_adapter(&available_adapters, preference)
            .and_then(|idx| available_adapters.get(idx).cloned());

        Self {
            selected_adapter,
            available_adapters,
            preference,
            texture_cache_bytes: cache.current_bytes(),
            texture_cache_max_bytes: cache.max_bytes(),
            texture_cache_entries: cache.len(),
            render_on_demand_active: repaint_policy.is_render_on_demand_active(),
            total_repaints: repaint_policy.total_repaints(),
        }
    }

    /// Probes the host system via [`enumerate_wgpu_adapters`] and combines the
    /// result with live cache and repaint-policy metrics.
    pub fn probe_live(
        preference: GpuPreference,
        cache: &TextureCache,
        repaint_policy: &RepaintPolicy,
    ) -> Self {
        let adapters = enumerate_wgpu_adapters();
        Self::from_components(preference, adapters, cache, repaint_policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_adapter(name: &str, kind: DeviceKind, backend: GraphicsBackend) -> AdapterInfoSummary {
        AdapterInfoSummary {
            name: name.to_string(),
            vendor_id: 0x10de,
            device_id: 0x2684,
            device_kind: kind,
            backend,
            driver: "test-driver".to_string(),
            driver_info: "1.0.0".to_string(),
        }
    }

    #[test]
    fn default_preference_is_auto() {
        assert_eq!(GpuPreference::default(), GpuPreference::Auto);
        assert_eq!(
            GpuPreference::Auto.wgpu_power_preference(),
            wgpu::PowerPreference::LowPower
        );
        assert!(!GpuPreference::Auto.force_fallback_adapter());
        assert!(GpuPreference::SoftwareFallback.force_fallback_adapter());
    }

    #[test]
    fn empty_adapter_list_returns_none() {
        for pref in GpuPreference::all() {
            assert_eq!(select_best_adapter(&[], *pref), None);
        }
    }

    #[test]
    fn hybrid_intel_igpu_and_nvidia_dgpu_prefers_igpu_even_when_dgpu_is_index_zero() {
        let adapters = vec![
            make_adapter(
                "NVIDIA GeForce RTX 4080",
                DeviceKind::DiscreteGpu,
                GraphicsBackend::Vulkan,
            ),
            make_adapter(
                "Intel Iris Xe Graphics",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Gl,
            ),
            make_adapter(
                "Intel Iris Xe Graphics",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Dx12,
            ),
            make_adapter(
                "Microsoft Basic Render Driver",
                DeviceKind::Cpu,
                GraphicsBackend::Dx12,
            ),
        ];

        // Auto & Integrated MUST skip index 0 (NVIDIA dGPU) AND skip GL iGPU in favor of DX12 iGPU.
        assert_eq!(select_best_adapter(&adapters, GpuPreference::Auto), Some(2));
        assert_eq!(
            select_best_adapter(&adapters, GpuPreference::Integrated),
            Some(2)
        );

        // HighPerformance selects NVIDIA dGPU at index 0.
        assert_eq!(
            select_best_adapter(&adapters, GpuPreference::HighPerformance),
            Some(0)
        );

        // SoftwareFallback selects CPU renderer at index 3.
        assert_eq!(
            select_best_adapter(&adapters, GpuPreference::SoftwareFallback),
            Some(3)
        );
    }

    #[test]
    fn modern_backends_beat_gl_within_same_device_kind() {
        let adapters = vec![
            make_adapter(
                "Intel UHD (GL)",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Gl,
            ),
            make_adapter(
                "Intel UHD (Vulkan)",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        assert_eq!(select_best_adapter(&adapters, GpuPreference::Auto), Some(1));

        let metal_vs_gl = vec![
            make_adapter(
                "Apple M3 (GL)",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Gl,
            ),
            make_adapter(
                "Apple M3 (Metal)",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Metal,
            ),
        ];
        assert_eq!(
            select_best_adapter(&metal_vs_gl, GpuPreference::Auto),
            Some(1)
        );
    }

    #[test]
    fn missing_igpu_falls_back_safely_without_failure() {
        // Desktop with only dGPU and CPU fallback: Auto/Integrated falls back to dGPU.
        let dgpu_only = vec![
            make_adapter("llvmpipe", DeviceKind::Cpu, GraphicsBackend::Vulkan),
            make_adapter(
                "AMD Radeon RX 7800 XT",
                DeviceKind::DiscreteGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        assert_eq!(
            select_best_adapter(&dgpu_only, GpuPreference::Auto),
            Some(1)
        );
        assert_eq!(
            select_best_adapter(&dgpu_only, GpuPreference::Integrated),
            Some(1)
        );

        // VM with VirtualGpu and Cpu: falls back to VirtualGpu.
        let vm_only = vec![
            make_adapter("llvmpipe", DeviceKind::Cpu, GraphicsBackend::Vulkan),
            make_adapter(
                "VirtIO GPU",
                DeviceKind::VirtualGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        assert_eq!(select_best_adapter(&vm_only, GpuPreference::Auto), Some(1));

        // Headless/CI with only CPU adapter: falls back to Cpu cleanly.
        let cpu_only = vec![make_adapter(
            "llvmpipe",
            DeviceKind::Cpu,
            GraphicsBackend::Vulkan,
        )];
        assert_eq!(select_best_adapter(&cpu_only, GpuPreference::Auto), Some(0));
        assert_eq!(
            select_best_adapter(&cpu_only, GpuPreference::HighPerformance),
            Some(0)
        );
    }

    #[test]
    fn software_fallback_order_cpu_virtual_integrated_discrete() {
        let no_cpu = vec![
            make_adapter("RTX 4070", DeviceKind::DiscreteGpu, GraphicsBackend::Vulkan),
            make_adapter(
                "Intel iGPU",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Vulkan,
            ),
            make_adapter(
                "VirtIO GPU",
                DeviceKind::VirtualGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        assert_eq!(
            select_best_adapter(&no_cpu, GpuPreference::SoftwareFallback),
            Some(2)
        );

        let no_cpu_or_vm = vec![
            make_adapter("RTX 4070", DeviceKind::DiscreteGpu, GraphicsBackend::Vulkan),
            make_adapter(
                "Intel iGPU",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        assert_eq!(
            select_best_adapter(&no_cpu_or_vm, GpuPreference::SoftwareFallback),
            Some(1)
        );

        let dgpu_only = vec![make_adapter(
            "RTX 4070",
            DeviceKind::DiscreteGpu,
            GraphicsBackend::Vulkan,
        )];
        assert_eq!(
            select_best_adapter(&dgpu_only, GpuPreference::SoftwareFallback),
            Some(0)
        );
    }

    #[test]
    fn diagnostics_from_components_populates_selected_adapter_and_metrics() {
        let adapters = vec![
            make_adapter(
                "NVIDIA dGPU",
                DeviceKind::DiscreteGpu,
                GraphicsBackend::Vulkan,
            ),
            make_adapter(
                "AMD Radeon iGPU",
                DeviceKind::IntegratedGpu,
                GraphicsBackend::Vulkan,
            ),
        ];
        let mut cache = TextureCache::new(1024 * 1024);
        cache
            .insert("cover:1", 2, 2, vec![255; 16])
            .expect("small cover should fit");
        let mut policy = RepaintPolicy::new();
        policy.on_frame_painted(100);
        policy.on_frame_painted(600);

        let diag =
            GpuDiagnostics::from_components(GpuPreference::Auto, adapters.clone(), &cache, &policy);

        assert_eq!(diag.preference, GpuPreference::Auto);
        assert_eq!(diag.available_adapters.len(), 2);
        assert_eq!(diag.selected_adapter, Some(adapters[1].clone()));
        assert_eq!(diag.texture_cache_bytes, 16);
        assert_eq!(diag.texture_cache_max_bytes, 1024 * 1024);
        assert_eq!(diag.texture_cache_entries, 1);
        assert!(diag.render_on_demand_active);
        assert_eq!(diag.total_repaints, 2);

        // Verify serde roundtrip.
        let json = serde_json::to_string(&diag).expect("serialize GpuDiagnostics");
        let decoded: GpuDiagnostics =
            serde_json::from_str(&json).expect("deserialize GpuDiagnostics");
        assert_eq!(decoded, diag);
    }

    #[test]
    fn wgpu_enum_conversions_cover_all_variants() {
        assert_eq!(
            DeviceKind::from(wgpu::DeviceType::IntegratedGpu),
            DeviceKind::IntegratedGpu
        );
        assert_eq!(
            DeviceKind::from(wgpu::DeviceType::DiscreteGpu),
            DeviceKind::DiscreteGpu
        );
        assert_eq!(
            DeviceKind::from(wgpu::DeviceType::VirtualGpu),
            DeviceKind::VirtualGpu
        );
        assert_eq!(DeviceKind::from(wgpu::DeviceType::Cpu), DeviceKind::Cpu);
        assert_eq!(DeviceKind::from(wgpu::DeviceType::Other), DeviceKind::Other);

        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::Dx12),
            GraphicsBackend::Dx12
        );
        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::Vulkan),
            GraphicsBackend::Vulkan
        );
        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::Metal),
            GraphicsBackend::Metal
        );
        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::Gl),
            GraphicsBackend::Gl
        );
        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::BrowserWebGpu),
            GraphicsBackend::BrowserWebGpu
        );
        assert_eq!(
            GraphicsBackend::from(wgpu::Backend::Empty),
            GraphicsBackend::Other
        );
    }
}
