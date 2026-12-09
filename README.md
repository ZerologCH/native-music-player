# ZeroLog Music

> **ZeroLog Music is a free, MIT-licensed native Rust music player for Windows, Linux, and Android 16 with local 100k-track playback, zero Electron, zero ZeroLog telemetry, and strict provider compliance.**

Built in pure Rust with **`egui`/`eframe` 0.31**, **`wgpu` 24 (DX12 / Vulkan / iGPU-preferred)**, **`Symphonia`**, **SQLite FTS5**, and **WASAPI / PipeWire / Oboe (AAudio)**, ZeroLog Music delivers responsive high-refresh-rate rendering, true `0 Hz` render-on-demand idle behavior, low memory overhead, and full offline local playback without shipping an embedded browser runtime.

- **Web Docs:** https://zerolog.ch/music-player/
- **ZeroLog Public Good:** https://zerolog.ch/public-good
- **Releases:** https://github.com/ZerologCH/native-music-player/releases
- **Architecture & Threat Model:** [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) · [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md)
- **Design Council & Parity:** [`docs/design/COUNCIL.md`](docs/design/COUNCIL.md) · [`docs/FEATURE_PARITY.md`](docs/FEATURE_PARITY.md)
- **Performance & Benchmarks:** [`docs/PERFORMANCE_REPORT.md`](docs/PERFORMANCE_REPORT.md) · [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)
- **Compliance & Release Gates:** [`policy/PROVIDER_COMPLIANCE.md`](policy/PROVIDER_COMPLIANCE.md) · [`docs/RELEASE_GATES.md`](docs/RELEASE_GATES.md)
- **Privacy, Security & Legal:** [`PRIVACY.md`](PRIVACY.md) · [`SECURITY.md`](SECURITY.md) · [`LEGAL.md`](LEGAL.md) · [`TERMS.md`](TERMS.md) · [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md)

---

## Key Features

- **Swiss Console Visual Identity (WCAG 2.2 AA):**
  - Clean neutral matte dark/light surfaces, crisp `1 px` structural hierarchy, `Figtree` + tabular `JetBrains Mono` typography, visible keyboard focus rings, AccessKit screen-reader semantics, a collapsible **Queue Drawer**, and an optional **OKLCH-clamped artwork tint** that preserves contrast guarantees.
- **Three Neutral Layouts — Instant Live Switch Without Stopping Playback:**
  - **`Library`** (`Ctrl+1` / `Alt+1`): Card-driven library layout with quick-access grid, shelves, and virtualized track table.
  - **`Discovery`** (`Ctrl+2` / `Alt+2`): Search-first visual browsing layout with compact shelf headers and high-contrast typography.
  - **`Classic`** (`Ctrl+3` / `Alt+3`): Dense sortable track table with inline audio/GPU engine telemetry.
  - Switch instantaneously on desktop (`Ctrl+1/2/3` or `Alt+1/2/3`) or with 1 tap on Android without pausing playback or losing queue/search state.
- **100,000-Track Native Local Audio, Public Radio & Self-Hosted Servers:**
  - Plays local `FLAC`, `MP3`, `AAC`, `Ogg Vorbis`, and `WAV` files natively via `Symphonia` + WASAPI / PipeWire / AAudio with a real-time **10-band biquad EQ**, ReplayGain, SQLite **FTS5** search, virtualized scrolling, and full background playback.
  - Streams curated public HTTPS internet radio stations directly from their broadcasters.
  - Supports optional user-operated OpenSubsonic/Navidrome, Jellyfin, and Plex servers (`ADR-012`) and Bandcamp local imports / `https://` handoff (`ADR-010`).
