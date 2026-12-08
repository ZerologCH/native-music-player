# ZeroLog Music

> **ZeroLog Music is a free, open-source native Rust music player for Windows, Linux and Android, with local audio playback, customisable layouts and optional connections to supported music services. No Electron. No ZeroLog telemetry. MIT licensed.**

Built in pure Rust with **`egui`/`eframe`**, **`wgpu` (Vulkan / DX12 / iGPU-preferred)**, **`Symphonia`**, and **Oboe / AAudio / WASAPI**, ZeroLog Music delivers responsive high-refresh-rate UI rendering, low idle RAM usage, and full offline local audio playback without shipping an embedded browser runtime.

- **Web Docs:** https://zerolog.ch/music-player/
- **ZeroLog Public Good:** https://zerolog.ch/public-good
- **Releases:** https://github.com/ZerologCH/native-music-player/releases
- **Performance Benchmarks:** [`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)
- **Privacy Notice:** [`PRIVACY.md`](PRIVACY.md) · **Third-Party Notices:** [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md)

---

## Key Features

- **Three Customisable Layouts — Switch Live Without Stopping Playback:**
  - **`Library`** (`Alt+1`): Card-driven dark library layout with shortcut grid, horizontal shelves, and emerald accent.
  - **`Discovery`** (`Alt+2`): Search-first visual browsing layout with compact shelf headers and high-contrast typography.
  - **`Classic`** (`Alt+3`): Dense numbered track table with inline audio engine telemetry and amber accent.
- **Native Local Audio & Public Radio:**
  - Plays local FLAC, MP3, AAC, Ogg Vorbis, and WAV files natively via `Symphonia` + WASAPI / AAudio with a real-time **10-band biquad EQ** and full background playback.
  - Streams curated public HTTPS internet radio stations directly from their broadcasters.
  - Supports optional self-hosted Subsonic / Navidrome, Jellyfin, and Plex servers.
- **Optional Authorised Third-Party Connections (Strict Workspace Isolation):**
  - Separate per-provider workspaces (`Local & Radio`, `Spotify`, `YouTube`) — datasets, search results, and queues are never mixed across providers.
  - System browser / Android Custom Tabs OAuth 2.0 PKCE (`S256`) only — zero embedded WebView login, zero cookie harvesting, zero third-party stream extractors.
  - OS-backed encrypted credential storage (**Android Keystore AES-256-GCM**, **Windows Credential Manager**, **Linux Secret Service**).

---

## Integration Availability & Compliance Status

| Integration | Status in `feat/compliance-security-v021` | Playback & API Path | Notes / Requirements |
|---|---|---|---|
| **Local Audio (FLAC/MP3/AAC/OGG/WAV)** | **Available** | Native `Symphonia` + 10-band EQ + WASAPI/AAudio | Works offline with zero external accounts |
| **Public Internet Radio** | **Available** | Direct HTTPS broadcast streams | User-selected public stations |
| **Spotify** | **Optional / Permission-Gated** | Official OAuth 2.0 PKCE + Spotify Web API v1 + Spotify Connect device control & official app handoff | No raw stream extraction; local EQ blocked on Spotify domain. Public multi-user distribution requires Spotify Extended Quota Mode & written policy approval ([`docs/compliance/permissions.md`](docs/compliance/permissions.md)). |
| **YouTube / YouTube Music** | **Optional / Verification-Gated** | Official Google OAuth 2.0 PKCE (`youtube.readonly`) + YouTube Data API v3 + visible official YouTube IFrame Player (`controls=1`) & official YouTube Music app handoff | No hidden/background YouTube playback, no ad modification, no stream extraction. Public multi-user OAuth requires Google OAuth consent screen verification ([`docs/compliance/permissions.md`](docs/compliance/permissions.md)). |
| **Self-Hosted (Subsonic / Jellyfin / Plex)** | **Optional** | Direct connection to user-operated servers | Requires user's own server |

---

## Architecture & Workspace Layout

```text
apps/desktop/       Native Rust desktop app (Windows x64 / Linux x64) + reproducible benchmark CLI
apps/mobile/        Native Rust Android 16 (API 36) app (Vulkan + Oboe/AAudio + Android Keystore + Custom Tabs)
crates/core/        Player state machine, queue & workspace isolation, policy gates, layout modes
crates/audio/       Symphonia decoding, lock-free ring buffer, 10-band EQ, cpal/Oboe output
crates/auth/        PKCE S256 OAuth 2.0, SecretString zeroing, OS keyring token store
crates/gpu/         iGPU-preferred wgpu adapter selection, render-on-demand, LRU texture cache
crates/providers/   Honest provider capability & compliance matrix (ADR-001 through ADR-012)
crates/storage/     Bundled SQLite library, playlists, and settings
crates/ui/          Shared egui UI view models and layouts
docs/compliance/    Provider compliance matrix, auth/playback audit, permissions & test report
docs/BENCHMARKS.md  Reproducible performance benchmark methodology & verified results
scripts/bench/      1-command benchmark comparison scripts for Windows (.ps1) & Linux (.sh)
```

---

## Build & Reproduce Benchmarks

### Desktop (Windows / Linux)
```bash
cargo run --release --locked -p native-music-player
```

### Run Reproducible Benchmarks
```bash
# Headless 10k library, UI input-to-render latency, RAM, CPU & power proxy suite:
cargo run --release --locked -p native-music-player -- --bench-full --format markdown

# Side-by-side comparison harnesses (ZeroLog Music vs Spotify Desktop vs YouTube Music Browser):
# Windows PowerShell:  .\scripts\bench\run-benchmarks.ps1
# Linux Bash:          ./scripts/bench/run-benchmarks.sh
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
```

---

## Disclaimer, Privacy & License

> ZeroLog Music is an independent, MIT-licensed music player and is not affiliated with or endorsed by Spotify, Google, YouTube or VideoLAN. Third-party marks and content remain the property of their respective owners. Users connect their own accounts and remain subject to the applicable service terms. Provider integrations may be limited or discontinued. ZeroLog Music does not host or redistribute provider music, bypass subscriptions or interfere with advertisements. The software is provided as is under the MIT licence.

- **License:** [MIT License](LICENSE) (applies to ZeroLog-authored code only; see [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md)).
- **Privacy:** [`PRIVACY.md`](PRIVACY.md) — zero ZeroLog telemetry; third-party services apply their own privacy policies.
- **Compliance & Security Contact:** `info@zerolog.ch`
