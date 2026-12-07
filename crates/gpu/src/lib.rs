//! GPU adapter selection, bounded texture caching, and render-on-demand
//! repaint scheduling for ZeroLog Native Music Player (`nmp-gpu`).
//!
//! Design goals:
//! - **iGPU-first on hybrid systems**: [`select_best_adapter`] explicitly
//!   prefers integrated GPUs on modern native backends (DX12, Vulkan, Metal)
//!   over discrete GPUs or OpenGL, with safe fallbacks when no iGPU exists.
//! - **Bounded artwork memory**: [`TextureCache`] enforces a strict total byte
//!   cap (default 32 MiB) and single-image upper bounds (default 4 MiB,
//!   1024x1024) with deterministic LRU eviction.
//! - **Zero-idle-cost rendering**: [`RepaintPolicy`] renders at 0 FPS when
//!   idle or minimized, 2 Hz (500 ms) for sparse playback progress ticks, and
//!   immediate frames only during active UI interaction or animations.

pub mod adapter;
pub mod repaint;
pub mod texture_cache;

pub use adapter::{
    enumerate_wgpu_adapters, select_best_adapter, AdapterInfoSummary, DeviceKind, GpuDiagnostics,
    GpuPreference, GraphicsBackend,
};
pub use repaint::{
    RepaintDecision, RepaintPolicy, DEFAULT_INTERACTION_WINDOW_MS, DEFAULT_PROGRESS_TICK_MS,
};
pub use texture_cache::{
    CachedTexture, TextureCache, TextureCacheError, DEFAULT_MAX_CACHE_BYTES, DEFAULT_MAX_DIMENSION,
    DEFAULT_MAX_ENTRY_BYTES,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_to_end_gpu_subsystem_diagnostics_snapshot() {
        let adapters = vec![
            AdapterInfoSummary {
                name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_string(),
                vendor_id: 0x10de,
                device_id: 0x28e0,
                device_kind: DeviceKind::DiscreteGpu,
                backend: GraphicsBackend::Dx12,
                driver: "NVIDIA".to_string(),
                driver_info: "560.94".to_string(),
            },
            AdapterInfoSummary {
                name: "Intel(R) Iris(R) Xe Graphics".to_string(),
                vendor_id: 0x8086,
                device_id: 0x46a6,
                device_kind: DeviceKind::IntegratedGpu,
                backend: GraphicsBackend::Dx12,
                driver: "Intel".to_string(),
                driver_info: "31.0.101".to_string(),
            },
        ];

        let mut cache = TextureCache::default();
        cache
            .insert("local:default:album-1", 64, 64, vec![128; 64 * 64 * 4])
            .expect("64x64 RGBA8 texture fits");

        let mut policy = RepaintPolicy::new();
        assert_eq!(policy.decide(0), RepaintDecision::Wait);

        policy.set_playing(true);
        assert_eq!(
            policy.on_frame_painted(1_000),
            RepaintDecision::AfterMs(500)
        );

        let diag =
            GpuDiagnostics::from_components(GpuPreference::Auto, adapters.clone(), &cache, &policy);

        assert_eq!(diag.selected_adapter, Some(adapters[1].clone()));
        assert_eq!(diag.texture_cache_bytes, 64 * 64 * 4);
        assert_eq!(diag.texture_cache_max_bytes, DEFAULT_MAX_CACHE_BYTES);
        assert_eq!(diag.texture_cache_entries, 1);
        assert!(diag.render_on_demand_active);
        assert_eq!(diag.total_repaints, 1);
    }
}
