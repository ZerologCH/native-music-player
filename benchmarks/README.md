# ZeroLog Music — Reproducible Benchmark Suite & Protocol (`v2.0.0`)

**Protocol Version:** `2.0.0` (Frozen Section 3.3 Statistical Protocol + Section 3.2 Compliance Gate)  
**Machine-Readable Output Schema:** [`benchmarks/schema-v2.json`](schema-v2.json)  
**Primary Harnesses:** [`scripts/bench/run-benchmarks.sh`](../scripts/bench/run-benchmarks.sh) (Linux) · [`scripts/bench/run-benchmarks.ps1`](../scripts/bench/run-benchmarks.ps1) (Windows 10/11)

> ### Core Engineering Mission (Non-Negotiable)
> **"20x minimum performance advantage and 50x engineering target against Spotify Desktop and YouTube Music Web on defined, equivalent, permitted primary workloads — MUST HAVE, NON-NEGOTIABLE."**

---

## 1. Section 3.2 Compliance Gate (Gate G5 — Mandatory)

- **Spotify Developer Policy §III (3.13)** restricts benchmarking or analyzing the Spotify Service without written Spotify permission.
- **Zero-Fabrication & Zero-Unauthorized-Execution Rule:**
  1. Default invocations of `run-benchmarks.sh` and `run-benchmarks.ps1` **NEVER** launch, inspect, or benchmark `Spotify.exe`, `spotify`, or YouTube Music browser windows.
  2. Default runs execute **ZeroLog Music profiling + deterministic synthetic reference workloads (`SyntheticProvider`)** only.
  3. All competitor comparison cells in [`docs/BENCHMARKS.md`](../docs/BENCHMARKS.md) and [`docs/PERFORMANCE_REPORT.md`](../docs/PERFORMANCE_REPORT.md) MUST read **`BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)`** until explicit written authorization is recorded in [`policy/approval-registry.json`](../policy/approval-registry.json).
  4. On Windows, any future authorized competitor evaluation inside `scripts/bench/run-benchmarks.ps1` is hard-locked behind **both** `-WrittenProviderPermissionGranted` and `-PolicyPermissionReference "<approval-id>"`.

---

## 2. Frozen Section 3.3 Statistical & Measurement Protocol (`v2.0.0`)

Every compliant `v2.0.0` run MUST adhere to the following rules and validate against [`benchmarks/schema-v2.json`](schema-v2.json):

### 2.1 Trial Counts, Warmup & Dispersion
- **Warmup Separation:** Warmup iterations (`>= 5` for process startup; `>= 10` for UI frame rendering; `>= 5` for FTS5 search) are executed first and **strictly discarded** from measured distributions.
- **Sample Size (`n`):**
  - Process startup (warm): **`30–100` trials** (default `30` external `--bench-startup-frame` spawns).
  - Search latency (`1k`, `10k`, `100k`): **`>= 50` queries** across deterministic vocabulary.
  - UI input-to-render latency: **`>= 200` interactive frames** (layout swaps, search input, pointer movement, wheel scroll).
  - Audio decode & 10-band EQ: **`>= 30` passes** over deterministic 48 kHz stereo PCM fixture.
- **Mandatory Summary Statistics (`DistributionStats`):**
  - `n`, `warmup_discarded`
  - `min`, `median`, `mean`, `stddev`, `iqr`, `mad`, `p95`, `p99`, `max`
  - **Bootstrap 95% Confidence Interval on Median:** **`10,000` resamples** (`bootstrap_resamples = 10000`) using a fixed deterministic RNG seed (`bootstrap_seed`), reporting `ci95_low` and `ci95_high`.

### 2.2 Library Scaling Fixtures (`1k`, `10k`, `100k`) & `SyntheticProvider`
- **Deterministic Fixtures:** Generated deterministically without network access at three explicit library scales:
  - **`1,000` tracks (`1k`)** — small library baseline
  - **`10,000` tracks (`10k`)** — standard active collector library
  - **`100,000` tracks (`100k`)** — heavy archive stress scale
- **SQLite FTS5 + Virtualized UI:** Measures bulk transaction insert, FTS5 full-text query latency (`median`, `p95`, `p99`, 95% CI), full load-to-usable wall time, and O(visible_rows) virtualized `egui` tessellation latency at `1k`, `10k`, and `100k`.
- **`SyntheticProvider` Reference Workload:** Exercises the complete `MusicProvider` trait (paginated browse, deterministic search, `PlayerActor` lease transfer, `GenerationId` stale-callback rejection, Disconnect token/cache purge) with zero real third-party network calls.

### 2.3 Accurate OS Resource & Wakeup Accounting
- **Linux All-Thread Wakeups:** Context switches (`voluntary_ctxt_switches` + `nonvoluntary_ctxt_switches`) MUST be summed across **every thread** in `/proc/<pid>/task/*/status` (never `/proc/self/status` main-thread-only, which undercounts Tokio workers, audio decode threads, and loopback bridge threads).
- **Windows Scoped Process/Job-Object Tree:** Memory (`WorkingSet64`, `PrivateMemorySize64`), CPU utilization, and process counts MUST be measured strictly over the benchmarked process's **Windows Job Object / PID descendant tree** — never via global `Get-Process -Name`.
- **Single-Run JSON -> Markdown:** Harnesses MUST execute `--bench-full --format json` **exactly once per hardware profile** and render the Markdown summary directly from that captured JSON file so JSON and Markdown reports always represent the exact same run.
- **Idle Render-on-Demand Verification:** Idle observation window MUST verify `0` unnecessary UI repaints and near-`0%` idle CPU/GPU utilization.

### 2.4 Hardware Profiles
1. **`standard` (`linux-standard` / `windows-standard`):** Native host CPU scheduling and default iGPU-preferred `wgpu` adapter.
2. **`low-end-2core` (`linux-low-end-2core` / `windows-low-end-2core`):** Constrained older/low-end simulation pinned to **2 logical cores** (`taskset -c 0,1`, `TOKIO_WORKER_THREADS=1`, `WGPU_BACKEND=gl` on Linux; Job Object / `ProcessorAffinity 0x3` on Windows).

---

## 3. Running the Suite

### Linux
```bash
./scripts/bench/run-benchmarks.sh
```

### Windows 10 / 11 (PowerShell)
```powershell
# Standard profile (ZeroLog-only + synthetic workloads):
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe

# Constrained 2-core low-end hardware simulation:
.\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe -LowEnd2Core
```

Outputs are written to `./bench-output/` as validated JSON (`schema_version: "2.0.0"`) and single-run rendered Markdown.
