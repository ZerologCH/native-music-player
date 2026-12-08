# ZeroLog Music — Offline Performance & Low-Resource Benchmark Protocol (`docs/offline/BENCHMARKS.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Baseline Reference:** [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md) (`v2.1.0` schema, `zl-build-lnx`)  
**Coupled Performance Protocols:** [`docs/performance/1GB_RAM_TEST_PLAN.md`](../performance/1GB_RAM_TEST_PLAN.md) · [`docs/performance/1000FPS_PROTOCOL.md`](../performance/1000FPS_PROTOCOL.md) · [`docs/performance/ENERGY_PROTOCOL.md`](../performance/ENERGY_PROTOCOL.md) · [`docs/BENCHMARKS.md`](../BENCHMARKS.md)  
**Coupled Release Gates:** **`O4`** ([`RELEASE_GATES.md`](RELEASE_GATES.md)), **`G3`**, **`G5`**, **`A3`**, **`A4`**, **`A5`**, **`A7`** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md))

> ### Non-Negotiable Targets & Honesty Discipline (Zero Relaxed Thresholds)
> 1. **Zero Lowered Targets:** Adding `crates/music-offline` and the Native Downloads UI MUST NOT relax any existing mission target:
>    - **`1 GiB` total system RAM** supported lightweight Linux profile (`<= 30 MiB` native idle, `<= 60 MiB` loaded 100k library, `<= 100 MiB` active playback, `<= 0.1%` idle CPU)
>    - **`>= 1,000 FPS` sustained** (`<= 1.0 ms` mean, `<= 1.5 ms` p95) on a declared suitable reference iGPU in the populated `1920×1080` 100k scene
>    - **`>= 20×` minimum / `50×` target** comparative speedup and **`50%` min / `80%` stretch** incremental energy advantage on defined, equivalent, **permitted** workloads
> 2. **Strict Separation of Evidence:** Headless CPU throughput (`CpuSceneThroughput`), encrypted fixture pipeline metrics, physical reference iGPU completion (`GpuCompletedPresent`), whole-system `1 GiB` Linux VM trials, and permitted comparative benchmarks are **always measured and reported separately**.
> 3. **No Extrapolation from Fixtures:** Local synthetic fixture encryption/disk throughput MUST NEVER be presented as real Spotify or YouTube Music download speeds or offline mobile battery savings.
> 4. **Zero Fabricated Metrics:** Every unexecuted benchmark cell in this protocol remains explicitly marked **`PENDING EXECUTION`**, **`HARDWARE NOT TESTED`**, or **`BLOCKED`** until raw JSON/log evidence is captured in [`TEST_REPORT.md`](TEST_REPORT.md).

---

## 1. Verified Pre-Offline Baseline (`v2.1.0` on `zl-build-lnx`, `2026-12-08`)

Every Gate **`O4`** regression check compares post-offline builds directly against these verified pre-offline measurements from [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md):

| Metric | Non-Negotiable Budget | Verified Pre-Offline Baseline (`zl-build-lnx`, Linux `x86_64`) | Hardware / Gate Status |
| --- | :---: | --- | :---: |
| **Idle Native RSS / PSS** | **`<= 30 MiB`** | **`12.68 MiB`** (`Pss 9.54 MiB` / `PrivDirty 8.15 MiB`) · `music-sdk` demo **`3.4 MiB`** | `PASS` *(Linux host)* |
| **Loaded 100k Library Steady-State RSS / PSS** | **`<= 60 MiB`** | **`16.00 MiB`** (`Pss 13.91 MiB` / `PrivDirty 7.50 MiB`; `-92.2%` after P0 sliding-window remediation) | `PASS` *(Linux host)* |
| **Active Streaming Playback + 10-Band EQ RSS** | **`<= 100 MiB`** | **`17.58 MiB`** (`VmHWM 17.58 MiB`, `73 KiB` Symphonia streaming scratch) | `PASS` *(Linux host)* |
| **Warm Process Startup (`n = 30`, 10k-bootstrap 95% CI)** | `<= 100 ms` median | **`23.89 ms`** `[95% CI: 23.65–24.86 ms]`, `p95 34.41 ms` (Cold: `40.24 ms`) | `PASS` *(headless)* |
| **Idle CPU & All-Thread Wakeups** (`/proc/<pid>/task/*/status`) | **`<= 0.1%` CPU**, `0 Hz` static | **`0.00%` CPU · `1.0 ctx/s` (1 thread)** | `PASS` |
| **100k UI Render & Headless CPU Scene (`1920×1080`)** | `< 1 ms` UI / `>= 1,000 FPS` iGPU | UI `0.218 ms` med / `0.625 ms` p95 · `CpuSceneThroughput`: **`3,510.3 FPS`** (`0.285 ms` mean, `15.82 MiB` RSS) | CPU `PASS` · Physical iGPU **`HARDWARE NOT TESTED` (`A3`)** |
| **Whole-System `1 GiB` Linux VM + 60-Min Soak** | `0` OOM, `0` dropouts | `qemu-system-x86_64` not installed on `zl-build-lnx` | **`HARDWARE NOT TESTED` (`A4`)** |
| **Comparative `20×`/`50×` Speedup & `50%`/`80%` Energy** | `>= 20×` / `50%` min | Locked by Spotify Policy §III (3.13) + no RAPL/meter on CI VM | **`BLOCKED` (`G5`/`A5`/`A7`)** |

