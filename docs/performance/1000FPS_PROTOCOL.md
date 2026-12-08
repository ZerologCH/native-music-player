# ZeroLog Music — 1,000 FPS iGPU Renderer Benchmark Protocol (`docs/performance/1000FPS_PROTOCOL.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gate:** **Gate A3** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)) · Coupled Master Gate: **G3** ([`docs/RELEASE_GATES.md`](../RELEASE_GATES.md))  
**Related Documents:** [`docs/BENCHMARKS.md`](../BENCHMARKS.md) · [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md) · [`benchmarks/README.md`](../../benchmarks/README.md) · [`benchmarks/schema-v2.json`](../../benchmarks/schema-v2.json) · [`1GB_RAM_TEST_PLAN.md`](1GB_RAM_TEST_PLAN.md) · [`ENERGY_PROTOCOL.md`](ENERGY_PROTOCOL.md)

> ### Non-Negotiable Renderer Throughput Target (Gate A3 — Verbatim)
> - **`>= 1,000 FPS` sustained** (**`<= 1.0 ms` mean frame time**, **`<= 1.5 ms` p95 frame time**) on a **declared suitable integrated GPU (iGPU)** in a populated **`1920x1080` 100,000-track representative scene** over **`>= 60 s`** continuous duration across **`>= 5` independent repetitions** after warm-up.
> - **Zero Fabricated Numbers / Zero Fake Passes:** On the current headless Linux CI server (`Linux 6.12.118+deb13-cloud-amd64`, `/dev/dri` absent, zero physical GPU), Gate A3 is **`NOT TESTED — REQUIRES PHYSICAL iGPU HARDWARE`** (`BLOCKED`). Headless CPU tessellation timings NEVER count as a Gate A3 pass.

> ### Critical Scope & Separation Disclosures (Mandatory)
> 1. **Renderer Pipeline Throughput vs. Physical Display Refresh:** Real-world monitors scan out at discrete refresh rates (60 Hz, 120 Hz, 144 Hz, 240 Hz, 360 Hz, 540 Hz) and cap visible frames under VSync (`PresentMode::Fifo`). The `>= 1,000 FPS` (`<= 1.0 ms` mean, `<= 1.5 ms` p95) target verifies **end-to-end renderer headroom** (CPU input/layout/tessellation + GPU command encoding + GPU rasterization + presentation/fence completion) under the opt-in **`Extreme Performance`** benchmark/uncapped mode so UI rendering never bottlenecks high-refresh panels or steals latency headroom from audio/input.
> 2. **Reference iGPU Throughput Profile vs. Everyday Runtime (`Automatic`) vs. 1 GB Low-End Linux Profile:**
>    - **Default runtime (`Automatic`):** Enforces **`0 Hz` idle render-on-demand** (`nmp-gpu::RepaintPolicy::Wait`), `1–2 Hz` sparse progress ticks during audio playback, and display-synced VSync during active interaction — it NEVER burns power spinning at 1,000 FPS when idle.
>    - **1 GB RAM low-end Linux profile (`Eco`, Gate A1):** Targets legacy/constrained hardware (`1,024 MiB` total system RAM, `<= 30/60/100 MiB` native RAM budgets, `<= 0.1%` idle CPU) and is **strictly separated** from the `>= 1,000 FPS` reference iGPU gate (Gate A3). Never conflate the two hardware classes or lower either target.

---

## 1. Frozen Reference iGPU Hardware Declaration (No Flagship dGPU Substitution)

Gate A3 MUST be verified on a **mainstream integrated GPU (iGPU)** sharing system memory — **NOT** on a flagship discrete GPU (such as NVIDIA RTX 4080/4090 or AMD RX 7900 XTX). Passing on a discrete GPU while failing on the declared reference iGPU is a **`FAIL`**.

### 1.1 Declared Reference iGPU Tiers

