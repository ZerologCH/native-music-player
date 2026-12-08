# ZeroLog Music — 1 GB Total System RAM Test Plan (`docs/performance/1GB_RAM_TEST_PLAN.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gates:** **Gate A1 & Gate A2** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)) · Coupled Master / Transfer Gates: **G3** ([`docs/RELEASE_GATES.md`](../RELEASE_GATES.md)), **T4** ([`docs/transfer/RELEASE_GATES.md`](../transfer/RELEASE_GATES.md))  
**Related Documents:** [`1000FPS_PROTOCOL.md`](1000FPS_PROTOCOL.md) · [`ENERGY_PROTOCOL.md`](ENERGY_PROTOCOL.md) · [`docs/sdk/SDK_GUIDE.md`](../sdk/SDK_GUIDE.md) · [`docs/sdk/COMPATIBILITY_MATRIX.md`](../sdk/COMPATIBILITY_MATRIX.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)

> ### Non-Negotiable 1 GB RAM & Native Footprint Targets (Gate A1 — Verbatim)
> - **Whole-System Operational Target:** Runs reliably end-to-end on **`1 GB` (`1,024 MiB`) total system RAM** on a supported lightweight Linux OS with **zero OOM kills**, **zero crashes**, and **zero audio dropouts**.
> - **ZeroLog Music Native Component Budgets:**
>   - **Idle (static UI, `0 Hz` render-on-demand):** **`<= 30 MiB`** RSS/PSS, **`<= 0.1%`** idle CPU
>   - **Loaded / Interactive (populated library, active search/scroll/UI):** **`<= 60 MiB`** RSS/PSS
>   - **Active Native Playback (`48 kHz` stereo + 10-band EQ + bounded cover cache):** **`<= 100 MiB`** RSS/PSS
> - **Zero Fabricated Numbers / Zero Fake Passes:** On the current 47 GiB headless cloud Linux CI server (`Linux 6.12.118+deb13-cloud-amd64`), no 1 GiB VM or physical low-end Linux test has yet been executed. All 1 GiB–8 GiB execution cells are explicitly marked **`NOT TESTED — REQUIRES 1 GiB LINUX VM / PHYSICAL LOW-END HARDWARE`**.

---

## 1. Whole-System RAM Tier Test Matrix (`1 GiB`, `2 GiB`, `4 GiB`, `8 GiB`)

Every tier below uses the exact same locked release binary (`--release --locked`, `Eco` profile auto-engaged at `<= 2 GiB` total RAM; `Automatic` at `>= 4 GiB`), measuring **both** ZeroLog Music's native process footprint **and** whole-system memory pressure (kernel + display server + lightweight WM + audio daemon + Secret Service + optional external provider browser/player when testing commercial journeys).

