# ZeroLog Music — Whole-System & Incremental Energy Measurement Protocol (`docs/performance/ENERGY_PROTOCOL.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gate:** **Gate A7** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)) · Coupled Master Gate: **G5** ([`docs/RELEASE_GATES.md`](../RELEASE_GATES.md))  
**Compliance References:** [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) (`CMP-SP-07`) · [`policy/approval-registry.json`](../../policy/approval-registry.json) (`CMP-SP-04`, `CMP-YT-04`) · [`benchmarks/README.md`](../../benchmarks/README.md) · [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md)

> ### Non-Negotiable Energy & Comparative Performance Targets (Gate A7 / G5 — Verbatim)
> - **Incremental Application Energy Reduction:** **`50%` minimum / `80%` stretch** lower **incremental application energy** (Joules / Watt-hours) on matched, equivalent, **permitted** workloads.
> - **Comparative Speedup (Inherited Master Mission):** **`>= 20x` minimum / `50x` target** comparative speedup on defined, equivalent, **permitted** primary workloads.
> - **Zero Fabricated Numbers / Zero Unauthorized Competitor Runs:** On the headless Linux CI server (`Linux 6.12.118+deb13-cloud-amd64`), neither physical RAPL/battery/external power instrumentation nor written Spotify/Google benchmarking permission exists. ZeroLog physical energy trials are **`NOT TESTED — REQUIRES PHYSICAL HARDWARE & POWER METER`**, and all Spotify Desktop / YouTube Music Web comparisons are **`BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)`**.

---

## 1. Gate A7 / G5 Compliance Lock (Prohibition on Unauthorized Competitor Benchmarking)

Per **Spotify Developer Policy §III (3.13)** (`https://developer.spotify.com/policy`) and ZeroLog's zero-circumvention governance (`policy/PROVIDER_COMPLIANCE.md` `CMP-SP-07`, `policy/approval-registry.json` `CMP-SP-04` & `CMP-YT-04`):

1. **Zero Unauthorized Competitor Profiling:** Automated harnesses (`scripts/bench/run-benchmarks.ps1`, `scripts/bench/run-benchmarks.sh`) and manual energy test runs **MUST NOT** launch, profile, or publish power/energy measurements of **Spotify Desktop** or **YouTube Music Web** until explicit written benchmarking permission from Spotify AB and Google/YouTube is recorded in [`policy/approval-registry.json`](../../policy/approval-registry.json).
2. **Permitted Unblocked Scope (Today):**
   - **ZeroLog-Only Energy Characterization:** Measuring ZeroLog Music (`edition-core` & synthetic workloads) across AC and Battery modes and across all four operating profiles (`Automatic`, `Balanced`, `Eco`, `Extreme Performance`) on physical hardware is 100% permitted and required prior to Gate A7 hardware sign-off.
   - **Permitted Open-Source Synthetic Reference Baseline (Internal Engineering Check Only):** Engineers MAY optionally compare ZeroLog Music against a clean, self-authored MIT-licensed reference web/Electron audio harness playing the exact same local CC0/public-domain FLAC fixture — **NEVER** loading Spotify or YouTube. Any such measurement MUST be labeled **`SYNTHETIC OPEN-SOURCE BASELINE (NOT SPOTIFY / NOT YOUTUBE)`** and NEVER used to claim Gate G5 / Spotify / YouTube comparative sign-off.
3. **Locked Competitor Cells:** Every Spotify Desktop and YouTube Music Web energy/power cell MUST display **`BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)`** until Gate G5 / A10 is formally cleared.

---

## 2. Physical Energy Metric Definitions (Whole-System vs. Incremental Energy)

Reporting CPU percentage alone hides display, GPU, memory-controller, and timer-coalescing energy waste; reporting raw wall watts alone hides application delta inside fixed display/chassis draw. This protocol mandates reporting **both Whole-System Energy and Incremental Application Energy** in **Joules (J)**, **Watt-hours (Wh)**, and **average Watts (W)**.

### 2.1 Authoritative Mathematical Formulas

Let $T$ be the measured steady-state window duration in seconds (after discarding the stabilization warm-up window):

1. **Whole-System Energy ($E_{\text{total}}$) & Average Whole-System Power ($\bar{P}_{\text{total}}$):**
   $$E_{\text{total}} = \int_{t_0}^{t_0 + T} P_{\text{sys}}(t)\,dt \quad [\text{J}], \qquad E_{\text{total,Wh}} = \frac{E_{\text{total}}}{3{,}600} \quad [\text{Wh}], \qquad \bar{P}_{\text{total}} = \frac{E_{\text{total}}}{T} \quad [\text{W}]$$