| Tier | Reference Hardware Class | Target OS & `wgpu` 24 Backend | Minimum System Config | Allowed for Gate A3 Sign-Off? |
| --- | --- | --- | --- | :---: |
| **Ref-iGPU-Intel (Primary)** | **Intel Iris Xe Graphics** (96 EU, 11th–13th Gen Core, e.g. Core i5-1240P / i7-1260P / i7-1360P) or **Intel Arc iGPU** (Meteor Lake) | Windows 11 x64 (`DX12` primary, `Vulkan` secondary) · Linux x64 (`Vulkan` Mesa ANV) | `>= 8 GiB` dual-channel LPDDR4x/DDR5 (single-channel RAM explicitly rejected as misconfigured for Iris Xe), AC power | **YES (Primary)** |
| **Ref-iGPU-AMD (Primary)** | **AMD Radeon 780M iGPU** (RDNA 3, 12 CU, Ryzen 7 7840U / 8840U) or **Radeon 680M** (RDNA 2, 12 CU) | Windows 11 x64 (`DX12` primary, `Vulkan` secondary) · Linux x64 (`Vulkan` Mesa RADV) | `>= 8 GiB` dual-channel DDR5/LPDDR5x, AC power | **YES (Primary)** |
| **Ref-iGPU-Apple (Secondary)** | **Apple Silicon M2 / M3** integrated GPU (8–10 GPU cores, unified memory) | macOS ARM64 (`Metal`) | `>= 8 GiB` unified memory, AC power | **YES (macOS Verification)** |
| **Flagship / Discrete GPU (dGPU)** | Any `DeviceKind::DiscreteGpu` (e.g., NVIDIA RTX, AMD Radeon RX dGPU) | Any | Any | **NO — FORBIDDEN FOR GATE A3** |
| **Software / Virtual GPU** | `llvmpipe`, `WARP`, `SwiftShader`, `VirtIO-GPU` (`DeviceKind::Cpu` / `VirtualGpu`) | Headless CI / VM | Any | **NO — DIAGNOSTIC ONLY** |

### 1.2 Mandatory Adapter Selection Verification

Before running any Gate A3 repetition, the harness MUST execute `native-music-player --diagnostics` and record the JSON output confirming:
1. `nmp-gpu::select_best_adapter` (`crates/gpu/src/adapter.rs`) selected an adapter with `device_kind == "integrated_gpu"` (`GpuPreference::Auto` or `GpuPreference::Integrated`).
2. `backend` is the native modern API for the OS (`dx12` on Windows, `vulkan` on Linux, `metal` on macOS) — never legacy `gl` or CPU fallback.
3. On hybrid-graphics laptops (iGPU + dGPU), OS telemetry confirms the discrete GPU remains suspended in **D3cold** (`0%` utilization, `0 W` draw) throughout the benchmark.

### 1.3 Mandatory Environment Disclosure Block (Recorded in Every Run Artifact)

Every Gate A3 result file MUST capture and embed:
- Git commit SHA (`git rev-parse HEAD`), build profile (`--release --locked`), Rust compiler version (`rustc -Vv`), and Cargo feature set.
- Exact CPU model, logical/physical core count, RAM capacity, channel count (must be dual-channel for iGPU bandwidth), and MT/s speed.
- Exact `wgpu::AdapterInfo` (`name`, `vendor`, `device`, `device_type`, `backend`, `driver`, `driver_info`).
- OS version/build, kernel version, Mesa/GPU driver version, display server (Win32 DWM / Wayland compositor + version / X11 + compositor / macOS WindowServer), monitor native resolution & refresh rate, and power state (`AC` + Windows power plan / Linux CPU governor).

---

## 2. Exact 100,000-Track Populated Representative Scene Specification

Trivial empty windows, static cached bitmaps, cleared solid-color swapchains, or synthetic triangle-only demos are **strictly invalid** for Gate A3. Every measured frame MUST execute the full ZeroLog Music UI layout, virtualized 100k-track row building, text glyph shaping, artwork texture sampling, and GPU rasterization.

### 2.1 Resolution & DPI Matrix

