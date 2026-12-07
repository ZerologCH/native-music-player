# ZeroLog Native Music Player

**License:** MIT (`LICENSE`)  
**Workspace Version:** `0.1.0` | **Rust Edition:** `2021` | **MSRV:** `1.81`  
**Primary Target:** Windows 11 x64 | **Secondary Target:** Linux x64 (Wayland / X11)  
**Project Page:** https://zerolog.ch/music-player/

ZeroLog Native Music Player (`native-music-player`) is a standalone, MIT-licensed desktop music player written in Rust. It uses `egui` / `eframe` on `wgpu` with integrated-GPU preference (`IntegratedGpu` first) and pure-Rust CPU audio decoding via `symphonia`. The desktop binary ships with zero Electron, zero general-purpose WebView GUI, zero Node.js or Python sidecar runtimes, zero cloud dependency, and zero telemetry.

This repository enforces a strict honesty rule: no commercial streaming service is claimed as integrated until real, authorized playback has been live-verified without DRM, ad, region, or access-control bypass. Compile-time feature flags do not substitute for contractual provider approval.

---

## Supported Features Today

The following capabilities are implemented and supported natively in the default MIT release:

- **Local Audio Library (`Local`):**
  - Pure-Rust CPU decoding via `symphonia` (`0.5.4`, `opt-simd`) for **FLAC** (`.flac`), **MP3** (`.mp3`), **AAC** (`.m4a`, `.mp4`, `.aac` ADTS via `isomp4`/`aac`), **Ogg / Vorbis** (`.ogg`, `.oga`), and **WAV / PCM** (`.wav`).
  - *Note on Opus:* Ogg Opus (`.opus`) is marked `planned` and is not claimed as ready until a license-compatible MIT/BSD Opus decoder crate is integrated and verified.
  - Recursive folder indexing, metadata tag parsing, embedded cover extraction, local playlist storage, and validated `.m3u` / `.m3u8` / `.pls` import (with path-traversal rejection).
- **Internet Radio (`Radio`):**
  - Native playback of user-authorized HTTP(S) live audio streams and M3U / PLS station lists over `reqwest` + `rustls` with strict TLS certificate verification, bounded read buffers, and SSRF validation (rejecting non-HTTP(S) schemes, embedded credentials, and loopback/private/link-local IP targets).
- **Self-Hosted User-Authorized Servers (`Subsonic`, `Jellyfin`, `Plex`):**
  - **OpenSubsonic / Navidrome:** salted token authentication (`u`/`t`/`s`) over HTTPS, paginated `search3`, artists/albums/tracks, server playlists, and authorized HTTP streaming.
  - **Jellyfin:** `MediaBrowser` user API token authentication over HTTPS, paginated `Items` browsing/search, playlists, and authorized HTTP streaming.
  - **Plex (Optional):** user `X-Plex-Token` server authentication over HTTPS, music section browsing/search, playlists, and authorized HTTP streaming.
- **Bandcamp (`Bandcamp`):**
  - Purchased Bandcamp downloads play natively via the `Local` library. Remote catalog links open in the user's system browser via strict `https://` validation (`ExternalLink`). No consumer full-streaming API is assumed.
- **Three Native Switchable Layouts (`nmp-ui`):**
  - `Library` (sidebar + central track/album workspace + optional right queue + bottom transport), `Discovery` (home/explore/library grid + optional right queue), and `Classic` (compact table-first view).
  - All three layouts consume a single unified `AppViewModel` with zero duplicated business logic. Switching layouts preserves active playback, timeline position, queue, and search query without restart or re-authentication.
  - Dark / Light / System themes, Comfortable / Compact density, scalable typography, full keyboard navigation, AccessKit accessibility, and virtualized scrolling built for 10,000+ tracks.
- **CPU Audio Engine & Policy-Gated DSP (`nmp-audio`):**
  - Lock-free bounded SPSC ringbuffer (`SpscRingBuffer`) feeding the real-time output callback (`cpal` WASAPI on Windows, PipeWire/PulseAudio/ALSA on Linux) with zero locks, zero heap allocations, zero I/O, and zero logging inside the audio callback.
  - **10-band biquad equalizer** (`31`, `62`, `125`, `250`, `500`, `1k`, `2k`, `4k`, `8k`, `16k` Hz), **ReplayGain** (preamp + track gain), gapless next-track preloading, and volume/mute.
  - DSP is strictly gated by `MultiServicePolicy::can_apply_dsp` and automatically bypassed for any non-native or policy-restricted provider backend.