2. **Matched Idle OS Baseline Energy ($E_{\text{baseline}}$):**
   Measured over identical duration $T$ on the exact same physical machine, identical display brightness (fixed calibrated nits / OS brightness step), identical audio endpoint, identical radio/network state, and ZeroLog Music **not running**. Baseline trials MUST be interleaved with application trials (`B-A-B-A-...`) to cancel battery state-of-charge drift and ambient thermal drift.
3. **Incremental Application Energy ($\Delta E_{\text{app}}$) & Average Incremental Power ($\Delta \bar{P}_{\text{app}}$):**
   $$\Delta E_{\text{app}} = E_{\text{total,app}} - E_{\text{baseline}} \quad [\text{J or Wh}], \qquad \Delta \bar{P}_{\text{app}} = \frac{\Delta E_{\text{app}}}{T} \quad [\text{W}]$$
4. **Comparative Incremental Energy Reduction (Permitted Baselines / Post-G5 Only):**
   $$\text{Reduction \%} = \left(1 - \frac{\Delta E_{\text{ZeroLog}}}{\Delta E_{\text{PermittedRef}}}\right) \times 100\%$$
   - **Minimum Gate Target:** **`>= 50.0%`** lower incremental application energy (with **10,000-resample bootstrap 95% CI lower bound `>= 50.0%`** over `>= 5` interleaved trial pairs).
   - **Stretch Target:** **`>= 80.0%`** lower incremental application energy.
5. **Mandatory Companion Context:** Every incremental energy table MUST ALSO publish:
   - Absolute whole-system power $\bar{P}_{\text{total}}$ (W) and baseline $\bar{P}_{\text{baseline}}$ (W)
   - Estimated battery life delta (hours) for the tested laptop battery design capacity (Wh)
   - Sensor noise floor / baseline standard deviation $\sigma_{\text{baseline}}$ (W) — if $\Delta \bar{P}_{\text{app}} < 2\,\sigma_{\text{baseline}}$, the run MUST be flagged `BELOW_NOISE_FLOOR` and re-tested on a higher-resolution external meter or longer window $T$.

---

## 3. Cross-Platform Instrumentation Stack (OS Counters + External Hardware Meter)

| Platform | Primary Software / Telemetry Instrumentation | Key Counters Captured | Required Commands / Collection Notes | Limitations & Calibration Requirement |
| --- | --- | --- | --- | --- |
| **Windows 10 / 11** | `powercfg /srumutil` (Energy Estimation Engine E3) · `powercfg /energy` · Windows Energy Meter Interface (`EMI` / RAPL via PresentMon / Intel Power Gadget) · WMI `root\wmi::BatteryStatus` (`DischargeRate` mW) · `wpr -start Power` / WPA | Package/Core/iGPU RAPL (J, W), SRUM per-app energy (mJ), battery discharge rate (mW), timer resolution (ms), dGPU D3cold residency (%) | `powercfg /srumutil /output srum-energy.csv /csv`, `wpr -start Power -filemode` / `wpr -stop zerolog-power.etl`, plus `scripts/bench/run-benchmarks.ps1` (`Get-BatteryRateMw`) | SRUM E3 is model-estimated; MUST cross-validate against hardware RAPL and external USB-C/wall meter on primary reference machine. |
| **Linux (x64 & ARM64)** | Intel/AMD **RAPL** (`/sys/class/powercap/intel-rapl:0/energy_uj` + subzones `core`, `uncore`/iGPU, `dram`) · `perf stat` power events · `powerstat -R 1 <N>` · `powertop --csv` · `/sys/class/power_supply/BAT*/power_now` · `/proc/<pid>/task/*/status` | Hardware RAPL microjoules (wraparound-safe via `max_energy_range_uj`), battery instantaneous power (µW), package C-state residency (PC6/PC8/PC10), all-thread wakeups/sec | `sudo perf stat -a -e power/energy-pkg/,power/energy-gpu/ -- sleep 900` and `powerstat -R -d 10 1 900`; ARM64 SBCs without RAPL MUST use external USB-C/DC meter | RAPL excludes display backlight, VR losses, and SSD/audio DAC; pair with `BAT*/power_now` (battery) and external meter (AC). |
| **macOS (Apple Silicon & Intel)** | `sudo powermetrics` (`cpu_power`, `gpu_power`, `ane_power`, `tasks`, `battery` samplers) | Combined CPU + GPU + ANE mW, per-process idle wakeups/sec, Energy Impact, battery discharge mW | `sudo powermetrics --samplers cpu_power,gpu_power,ane_power,tasks,battery -i 1000 -n 900 --format plist -o macos-energy.plist` | `powermetrics` reports SoC package power (excluding display/speaker amp); pair with USB-C inline meter for whole-system AC truth. |
| **External Hardware Power Meter (Gold Standard)** | **Laptops (USB-C PD):** Power-Z KM003C / Monsoon / Otii Arc Pro (`>= 10 Hz` CSV logging)<br>**Desktops (AC Wall):** Yokogawa WT310E / Watts Up? Pro / calibrated Shelly Plug S (`>= 1–10 Hz`) | True whole-system electrical power $V(t)\cdot I(t)$ (W) & integrated energy (J / Wh) including display, VRM, RAM, SSD, audio codec, and dGPU leaks | Sync host monotonic clock to logger; on AC laptop tests, hold battery at fixed charge-limit bypass (e.g. 80% Conservation/Charge-Threshold mode) so charging current = `0 mA` | **Mandatory for Gate A7 final certification.** Eliminates OS estimation bias and captures discrete GPU / audio DAC / backlight overhead. |

