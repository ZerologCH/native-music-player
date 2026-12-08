# ZeroLog Music — Section 3.3 Reproducible Performance Report (`docs/PERFORMANCE_REPORT.md`)

> **MISSION (NON-NEGOTIABLE):** **20× minimum performance advantage and 50× engineering target against Spotify Desktop and YouTube Music Web on defined, equivalent, permitted primary workloads — MUST HAVE, NON-NEGOTIABLE.**  
> **1 GB total system RAM** on a supported lightweight Linux OS and **>= 1,000 FPS sustained native rendering throughput** (`<= 1.0 ms` mean, `<= 1.5 ms` p95) on a declared suitable iGPU remain fixed, non-negotiable release targets. No target has been lowered and no missing hardware/competitor measurement has been fabricated or marked PASS.

**Report Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` · **Schema:** `v2.0.0`  
**Host Hardware:** `zl-build-lnx` (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 32 logical cores, 31 GiB RAM, Linux `x86_64`, headless CPU tessellation — no physical iGPU attached)  
**Compliance Gate Status (Section 3.2 / Gate G5):** **BLOCKED / NOT VERIFIED** for Spotify Desktop and YouTube Music Web competitor comparisons pending written provider benchmarking permission (Spotify Developer Policy §III / 3.13).

---

## 1. Verified ZeroLog Music `v2.0.0` Measurements (100,000 Tracks, 30 Trials, 10,000-Resample Bootstrap 95% CI)

| # | Primary Workload | ZeroLog Music (Standard 32-vCPU) | ZeroLog Music (Low-End 2-Core `taskset -c 0,1`) | Spotify Desktop | YouTube Music Web |
| ---: | --- | --- | --- | :---: | :---: |
| **1a** | **Cold / First Process Startup** *(TempDir isolated, OS spawn -> init + fonts + Frame 0)* | **162.72 ms** | **20.74 ms** *(warm page cache)* | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **1b** | **Warm Process Startup** *(30 external OS spawns)* | **median 18.57 ms** `[95% CI: 18.02–20.07 ms]`<br>`p95 55.62 ms` · `p99 63.15 ms` | **median 16.97 ms** `[95% CI: 15.72–17.90 ms]`<br>`p95 44.80 ms` · `p99 63.54 ms` | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **2** | **App-Owned Local UI Interaction** *(200 real `app.render_ui` frames @ **100,000 tracks**, live search + layout switches + scroll)* | **median 0.340 ms** `[0.327–0.347 ms]`<br>`p95 0.544 ms` · `p99 0.714 ms` | **median 0.268 ms** `[0.259–0.286 ms]`<br>`p95 0.526 ms` · `p99 0.674 ms` | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **3** | **Deterministic 100k Local Search** *(25 queries against 100,000 tracks)* | **median 0.010 ms** `[0.009–0.012 ms]`<br>`p95 0.284 ms` *(index build `188.09 ms`)* | **median 0.008 ms** `[0.007–0.010 ms]`<br>`p95 0.300 ms` *(index build `204.39 ms`)* | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **4** | **Idle & Active RAM (`VmRSS` / `VmHWM`)** | **Idle: 12.49 MiB**<br>100k resident + UI: `204.52 MiB` *(peak `239.11 MiB`)*\* | **Idle: 12.42 MiB**<br>100k resident + UI: `204.48 MiB` *(peak `239.62 MiB`)*\* | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **5** | **Idle vs Active CPU & All-Thread Wakeups** *(`/proc/self/task/*/status`)* | **Idle: 0.00% CPU · 1.0 ctx/s (1 thread)**<br>**Active 48kHz+EQ: 1.00% CPU · 10.0 ctx/s** | **Idle: 0.00% CPU · 1.0 ctx/s (1 thread)**<br>**Active 48kHz+EQ: 1.50% CPU · 10.5 ctx/s** | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **6** | **SQLite 10k FTS5 Search & 10-Band EQ** | SQLite FTS5 **p95 2.494 ms** · EQ **175.5× realtime** | SQLite FTS5 **p95 2.036 ms** · EQ **236.4× realtime** | N/A | N/A |
| **7** | **100k Native Import / Export & Matching** | JSON `0.249s / 0.570s` · CSV `0.194s / 0.258s` · M3U8 `0.293s / 0.242s` · **Match `0.735 s` (100% precision)** | *(Same single-core bound)* | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **8** | **Sustained Renderer Throughput (`1920×1080`, 100k tracks)** | **CPU Scene Throughput (`CpuSceneThroughput`): `2,305.6 FPS`** (`mean 0.4337 ms`, `p50 0.3254 ms`, `p95 0.5889 ms`, `82.99 MiB` RSS) | Physical iGPU `GpuCompletedPresent >= 60s`: **NOT TESTED (Gate A3)** | N/A | N/A |

*\*Honest Gap Flagged for 1 GiB Gate A4:* Idle RSS (**`12.49 MiB`**) and the `music-sdk` minimal player (**`3.4 MiB`**) comfortably beat the `<= 30 MiB` native idle target. However, keeping all `100,000` full `Track` structs resident simultaneously in `apps/desktop` uses **`204.52 MiB` RSS** (above the `<= 60 MiB` loaded / `<= 100 MiB` playback 1 GiB budget). Implementing SQLite row-paged windowing (`Arc<[TrackRow]>` sliding window + chunked streaming audio decode) is required before Gate A4 (`1 GiB` whole-system VM) can pass on 100k libraries.

---

## 2. Absolute Budget & Gate Summary

| Budget / Gate | Target | Measured (`zl-build-lnx`) | Status |
|---|---|---|---|
| Cold native shell startup | `<= 300 ms` median | **`162.72 ms`** | **PASS** (headless) / **PENDING** live GPU window |
| Warm native shell startup | `<= 100 ms` median | **`18.57 ms`** `[18.02–20.07 ms]` | **PASS** (headless) / **PENDING** live GPU window |
| App-owned input processing (`100k` tracks) | `<= 1 ms` median / `<= 4 ms` p95 | **`0.340 ms` median / `0.544 ms` p95** | **PASS** |
| Idle CPU & wakeups (all threads) | `<= 0.1%` CPU, 0 Hz static | **`0.00%` CPU, `1.0 ctx/s` (1 thread)** | **PASS** |
| Native idle resident memory | `<= 30 MiB` | **`12.49 MiB`** (`music-sdk` demo: **`3.4 MiB`**) | **PASS** |
| 100k loaded resident memory (`1 GiB` gate) | `<= 60 MiB` loaded / `<= 100 MiB` playback | `204.52 MiB` *(full 100k `Vec<Track>` resident)* | **IN PROGRESS (needs SQLite windowing)** |
| 100k transfer parse/export/match/precision | `<= 2s` / `<= 5s` / `>= 99%` | **`0.19–0.57s`** / **`0.735s`** / **`100.00%`** | **PASS** |
| `>= 1,000 FPS` physical iGPU (`>= 60s`) | `<= 1.0 ms` mean / `<= 1.5 ms` p95 | CPU scene: **`2,305.6 FPS`** (`0.434 ms` mean); physical iGPU **NOT TESTED** | **BLOCKED (Gate A3 — requires physical iGPU)** |
| `>= 20×` min / `50×` target vs Spotify & YTM Web | `>= 20×` each permitted primary workload | Competitor runs gated by Spotify Policy §III (3.13) | **BLOCKED (Gate G5 / A5)** |
| `50%` min / `80%` stretch energy reduction | Matched joules/Wh | Unprivileged VM has no RAPL; competitor gated | **BLOCKED (Gate A7)** |