| RAM Tier | Total Guest / Host RAM | Supported Lightweight OS Stack | Swap / zram Matrix | ZeroLog Native Budgets (Idle / Loaded / Playback) | Expected Whole-System Scope & Honest Headroom Note |
| :---: | :---: | --- | --- | :---: | --- |
| **Tier 1 (Floor — Gate A1)** | **`1 GiB`** (`1,024 MiB`) | Debian 13 minimal or Alpine Linux 3.21 + Openbox (X11) or Labwc (Wayland) + ALSA / minimal PipeWire + `dbus` + `gnome-keyring-daemon` (idle OS footprint `~180–280 MiB`) | Tested in **2 sub-modes**:<br>(a) `0 MiB` swap (`swapoff -a`) — proves zero hidden swap masking for Core<br>(b) `512 MiB` `zram` (zstd) — evaluates realistic low-end desktop resilience | **`<= 30 MiB`** idle<br>**`<= 60 MiB`** loaded/interactive<br>**`<= 100 MiB`** active playback<br>**`<= 0.1%`** idle CPU | **ZeroLog Music Core (`edition-core`: local files, radio, self-hosted, offline transfer)** fits comfortably inside `1 GiB` with `>= 500 MiB` headroom. Official third-party Chromium/WebView/Spotify runtimes are tested separately and governed by **Section 5 Escalation Rule** (never bypassed!). |
| **Tier 2 (Low-End Standard)** | **`2 GiB`** (`2,048 MiB`) | Same lightweight Linux stack (plus Xfce / LXQt optional verification) | `0 MiB` swap and `1 GiB` `zram` | Same strict native budgets (`<= 30 / 60 / 100 MiB`, `<= 0.1%` idle CPU) | Comfortable headroom for Core + 100k library + offline transfer; evaluates whether official system browser OAuth + visible YouTube IFrame Player can coexist without thrashing. |
| **Tier 3 (Mainstream Entry)** | **`4 GiB`** (`4,096 MiB`) | Lightweight Linux + standard Ubuntu/Fedora desktop + Windows 10/11 entry laptop | OS default swap/pagefile | Same strict native budgets (`<= 30 / 60 / 100 MiB`, `<= 0.1%` idle CPU) | Standard desktop baseline including official browser OAuth, visible YouTube IFrame, and Spotify Connect evaluation (post-Gate G4). |
| **Tier 4 (Reference Desktop)** | **`8 GiB`** (`8,192 MiB`) | Windows 11 x64, Linux x64, macOS ARM64 | OS default swap/pagefile | Same strict native budgets (`<= 30 / 60 / 100 MiB`, `<= 0.1%` idle CPU) | Reference tier for standard multi-app desktop usage and Gate A3 iGPU dual-channel throughput testing (see [`1000FPS_PROTOCOL.md`](1000FPS_PROTOCOL.md)). |

---

## 2. Reproducible QEMU/KVM 1 GiB Linux VM & Physical Low-End Checklist

### 2.1 Reproducible QEMU/KVM Command (`1,024 MiB` Hard Memory Cap)

Use an exact, reproducible KVM guest with **no memory ballooning** and **explicit kernel `mem=1024M`** so the guest kernel sees strictly `1,024 MiB` total physical memory:

```bash
# Reproducible 1 GiB (1,024 MiB) Linux Test VM (Tier 1 — Gate A1)
# Swap out -m 1024M for 2048M / 4096M / 8192M for Tiers 2, 3, and 4.
# Prerequisite: minimal Debian 13 or Alpine 3.21 image with Openbox/Xorg or Labwc/Wayland,
# PipeWire/ALSA, gnome-keyring, dbus, smem, sysstat, procps, and zerolog release binary.
qemu-system-x86_64 \
  -name "zerolog-1gb-ram-gate-a1" \
  -machine q35,accel=kvm \
  -cpu host \
  -smp cores=2,threads=1,sockets=1 \
  -m 1024M \
  -no-reboot \
  -drive file=./images/debian13-minimal-openbox.qcow2,if=virtio,format=qcow2,cache=none \
  -device virtio-vga-gl \
  -display sdl,gl=on \
  -audiodev pa,id=snd0 \
  -device intel-hda -device hda-duplex,audiodev=snd0 \
  -netdev user,id=net0,hostfwd=tcp:127.0.0.1:2222-:22 \
  -device virtio-net-pci,netdev=net0 \
  -rtc base=utc \
  -serial mon:stdio
```

**Mandatory VM Configuration Notes:**
1. **No Hidden Host Page Cache or Ballooning:** `cache=none` disables host page-cache inflation of guest disk I/O; omit `-device virtio-balloon` so the guest always operates strictly within `1,024 MiB`.
2. **Graphics Disclosure:** Record whether guest rendering uses `virtio-vga-gl` (VirGL hardware-accelerated paravirtual GPU) or `virtio-vga` (`llvmpipe` software fallback). Software `llvmpipe` allocates framebuffers and LLVM JIT shader code in guest RAM, inflating RSS — both modes MUST be disclosed explicitly, and physical hardware validation (§2.2) is required to measure real iGPU shared memory honestly.
3. **Swap / zram Control:**
   - **Sub-Run A (Strict No-Swap):** Run `sudo swapoff -a` inside the guest before launching ZeroLog Music (`free -m` MUST show `Swap: 0`).
   - **Sub-Run B (Standard Low-End zram):** Configure `512 MiB` `zram0` (`zstd` compression, `swappiness=60`) and record exact `zramctl` compressed/uncompressed bytes and major page fault rates (`pgmajfault/s`).
