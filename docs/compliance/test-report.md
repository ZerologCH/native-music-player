# Compliance, Security & Performance Test Report (`feat/compliance-security-v021`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (remediation of baseline `v0.2.0` / `dd0e871`)  
**Operator / Owner:** Gian-Luca Luongo (ZeroLog — natural person, Dorfstrasse 77, 5430 Wettingen, Switzerland; `info@zerolog.ch`)  
**Build & Test Host:** `zl-build-lnx` (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 32 vCPU, 31 GiB RAM, Linux `x86_64`)  
**Canonical Gate References:** [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md) (`A1` Existing scope · `A2` Council · `A3` 1,000 FPS · `A4` 1 GiB RAM · `A5` Performance 20x/50x · `A6` Accessibility · `A7` Energy · `A8` Library · `A9` Platform · `A10` SDK · `A11` Compliance) · [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md) (`G0`–`G8`) · [`docs/transfer/RELEASE_GATES.md`](../transfer/RELEASE_GATES.md) (`T0`–`T7`)

---

## 1. Automated Unit, Integration & Release Performance Tests (**283 passed, 0 failed**)

| Suite / Crate | Command | Result |
|---|---|---|
| `music-power` | `cargo test --workspace --exclude native-music-player-android` | **21 passed, 0 failed** |
| `music-sdk` | `cargo test --workspace --exclude native-music-player-android` | **15 passed, 0 failed** |
| `native-music-player` (Desktop) | `cargo test --workspace --exclude native-music-player-android` | **25 passed, 0 failed** (incl. `PagedLocalLibrary`, `--validate-device`, WCAG 200%) |
| `nmp-audio` | `cargo test --workspace --exclude native-music-player-android` | **27 passed, 0 failed** (incl. `StreamingSymphoniaDecoder` exact match + bounded RAM EQ) |
| `nmp-auth` (native `os-keyring`) | `cargo test --workspace --exclude native-music-player-android` | **24 passed, 0 failed** |
| `nmp-core` | `cargo test --workspace --exclude native-music-player-android` | **15 passed, 0 failed** |
| `nmp-gpu` | `cargo test --workspace --exclude native-music-player-android` | **18 passed, 0 failed** |
| `nmp-platform` | `cargo test --workspace --exclude native-music-player-android` | **20 passed, 0 failed** |
| `nmp-providers` (all 5 feature profiles) | `cargo test --workspace --exclude native-music-player-android` | **52 passed, 0 failed** |
| `nmp-storage` (FTS5 Migration v2 + Columnar Sliding Window) | `cargo test --workspace --exclude native-music-player-android` | **8 passed, 0 failed** |
| `nmp-test-support` | `cargo test --workspace --exclude native-music-player-android` | **4 passed, 0 failed** |
| `nmp-ui` (`BYO yt-dlp` purged) | `cargo test --workspace --exclude native-music-player-android` | **6 passed, 0 failed** |
| `transfer-core` (debug + `--release`) | `cargo test --release -p transfer-core` | **21 passed, 0 failed** (100% precision on 250-item adversarial corpus; 100k match `< 5s`) |
| `transfer-formats` (debug + `--release`) | `cargo test -p transfer-formats` | **13 passed, 0 failed** (100k JSON/CSV/M3U `< 2s`; OWASP + leading `\n` + Unicode full-width `＝`/`＋`/`－`/`＠` CSV formula neutralization & zip-bomb blocked) |
| `transfer-provider-api` | `cargo test --workspace --exclude native-music-player-android` | **3 passed, 0 failed** (fault injection: 429/401/403/quota/lost-write reconcile) |
| `transfer-spotify` (Feb 2026 `/items`) | `cargo test --workspace --exclude native-music-player-android` | **3 passed, 0 failed** |
| `transfer-youtube` (50/100-unit quota) | `cargo test --workspace --exclude native-music-player-android` | **5 passed, 0 failed** |
| `native-music-player-android` (host) | `cargo test -p native-music-player-android --no-default-features --features multi-service` | **9 passed, 0 failed** |
| **Total Automated Tests** | | **289 passed, 0 failed** |

---

## 2. Edition Isolation & Multi-Platform Build Verification