| Scene Variant | Logical Viewport | Scale Factor (DPI) | Physical Framebuffer | Gate Role |
| --- | :---: | :---: | :---: | --- |
| **S1 — Primary Gate A3 Scene** | `1920x1080` | `1.0x` (`100%`) | `1920x1080` | **Mandatory Gate A3 (`>= 1,000 FPS`, `<= 1.0 ms` mean, `<= 1.5 ms` p95)** |
| **S2 — Compact / Low-End Viewport** | `1024x600` | `1.0x` (`100%`) | `1024x600` | Mandatory ergonomic & layout non-clipping verification (also linked to Gate A4 WCAG2ICT Reflow) |
| **S3 — HiDPI 200% Text/UI Scaling** | `1920x1080` *(or `960x540` logical @ `2.0x` -> `1920x1080` physical; plus native `3840x2160` @ `200%`)* | `2.0x` (`200%`) | `1920x1080` / `3840x2160` | Mandatory HiDPI scaling & glyph atlas stress check (recorded separately from S1; discloses physical pixel fill count) |

### 2.2 Populated Scene Contents (Every Frame)

The scene is populated deterministically offline (zero network egress, `startup_network_calls == 0`) using the `SplitMix64` deterministic 100,000-track fixture (`apps/desktop/src/benchmarks.rs::generate_inline_tracks`) backed by bundled SQLite FTS5 (`nmp-storage`) and Concept A "ZeroLog Swiss Console" (`apps/desktop/src/theme.rs`, Dark standard palette):

1. **Left Navigation & Playlist Sidebar:** Active workspace switcher (`Local & Radio`), navigation links, and `>= 25` populated user playlists with track counts and icons.
2. **Top Header & Live Filter Bar:** Active search input cycling deterministically across the 25-term benchmark query vocabulary (`SEARCH_QUERIES` in `apps/desktop/src/benchmarks.rs`) on a deterministic cadence (e.g., query update every 600 frames) exercising SQLite FTS5 / cached filtered index invalidation without stalling the render thread.
3. **Central 100,000-Track Virtualized Table (`ScrollArea::show_rows`):**
   - Total backing dataset: **`100,000` tracks** (`O(visible_rows)` layout & tessellation — never materializing offscreen widgets).
   - Visible rows per frame at `1920x1080 @ 100%`: `~16–24` track rows simultaneously visible.
   - **Active Continuous Scroll Mutation:** Deterministic smooth scroll velocity advancing continuously every single frame (`scroll_offset_px` mutated every frame so vertex positions, visible row indices, text glyph quads, and artwork UV bindings genuinely change on every frame — preventing static-frame caching).
   - Each row renders: deterministic cover thumbnail (`40x40` / `48x48` RGBA8 sampled from bounded `nmp-gpu::TextureCache`, `<= 96` resident GPU textures / `<= 32 MiB`), track title, artist, album, codec badge (`FLAC`/`MP3`/`WAV`), tabular `JetBrains Mono` duration (`MM:SS`), and active/hover highlight state.
4. **Bottom Transport Bar & Optional Queue Drawer Variant:**
   - Fixed bottom transport bar with active track artwork, title/artist, play/pause/prev/next/shuffle/repeat controls, live advancing seek bar, tabular elapsed/total `MM:SS` timecode, volume control, and `PlaybackDomain::Local` badge.
   - Companion stress pass (`S1-QueueOpen`) repeats the scene with the **Collapsible Queue Drawer** open (`>= 50` queued tracks virtualized alongside the 100k table) and sweeps all three layouts (`Library`, `Discovery`, `Classic`).
5. **Mandatory Per-Run Geometry Disclosure:**
   - Report exact measured `avg_vertices_per_frame`, `avg_triangles_per_frame`, `avg_draw_calls_per_frame`, `avg_texture_binds_per_frame`, and `avg_dynamic_upload_kib_per_frame` so reviewers can verify the scene was genuinely populated and complex.

---

## 3. Timing Methodology: GPU Timestamp Queries, Fence-Completion vs. Offscreen Disclosure

To eliminate hidden queueing lag, driver batching illusions, and conflation of CPU-only timings with real GPU rendering, ZeroLog Music strictly separates **four measurement layers**:

| Layer | Mode Identifier | What It Measures | Hardware Requirement | Valid for Gate A3? |
| --- | --- | --- | --- | :---: |
| **Layer 1** | `headless_cpu_tessellation` | Rust `egui` layout, FTS5/index lookup, widget painting, and triangle mesh tessellation (`--bench-full` in `apps/desktop/src/benchmarks.rs`). Zero GPU upload or rasterization. | Any CPU (runs on headless Linux CI) | **NO — CPU-ONLY** |
| **Layer 2** | `offscreen_gpu_fence` | Full CPU scene build + `wgpu` vertex/index/uniform upload + GPU render pass rasterization to an offscreen `1920x1080` `Bgra8UnormSrgb` texture + GPU timestamp query + explicit `Device::poll(Maintain::Wait)` completion fence. No OS compositor/swapchain present. | Physical iGPU (or headless Vulkan DRM node) | **NO — DIAGNOSTIC ONLY (MUST DISCLOSE AS OFFSCREEN)** |
| **Layer 3** | `windowed_swapchain_present` | Full end-to-end live windowed pipeline: OS event pump + CPU scene build + `wgpu` buffer upload + GPU render pass rasterization (measured via `wgpu::Features::TIMESTAMP_QUERY`) + live swapchain present (`PresentMode::Immediate` / `Mailbox`) + bounded in-flight fence (`desired_maximum_frame_latency = 2`). | Physical Reference iGPU + Live OS Windowing Session | **YES — MANDATORY FOR GATE A3** |
| **Layer 4** | `external_motion_to_photon` | Optional high-speed camera (`>= 1,000 fps`) or photodiode verification of real pixel transitions on a high-refresh monitor. | Physical iGPU + High-Refresh Display + Optical Rig | **OPTIONAL SUPPLEMENTAL** |

### 3.1 Required Per-Frame Timers in Layer 3 (`windowed_swapchain_present`)

Every measured frame $i$ in Layer 3 MUST record five orthogonal timestamps/durations (in milliseconds, float64 precision):
1. **`frame_to_frame_present_ms` (Authoritative Gate A3 Metric):** Monotonic wall-clock delta $t_{\text{present}}(i) - t_{\text{present}}(i-1)$ between consecutive completed swapchain presentations (`SurfaceTexture::present()`). Sustained FPS is computed strictly as $N_{\text{frames}} / \sum \Delta t_{\text{present}}$.
2. **`cpu_scene_build_ms`:** Wall-clock time from frame start through `egui::Context::run` + `egui::Context::tessellate` (layout, FTS5 cache lookup, virtualized row emission, clipped primitive generation).
3. **`gpu_encode_submit_ms`:** Wall-clock time to update `wgpu` dynamic vertex/index/uniform staging buffers, encode the render pass, and call `Queue::submit`.
4. **`gpu_render_pass_ms` (Hardware GPU Timestamp Query):** Calibrated via `wgpu::Features::TIMESTAMP_QUERY` (`QuerySet { ty: QueryType::Timestamp, count: 2 }` at render-pass begin/end resolved via `CommandEncoder::resolve_query_set` and scaled by `Queue::get_timestamp_period()` nanoseconds/tick). Where a driver lacks `TIMESTAMP_QUERY`, the artifact MUST set `gpu_timestamp_queries_supported = false` and fall back to explicit fence timing with a visible disclosure note.
5. **`fence_completion_ms` (Anti-Backlog Integrity Check):** Wall-clock delta from `Queue::submit` to `Queue::on_submitted_work_done` completion for frame $i$, proving the GPU actually completed rasterizing every frame within the `<= 1.0 ms` budget rather than accumulating an unbounded driver command queue.

### 3.2 Anti-Cheating & Swapchain Configuration Invariants