4. **ZeroLog `Eco` Low-RAM Runtime Env:**
   ```bash
   TOKIO_WORKER_THREADS=1 ./native-music-player --diagnostics > tier1-diagnostics.json
   TOKIO_WORKER_THREADS=1 ./native-music-player --music-dir /home/tester/music-fixture
   ```

### 2.2 Physical Low-End Hardware Verification Checklist (Complements QEMU/KVM)

Because QEMU/KVM cannot replicate real unified-memory iGPU GEM/TTM allocations, real eMMC/SATA paging latency, or real thermal/USB-audio behavior, Gate A1 MUST also be verified on **at least one physical low-end machine**:

- [ ] **Candidate Hardware Class:** Dual-core x86_64 laptop/mini-PC/thin client (e.g., Intel Celeron N4020 / Pentium Silver / older Core i3/i5 booted with Linux kernel parameter `mem=1024M` in GRUB) **OR** ARM64 1 GiB SBC (e.g., Raspberry Pi 3B+ / 4B 1 GB / Orange Pi Zero 3 running minimal Debian/Alpine Linux).
- [ ] **Verify Kernel Memory Ceiling:** Confirm `/proc/meminfo` reports `MemTotal <= 1048576 kB` (`<= 1,024 MiB`) and record exact usable kernel memory after BIOS/iGPU stolen memory reservation.
- [ ] **Record Display & Audio Hardware:** Record native panel resolution (verify `1024x600` and `1366x768`), iGPU driver (`i915` / `amdgpu` / `vc4`), and audio output (`ALSA` / `PipeWire`).
- [ ] **Clean Boot Baseline:** Disable background browser sessions, auto-updaters (`unattended-upgrades`), and desktop file indexers (`tracker-miner`, `baloo`) before capturing baseline OS memory.

---

## 3. Memory, GPU Shared Memory, Swap/zram & Idle CPU Accounting Definitions

Zero hidden memory is allowed. Every measurement checkpoint MUST capture **all six accounting dimensions** across the **entire ZeroLog Music process tree** (and separately for any external provider browser/player process tree):