---

## 2. Three-Way Lazy-Initialization & Startup Regression Protocol (`A` / `B` / `C`)

Offline functionality MUST be strictly lazy-initialized (`Option<Box<OfflineCoordinatorState>> = None` at boot) and MUST NOT delay the first usable frame, spawn idle polling threads, trigger background downloads without user choice, or issue persistent network calls for disabled routes.

**Never claim literal `0 ms` startup overhead without statistical proof.** Instead, execute **`n >= 30` trials** (up to `100` trials for warm start, discarding initial warmup trials, reporting median, IQR/MAD, p95, p99, and **10,000-resample bootstrap 95% CI** per `benchmarks/schema-v2.json`) across three explicit build/data configurations on the exact same machine:

| Case | Configuration | Mandatory Invariants & Pass Criteria |
| :---: | --- | --- |
| **Case A — Feature Disabled** | Build compiled without `offline-local` / `offline-synthetic-demo` (`--no-default-features --features edition-core`) | Reference baseline distribution (`median_A`, `CI_95_A`, `RSS_A`, `idle_CPU_A`, `threads_A`). |
| **Case B — Enabled, Unused (Lazy)** | Build compiled with `music-offline` enabled, empty vault, Downloads screen never opened during startup/idle measurement | • Startup delta `median_B - median_A` within declared measurement noise (overlapping 95% bootstrap CIs and `<= +2.0 ms` absolute ceiling).<br>• **`idle_RSS_B <= 30 MiB`** (target delta `<= +0.5 MiB` vs Case A).<br>• **`idle_CPU_B <= 0.1%`** of 1 logical core over `>= 60 s` (all threads).<br>• `startup_network_calls == 0`, `idle_repaint_count == 0`, `0` new idle polling threads. |
| **Case C — Enabled, Populated Vault (`1k` / `10k` / `100k` Manifest)** | Build compiled with `music-offline` enabled and pre-populated SQLite offline manifest (`1,000`, `10,000`, and `100,000` entries on disk), measured at boot **before** opening Downloads AND **after** opening & scrolling Downloads | • **Boot (before opening Downloads):** Lazy manifest handle stays unopened; startup latency matches Case B within noise; idle RSS **`<= 30 MiB`**.<br>• **Loaded 100k Manifest + 100k Library Open:** Paged SQLite manifest (`<= 512` resident rows) keeps combined steady-state RSS **`<= 60 MiB`** (`PSS + VmSwap + drm-resident`).<br>• **100k Downloads UI Scroll:** `ScrollArea::show_rows` CPU frame time `<= 1.0 ms` p95 (zero regression to 1,000 FPS pipeline). |

---

## 3. Deterministic Synthetic Audio Fixture Corpus Specification

All offline benchmarks and tests use **100% locally generated deterministic synthetic audio** — NEVER copyrighted music and NEVER real Spotify/YouTube streams.