1. **Bounded Frame Latency:** Surface configuration MUST enforce `desired_maximum_frame_latency = 2` (at most 2 frames in flight).
2. **Explicit Present Mode Disclosure:** Record the exact active `wgpu::PresentMode`:
   - Windows 11 DX12: `PresentMode::Immediate` (DXGI `ALLOW_TEARING` flip-model windowed/borderless fullscreen) or `PresentMode::Mailbox` (if driver-supported without throttling).
   - Linux Vulkan (Wayland / X11): `PresentMode::Immediate` (via Wayland `wp_tearing_control_v1` or X11 unredirected fullscreen) or `PresentMode::Mailbox`. If a compositor clamps to display VSync (`Fifo`), the harness MUST detect `present_mode == Fifo` and **abort / mark `INVALID_VSYNC_CLAMPED`** rather than reporting fake low FPS or switching silently to offscreen rendering.
   - macOS Metal: `CAMetalLayer.displaySyncEnabled = NO` (`PresentMode::Immediate`).
3. **Mandatory Dirty-Scene Verification:** Assert on every frame that `scroll_offset_px` advanced, `clipped_primitives.len() > 0`, `vertices_uploaded > 0`, and `triangles_drawn > 0`. Skipping tessellation or re-presenting a cached framebuffer invalidates the run.
4. **Zero-Allocation Hot Path Verification:** Gate A3 engineering requires pre-allocated vertex/index staging ring buffers, persistent glyph atlas, and zero per-frame disk/network/SQLite blocking I/O on the render thread.

---

## 4. Statistical Protocol & Sustained Duration (`>= 60 s` × `>= 5` Repetitions)

Aligned with [`benchmarks/README.md`](../../benchmarks/README.md) and [`benchmarks/schema-v2.json`](../../benchmarks/schema-v2.json):

| Protocol Parameter | Mandatory Requirement | Rationale |
| --- | --- | --- |
| **Warm-Up Phase** | **`>= 10.0 s`** (or `>= 5,000` rendered frames), strictly discarded | Warms GPU shaders, PSO cache, glyph atlas, artwork LRU, CPU/iGPU boost states |
| **Measured Duration per Repetition** | **`>= 60.0 s`** continuous sustained scrolling/rendering | Exposes thermal throttling, power-limit (PL1/PL2) drop-offs, allocator fragmentation, and driver hiccups |
| **Independent Repetitions** | **`>= 5` repetitions** (separate sustained windows with `>= 15 s` idle cool-down between runs) | Prevents cherry-picking a single cool-boot burst; tests thermal repeatability |
| **Total Measured Frames** | `>= 300,000` frames across 5 repetitions (at `>= 1,000 FPS`) | High statistical power for p95 / p99 / p99.9 tail latency |
| **Summary Statistics (`DistributionStats`)** | `n`, `warmup_discarded`, `min`, `median`, `mean`, `stddev`, `iqr`, `mad`, `p95`, `p99`, `p99_9`, `max`, plus **10,000-resample bootstrap 95% CI** on median and p95 (fixed seed) | Matches frozen Section 3.3 `schema-v2.json` rigor |
| **Hitch / Tail Accounting** | Count & percentage of frames `> 1.5 ms`, `> 4.0 ms`, and `> 16.67 ms` | Exposes GC/driver/OS micro-stutters |
| **Thermal & Clock Telemetry** | Log start/mid/end CPU/iGPU frequency (MHz), package temperature (°C), and package power (W) | Verifies sustained performance under realistic laptop/desktop thermals |

### 4.1 Strict Gate A3 Pass Criteria

Gate A3 transitions to **`PASS`** **ONLY** when **ALL** of the following hold on at least one declared Primary Reference iGPU (`Ref-iGPU-Intel` or `Ref-iGPU-AMD`, preferably both) in **Layer 3 (`windowed_swapchain_present`)** for Scene **S1 (`1920x1080 @ 100%`, 100k populated tracks)**:
1. **Every repetition** ($r \in \{1, \dots, 5\}$) achieves:
   - **`sustained_fps >= 1,000.0 FPS`** (equivalently **`mean_frame_ms <= 1.000 ms`**)
   - **`p95_frame_ms <= 1.500 ms`**