| Accounting Metric | Authoritative Linux Source | Exact Meaning & Why It Matters | Target (ZeroLog Native Process Tree) |
| --- | --- | --- | --- |
| **RSS (`VmRSS`)** | `/proc/<pid>/status` (`VmRSS`, `VmHWM`, `RssAnon`, `RssFile`, `RssShmem`) | Total resident physical pages mapped into the process (anonymous heap/stack + mapped binaries/libraries + shared memory). Peak watermark tracked via `VmHWM`. | Idle `<= 30 MiB` · Loaded `<= 60 MiB` · Playback `<= 100 MiB` |
| **PSS (Proportional Set Size)** | `/proc/<pid>/smaps_rollup` (`Pss`, `Pss_Anon`, `Pss_File`, `Pss_Shmem`) or `smem -P native-music-player` | Splits shared pages (`libc`, `libwayland`, Mesa) proportionally across sharing processes. Authoritative whole-system additive footprint (`sum(PSS) ≈ real RAM used`). | Idle `<= 30 MiB` · Loaded `<= 60 MiB` · Playback `<= 100 MiB` |
| **Private Commit / USS** | `/proc/<pid>/smaps_rollup` (`Private_Clean + Private_Dirty`) · Windows `PrivateMemorySize64` (Job Object) | Memory exclusively owned by ZeroLog Music that would be freed immediately on exit. Exposes heap leaks and SQLite/texture buffer bloat. | Recorded at every checkpoint; monotonic growth `<= 0.05 MiB/min` over 60-min soak |
| **GPU Shared Memory (GEM / TTM / Unified VRAM)** | `/proc/<pid>/fdinfo/*` (`drm-memory-*`, `drm-resident-*`, `drm-purgeable-*`), `/sys/kernel/debug/dri/*/gem_objects` (if root), plus `nmp-gpu::GpuDiagnostics` (`texture_cache_bytes`) | On unified-memory iGPUs, GPU textures, swapchains, and staging buffers live in system RAM even when omitted from `VmRSS`! MUST be added and reported explicitly alongside RSS/PSS. | `TextureCache <= 8 MiB` (`Eco` / 1 GB) / `<= 32 MiB` (`Balanced`); total `PSS + drm-resident` disclosed |
| **Swap & zram Accounting** | `/proc/<pid>/status` (`VmSwap`), `/proc/swaps`, `zramctl --output-all`, `/proc/<pid>/stat` (`majflt`), `/proc/vmstat` (`pswpin`, `pswpout`), `/proc/pressure/memory` (PSI `some` & `full`) | Prevents "fake low RSS" caused by the kernel paging anonymous memory out to swap/zram. Total committed native footprint is evaluated as **`PSS + VmSwap + drm-resident`**. | `0` OOM kills (`dmesg`); PSI `memory full avg60 < 5%`; zero audio dropouts under paging |
| **Idle CPU & All-Thread Wakeups** | Sum of `utime + stime` across `/proc/<pid>/task/*/stat` over `>= 60 s` idle window + sum of `voluntary_ctxt_switches + nonvoluntary_ctxt_switches` across `/proc/<pid>/task/*/status` | Captures EVERY thread (UI, Tokio, audio, bridge — never main-thread-only). Verifies true `0 Hz` render-on-demand (`idle_repaint_count == 0`). | **`<= 0.1%` idle CPU** over `>= 60 s` steady-state idle; `idle_repaint_count == 0` |

### 3.1 Reproducible Linux Read-Only Accounting Sampler

```bash
# Read-only per-checkpoint sampler (run against ZeroLog PID on Linux test guest/host)
sample_zerolog_mem_cpu() {
  local pid="$1"
  echo "=== Timestamp: $(date -u +%Y-%m-%dT%H:%M:%SZ) PID=${pid} ==="
  grep -E '^(VmPeak|VmSize|VmHWM|VmRSS|RssAnon|RssFile|RssShmem|VmSwap|Threads):' "/proc/${pid}/status"
  if [[ -r "/proc/${pid}/smaps_rollup" ]]; then
    grep -E '^(Rss|Pss|Pss_Anon|Pss_File|Pss_Shmem|Private_Clean|Private_Dirty|Swap|SwapPss):' "/proc/${pid}/smaps_rollup"
  fi
  echo "--- DRM GPU fdinfo (if physical DRI adapter present) ---"
  grep -hE '^drm-(memory|resident|purgeable|shared)-' "/proc/${pid}/fdinfo"/* 2>/dev/null || echo "drm-fdinfo: unavailable (headless or non-DRM)"
  echo "--- Whole-System /proc/meminfo & PSI ---"
  grep -E '^(MemTotal|MemFree|MemAvailable|Buffers|Cached|SwapTotal|SwapFree):' /proc/meminfo
  [[ -r /proc/pressure/memory ]] && cat /proc/pressure/memory
  echo "--- All-Thread Context Switches ---"
  awk '/^(voluntary|nonvoluntary)_ctxt_switches:/ { s[$1]+=$2 } END { for (k in s) print k, s[k] }' "/proc/${pid}"/task/*/status
}
```

---

## 4. Full End-to-End User-Journey Verification Checklist (1 GiB Total System RAM)

