# ZeroLog Native Music Player — Benchmark & Verification Report

**Date:** 2026-12-07
**Version:** `0.1.0`
**License:** MIT
**Build Artifact:** `target/release/native-music-player` (`20 MB`, `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`)
**Host:** Linux `x86_64` (headless verification environment; `wgpu` selected `llvmpipe` Vulkan software fallback with `PowerPreference::LowPower` active; `NullAudioOutput` backend; `startup_network_calls = 0`; `telemetry_enabled = false`)

> **Honesty Note:** Every number in Section 1 below was measured directly by executing `./target/release/native-music-player --bench-10k` and `./target/release/native-music-player --diagnostics`. Metrics requiring an interactive desktop GPU session (Windows 11 D3D12/Vulkan iGPU utilization, interactive idle RAM after 10 minutes of GUI rendering, cold GUI first-paint ms) are explicitly marked **Not yet measured on interactive GUI** in Section 2.

---

## 1. Real Measured Headless Release Benchmarks (`--bench-10k`)

Executed via `./target/release/native-music-player --bench-10k` (**Total Wall Time: `261.42 ms`**, **All Checks: `PASS`**):

| Benchmark | Measured Detail | Median | p95 | Target / Invariant | Result |
| --- | --- | ---: | ---: | --- | :---: |
| **1. SQLite 10,000-Track Bulk + Search** | Fixture gen `8.33 ms`, bulk insert `49.25 ms`, 25 queries (`2,500` hits) | `2.703 ms` | `4.445 ms` | `p95 < 100 ms` | **PASS** |
| **2. LocalProvider 10,000-Track In-Memory Search** | Index build `11.09 ms`, 25 queries (`2,500` hits) | `0.241 ms` | `0.473 ms` | `p95 < 100 ms` | **PASS** |
| **3a. Symphonia WAV PCM Decode** | `48,000 Hz`, 2ch, `5,000 ms` (`480,000` samples, `960,044` bytes WAV) | `1.766 ms` | `2.801 ms` | Real PCM decode | **PASS** |
| **3b. 10-Band Biquad EQ DSP Pipeline** | `49.37 Msamples/s` (**`514.2×` realtime**), `local = allowed`, `spotify = blocked` | `9.723 ms` | `10.182 ms` | DSP policy enforced | **PASS** |
| **4. 100 Rapid Provider Switches (Soak)** | `100` stale callbacks rejected, `15` simulated errors handled, `0.261 ms` total | `0.002 ms` | `0.003 ms` | `0` overlaps / `0` token leaks / `0` autoplays | **PASS** |
| **5. 300 All-3 Layout Switches** | `Library` / `Discovery` / `Classic` over unified `AppViewModel` (`0.238 ms` total) | `0.030 us` | `0.031 us` | `0` state / queue / position loss | **PASS** |

---

## 2. Verification Matrix (Tests, Policy Gates, SBOM)

| Check | Command | Result |
| --- | --- | --- |
| Full Rust workspace unit tests (10 crates) | `cargo test --workspace` | **170 / 170 PASS**, 0 warnings |
| Spotify standalone isolated profile | `cargo test -p nmp-providers --no-default-features --features spotify-standalone` | **49 / 49 PASS**, 0 warnings |
| Spotify Policy III.5 / III.11 compile-time block | `cargo build -p nmp-providers --features multi-service,spotify-standalone` | **FAIL CLOSED (Expected `compile_error!`)** |
| Release binary size (`x86_64-unknown-linux-gnu`) | `cargo build --release -p native-music-player` | **`20 MB`** stripped binary |
| CycloneDX 1.5 SBOM generation | `node sbom/generate-sbom.mjs` | **764 components** (`551` Cargo + `213` npm) |
| Interactive Windows 11 iGPU / idle RAM / first paint | Run `native-music-player` on Windows 11 x64 (`--features cpal-output,os-keyring`) | **Not yet measured on interactive Windows 11 hardware** (Target budgets: cold start `< 600 ms`, idle RAM `< 80 MB`, idle GPU `< 1%`) |

---

## 3. Reproducing Locally

```bash
cargo build --release -p native-music-player
./target/release/native-music-player --diagnostics
./target/release/native-music-player --print-capabilities
./target/release/native-music-player --bench-10k
```