| Fixture Class | Duration | Codec / Container | Sample Rate & Channels | Deterministic Generation Rule | Primary Benchmark Purpose |
| --- | :---: | --- | --- | --- | --- |
| **`SYN-SHORT-PCM`** | `10 s` | Uncompressed PCM WAV (16-bit LE) | `44.1 kHz`, Stereo (`~1.76 MiB`) | Fixed seed `0x5A4C_4F46_0001` multi-tone harmonic chirp + SHA-256 reference digest | Fast CI encryption/verification, cancellation, crash-recovery & corruption tests |
| **`SYN-STD-FLAC`** | `3 min` (`180 s`) | Lossless FLAC (16-bit) | `48 kHz`, Stereo (`~18–25 MiB`) | Fixed seed `0x5A4C_4F46_0002` modulated harmonic sweep + dynamic envelope | Standard streaming `ZLOF` v1 encryption/decryption throughput, first playable frame, playback+EQ peak RSS |
| **`SYN-STD-OGG`** | `3 min` (`180 s`) | Ogg/Vorbis (~192 kbps) | `44.1 kHz`, Stereo (`~4.3 MiB`) | Fixed seed `0x5A4C_4F46_0003` synthetic polyphonic sequence | Compressed streaming download/decrypt & playlist batch ingestion |
| **`SYN-LONG-FLAC`** | `15 min` (`900 s`) | Lossless FLAC (16-bit) | `48 kHz`, Stereo (`~90–120 MiB`) | Fixed seed `0x5A4C_4F46_0004` continuous non-repeating spectral progression | Proves **zero full-file RAM buffering** (peak RSS must stay `<= 100 MiB` even on `100+ MiB` files!) |
| **`SYN-MANIFEST-100K`** | `100,000` rows | SQLite offline manifest (`offline_items`) | Mixed states (`Playable`, `Queued`, `Paused`, `Failed`, `Expired`) | Deterministic generator with Unicode/CJK/long titles + small (`10`-track) and large (`1,000`-track) playlists | 100k paging RSS (`<= 60 MiB`), search/filter latency, and `ScrollArea::show_rows` UI frame time |

---

## 4. Offline Pipeline Benchmark Matrix (Required Measurements for Gate `O4`)

Every workload reports **full process-tree** memory (`VmRSS`, `VmHWM`, `Pss`, `Private_Dirty`, `VmSwap`, and `drm-resident` where DRM exists) and **all-thread CPU** (`/proc/<pid>/task/*/stat` + `status`). If a future authorized commercial provider helper process/SDK is ever attached, its footprint MUST be measured **both independently and in aggregate** with the Rust core.

| Bench ID | Workload Description | Separated Dimensions Measured | Target / Regression Guard |
| :---: | --- | --- | --- |
| **`OB-01`** | **Pure AES-256-GCM Chunk Crypto Throughput** (`64 KiB` chunks, RAM-to-RAM, `SYN-STD-FLAC` & `SYN-LONG-FLAC`) | Encrypt `MiB/s`, Decrypt+Verify `MiB/s`, per-chunk latency (`p50`/`p95`/`p99`), CPU utilization — **strictly separated from disk I/O and network**. | Hardware-specific baseline recorded; decrypt throughput must exceed `>= 20×` lossless 48 kHz stereo audio bitrate (`~1.5 MiB/s` PCM -> `>= 30 MiB/s` minimum on low-end CPUs) with zero regression. |
| **`OB-02`** | **End-to-End Vault Write + Atomic Commit** (`SYN-STD-FLAC`, `SYN-LONG-FLAC`, 10-track & 1,000-track playlists) | Total throughput (`MiB/s`), disk bytes written vs. plaintext size (write amplification ratio), fsync latency, peak `VmHWM` / `Pss`, and `music-power` concurrency (`Eco`: 1 job vs `Balanced`: 2 jobs). | Write amplification `<= 1.05×` (16 B tag + 4 B len per 64 KiB chunk = `0.03%` crypto overhead + SQLite journal); peak RSS `<= 60 MiB` (vault write idle) / `<= 100 MiB` (concurrent with playback). |
| **`OB-03`** | **First Playable Frame from Encrypted `ZLOF` v1** | Latency from `authorize_playback()` -> header MAC check -> chunk 0 AEAD decrypt -> Symphonia first decoded PCM frame (`n >= 30`, 95% CI). | Low-latency responsive start (`<= 25 ms` median on NVMe/SSD baseline; exact hardware baseline recorded). |
| **`OB-04`** | **Simultaneous Vault Ingestion + Active Local Playback + 10-Band EQ** | Concurrent active encrypted ingestion of `SYN-LONG-FLAC` while playing `48 kHz` stereo audio with 10-band EQ enabled. | Peak RSS **`<= 100 MiB`**; **`0` audio underruns/dropouts**; bounded CPU contention (`music-power` `Eco` respected). |
| **`OB-05`** | **Mid-Transfer Cancellation & Cleanup Latency** | Cancel active ingestion of `SYN-LONG-FLAC` at `~50%` progress (`n = 20`). | Bounded cancellation latency (`<= 50 ms` p95); **`0`** remaining `.zlof.part` or plaintext temp files; storage budget reclaimed accurately. |
| **`OB-06`** | **Crash Recovery (`SIGKILL` Mid-Write) & Disk-Full (`ENOSPC`)** | Kill worker mid-chunk write (`SIGKILL`) and simulate full-budget / `ENOSPC` tmpfs cap; measure startup/recovery duration, manifest integrity, and orphan cleanup. | Clean transactional recovery (`0` corrupt manifest rows, `0` leaked `.part`/plaintext files, `0` panics, `0` OOM); failed item cleanly marked `Failed` or `Paused`. |
| **`OB-07`** | **Idle CPU & All-Thread Wakeup Verification** (`>= 60 s` observation window, `1 s` sampling resolution) | Measure Case B (enabled-unused) and Case C (populated 100k vault, Downloads screen open at rest) over `>= 60 s`. Document OS timer resolution (`CLOCK_MONOTONIC` / `sysconf(_SC_CLK_TCK)`). | **`<= 0.1%` of 1 logical core**; `idle_repaint_count == 0`; `0` background polling wakeups. |
| **`OB-08`** | **100k Offline Manifest UI Frame Throughput** (`1920×1080`, rapid scroll & filter switching) | Headless `CpuSceneThroughput` (`egui` layout + `show_rows` tessellation over 100k offline manifest entries) + steady-state RSS. | Frame p95 `<= 1.0 ms`; RSS **`<= 60 MiB`**; zero regression vs pre-offline `3,510.3 FPS` headless baseline. |