2. Across all 5 repetitions, zero crashes, zero GPU device-lost resets, zero swapchain stalls `> 16.67 ms` attributable to ZeroLog Music, and `fence_completion_ms` confirms zero unbounded GPU queue lag.
3. Companion scenes **S2 (`1024x600 @ 100%`)** and **S3 (`1920x1080 @ 200% DPI`)** complete cleanly with zero clipped controls, zero visual artifacts, and fully disclosed frame timings.
4. Raw JSON artifact + environment disclosure + GPU diagnostics are archived in the repository performance ledger.

---

## 5. Operating Profiles (`Automatic` Default / `Balanced` / `Eco` / `Extreme Performance`)

ZeroLog Music separates everyday energy efficiency from maximum throughput via four explicit user-selectable operating profiles (coordinated across `nmp-gpu::RepaintPolicy`, `nmp-gpu::GpuPreference`, `nmp-gpu::TextureCache`, `nmp-storage`, and `wgpu::PresentMode`):

| Operating Profile | Default? | Idle Repaint Rate | Playback Progress Tick (Static UI) | Active Interaction Cap & `PresentMode` | GPU Selection (`GpuPreference`) | Artwork Texture Cache Cap | SQLite & Runtime Tuning | Intended Hardware / Use Case |
| --- | :---: | :---: | :---: | --- | --- | :---: | --- | --- |
| **`Automatic`** | **YES (Default)** | **`0 Hz`** (`RepaintDecision::Wait`) | `2 Hz` (`500 ms` AC) / `1 Hz` (`1000 ms` Battery) | Display VSync (`Fifo` / `AutoVsync`); auto-steps down to `Eco` on battery or `<= 2 GiB` system RAM | `Auto` (iGPU-first; never wakes dGPU) | `32 MiB` / `96` textures (`8 MiB` if `<= 2 GiB` RAM) | Adaptive (`cache_size = -8000` normal; `-2000` low-RAM) | Everyday desktop & laptop listening (lowest hassle, optimal power/smoothness balance) |
| **`Balanced`** | No | **`0 Hz`** | `2 Hz` (`500 ms`) | Display VSync (`Fifo` / `AutoVsync`) up to native panel refresh (`60–240 Hz`) | `Auto` (iGPU-first) | `32 MiB` / `96` textures | Standard (`WAL`, `cache_size = -8000`) | Desktop users wanting consistent full visual polish (including opt-in OKLCH tint) on AC or battery |
| **`Eco`** | Auto-selected on `<= 2 GiB` RAM or low battery | **`0 Hz`** | `1 Hz` (`1000 ms`) | Capped `30–60 Hz` (`Fifo`); reduced-motion forced ON; OKLCH tint disabled | `Integrated` (or `SoftwareFallback` on GPU-less 1 GB Linux) | `<= 8 MiB` / `<= 24` textures | `TOKIO_WORKER_THREADS=1`, SQLite `cache_size = -2000` (`2 MiB`), `mmap_size = 0` | **1 GB RAM low-end Linux systems (Gate A1)** & maximum laptop battery longevity (Gate A7) |
| **`Extreme Performance`** | No (**Explicit Opt-In Only**) | **`0 Hz`** when minimized/static *(continuous only in `--bench-1000fps` harness)* | `4–10 Hz` or display-native | Uncapped (`Immediate` / `Mailbox`); pre-allocated staging ring buffers; explicit UI power/heat disclosure | `Integrated` (for Gate A3 iGPU verification) or `Auto` / user-selected | `32 MiB` / `96` textures (pre-warmed LRU) | High-throughput FTS5 cache (`cache_size = -16000`) | Ultra-high-refresh displays (`240–540+ Hz`) and **Gate A3 `>= 1,000 FPS` iGPU verification** |

---

## 6. Headless CI CPU Scene Timings vs. Physical iGPU Gate A3 (Mandatory Separation Table)