- **Partitioned Local Storage & Secret Hygiene (`nmp-storage`, `nmp-auth`):**
  - Embedded SQLite (`rusqlite` bundled) with transactional `schema_migrations` and strict `(provider_id, account_id)` partitioning across `tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, and `playback_session`.
  - Bounded byte-cap LRU cover cache (`TextureCache` + `CoverCachePolicy`), full `purge_provider_account` on Disconnect, and session restoration with `autoplay_on_restart = false` (no unexpected autoplay after restart).
  - OAuth 2.0 + PKCE (`S256`) with `127.0.0.1` loopback validation, `SecretString` redaction (`[REDACTED]` in `Debug`/`Display`), and OS keyring persistence (`keyring` -> Windows Credential Manager / Linux Secret Service).
- **GPU & Desktop Discipline (`nmp-gpu`, `nmp-platform`):**
  - `wgpu` 24.0 adapter enumeration preferring `IntegratedGpu` over `DiscreteGpu` (`Auto`, `Integrated`, `HighPerformance`, `SoftwareFallback`) with live adapter diagnostics.
  - Render-on-demand repaint policy (no continuous 60/144 FPS loop when idle or minimized).
  - Single-instance lockfile guard, strict `https://` external URL opener (zero shell command construction), and OS media-session bridge contracts (Windows SMTC / Linux MPRIS).

---

## Provider Gate Status

Every provider is statically registered in `ProviderRegistry` and governed by an explicit `PolicyGate` and Architecture Decision Record (ADR). No dynamic DLL plugins are loaded, and no provider-specific identities (`TrackRef { provider, account_scope, opaque_id }`) are merged heuristically by title.