- **Four Cleanly Auditable Editions & Strict Provider Compliance:**
  - `ZeroLog Music Core` (local + radio + self-hosted), `ZeroLog Music Multi-Provider [Gated]`, `YouTube Music Integration Proposal`, and `Spotify Integration Proposal` (`--no-default-features --features spotify-standalone`).
  - Strict `ActiveWorkspace` isolation (`Local & Radio`, `Spotify`, `YouTube`) — zero cross-provider catalog, search, or queue mixing.
  - System browser / Android Chrome Custom Tabs OAuth 2.0 PKCE (`S256`) only — zero embedded WebView login, zero cookie capture, zero `Piped` / `yt-dlp` / InnerTube extractors.
  - OS-backed encrypted credential storage (**Windows Credential Manager**, **Linux Secret Service**, **Android Keystore `AES-256-GCM` `sec_<key>.enc`**) with zero plaintext disk fallback and automatic `401` / Disconnect wipe.

---

## Integration Availability & Compliance Status

| Integration | Current Status | Playback & API Path | Notes / External Gates |
|---|---|---|---|
| **Local Audio (`FLAC`/`MP3`/`AAC`/`OGG`/`WAV`)** | **`Available`** | Native `Symphonia` + 10-band EQ + WASAPI/PipeWire/AAudio | Works 100% offline with zero external accounts |
| **Public Internet Radio** | **`Available`** | Direct HTTPS broadcast streams (SRG SSR, FluxFM, SomaFM) | User-selected public stations; SSRF & TLS verified |
| **Self-Hosted (Subsonic / Jellyfin / Plex)** | **`Available`** *(User server)* | Direct HTTPS connection to user-operated servers | Credentials isolated in OS keyring per account |
| **YouTube / YouTube Music** | **`Gated / Approval Pending`** / **`Official Handoff`** | Official Google OAuth 2.0 PKCE (`youtube.readonly`) + YouTube Data API v3 + visible official YouTube IFrame Player (`controls=1`, pauses on hide/background) & official YouTube Music handoff | Zero hidden/background playback, zero ad modification, zero stream extractors (`Piped`/`yt-dlp`/InnerTube purged). Broad public OAuth requires Google consent screen verification & YouTube API audit ([`docs/compliance/permissions.md`](docs/compliance/permissions.md)). |
| **Spotify** | **`Gated / Approval Pending`** / **`Official Handoff`** | Official OAuth 2.0 PKCE (4 minimal scopes) + Spotify Web API v1 + Spotify Connect device control & official `open.spotify.com` handoff | Zero raw stream extraction; local EQ hard-blocked (`PlaybackDomain::Spotify`). Development Mode is capped at 5 users; public multi-user distribution requires Extended Quota Mode (registered business + launched service + 250k MAU) and written policy approval (§III.5, §III.11; [`docs/compliance/permissions.md`](docs/compliance/permissions.md)). |

---

## Workspace Layout

```text
apps/desktop/         Native Rust desktop app (Windows x64 / Linux x64) + v2.0.0 benchmark CLI
apps/mobile/          Native Rust Android 16 (API 36, 16 KB aligned) app (Vulkan + Oboe + Keystore)
crates/core/          PlayerActor state machine, exclusive PlaybackLease, PolicyGate, Queue, M3U/PLS guard
crates/audio/         Symphonia decoding, lock-free SpscRingBuffer, 10-band EQ, CPAL/Oboe output
crates/auth/          PKCE S256 OAuth 2.0, SecretString zeroing, OS keyring token store
crates/gpu/           iGPU-preferred wgpu adapter ranking, 0 Hz RepaintPolicy, LRU TextureCache
crates/providers/     Static ProviderRegistry (14 providers, compile-time spotify-standalone profile)
crates/storage/       Bundled SQLite FTS5 partitioned library, playlists, settings & 24h/7d CoverCachePolicy
crates/ui/            Shared Swiss Console AppViewModel & virtualized layouts
benchmarks/           Frozen v2.0.0 benchmark protocol (README.md) & JSON schema (schema-v2.json)
policy/               Machine-readable approval-registry.json & PROVIDER_COMPLIANCE.md matrix
docs/                 Architecture, Desktop+Android Threat Model, Council, Parity, Gates, Partnership dossier
scripts/bench/        Gate G5 compliant ZeroLog-only + synthetic benchmark harnesses (.ps1 / .sh)
web/                  Static Public Good companion web app (zero telemetry, strict CSP)
```