### 3.1 Reproducible Platform Energy Capture Commands

```powershell
# Windows 10 / 11 (Administrator PowerShell — ZeroLog-only workload T = 900 s)
powercfg /srumutil /output srum-before.csv /csv
wpr -start Power -filemode
Start-Sleep -Seconds 900
wpr -stop zerolog-power.etl
powercfg /srumutil /output srum-after.csv /csv
```

```bash
# Linux x64 (Intel/AMD RAPL + powerstat + battery sysfs — ZeroLog-only workload T = 900 s)
sudo perf stat -a -e power/energy-pkg/,power/energy-cores/,power/energy-gpu/,power/energy-ram/ -- sleep 900
powerstat -R -d 10 1 900 > powerstat-900s.log
```

```bash
# macOS (Apple Silicon & Intel — ZeroLog-only workload T = 900 s)
sudo powermetrics \
  --samplers cpu_power,gpu_power,ane_power,tasks,battery \
  -i 1000 -n 900 --format plist -o macos-energy-900s.plist
```

---

## 4. Environmental Controls & Matched AC / Battery Workloads

### 4.1 Mandatory Pre-Run Environmental Lock

Before every measurement session (both AC and Battery), record and lock:
1. **Display Brightness:** Fixed hardware luminance (target `150 nits` or exact OS brightness percentage, e.g. `50%`, adaptive brightness / True Tone / ambient light sensor **OFF**).
2. **Audio Output & Volume:** Fixed wired headphone/line-out load (or fixed USB DAC) at exact matched OS volume (e.g., `50%`) and matched player volume (`100%`) so speaker amplifier variance never skews results.
3. **Background OS Hygiene:** Disable OS indexing (Windows Search, Spotlight, Tracker/Baloo), disable automatic OS updates, close unrelated apps/browser tabs, lock Wi-Fi/Bluetooth state (`OFF` for offline workloads W1–W5; fixed local AP for permitted streaming workload W6).
4. **Battery SoC Window (Battery Trials Only):** Start every battery trial strictly between **80% and 40% State of Charge** so Li-ion voltage sag and top-end trickle charge never skew discharge rate; alternate baseline and workload trials in interleaved order (`B1 -> Z1 -> B2 -> Z2 ...`, **`>= 5` repetitions**).
5. **Thermal Pre-Conditioning:** Run a `>= 2 min` stabilization warm-up before starting the energy integrator so fan speed and chassis temperature reach steady state.

### 4.2 Matched Workload Suite (`W1`–`W6`)