| Provider | Gate Status | Playback Backend | DSP / EQ Allowed | Multi-Service Queue / Search | Notes & ADR |
|---|---|---|---|---|---|
| **Local** (`Local`) | `READY` | `NativeAuthorized` | Yes | Yes (with cleared native/server sources) | Reference implementation: FLAC, MP3, AAC, Ogg/Vorbis, WAV; local index and M3U/PLS playlists. [ADR-011](docs/adr/ADR-011-internet-radio-and-local.md) |
| **Internet Radio** (`Radio`) | `READY` | `NativeAuthorized` (live stream) | Yes | Yes (with cleared native/server sources) | User-authorized HTTP(S) streams and M3U/PLS lists with SSRF and TLS validation; no audio caching. [ADR-011](docs/adr/ADR-011-internet-radio-and-local.md) |
| **OpenSubsonic / Navidrome** (`Subsonic`) | `USER-SERVER` | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes | Yes (with cleared native/server sources) | User-owned server over HTTPS with salted token auth stored in OS keyring. [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Jellyfin** (`Jellyfin`) | `USER-SERVER` | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes | Yes (with cleared native/server sources) | User-owned server over HTTPS with `MediaBrowser` token auth stored in OS keyring. [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Plex** (`Plex`) | `USER-SERVER` | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes | Yes (with cleared native/server sources) | Optional user-owned server over HTTPS with `X-Plex-Token` stored in OS keyring. [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Bandcamp** (`Bandcamp`) | `EXTERNAL-ONLY` | `ExternalLink` (remote) / `Local` (purchased) | Local files only | No (remote items external-only) | Purchased local files play natively via `Local`; remote links open in system browser over HTTPS. [ADR-010](docs/adr/ADR-010-bandcamp.md) |
| **YouTube Music** (`YouTubeMusic`) | `BLOCKED` (default) / Opt-In (`BYO yt-dlp`) | `Unavailable` (`ExternalLink` default; optional local `yt-dlp` opt-in) | No | No | **Native streaming is `BLOCKED` by default per [ADR-002](docs/adr/ADR-002-youtube-music.md).** No public official streaming API exists; users may optionally enable **"Connect at your own risk"** in the desktop app using their own locally installed `yt-dlp` binary after explicit ToS acknowledgement (zero bundled extraction/DRM bypass). |
| **Spotify** (`Spotify`) | `BLOCKED` (`RequiresApproval`) | `RemoteControl` (Connect, post-approval) / `Unavailable` in default build | No (Policy III.7) | No (Policy III.5 & III.11) | **Multi-service integration is `BLOCKED` pending written Spotify approval per [ADR-003](docs/adr/ADR-003-spotify.md).** Spotify Connect is remote control (not native audio). Isolated candidate profile exists via `--no-default-features --features spotify-standalone`. |
| **Apple Music** (`AppleMusic`) | `BLOCKED` (`RequiresApproval`) | `Unavailable` | No | No | Requires Apple Developer Program ES256 signer architecture decision (no private key in binary), Music User Token, and isolated MusicKit JS host decision on Windows. [ADR-004](docs/adr/ADR-004-apple-music.md) |
| **TIDAL** (`Tidal`) | `BLOCKED` (`RequiresApproval`) | `Unavailable` | No | No | Official TIDAL SDK Player is the sole permitted third-party playback path; pending Developer Portal approval and Windows host verification. [ADR-005](docs/adr/ADR-005-tidal.md) |
| **SoundCloud** (`SoundCloud`) | `BLOCKED` (`RequiresApproval`) | `Unavailable` | No | No | Pending approved SoundCloud API app credentials and per-track entitlement verification; previews are never presented as full tracks. [ADR-006](docs/adr/ADR-006-soundcloud.md) |
| **Deezer** (`Deezer`) | `BLOCKED` | `Unavailable` | No | No | New third-party app registrations are closed per Deezer Community Manager; partner onboarding required. [ADR-007](docs/adr/ADR-007-deezer.md) |
| **Qobuz** (`Qobuz`) | `BLOCKED` | `Unavailable` | No | No | No public self-service developer API; partner agreement required before verifying audio tiers and playback rights. [ADR-008](docs/adr/ADR-008-qobuz.md) |
| **Amazon Music** (`AmazonMusic`) | `BLOCKED` | `Unavailable` | No | No | Requires Login with Amazon (LWA) and Business Development onboarding for Amazon Music Web API v2. [ADR-009](docs/adr/ADR-009-amazon-music.md) |

See [SUPPORT_MATRIX.md](SUPPORT_MATRIX.md) and [docs/provider-feasibility.md](docs/provider-feasibility.md) for the complete capability, region (`CH`), and policy breakdown.

---

## Performance Targets (Budgets, Not Measured Guarantees)

The following budgets govern the native Rust core (`egui` + `wgpu` + `symphonia`) on a documented Windows 11 x64 reference machine with an Intel/AMD iGPU and SSD. They are engineering targets to be verified on target hardware, not unmeasured promises.

| Metric | Target Budget |
|---|---|
| Warm start to interactive UI | `< 500 ms` median (10 runs) |
| Cold start to interactive UI | `< 1 s` median (5 runs) |
| Native core RAM (UI + Audio) | `< 100 MB` working set steady state |
| CPU usage (idle / active audio) | `< 1%` idle / `< 3%` active audio average |
| GPU usage (idle) | Near `0%` (render-on-demand, no idle render loop) |
| Local search (10,000 tracks) | `< 100 ms` p95 |
| Local native track start | `< 250 ms` to audio |
| Authorized network stream start | `< 2 s` to audio on stable reference connection |
| Long-running soak | `8 h` continuous playback with zero crash, zero unbounded RAM growth, and zero audio dropouts |

---

## Build, Test, and Benchmark Commands

Requires Rust stable (`>= 1.81`). On Windows 11 x64, install the Visual Studio 2022 C++ Build Tools (MSVC); on Linux x64, install `libasound2-dev` and `libdbus-1-dev`. Full OS-specific instructions and packaging steps are in [docs/BUILD_WINDOWS.md](docs/BUILD_WINDOWS.md).

### 1. Build Profiles

The desktop binary (`apps/desktop`, package `native-music-player`) supports strict compile-time profile separation so unapproved commercial combinations cannot be bundled accidentally:

```bash
# Default multi-service MIT profile (Local, Radio, Subsonic, Jellyfin, Plex, Bandcamp external-only,
# plus policy-gated/blocked commercial roadmap adapters; zero Spotify multi-service mixing)
cargo build --release --locked -p native-music-player --features cpal-output,os-keyring

# Isolated Spotify standalone candidate profile (competing commercial providers omitted at compile time;
# DSP bypassed; requires valid Spotify registration & policy compliance per ADR-003)
cargo build --release --locked -p native-music-player --no-default-features --features spotify-standalone,cpal-output,os-keyring
```

> **Policy Notice:** The `spotify-approved-combined` feature is disabled by default and must never be enabled in any distributed build without documented written approval from Spotify (`ADR-003`).

### 2. Runtime Diagnostics, Capability Dump, and 10,000-Track Benchmark

```bash
# Print hardware GPU adapters (wgpu), selected iGPU/fallback, audio backend, and runtime diagnostics
cargo run --release -p native-music-player -- --diagnostics

# Print machine-readable provider capability and PolicyGate status table
cargo run --release -p native-music-player -- --print-capabilities

# Run deterministic 10,000-track local library & search/layout benchmark (JSON/summary output)
cargo run --release -p native-music-player -- --bench-10k
```

On Windows, invoke the built binary directly:

```powershell
.\target\release\native-music-player.exe --diagnostics
.\target\release\native-music-player.exe --print-capabilities
.\target\release\native-music-player.exe --bench-10k
```

### 3. Test, Lint, Security, and SBOM Gate

```bash
# Format check
cargo fmt --all -- --check

# Clippy lint gate across all targets
cargo clippy --workspace --all-targets -- -D warnings

# Unit, integration, policy-regression, and 100-switch stress tests (default multi-service profile)
cargo test --workspace

# Policy isolation tests for the standalone Spotify candidate profile
cargo test -p nmp-providers --no-default-features --features spotify-standalone
cargo test -p native-music-player --no-default-features --features spotify-standalone

# Locked release build verification
cargo build --release --locked

# License & supply-chain checks (requires cargo-deny and cargo-audit)
cargo deny check
cargo audit

# Generate deterministic CycloneDX 1.5 SBOM (sbom/sbom.cdx.json) from Cargo.lock + web/package-lock.json
node sbom/generate-sbom.mjs
```

---

## Workspace Layout

```text
apps/desktop/             # native-music-player binary, CLI flags, Tokio runtime, eframe/wgpu shell
crates/core/              # nmp-core: domain types, PolicyGate, Queue, PlayerActor, M3U/PLS & SSRF validation
crates/gpu/               # nmp-gpu: wgpu adapter selection (iGPU-first), LRU TextureCache, RepaintPolicy
crates/audio/             # nmp-audio: Symphonia decoder, SpscRingBuffer, 10-band EQ, ReplayGain, CPAL output
crates/storage/           # nmp-storage: bundled SQLite, transactional migrations, per-account partitioning
crates/auth/              # nmp-auth: OAuth 2.0 + PKCE (S256), SecretString redaction, OS keyring store
crates/platform/          # nmp-platform: SMTC/MPRIS contracts, SingleInstanceGuard, safe HTTPS opener
crates/providers/         # nmp-providers: MusicProvider trait, ProviderRegistry, 14 static provider modules
crates/ui/                # nmp-ui: unified AppViewModel, Library / Discovery / Classic layouts
crates/test-support/      # nmp-test-support: deterministic fake providers, PCM fixtures, 10k benchmark fixtures
docs/                     # INTERNAL_CONTRACT.md, BUILD_WINDOWS.md, provider-feasibility.md, ADRs (ADR-001..012)
sbom/                     # Zero-dependency CycloneDX 1.5 SBOM generator (generate-sbom.mjs)
scripts/blender/          # Optional Blender 4.x procedural studio platter render script + documentation
web/                      # Static companion project site (preview UI, provider matrix, ADRs; zero telemetry)
```

---

## Documentation Index

- [LICENSE](LICENSE) — MIT License (100% MIT project)
- [ARCHITECTURE.md](ARCHITECTURE.md) — Crate graph, `PlayerActor` concurrency model, audio pipeline, GPU policy, and data partitioning
- [DESIGN.md](DESIGN.md) — Visual system, three switchable layouts, keyboard/accessibility design, and honest provider states
- [SUPPORT_MATRIX.md](SUPPORT_MATRIX.md) — Complete 14-provider status matrix, codec matrix, build profiles, and OS targets
- [SECURITY.md](SECURITY.md) — Security controls, secret redaction, TLS/SSRF rules, and vulnerability reporting
- [THREAT_MODEL.md](THREAT_MODEL.md) — Attack surface analysis, trust boundaries, and mitigations
- [TEST_PLAN.md](TEST_PLAN.md) — Test pyramid, fault injection matrix, CI policy gates, and Windows 11 hardware checklist
- [docs/provider-feasibility.md](docs/provider-feasibility.md) — Detailed feasibility assessment and official policy sources per provider
- [docs/BUILD_WINDOWS.md](docs/BUILD_WINDOWS.md) — Windows 11 x64 primary build, portable ZIP, installer, checksums, and Linux x64 build guide
- [scripts/blender/README.md](scripts/blender/README.md) — Optional Blender 4.x procedural studio platter motion asset workflow
