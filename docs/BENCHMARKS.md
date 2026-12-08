# ZeroLog Music — Reproducible Performance Benchmarks (`docs/BENCHMARKS.md`)

**Updated:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Benchmark Protocol & Schema:** [`benchmarks/README.md`](../benchmarks/README.md) · [`benchmarks/schema-v2.json`](../benchmarks/schema-v2.json)  
**Detailed Statistical Report:** [`docs/PERFORMANCE_REPORT.md`](PERFORMANCE_REPORT.md)

> ### Core Engineering Mission (Non-Negotiable)
> **"20x minimum performance advantage and 50x engineering target against Spotify Desktop and YouTube Music Web on defined, equivalent, permitted primary workloads — MUST HAVE, NON-NEGOTIABLE."**

> ### Gate G5 Compliance Notice (Spotify Developer Policy §III 3.13 & Zero-Fabrication Policy)
> Because **Spotify Developer Policy §III (3.13)** restricts benchmarking or analyzing the Spotify Service without written Spotify permission, **default benchmark scripts (`scripts/bench/run-benchmarks.ps1` and `scripts/bench/run-benchmarks.sh`) NEVER launch or benchmark `Spotify.exe` or YouTube Music Web**. Default runs profile **ZeroLog Music + deterministic synthetic reference workloads (`SyntheticProvider`)** only. No third-party numbers are invented, estimated, or scraped.

---

## 1. Current Measurement Status (`v2.0.0` Post-Fix Protocol)

Council Round 2 identified harness defects in the earlier `d414a86` preliminary run (main-thread-only context-switch accounting, 10-trial startup sample without bootstrap 95% CI, missing 100k SQLite FTS5 scaling, 500 ms idle repaint timer, and unauthorized default competitor launching). Those preliminary numbers are retired in favor of the frozen **Section 3.3 `v2.0.0`** suite:

| Metric Dimension | ZeroLog Music (`v2.0.0` Standard & 2-Core Low-End) | Spotify Desktop | YouTube Music Web |
| --- | --- | --- | --- |
| **Runtime Architecture** | Native Rust (`egui` + `wgpu` + `Symphonia` + SQLite FTS5), single native process | Multi-process CEF / Chromium web shell | Multi-process Chromium / Edge browser web application |
| **Cold & Warm Startup (`n = 30–100`, 10k-bootstrap 95% CI)** | *`PENDING POST-FIX RUN`* *(see [`PERFORMANCE_REPORT.md`](PERFORMANCE_REPORT.md))* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **Input-to-Render Latency (`100k` Virtualized UI, `>= 200` frames)** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **Idle & Active RAM (Scoped Process/Job-Object Tree)** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **Idle CPU, GPU & Render-on-Demand (`0 Hz` Idle Repaints)** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **All-Thread Wakeups (`/proc/<pid>/task/*/status`) & Power** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **Library Load & Search (`1k` / `10k` / `100k` SQLite FTS5)** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |
| **`SyntheticProvider` Isolation & Audio DSP (`48 kHz` + 10-Band EQ)** | *`PENDING POST-FIX RUN`* | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` | `BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)` |

---

## 2. How to Reproduce (Compliant ZeroLog-Only + Synthetic Reference Suite)

Both platform scripts execute **a single `--bench-full --format json` run per hardware profile** and generate Markdown directly from that captured JSON file (zero duplicate runs, zero third-party competitor processes launched by default).

### Linux (Standard + Constrained Low-End 2-Core Profile)
```bash
./scripts/bench/run-benchmarks.sh
```
This script:
1. Runs the release binary once under **`linux-standard`** and once under **`linux-low-end-2core`** (`taskset -c 0,1`, `TOKIO_WORKER_THREADS=1`, `WGPU_BACKEND=gl`).
2. Captures all-thread context switches via `/proc/<pid>/task/*/status` and validates zero competitor processes are invoked.
3. Renders `./bench-output/zerolog-linux-*.md` directly from `./bench-output/zerolog-linux-*.json`.

### Windows 10 / 11 (PowerShell — Standard + Constrained Low-End 2-Core Profile)
```powershell
# Standard desktop run (ZeroLog-only + synthetic workloads; Gate G5 compliant):
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe

# Constrained older / low-end dual-core simulation (Job-Object / ProcessorAffinity 0x3):
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe -LowEnd2Core
```
This script:
1. Runs `native-music-player.exe --bench-full --format json` once per profile.
2. Measures live GUI startup, scoped **Windows Job-Object / PID-tree** `WorkingSet64` & `PrivateMemorySize64`, CPU%, process count, and `BatteryStatus` discharge rate (mW on unplugged laptops) strictly for ZeroLog Music's own process tree.
3. Explicitly keeps competitor mode **disabled** unless written provider permission is documented and passed via `-WrittenProviderPermissionGranted -PolicyPermissionReference "<id>"`.

---

## 3. Methodology Transparency & Fair-Comparison Rules

1. **Headless CPU Tessellation vs. Live GPU Rasterization:** Internal `--bench-full` UI timings measure full Rust `egui` layout, FTS5 search, painting, and triangle mesh tessellation (`~2,500` triangles/frame); live desktop runs measure OS window-ready startup, real `wgpu` surface composition, and scoped process-tree memory/CPU. Both are always reported separately.
2. **All-Thread Wakeup Integrity:** Linux measurements sum `voluntary_ctxt_switches` and `nonvoluntary_ctxt_switches` across every thread in `/proc/<pid>/task/*/status` so Tokio, audio decode, and loopback bridge threads are never hidden.
3. **Streaming vs. Local Separation:** ZeroLog Music's native DSP/Symphonia benchmark measures local `48 kHz` stereo playback. Where Spotify Connect or official visible YouTube IFrame playback is used, playback decoding runs inside the provider's authorized runtime; any future authorized SDK/WebView host process MUST be measured both independently and in aggregate alongside the Rust core.