---

## 5. Hardware Separation & Local-Only Owner Validation Protocol

Because headless CI servers (`zl-build-lnx`) have **no physical GPU**, **no KVM/QEMU hypervisor installed**, **no hardware power meter**, and **no smartphone battery telemetry**:

| Test Environment | What CAN Be Verified Here | What CANNOT Be Verified Here (Must Remain Honestly Open) |
| --- | --- | --- |
| **Headless Linux CI (`zl-build-lnx`)** | Startup A/B/C (`OB-01`–`OB-08`), native component RSS/PSS (`<= 30 / 60 / 100 MiB`), `<= 0.1%` idle CPU, all-thread wakeups, encryption/disk/cancel/crash benchmarks, headless `CpuSceneThroughput`. | Physical reference iGPU `1,000 FPS` (`Gate A3`), whole-system `1 GiB` Linux VM soak (`Gate A4`), physical power meter (`Gate A7`), real smartphone battery/thermal behavior. |
| **Dedicated `1 GiB` Linux QEMU/KVM Runner or Physical Low-End PC** | Full Gate `A4` (`1,024 MiB` total RAM, `0 MiB` swap & `512 MiB` zram) running `edition-core` + `OB-02`/`OB-04`/`OB-06` + 60-minute soak (`<= 0.05 MiB/min` slope, `0` OOM, `0` dropouts). | Reference iGPU `1,000 FPS` if running inside software `llvmpipe` or low-end non-reference GPU. |
| **Owner Laptop & Android 16 Smartphone Packages (`OWNER_TEST_GUIDE.md`)** | Physical iGPU `1,000 FPS` (`A3`), real NVMe/eMMC disk & battery/power draw (disclosing exact CPU, GPU, OS, driver, power-measurement tool, and limitations), physical screen-reader & `1024×600` / `200%` / `48 dp` UX verification. | Commercial provider comparative `20×`/`50×` speedups (`G5`/`A5`) and real Spotify/YouTube offline download measurements (`O5-S`/`O5-Y`) — strictly prohibited until written permissions exist. |

- **Strict Local-Only Reporting:** Owner validation packages write timestamped JSON/Markdown reports **strictly to a local directory on the owner's device** — zero automatic upload, zero telemetry endpoint, and zero device identifier collection.
- **No Server GPU Request:** Do **not** request a server GPU or prematurely mark Gate `A3` passed based on headless CPU numbers.