Every journey below MUST be executed sequentially inside the 1 GiB Linux environment (`Sub-Run A: no-swap` and `Sub-Run B: 512 MiB zram`) and recorded with exact sampler snapshots:

| # | User Journey | Exact Procedure | Mandatory Pass Criteria | Current Status (2026-12-08) |
| :---: | --- | --- | --- | :---: |
| **J1** | **Cold & Warm Launch to Idle** | Boot clean 1 GiB Linux OS, launch `native-music-player` (`edition-core`), wait 60 s untouched at static home screen. | `PSS + VmSwap <= 30 MiB`; `RSS <= 30 MiB`; idle CPU **`<= 0.1%`** over 60 s; `idle_repaint_count == 0`; `startup_network_calls == 0`; `0` OOM kills. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |
| **J2** | **First Login (Self-Hosted & Official Browser OAuth PKCE)** | (a) Core: connect user-operated OpenSubsonic/Navidrome server over HTTPS and save credential in Secret Service (`gnome-keyring`).<br>(b) Commercial *(Gated under G4)*: click Connect, complete RFC 8252 `127.0.0.1:<port>/callback` PKCE in official system browser, close browser, verify token in Secret Service. | Zero plaintext tokens on disk; post-auth native footprint returns to `<= 30 MiB` idle; browser coexistence measured honestly (if official browser OOMs at 1 GiB, trigger **Section 5 Escalation Rule** — NEVER bypass!). | (a) **`NOT TESTED`**<br>(b) **`BLOCKED`** *(G4 + 1 GiB VM)* |
| **J3** | **Session Restore & Zero Autoplay** | Start local FLAC playback, seek to `01:15`, quit cleanly, relaunch binary, observe 30 s idle. | Queue and exact position (`01:15`) restored; **`autoplay_on_restart == false`** (stays paused until user presses Play); single-instance lock prevents duplicate launch; idle RAM `<= 30 MiB`. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |
| **J4** | **100,000-Track Library Load, FTS5 Search & Virtualized Scroll** | Load deterministic 100,000-track SQLite FTS5 fixture, execute 25-term search queries, scroll rapidly top-to-bottom across `Library`, `Discovery`, and `Classic` at `1024x600`. | Loaded/interactive **`PSS + VmSwap <= 60 MiB`**; SQLite `cache_size = -2000`, `mmap_size = 0`; zero UI freeze or crash; `0` OOM kills. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |
| **J5** | **Active Multi-Codec Playback + 10-Band EQ + Radio** | Play consecutive `FLAC`, `MP3`, `AAC/M4A`, `Ogg/Vorbis`, `WAV`, and public HTTPS Radio streams with 10-band EQ enabled and cover art displayed (`Eco` texture cache `<= 8 MiB`). | Active playback **`PSS + VmSwap <= 100 MiB`**; `0` audio underruns/dropouts; `TextureCache` strictly bounded; zero dGPU wakeups; local EQ works exclusively on `PlaybackDomain::Local`. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |
| **J6** | **Offline Library Transfer (`transfer-core` / `transfer-formats`)** | Verify transfer subsystem allocates `0 MiB` at boot (lazy init); open Transfer view; export 10k & 100k library to Canonical JSON v1.0.0, OWASP-sanitized CSV, and Extended M3U8; import Google Takeout ZIP and run local deterministic matching; close Transfer view. | Lazy init confirmed (`0 ms` startup / `0 MiB` idle before open); peak memory during transfer stays within system headroom with `0` OOM kills; memory released on close; zero secrets serialized in journal. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |
| **J7** | **60-Minute Continuous Soak Test (1 GiB RAM)** | Run 60 minutes of continuous local/radio playback with scripted search, layout switches, queue drawer toggles, and artwork loading every 2 minutes inside 1 GiB guest. | Peak native **`RSS/PSS <= 100 MiB`**; memory leak slope **`<= 0.05 MiB/min`** after 10-min warmup; `0` crashes/panics; `0` audio dropouts; `0` OOM kills (`dmesg`); PSI `memory full avg60 < 5%`. | **`NOT TESTED`** *(Requires 1 GiB VM / Hardware)* |