---

## Build, Test & Reproduce Benchmarks

### Desktop (Windows / Linux)
```bash
cargo run --release --locked -p native-music-player
```

### Run Reproducible Benchmarks (Gate G5 Compliant — ZeroLog-Only + Synthetic Workloads)
> **Gate G5 Compliance Notice (Spotify Developer Policy §III 3.13):** Default benchmark scripts **never** launch or benchmark Spotify Desktop (`Spotify.exe`) or YouTube Music Web. Competitor comparison cells in [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md) and [`docs/PERFORMANCE_REPORT.md`](docs/PERFORMANCE_REPORT.md) remain explicitly `BLOCKED / NOT VERIFIED` pending written provider benchmarking permission.

```bash
# Linux (Standard + Constrained Low-End 2-Core, single-run JSON -> Markdown):
./scripts/bench/run-benchmarks.sh

# Windows 10/11 PowerShell (Standard or -LowEnd2Core, Job-Object scoped):
# .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe
# .\scripts\bench\run-benchmarks.ps1 -ZeroLogExe .\target\release\native-music-player.exe -LowEnd2Core
```

### Android 16 (`arm64-v8a`, 16 KB Page-Size Aligned)
```bash
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-undefined -C link-arg=-lc++_static -C link-arg=-lc++abi" \
  cargo ndk -t arm64-v8a --platform 28 -o ./jniLibs \
  build -p native-music-player-android --release
```

### Tests
```bash
cargo test --workspace --locked --exclude native-music-player-android
cd web && npm test
```

---

## Disclaimer, Privacy & License

> ZeroLog Music is an independent, MIT-licensed music player and is not affiliated with or endorsed by Spotify AB, Google LLC, YouTube, or VideoLAN. Third-party marks and content remain the property of their respective owners. Users connect their own accounts and remain subject to applicable service terms. Provider integrations may be limited or discontinued. ZeroLog Music does not host or redistribute provider music, bypass subscriptions, or interfere with advertisements. The software is provided "as is" under the MIT License.

- **License:** [MIT License](LICENSE) (applies to ZeroLog-authored code only; see [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md) and [`LEGAL.md`](LEGAL.md)).
- **Contributing:** See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).
- **Privacy & Terms:** [`PRIVACY.md`](PRIVACY.md) · [`TERMS.md`](TERMS.md) (zero ZeroLog telemetry; third-party services apply their own policies).
- **Compliance & Security Contact:** `info@zerolog.ch`

## Related ZeroLog Projects

ZeroLog Music is part of [ZeroLog Public Good](https://zerolog.ch/public-good). Related public repositories from [ZerologCH](https://github.com/ZerologCH):

- [zerolog-migrate](https://github.com/ZerologCH/zerolog-migrate) (MIT) - Offline WebAssembly VMware ESXi-to-Proxmox VE migration planner and local Rust runner.
- [zal](https://github.com/ZerologCH/zal) (BSL 1.1 source-available, converts to Apache 2.0 after 4 years) - Statically typed agent workflow language, IR, VM, and Cranelift backend.
- [monitoring-converter](https://github.com/ZerologCH/monitoring-converter) (MIT) - Local-first Rust/WASM monitoring and alerting converter across 11 platforms.
- [proxy-converter](https://github.com/ZerologCH/proxy-converter) (MIT) - Local-first Rust/WASM reverse proxy and Kubernetes Ingress/Gateway API converter across 12 platforms.
- [pipeline-converter](https://github.com/ZerologCH/pipeline-converter) (MIT) - Local-first Rust/WASM CI/CD pipeline converter across 12 platforms.
- [policy-converter](https://github.com/ZerologCH/policy-converter) (MIT) - Local-first Rust/WASM Windows GPO to Intune and PowerShell DSC converter.