| Verification Track | Execution Environment | Measurement Layer | Current Status (2026-12-08) | Measured Values | Gate A3 Impact |
| --- | --- | --- | :---: | --- | --- |
| **Headless CI CPU Scene Build (`--bench-full`)** | Headless Linux CI (`Linux 6.12.118+deb13-cloud-amd64`, 12 vCPUs, **no `/dev/dri`**) | Layer 1 (`headless_cpu_tessellation`) | **`PENDING POST-FIX RUN`** *(Wave 2 integration)* | *No values claimed until post-fix run executes* | **Informational CPU budget check only — CANNOT satisfy Gate A3** |
| **Offscreen GPU Render Target Diagnostic** | Physical iGPU (Windows DX12 / Linux Vulkan / macOS Metal) | Layer 2 (`offscreen_gpu_fence`) | **`NOT TESTED — REQUIRES PHYSICAL iGPU HARDWARE`** | *None — zero fabricated numbers* | **Diagnostic GPU rasterization isolation only — CANNOT satisfy Gate A3 alone** |
| **Gate A3 Primary: Intel Iris Xe iGPU (`1920x1080 @ 100%`, 100k Scene, `>= 60 s` × `5` reps)** | Physical Windows 11 (DX12) / Linux (Vulkan ANV) host | Layer 3 (`windowed_swapchain_present` + GPU timestamps + fence) | **`BLOCKED / NOT TESTED — REQUIRES PHYSICAL iGPU HARDWARE`** | *None — zero fabricated numbers* | **MANDATORY FOR GATE A3 `PASS`** |
| **Gate A3 Primary: AMD Radeon 780M iGPU (`1920x1080 @ 100%`, 100k Scene, `>= 60 s` × `5` reps)** | Physical Windows 11 (DX12) / Linux (Vulkan RADV) host | Layer 3 (`windowed_swapchain_present` + GPU timestamps + fence) | **`BLOCKED / NOT TESTED — REQUIRES PHYSICAL iGPU HARDWARE`** | *None — zero fabricated numbers* | **MANDATORY FOR GATE A3 `PASS`** |
| **Gate A3 Secondary: Apple M2/M3 iGPU (`1920x1080 @ 100%`, 100k Scene, `>= 60 s` × `5` reps)** | Physical macOS ARM64 host (Metal) | Layer 3 (`windowed_swapchain_present` + Metal timestamps) | **`BLOCKED / NOT TESTED — REQUIRES PHYSICAL MACOS HARDWARE`** | *None — zero fabricated numbers* | **Required for macOS desktop throughput sign-off** |
| **Companion Viewport/DPI Sweeps (`1024x600 @ 100%` & `1920x1080 @ 200%`)** | Physical Reference iGPU host | Layer 3 (`windowed_swapchain_present`) | **`BLOCKED / NOT TESTED — REQUIRES PHYSICAL iGPU HARDWARE`** | *None — zero fabricated numbers* | **Required alongside S1 for Gate A3 & Gate A4 completeness** |

---

## 7. Checklist to Unblock Gate A3

1. [ ] Implement `--bench-1000fps` live windowed `wgpu` benchmark driver with `PresentMode::Immediate`/`Mailbox`, `TIMESTAMP_QUERY`, `on_submitted_work_done` fence checks, continuous 100k virtualized scroll mutation, and JSON export aligned with `benchmarks/schema-v2.json`.
2. [ ] Provision physical **Ref-iGPU-Intel** (Intel Iris Xe 96 EU, dual-channel RAM) and/or **Ref-iGPU-AMD** (AMD Radeon 780M, dual-channel RAM) test machine.
3. [ ] Confirm `native-music-player --diagnostics` selects `IntegratedGpu` on native DX12/Vulkan and zero dGPU wakeups occur.
4. [ ] Execute `>= 10 s` warm-up + `5 × 60 s` continuous runs on **S1 (`1920x1080 @ 100%`)** plus **S2 (`1024x600 @ 100%`)** and **S3 (`1920x1080 @ 200%`)**.
5. [ ] Verify every S1 repetition satisfies `mean_frame_ms <= 1.000 ms` (`>= 1,000 FPS`) and `p95_frame_ms <= 1.500 ms` with zero visual corruption, then record raw artifacts and update [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md).