---

## 5. Explicit Escalation Rule: Official Provider Browser / Player on 1 GiB RAM (Non-Negotiable Compliance Lock)

Commercial streaming services (Spotify Web Player / Spotify Desktop CEF, YouTube IFrame Player / YouTube Music Web in Chromium/Firefox/WebView) require **provider-controlled browser or official client runtimes** whose memory consumption (often `400–900+ MiB` RSS alone) is outside ZeroLog Music's control.

### Mandatory Escalation Policy (Zero Exceptions)

If, during Tier 1 (`1 GiB` total system RAM) execution, an **official provider browser, WebView host, or official provider desktop player** cannot run within `1,024 MiB` total system RAM without triggering the Linux OOM killer or severe swap thrashing (`PSI memory full avg60 >= 15%` or unusable audio/UI):

1. **Mark Honestly:** Mark the commercial provider's `1 GiB` RAM cell **`FAIL (OFFICIAL PROVIDER RUNTIME EXCEEDS 1 GiB RAM)`** or **`BLOCKED (EXTERNAL PROVIDER RUNTIME MEMORY FLOOR)`** in [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md) and [`docs/sdk/COMPATIBILITY_MATRIX.md`](../sdk/COMPATIBILITY_MATRIX.md).
2. **Disclose Separate Footprints:** Publish ZeroLog Music's measured native process-tree footprint (`PSS + VmSwap + drm-resident`) side-by-side with the external official provider browser/player process-tree footprint so users and partners see the exact breakdown.
3. **NEVER Substitute Unofficial Extraction or Circumvention:**
   - **STRICTLY PROHIBITED** to introduce or re-enable undocumented InnerTube endpoints, `yt-dlp`, `Piped`, `librespot`, raw stream extraction, cookie scraping (`SAPISID`, `sp_dc`), hidden/zero-opacity WebViews, or DRM/ad bypasses in order to "fit inside 1 GiB".
   - Provider policy compliance ([`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)) is **strictly non-negotiable** and ALWAYS outranks fitting a third-party commercial player into 1 GiB.
4. **Escalate to Maintainer & Hardware Tier Matrix:** Document the truthful verified minimum system RAM floor for official browser-hosted commercial streaming (e.g., `2 GiB` or `4 GiB` as measured) while keeping **ZeroLog Music Core (`edition-core`)** independently verified and supported at **`1 GiB` total system RAM**.

---

## 6. Current Execution Status Ledger (2026-12-08)

| Tier / Scenario | Native Core (`edition-core`) Status | Official Commercial Provider Browser/Player Coexistence | Blocking Condition |
| --- | :---: | :---: | --- |
| **Tier 1: `1 GiB` QEMU/KVM Linux (No-Swap & zram)** | **`NOT TESTED`** | **`BLOCKED / NOT TESTED`** | Requires 1 GiB KVM guest image + post-fix release binary + G4 for commercial auth |
| **Tier 1: `1 GiB` Physical Low-End Linux Hardware** | **`NOT TESTED`** | **`BLOCKED / NOT TESTED`** | Requires physical low-end Linux test device (`mem=1024M` or native 1 GB SBC) |
| **Tier 2: `2 GiB` Linux VM / Hardware** | **`NOT TESTED`** | **`BLOCKED / NOT TESTED`** | Requires 2 GiB guest/hardware + G4 for commercial provider journeys |
| **Tier 3: `4 GiB` Linux & Windows 10/11** | **`NOT TESTED`** | **`BLOCKED / NOT TESTED`** | Requires physical desktop verification + G4 for commercial provider journeys |
| **Tier 4: `8 GiB` Reference Desktop (Win/Linux/macOS)** | **`NOT TESTED`** | **`BLOCKED / NOT TESTED`** | Requires physical desktop verification + G4 for commercial provider journeys |
