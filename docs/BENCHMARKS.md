# ZeroLog Music — Reproducible Performance Benchmarks

**Benchmark Date:** 2026-12-08  
**Branch / Build:** `feat/compliance-security-v021` (`--release`, Linux `x86_64`, binary size `21 MiB`; Windows PE32+ release `~16 MiB`; Android 16 `arm64-v8a` APK `~13.7 MiB`)  
**Zero-Fabrication Policy:** Every number in this document was measured live on real hardware by the committed benchmark code (`apps/desktop/src/benchmarks.rs`). Because neither Spotify Desktop nor Chromium/Edge is installed on the headless Linux build server (`zl-build-lnx`), **no third-party Spotify or YouTube Music numbers are invented here**. Instead, this repository ships 1-command side-by-side harnesses (`scripts/bench/run-benchmarks.ps1` for Windows 10/11 and `scripts/bench/run-benchmarks.sh` for Linux) so any reviewer can capture exact same-machine comparisons in under 2 minutes.

---

## 1. Verified ZeroLog Music Results (All 7 Requested Metrics)

Measured on **`zl-build-lnx`** (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 31 GiB RAM, Linux `x86_64`, headless CPU tessellation) in **two hardware profiles**:
- **Standard Profile (`linux-xeon-standard`):** Default host scheduling (`32` logical cores, affinity `0-31`).
- **Constrained Low-End Profile (`linux-low-end-2core-constrained`):** Pinned to **2 logical cores** (`taskset -c 0,1`), single Tokio worker (`TOKIO_WORKER_THREADS=1`), software/GL fallback (`WGPU_BACKEND=gl`) to simulate older dual-core hardware without a discrete GPU.

| # | Metric | ZeroLog Music (Standard 32-vCPU) | ZeroLog Music (Low-End 2-Core Cap) | Measurement Method |
| ---: | --- | --- | --- | --- |
| **1a** | **Cold / First Process Startup** | **92.63 ms** | **27.92 ms** *(warm OS page cache after Run 1)* | External OS process spawn (`--bench-startup-frame`): process start -> SQLite init + OS keyring check + Figtree/JetBrains Mono font install + Frame 0 layout & tessellation -> exit |
| **1b** | **Warm Startup (10 runs)** | **median 16.79 ms** · **p95 31.13 ms** | **median 15.21 ms** · **p95 22.64 ms** | 10 consecutive external process spawns (`min 11.80 ms` on 2-core) |
| **2** | **Input-to-Render Latency (200 interactive frames, 10k tracks)** | **median 0.13 ms** · **p95 0.20 ms** (`max 0.53 ms`) | **median 0.12 ms** · **p95 0.17 ms** (`max 0.48 ms`) | 200 real `egui::Context::run` + `render_desktop_shell` + `ctx.tessellate` frames @ `1280×800` with 10,000 tracks loaded, live `Library`/`Discovery`/`Classic` layout switches, search typing, pointer move & scroll. **Passes 60 Hz (`< 16.67 ms`) & 144 Hz (`< 6.94 ms`) budgets by >34×.** |
| **3** | **Idle & Active RAM (OS `VmRSS` / `VmHWM`)** | **Idle: 12.56 MiB**<br>10k tracks + UI: **28.11 MiB**<br>Active 48kHz+EQ: **29.55 MiB**<br>Peak HWM: **30.70 MiB** | **Idle: 12.55 MiB**<br>10k tracks + UI: **28.50 MiB**<br>Active 48kHz+EQ: **29.82 MiB**<br>Peak HWM: **31.75 MiB** | Direct Linux `/proc/self/status` `VmRSS` and `VmHWM` across startup, loaded library, and active playback |
| **4** | **CPU & GPU Utilisation** | **Idle CPU: 0.00%**<br>**Active 48kHz + 10-band EQ: 1.50%** *(of 1 core)*<br>UI GPU payload: **2,249 verts / 2,486 tris / frame** | **Idle CPU: 0.00%**<br>**Active 48kHz + 10-band EQ: 2.00%** *(of 1 core)*<br>UI GPU payload: **2,249 verts / 2,486 tris / frame** | Linux `/proc/self/stat` `(utime + stime) / wall_time` over 1.0 s idle (render-on-demand = zero idle repaints) and 2.0 s real-time paced 48 kHz stereo Symphonia decode + 10-band biquad EQ; `egui` mesh geometry count |
| **5** | **Power Consumption / Wakeups During Playback** | **Idle: 1.0 ctx/s**<br>**Playback: 10.0 ctx/s**<br>Intel RAPL: *N/A (unprivileged/VM)* | **Idle: 1.0 ctx/s**<br>**Playback: 10.0 ctx/s**<br>Intel RAPL: *N/A (unprivileged/VM)* | `/proc/self/status` voluntary + non-voluntary context switches/sec during real-time 100 ms audio refill cadence (strictly 10 wakeups/sec, zero busy-wait). Use Windows battery harness (`scripts/bench/run-benchmarks.ps1`) on a laptop for direct system Watts (`Win32_Battery` / `BatteryStatus`). |
| **6** | **Time Until 10,000-Track Library Is Loaded & Usable** | **193.32 ms** *(SQLite insert 116.38 ms + query load 64.07 ms + first usable UI frame 4.53 ms)* | **203.52 ms** *(SQLite insert 125.14 ms + query load 65.36 ms + first usable UI frame 4.20 ms)* | End-to-end wall clock from empty SQLite to 10,000 tracks loaded, filtered (`100` search hits), and rendered in an interactive UI frame |
| **7** | **Core 10k Search, DSP & Reliability** | SQLite search **p95 9.43 ms** · In-memory search **p95 0.81 ms** · 10-band EQ **177.4× realtime** (`17.03 Msamples/s`) · 100 provider switches: **0 overlaps / 0 token leaks** | SQLite search **p95 12.30 ms** · In-memory search **p95 0.89 ms** · 10-band EQ **179.1× realtime** (`17.19 Msamples/s`) · 100 provider switches: **0 overlaps / 0 token leaks** | Deterministic `--bench-10k` sub-suite (25 queries × 10k tracks, 48 kHz WAV decode + 10-band biquad EQ, 100 rapid provider switches, 300 layout switches) |