| Target / Edition | Artifact | Verification Evidence | Status |
|---|---|---|---|
| **Linux `edition-core`** | `zerolog-core` (`22 MiB` ELF) | `strings -a` forbidden Spotify/YouTube/IFrame/Edge/`yt-dlp`/`VlcCone` hits: **`0`** | **PASS** |
| **Linux `edition-youtube-proposal` (Music Y)** | `zerolog-music-y` (`23 MiB` ELF) | `strings -a` forbidden Spotify/`yt-dlp`/`VlcCone` hits: **`0`** | **PASS** |
| **Linux `edition-spotify-proposal` (Music S)** | `zerolog-music-s` (`23 MiB` ELF) | `strings -a` forbidden YouTube/IFrame/Edge/`yt-dlp`/`VlcCone` hits: **`0`** | **PASS** |
| **Linux `edition-multi-gated`** | `native-music-player` (`23 MiB` ELF) | `cargo clippy --all-targets -- -D warnings`: **0 warnings**; 5 mutual-exclusion `compile_error!` guards verified | **PASS** |
| **Android 16 (`arm64-v8a`, API 36)** | `libnative_music_player_android.so` (`14 MiB`) + `classes.dex` (`34 KiB`) | `javac --release 17` + `d8` clean; `0x4000` 16 KB page-size aligned; `dlopen` audit: **`251/251` resolved, `0` missing** | **PASS** |
| **Windows `x86_64-pc-windows-msvc`** | `native-music-player.exe` (`17 MiB` PE32+ GUI) | Built via `cargo xwin` with real native Windows Credential Manager (`keyring v3.6.3` + `windows-sys`) & `accesskit_windows` | **PASS** |
| **Provider-Neutral `music-sdk` Demo** | `minimal_local_player` (`--release`) | Ran cleanly at **`3.4 MiB` RSS**, `UltraLow1GiB -> Eco`, 2 duplicate groups, diff/undo/redo, shortcut conflict caught | **PASS** |
| **CycloneDX 1.5 SBOM** | `sbom/sbom.cdx.json` (`710 KiB`) | `node sbom/generate-sbom.mjs --strict`: **815 components** (`602` cargo + `213` npm) | **PASS** |
| **Secret & Forbidden Pattern Scan** | Git tree | **0** embedded secrets, **0** runtime `SAPISID`/`sp_dc`/`Piped`/`InnerTube`/`yt-dlp`/`VlcCone` | **PASS** |

---

## 3. Performance Comparison (`v0.2.0` / Preliminary `d414a86` vs Hardened `v0.2.1` `feat/compliance-security-v021`)

| Metric | Preliminary `d414a86` (Defective Harness) | Pre-Fix `v0.2.1` (Full `Vec<Track>`) | Verified `v0.2.1` (`PagedLocalLibrary` + Streaming Audio) | Notes |
|---|---:|---:|---:|---|
| **Warm Startup (median)** | `16.79 ms` (10 runs) | `18.57 ms` | **`23.89 ms`** `[95% CI: 23.65–24.86 ms]` (30 trials) | TempDir-isolated OS spawn -> init + fonts + Frame 0 |
| **Idle CPU & All-Thread Wakeups** | `~160 ctx/s` *(hidden by single-thread read)* | `0.00% CPU` · `1.0 ctx/s` | **`0.00% CPU` · `1.0 ctx/s` (1 thread)** | True `/proc/self/task/*/status` all-thread sum (`RepaintPolicy::Wait` + blocking `rx.recv()`) |
| **Idle RAM (VmRSS)** | `12.56 MiB` | `12.49 MiB` | **`12.68 MiB`** (`Pss 9.54 MiB`) | `<= 30 MiB` 1 GiB native idle budget PASS |
| **Loaded 100k Steady-State RAM (VmRSS)** | *Not supported (4k cap)* | `204.52 MiB` *(FAIL)* | **`16.00 MiB`** (`-92.2%`, `Pss 13.91 MiB`) | `<= 60 MiB` 1 GiB native 100k budget **PASS** (SQLite columnar sliding window, `<= 512` rows cached) |
| **Active Streaming Playback + 10-Band EQ RAM** | Full-file PCM `Vec<f32>` | Full-file PCM `Vec<f32>` | **`17.58 MiB`** (`VmHWM 17.58 MiB`, `73 KiB` scratch) | `<= 100 MiB` 1 GiB native playback budget **PASS** |
| **SQLite 10k / 100k FTS5 Search** | `9.426 ms` (10k p95) | `2.494 ms` (10k p95) | **10k p95 `1.856 ms`** · **100k median `1.719 ms`** | Zero-JSON columnar SQLite FTS5 trigram + 80 Unicode hits |
| **Real `app.render_ui` @ 100k Tracks (median / p95)** | *O(N) clones & unvirtualized* | `0.340 ms` / `0.544 ms` | **`0.218 ms` / `0.625 ms`** (deep scroll `50k`/`99.9k`) | `ScrollArea::show_rows` + `PagedLocalLibrary` (`<= 512` rows) |
| **Sustained 1080p CPU Scene (`--bench-1000fps-cpu`)** | — | `2,305.6 FPS` (`82.99 MiB`) | **`3,510.3 FPS`** (`mean 0.285 ms`, **`15.82 MiB` RSS**) | Headless `CpuSceneThroughput` only; physical iGPU `Gate A3` still pending |
| **Active 48 kHz + 10-Band EQ CPU / Throughput** | `1.50%` / `177.4×` | `1.00%` / `175.5×` | **`1.50%` / `297.5×` realtime** (`28.56 Msamp/s`) | Chunked streaming Symphonia decode; zero sample drops; zero RT logging |

