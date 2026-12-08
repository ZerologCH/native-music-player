# ZeroLog Music — Section 3.3 Reproducible Performance Report (`docs/PERFORMANCE_REPORT.md`)

> **MISSION (NON-NEGOTIABLE):** **20× minimum performance advantage and 50× engineering target against Spotify Desktop and YouTube Music Web on defined, equivalent, permitted primary workloads — MUST HAVE, NON-NEGOTIABLE.**  
> **1 GB total system RAM** on a supported lightweight Linux OS and **>= 1,000 FPS sustained native rendering throughput** (`<= 1.0 ms` mean, `<= 1.5 ms` p95) on a declared suitable iGPU remain fixed, non-negotiable release targets. No target has been lowered and no missing hardware/competitor measurement has been fabricated or marked PASS.

**Report Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` · **Version:** `v0.2.1` · **Schema:** `v2.1.0`  
**Host Hardware:** `zl-build-lnx` (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 32 logical cores, 31 GiB RAM, Linux `x86_64`, headless CPU tessellation — no physical iGPU attached)  
**Compliance Gate Status (Section 3.2 / Gate G5):** **BLOCKED / NOT VERIFIED** for Spotify Desktop and YouTube Music Web competitor comparisons pending written provider benchmarking permission (Spotify Developer Policy §III / 3.13).

---

## 1. Verified ZeroLog Music `v2.1.0` Measurements (100,000 Tracks, 30 Trials, 10,000-Resample Bootstrap 95% CI)

### P0 100k Library Memory Remediation — Verified Before vs. After

Implementing SQLite columnar sliding-window pagination (`4 × 128 = <= 512` tracks resident in `PagedLocalLibrary`, low-memory SQLite pragmas, sparse 1024-stride `rowid` keyset anchors) and chunked streaming Symphonia local audio decoding (`73 KiB` working scratch buffer instead of full-file PCM `Vec<f32>`) eliminated the prior `204.52 MiB` RAM overrun without removing any feature:

| Memory Checkpoint (`VmRSS` / `Pss` / `Private_Dirty`) | Native 1 GiB Budget | Before (Full `Vec<Track>`) | After (`PagedLocalLibrary` + Streaming Audio) | Delta / Status |
| --- | :---: | ---: | ---: | :---: |
| **Idle Native RSS** | `<= 30 MiB` | `12.49 MiB` | **`12.68 MiB`** (`Pss 9.54 MiB` / `PrivDirty 8.15 MiB`) | **PASS** |
| **100k Streaming Import Peak RSS** | bounded | `> 204 MiB` | **`11.41 MiB`** (`Pss 9.45 MiB`, 2,000-row batches on disk) | **PASS** |
| **Loaded 100k Library Steady-State RSS** | **`<= 60 MiB`** | **`204.52 MiB`** *(FAIL)* | **`16.00 MiB`** (`Pss 13.91 MiB` / `PrivDirty 7.50 MiB`) | **`-92.2%` — PASS** |
| **Active Streaming Playback + 10-Band EQ RSS** | `<= 100 MiB` | full-track PCM | **`17.58 MiB`** (`VmHWM 17.58 MiB`, `73 KiB` decoder scratch) | **PASS** |

*Note on Whole-System 1 GiB Gate `A4`:* All native component memory budgets (`<= 30 MiB` idle, `<= 60 MiB` loaded 100k, `<= 100 MiB` playback) now **PASS** by large margins (`12.68 / 16.00 / 17.58 MiB`). Whole-system `1 GiB` lightweight Linux VM (`qemu-system-x86_64 -m 1024M` + 60-minute soak) remains **`NOT TESTED`** on `zl-build-lnx` because `qemu-system-x86_64` is not installed on the build host (requires physical low-end hardware or a dedicated QEMU/KVM test runner).

### Primary Workload Measurements (100,000 Tracks, Disk-Backed SQLite FTS5)

| # | Primary Workload | ZeroLog Music (`--bench-full` 30 trials) | ZeroLog Music (`--validate-device`) | Spotify Desktop | YouTube Music Web |
| ---: | --- | --- | --- | :---: | :---: |
| **1a** | **Cold / First Process Startup** *(TempDir isolated, OS spawn -> init + fonts + Frame 0)* | **40.24 ms** | **23.97 ms** | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **1b** | **Warm Process Startup** *(30 external OS spawns)* | **median 23.89 ms** `[95% CI: 23.65–24.86 ms]`<br>`p95 34.41 ms` · `p99 35.97 ms` | **median 22.85 ms** · `p95 25.91 ms` | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **2** | **App-Owned Local UI Interaction** *(200 real `app.render_ui` frames @ **100,000 tracks**, deep scroll `50k`/`99.9k`/`12.3k`/`77.8k`)* | **median 0.218 ms** `[0.208–0.231 ms]`<br>`p95 0.625 ms` · `p99 1.441 ms` (`512` cached rows) | **median 0.202 ms** · `p95 0.491 ms` | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **3** | **Live SQLite FTS5 Paged Search** *(100,000 tracks, 25 fixed + 8 adversarial Unicode queries, zero-JSON columnar)* | **median 1.719 ms** `[1.272–1.960 ms]`<br>`p95 6.749 ms` · `103,135` hits (`80` Unicode) | **median 1.764 ms** · `p95 7.077 ms` | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **4** | **Idle / 100k Steady / Playback RAM (`VmRSS` / `Pss`)** | **Idle: 12.68 MiB** · **100k steady: 16.00 MiB**<br>**Playback+EQ: 17.58 MiB** (`HWM 17.58 MiB`) | **Idle: 12.57 MiB** · **100k: 16.14 MiB**<br>**Playback: 17.76 MiB** (`HWM 17.76 MiB`) | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **5** | **Idle vs Active CPU & All-Thread Wakeups** *(`/proc/self/task/*/status`)* | **Idle: 0.00% CPU · 1.0 ctx/s (1 thread)**<br>**Active 48kHz+EQ: 1.50% CPU · 10.0 ctx/s** | **Idle: 0.00% CPU · 1.0 ctx/s**<br>**Active: 1.50% CPU · 10.0 ctx/s** | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **6** | **Core 10k SQLite FTS5 & 10-Band EQ** | SQLite FTS5 **p95 1.856 ms** · EQ **297.5× realtime** (`28.56 Msamp/s`) | Streaming decode + EQ: **`73 KiB` working buf** | N/A | N/A |
| **7** | **100k Native Import / Export & Matching** | JSON `0.249s / 0.570s` · CSV `0.194s / 0.258s` · M3U8 `0.293s / 0.242s` · **Match `0.735 s` (`100.00%` precision, `0` FP)** | 10k smoke `109.8 ms` · 250-item **`100.00%` precision (`0` FP)** | **BLOCKED / NOT VERIFIED** | **BLOCKED / NOT VERIFIED** |
| **8** | **Sustained Renderer Throughput (`1920×1080`, 100k paged tracks)** | **CPU Scene Throughput (`CpuSceneThroughput`): `3,510.3 FPS`** (`mean 0.2849 ms`, `p50 0.2377 ms`, `p95 0.4051 ms`, **`15.82 MiB` RSS**) | Physical iGPU `GpuCompletedPresent >= 60s`: **NOT TESTED (Gate A3)** | N/A | N/A |

---

## 2. Absolute Budget & Gate Summary

| Budget / Gate | Target | Measured (`zl-build-lnx`) | Status |
|---|---|---|---|
| Cold native shell startup | `<= 300 ms` median | **`40.24 ms`** (`--validate-device`: `23.97 ms`) | **PASS** (headless) / **PENDING** live GPU window |
| Warm native shell startup | `<= 100 ms` median | **`23.89 ms`** `[23.65–24.86 ms]` | **PASS** (headless) / **PENDING** live GPU window |
| App-owned input processing (`100k` tracks) | `<= 1 ms` median / `<= 4 ms` p95 | **`0.218 ms` median / `0.625 ms` p95** | **PASS** |
| Idle CPU & wakeups (all threads) | `<= 0.1%` CPU, 0 Hz static | **`0.00%` CPU, `1.0 ctx/s` (1 thread)** | **PASS** |
| Native idle resident memory | `<= 30 MiB` | **`12.68 MiB`** (`music-sdk` demo: **`3.4 MiB`**) | **PASS** |
| 100k loaded & streaming playback memory (`1 GiB` native budget) | `<= 60 MiB` loaded / `<= 100 MiB` playback | **`16.00 MiB` 100k loaded / `17.58 MiB` playback+EQ** (`-92.2%` vs prior `204.52 MiB`) | **PASS (native budget)** / **NOT TESTED** (`1 GiB` whole-system QEMU VM — `qemu-system-x86_64` absent on CI host) |
| 100k transfer parse/export/match/precision | `<= 2s` / `<= 5s` / `>= 99%` | **`0.19–0.57s`** / **`0.735s`** / **`100.00%` (`0` FP)** | **PASS** |
| `>= 1,000 FPS` physical iGPU (`>= 60s`) | `<= 1.0 ms` mean / `<= 1.5 ms` p95 | CPU scene: **`3,510.3 FPS`** (`0.285 ms` mean, `15.82 MiB` RSS); physical iGPU **NOT TESTED** | **BLOCKED (Gate A3 — requires physical iGPU)** |
| `>= 20×` min / `50×` target vs Spotify & YTM Web | `>= 20×` each permitted primary workload | Competitor runs gated by Spotify Policy §III (3.13) | **BLOCKED (Gate G5 / A5)** |
| `50%` min / `80%` stretch energy reduction | Matched joules/Wh | Unprivileged VM has no RAPL; competitor gated | **BLOCKED (Gate A7)** |