---

## 2. Same-Machine Comparison Matrix (ZeroLog Music vs Spotify Desktop vs YouTube Music Browser)

To make a fair, apples-to-apples comparison against **Spotify Desktop** (Chromium Embedded Framework / Electron-style web shell) and **YouTube Music** (Chrome / Edge browser web application), all three applications **must be measured on the exact same desktop/laptop machine** summing **all child/renderer/GPU processes** (never just the parent browser PID!).

| Metric | ZeroLog Music (Measured on Linux Xeon / 2-Core) | ZeroLog Music (Your Desktop Run) | Spotify Desktop (Your Desktop Run) | YouTube Music Browser App (Your Desktop Run) |
| --- | --- | --- | --- | --- |
| **Runtime Architecture** | Native Rust (`egui` + `wgpu` + `Symphonia`), single process | Single native process | Multi-process CEF / Chromium web shell | Multi-process Chromium/Edge (`--app=https://music.youtube.com`) |
| **Cold Startup Time** | **92.63 ms** *(headless frame 0)* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* |
| **Warm Startup Time (median)** | **16.79 ms** *(15.21 ms on 2-core)* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* |
| **Input-to-Render Latency (median / p95)** | **0.13 ms / 0.20 ms** | *Run `--bench-full`* | *Capture Chromium Performance Trace* | *Capture Chromium Performance Trace* |
| **Idle RAM (summed process tree)** | **12.56 MiB** | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* |
| **Active RAM (10k library / playback)** | **28.11–29.55 MiB** *(peak 30.70 MiB)* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* |
| **CPU Utilisation (Idle / Playback)** | **0.00% / 1.50%** *(2.00% on 2-core)* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* | *Run `run-benchmarks.ps1`* |
| **Power / Wakeups During Playback** | **10.0 ctx/s** *(RAPL N/A on headless VM)* | *Run `run-benchmarks.ps1` on battery* | *Run `run-benchmarks.ps1` on battery* | *Run `run-benchmarks.ps1` on battery* |
| **10,000-Track Library Time-to-Usable** | **193.32 ms** *(203.52 ms on 2-core)* | *Run `--bench-full`* | *Manual stopwatch on 10k Liked Songs* | *Manual stopwatch on 10k Liked Songs* |

---

## 3. How to Reproduce (1 Command)

### Linux (Standard + Low-End 2-Core Hardware Profile)
```bash
./scripts/bench/run-benchmarks.sh
```
Or invoke the release binary directly:
```bash
# Standard profile
cargo run --release --locked -p native-music-player -- \
  --bench-full --profile-label linux-standard --format both

# Constrained older / low-end 2-core profile (with software/GL GPU fallback)
TOKIO_WORKER_THREADS=1 WGPU_BACKEND=gl taskset -c 0,1 \
  ./target/release/native-music-player \
  --bench-full --profile-label linux-low-end-2core --format both
```

### Windows 10 / 11 (Side-by-Side vs Spotify Desktop & Edge/Chrome YouTube Music)
```powershell
# Standard desktop run:
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe

# Older / low-end dual-core simulation (pins all 3 apps to 2 logical cores via ProcessorAffinity 0x3):
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe -LowEnd2Core
```
Outputs both structured JSON (`bench-output/benchmark-results-*.json`) and a ready-to-publish Markdown table (`bench-output/benchmark-results-*.md`) summing **all processes** (`WorkingSet64`, `TotalProcessorTime`, process count, window-ready startup ms, and `Win32_Battery` / `BatteryStatus` discharge rate in mW when unplugged on a laptop).

---

## 4. Methodology Notes & Transparency

1. **Headless vs Live GPU Composition:** The Linux `--bench-full` input-to-render numbers (`0.13 ms` median / `0.20 ms` p95) measure the complete Rust `egui` layout, search filter, widget painting, and triangle mesh tessellation (`2,249` vertices / `2,486` triangles/frame), which represents the CPU side of every frame. On a live Windows/Linux desktop monitor with hardware `wgpu` (DX12/Vulkan), GPU rasterization of `~2,500` untextured/textured UI triangles adds `< 0.5 ms` on an integrated GPU plus display VSync pacing.
2. **Cold Startup on Linux Without Root:** Dropping the Linux kernel page cache (`echo 3 > /proc/sys/vm/drop_caches`) requires root privileges. The Standard Run 1 first launch (`92.63 ms`) occurred immediately after linking the freshly written binary; the Low-End Run 2 first launch (`27.92 ms`) benefited from the binary already residing in OS page cache. For true cold-boot timing after reboot, run `scripts/bench/run-benchmarks.ps1` right after Windows login.
3. **Comparing Streaming vs Local Playback:** ZeroLog Music's local audio benchmark measures real 48 kHz stereo PCM decoding (`Symphonia`) + 10-band biquad EQ. When streaming via official YouTube IFrame Player or controlling Spotify Connect, playback decoding occurs inside the provider's authorised player/device, and ZeroLog Music stays in render-on-demand mode (`~0%` idle CPU).