---

## 4. Not-Run / Blocked Tests (Requiring Physical Hardware or Written Provider Permission)

| Test Category | Status | Reason / Prerequisite |
|---|---|---|
| Live Spotify OAuth + Connect + Feb 2026 `/items` | **BLOCKED (Gate `G4` / `T5` / `A11`)** | Requires written Spotify approval under Policy §III.5 / §III.11 & Extended Quota Mode |
| Live Google OAuth + YouTube Data API v3 + Visible IFrame + Data Portability | **BLOCKED (Gate `G4` / `T5` / `A11`)** | Requires Google Cloud OAuth consent screen verification (`youtube.readonly` / write scopes) + YouTube API Audit + authorized test account |
| Competitor Benchmarking vs Spotify Desktop / YouTube Music Web (`20x`/`50x` & `50%`/`80%`) | **BLOCKED (Gate `G5` / `A5` / `A7` / `A11`)** | Spotify Developer Policy §III (3.13) restricts benchmarking without written permission |
| Physical iGPU `>= 1,000 FPS` `GpuCompletedPresent >= 60s` | **NOT TESTED (Gate `A3`)** | Headless Xeon Linux build VM has no physical iGPU (`CpuSceneThroughput` verified at `3,510.3 FPS` / `mean 0.285 ms` / `15.82 MiB` RSS); real-device owner run scripted in [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md) |
| Whole-System `1 GiB` Linux VM + Official Browser/Player Soak | **NOT TESTED (Gate `A4`)** | Native component budgets all PASS (`12.68 MiB` idle, `16.00 MiB` 100k steady, `17.58 MiB` playback+EQ); `qemu-system-x86_64` is not installed on `zl-build-lnx`, so whole-system `1 GiB` Linux VM + 60-min soak requires a QEMU/KVM runner or physical low-end device per [`docs/performance/1GB_RAM_TEST_PLAN.md`](../performance/1GB_RAM_TEST_PLAN.md) |
| Manual Assistive Technology (Narrator/NVDA, VoiceOver, Orca, Android TalkBack) | **NOT TESTED (Gate `A6`)** | Requires physical desktop & smartphone AT sessions per [`docs/accessibility/WCAG2ICT_MATRIX.md`](../accessibility/WCAG2ICT_MATRIX.md) & [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md) |
| Physical Energy / Battery & External Power-Meter Trials | **NOT TESTED (Gate `A7`)** | Requires physical laptop/battery + external USB-C/wall power meter per [`docs/performance/ENERGY_PROTOCOL.md`](../performance/ENERGY_PROTOCOL.md) |
| Physical Laptop & Android 16 Smartphone Real-Device Validation | **NOT TESTED (Gate `A9` / `OWNER_TEST_GUIDE.md`)** | Turnkey local validation scripts (`scripts/owner-test/run-laptop-validation.{ps1,sh}`) and smartphone guide ready for owner execution |
| `web/` TypeScript `tsc` / Vitest / Vite build | **PASS (Verified 2026-12-08)** | `npx tsc --noEmit` (`0` errors), `npx vitest run` (`7/7` PASS), `npx vite build` (`0` `BYO yt-dlp` strings) |
