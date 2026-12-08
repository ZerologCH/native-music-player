# Compliance, Security & Performance Test Report (`feat/compliance-security-v021`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (remediation of baseline `v0.2.0` / `dd0e871`)  
**Build & Test Host:** `zl-build-lnx` (`Intel(R) Xeon(R) Silver 4210 CPU @ 2.20GHz`, 32 vCPU, 31 GiB RAM, Linux `x86_64`)

---

## 1. Automated Unit, Integration & Release Performance Tests (**282 passed, 0 failed**)

| Suite / Crate | Command | Result |
|---|---|---|
| `music-power` | `cargo test --workspace --exclude native-music-player-android` | **21 passed, 0 failed** |
| `music-sdk` | `cargo test --workspace --exclude native-music-player-android` | **15 passed, 0 failed** |
| `native-music-player` (Desktop) | `cargo test --workspace --exclude native-music-player-android` | **22 passed, 0 failed** |
| `nmp-audio` | `cargo test --workspace --exclude native-music-player-android` | **25 passed, 0 failed** |
| `nmp-auth` (native `os-keyring`) | `cargo test --workspace --exclude native-music-player-android` | **24 passed, 0 failed** |
| `nmp-core` | `cargo test --workspace --exclude native-music-player-android` | **15 passed, 0 failed** |
| `nmp-gpu` | `cargo test --workspace --exclude native-music-player-android` | **18 passed, 0 failed** |
| `nmp-platform` | `cargo test --workspace --exclude native-music-player-android` | **20 passed, 0 failed** |
| `nmp-providers` (all 5 feature profiles) | `cargo test --workspace --exclude native-music-player-android` | **52 passed, 0 failed** |
| `nmp-storage` (FTS5 Migration v2) | `cargo test --workspace --exclude native-music-player-android` | **7 passed, 0 failed** |
| `nmp-test-support` | `cargo test --workspace --exclude native-music-player-android` | **4 passed, 0 failed** |
| `nmp-ui` (`BYO yt-dlp` purged) | `cargo test --workspace --exclude native-music-player-android` | **6 passed, 0 failed** |
| `transfer-core` (debug + `--release`) | `cargo test --release -p transfer-core` | **21 passed, 0 failed** (100% precision on 250-item adversarial corpus; 100k match `< 5s`) |
| `transfer-formats` (debug + `--release`) | `cargo test --release -p transfer-formats` | **12 passed, 0 failed** (100k JSON/CSV/M3U `< 2s`; CSV formula injection & zip-bomb blocked) |
| `transfer-provider-api` | `cargo test --workspace --exclude native-music-player-android` | **3 passed, 0 failed** (fault injection: 429/401/403/quota/lost-write reconcile) |
| `transfer-spotify` (Feb 2026 `/items`) | `cargo test --workspace --exclude native-music-player-android` | **3 passed, 0 failed** |
| `transfer-youtube` (50/100-unit quota) | `cargo test --workspace --exclude native-music-player-android` | **5 passed, 0 failed** |
| `native-music-player-android` (host) | `cargo test -p native-music-player-android --no-default-features --features multi-service` | **9 passed, 0 failed** |
| **Total Automated Tests** | | **282 passed, 0 failed** |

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

## 3. Performance Comparison (`v0.2.0` / Preliminary `d414a86` vs Hardened `feat/compliance-security-v021`)

| Metric | Preliminary `d414a86` (Defective Harness) | Verified `feat/compliance-security-v021` (Standard 32-vCPU, 100k) | Verified `feat/compliance-security-v021` (Low-End 2-Core, 100k) | Notes |
|---|---:|---:|---:|---|
| **Warm Startup (median)** | `16.79 ms` (10 runs) | **`18.57 ms`** `[95% CI: 18.02–20.07 ms]` (30 trials) | **`16.97 ms`** `[15.72–17.90 ms]` (30 trials) | TempDir-isolated OS spawn -> init + fonts + Frame 0 |
| **Idle CPU & All-Thread Wakeups** | `~160 ctx/s` *(hidden by single-thread read)* | **`0.00% CPU` · `1.0 ctx/s` (1 thread)** | **`0.00% CPU` · `1.0 ctx/s` (1 thread)** | True `/proc/self/task/*/status` all-thread sum (`RepaintPolicy::Wait` + blocking `rx.recv()`) |
| **Idle RAM (VmRSS)** | `12.56 MiB` | **`12.49 MiB`** | **`12.42 MiB`** | `<= 30 MiB` 1 GiB native idle budget PASS |
| **SQLite 10k Search (p95)** | `9.426 ms` | **`2.494 ms`** (**3.8× faster**) | **`2.036 ms`** (**4.6× faster**) | SQLite FTS5 trigram Migration v2 |
| **Live 100k Indexed Search (median / p95)** | *Not supported (4k cap)* | **`0.010 ms` / `0.284 ms`** | **`0.008 ms` / `0.300 ms`** | Precomputed inverted + contiguous index |
| **Real `app.render_ui` @ 100k Tracks (median / p95)** | *O(N) clones & unvirtualized* | **`0.340 ms` / `0.544 ms`** | **`0.268 ms` / `0.526 ms`** | `ScrollArea::show_rows` + `Arc<Vec<Track>>` |
| **Active 48 kHz + 10-Band EQ CPU / Throughput** | `1.50%` / `177.4×` | **`1.00%` / `175.5×`** | **`1.50%` / `236.4×`** | CPAL 2.67× sample drop fixed; zero RT logging |

---

## 4. Not-Run / Blocked Tests (Requiring Physical Hardware or Written Provider Permission)

| Test Category | Status | Reason / Prerequisite |
|---|---|---|
| Live Spotify OAuth + Connect + Feb 2026 `/items` | **BLOCKED (Gate G4)** | Requires written Spotify approval under Policy III.5 / III.11 & Extended Quota Mode |
| Live Google OAuth + YouTube Data API v3 + Visible IFrame | **BLOCKED (Gate G4)** | Requires Google Cloud OAuth consent screen verification (`youtube.readonly`) + authorized test account |
| Competitor Benchmarking vs Spotify Desktop / YouTube Music Web | **BLOCKED (Gate G5)** | Spotify Developer Policy §III (3.13) restricts benchmarking without written permission |
| Physical iGPU `>= 1,000 FPS` `GpuCompletedPresent >= 60s` | **NOT TESTED (Gate A3)** | Headless Xeon Linux build VM has no physical iGPU (CPU scene throughput verified at `2,305.6 FPS` / `mean 0.4337 ms`) |
| Whole-System `1 GiB` Linux VM + Official Browser/Player Soak | **NOT TESTED (Gate A4)** | Requires dedicated 1 GiB Linux VM / physical low-end laptop run per `docs/performance/1GB_RAM_TEST_PLAN.md` |
| Manual Assistive Technology (Narrator/NVDA, VoiceOver, Orca) | **NOT TESTED (Gate A6)** | Requires desktop OS AT sessions per `docs/accessibility/WCAG2ICT_MATRIX.md` |
| `web/` TypeScript `tsc` / Vitest check | **NOT RUN** | `node_modules` not installed on headless build host; run `cd web && npm ci && npm run typecheck` in CI |