| Workload ID | Name | Window Duration ($T$) & Reps | Exact Execution Specification | Power States Tested | Gate / Permission Status |
| :---: | --- | :---: | --- | :---: | :---: |
| **W1** | **Visible Idle (`0 Hz` Render-on-Demand)** | `>= 15 min` (`900 s`) × `>= 5` reps (after 2 min settle) | 100k library loaded, window visible at `1920x1080`, playback paused, zero input. Verify `idle_repaint_count == 0`, idle CPU `<= 0.1%`, dGPU in D3cold (`0 W`). | AC + Battery | **Permitted** · `NOT TESTED` (Requires physical hardware) |
| **W2** | **Minimized / Hidden Native Playback** | `>= 15 min` × `>= 5` reps (plus 60 min endurance soak) | Continuous local `48 kHz` stereo FLAC/MP3 playback + 10-band EQ (`PlaybackDomain::Local`), window minimized (`0 FPS` GPU render). | AC + Battery | **Permitted** · `NOT TESTED` (Requires physical hardware) |
| **W3** | **Visible Native Playback (Sparse Tick)** | `>= 15 min` × `>= 5` reps | Same `48 kHz` stereo local playback + 10-band EQ with visible `1920x1080` window (`1–2 Hz` sparse progress tick only). | AC + Battery | **Permitted** · `NOT TESTED` (Requires physical hardware) |
| **W4** | **Active 100k Library Browse, FTS5 Search & Scroll** | `>= 15 min` × `>= 5` reps | Deterministic scripted scroll + 25-term SQLite FTS5 search cadence + layout switching (`Library`/`Discovery`/`Classic`) at `1920x1080`. | AC + Battery | **Permitted** · `NOT TESTED` (Requires physical hardware) |
| **W5** | **Offline Library Export & Matching (`transfer-*`)** | Full 100k batch × `>= 5` reps | End-to-end 100k Canonical JSON v1.0.0 + OWASP CSV export + local deterministic matching (`transfer-core`/`transfer-formats`); measures total **Joules per 100k tracks**. | AC + Battery | **Permitted** · `NOT TESTED` (Requires physical hardware) |
| **W6** | **Permitted Commercial Streaming Comparison** | `>= 15 min` × `>= 5` interleaved pairs | Side-by-side matched playback & library browse comparing ZeroLog Music against Spotify Desktop and YouTube Music Web with identical window size, brightness, volume, codec class, and full process-tree attribution. | AC + Battery | **`BLOCKED — GATE G5 / A7`** *(Pending written Spotify §III 3.13 & Google/YouTube permission)* |

---

## 5. Operating Profile Energy Reporting Matrix (`Automatic` / `Balanced` / `Eco` / `Extreme Performance`)

Every physical energy report MUST disclose all four operating profiles separately so `Extreme Performance` (opt-in uncapped throughput mode) is never conflated with `Automatic` (default) or `Eco` (battery / 1 GB RAM mode):

| Operating Profile | Power Mode | Baseline $\bar{P}_{\text{base}}$ (W) | W1 Idle $\Delta E$ (J) / $\Delta\bar{P}$ (W) | W2 Min Playback $\Delta E$ (J) / $\Delta\bar{P}$ (W) | W3 Vis Playback $\Delta E$ (J) / $\Delta\bar{P}$ (W) | W4 Active 100k $\Delta E$ (J) / $\Delta\bar{P}$ (W) | vs. Permitted Reference ($\Delta E$ Reduction %) | Status (2026-12-08) |
| --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **`Automatic` (Default)** | AC / Battery | *Pending* | *Pending* | *Pending* | *Pending* | *Pending* | **`BLOCKED / NOT VERIFIED`** *(Gate G5 / A7)* | **`NOT TESTED — REQUIRES PHYSICAL HARDWARE`** |
| **`Balanced`** | AC / Battery | *Pending* | *Pending* | *Pending* | *Pending* | *Pending* | **`BLOCKED / NOT VERIFIED`** *(Gate G5 / A7)* | **`NOT TESTED — REQUIRES PHYSICAL HARDWARE`** |
| **`Eco` (Battery & 1 GB RAM)** | AC / Battery | *Pending* | *Pending* | *Pending* | *Pending* | *Pending* | **`BLOCKED / NOT VERIFIED`** *(Gate G5 / A7)* | **`NOT TESTED — REQUIRES PHYSICAL HARDWARE`** |
| **`Extreme Performance` (Opt-In)** | AC *(Battery discouraged with UI notice)* | *Pending* | *Pending* | *Pending* | *Pending* | *Pending* | *N/A — Uncapped throughput mode (disclosed honestly)* | **`NOT TESTED — REQUIRES PHYSICAL HARDWARE`** |

### 5.1 Gate A7 Pass Requirements

1. **Part A — ZeroLog Physical Energy Characterization (Unblocked by G5):** Complete W1–W5 across `Automatic`, `Balanced`, `Eco`, and `Extreme Performance` on at least one physical Windows 11 laptop, one physical Linux laptop, and (for macOS sign-off) one Apple Silicon Mac using OS telemetry + external USB-C/wall meter, confirming `W1` idle incremental power approaches `0 W` (`<= 0.1%` idle CPU, `0` repaints, `0 W` dGPU wake).
2. **Part B — Comparative `50%` Minimum / `80%` Stretch Incremental Energy Verification (Gated by G5 / A10):**
   - Record written Spotify (§III 3.13) and Google/YouTube benchmarking authorization in [`policy/approval-registry.json`](../../policy/approval-registry.json).
   - Execute matched interleaved W6 trials (AC + Battery) measuring full process trees (including browser/WebView/helper processes).
   - Verify **10,000-resample bootstrap 95% CI lower bound `>= 50.0%`** incremental energy reduction (and report progress toward the **`80.0%` stretch target**), alongside **`>= 20x` minimum / `50x` target** comparative workload speedup.
