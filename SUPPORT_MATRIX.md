# ZeroLog Native Music Player — Support Matrix (`SUPPORT_MATRIX.md`)

**Matrix Version:** `1.0`  
**Last Verified:** `2026-12-07`  
**Reference Test Region:** Switzerland (`CH`)  
**Architectural Baseline:** [ADR-001](docs/adr/ADR-001-architecture-and-policy-gate.md)  
**Honesty Rule:** No music service is marked `ready` until real, authorized playback has been live-verified without DRM, ad, region, or access-control bypass. Compile-time feature flags do not substitute for contractual provider approval.

---

## 1. Status Classification Legend

| Matrix Status | `PolicyStatus` Variant | Meaning |
|---|---|---|
| `ready` | `ApprovedNative` | Verified native Rust playback, browsing, and compliance in the default MIT distribution. |
| `user-server` | `UserAuthorizedServer` | Native Rust playback from a user-owned / user-authorized self-hosted server over HTTPS using documented server APIs. |
| `external-only` | `ExternalOnly` | No full remote streaming API assumed; supports local purchased files (via `Local`) and explicit verified `https://` browser handoff only. |
| `requires-approval` | `RequiresApproval` | Official API or SDK exists, but written provider approval, developer/partner onboarding, or explicit stakeholder SDK-host decision is required before live integration or multi-service distribution. Surfaces as `Blocked` until cleared. |
| `blocked` | `Blocked` | No public native full-track streaming API, closed third-party app registrations, or unresolved contractual/technical prohibition. Displayed in UI as `Blocked / Roadmap` only. |

---

## 2. Provider Capability Matrix (All 14 Providers)

| Provider | Status | Auth | Search | Library | Playlists | PlaybackBackend | DSP Allowed | Offline Cache | Multi-Service Queue / Search Allowed | ADR Link |
|---|---|---|---|---|---|---|---|---|---|---|
| **Local** (`Local`) | `ready` | None (local filesystem) | Yes (local index, `< 100 ms` target at 10k tracks) | Yes (folder scan + audio tags) | Yes (local DB + M3U/M3U8/PLS import) | `NativeAuthorized` | Yes (10-band EQ, ReplayGain) | Native local files (bounded cover cache) | Yes (with other policy-cleared native/user-server sources) | [ADR-011](docs/adr/ADR-011-internet-radio-and-local.md) |
| **Internet Radio** (`Radio`) | `ready` | None (user-authorized HTTP/HTTPS streams) | Station filter / user directory | Saved stations (local DB) | M3U / PLS station lists | `NativeAuthorized` (live stream, no seek) | Yes (10-band EQ, volume/mute) | No audio cache (metadata/cover cache only) | Yes (with other policy-cleared native/user-server sources) | [ADR-011](docs/adr/ADR-011-internet-radio-and-local.md) |
| **OpenSubsonic / Navidrome** (`Subsonic`) | `user-server` | Subsonic salted token (`u`/`t`/`s`) over HTTPS (OS keyring) | Yes (`search3`, paginated) | Yes (artists, albums, songs) | Yes (server playlists) | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes (10-band EQ, ReplayGain) | Optional bounded cache if user-enabled; metadata/cover TTL | Yes (with Local, Radio, and other user-server sources) | [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Jellyfin** (`Jellyfin`) | `user-server` | Jellyfin API user token (`MediaBrowser`) over HTTPS (OS keyring) | Yes (`Items` API, paginated) | Yes (audio items, albums, artists) | Yes (server playlists) | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes (10-band EQ, ReplayGain) | Optional bounded cache if user-enabled; metadata/cover TTL | Yes (with Local, Radio, and other user-server sources) | [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Plex** (`Plex`) | `user-server` | User Plex server token (`X-Plex-Token`) over HTTPS (OS keyring) | Yes (music section search) | Yes (music libraries, albums, artists) | Yes (server playlists) | `NativeAuthorized` (`AuthorizedHttpStream`) | Yes (10-band EQ, ReplayGain) | Metadata/cover TTL cache (user-server authorized stream) | Yes (with Local, Radio, and other user-server sources) | [ADR-012](docs/adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| **Bandcamp** (`Bandcamp`) | `external-only` | None (no public consumer full-streaming API) | External / local purchased metadata only | Purchased files via `Local` | Local playlists of purchased files | `ExternalLink` (browser `https://` handoff; purchased files play via `Local`) | No on remote links (Yes after local import) | No remote audio cache | No (remote items external-only) | [ADR-010](docs/adr/ADR-010-bandcamp.md) |
| **YouTube Music** (`YouTubeMusic`) | `blocked` | Google OAuth 2.0 + PKCE (YouTube Data API v3 metadata only; no password/cookie scraping) | Metadata only via Data API v3 (quota-limited; no full YTM parity) | Blocked (no guaranteed YTM library API parity) | Read-only Data API v3 playlists (OAuth verification & quota gated) | `Unavailable` (native audio streaming BLOCKED; `ExternalLink` allowed; visible official embed requires explicit stakeholder WebView2 decision) | No (audio extraction / DSP prohibited) | No (offline download / audio caching prohibited) | No | [ADR-002](docs/adr/ADR-002-youtube-music.md) |
| **Spotify** (`Spotify`) | `requires-approval` | OAuth 2.0 Auth Code + PKCE (`127.0.0.1` loopback, OS keyring; no client secret in binary) | Web API (`spotify-standalone` profile / post-approval only) | Web API paginated saved tracks/albums (scope & approval gated) | Web API read/mutate where verified scopes & endpoints permit | `RemoteControl` (Spotify Connect, Premium required; NOT native audio); `OfficialSdk` (Web Playback SDK) only post-approval + isolated host decision | No (prohibited by Spotify Developer Policy III.7) | No (audio cache prohibited; cover/metadata attribution required) | No (prohibited by Spotify Developer Policy III.5 & III.11 without written approval; isolated build profile) | [ADR-003](docs/adr/ADR-003-spotify.md) |
| **Apple Music** (`AppleMusic`) | `requires-approval` | Apple Developer Program ES256 token (private key must NOT ship in binary — no-cloud conflict) + Music User Token + subscription | Apple Music API (pending registration & signer decision) | Apple Music API (pending registration & user token) | Apple Music API (pending registration & user token) | `Unavailable` (`OfficialSdk` via MusicKit JS in optional isolated WebView2 host on Windows or native MusicKit on Apple OS pending approval; currently BLOCKED) | No | No | No (pending Apple terms & approval verification) | [ADR-004](docs/adr/ADR-004-apple-music.md) |
| **TIDAL** (`Tidal`) | `requires-approval` | OAuth 2.0 + PKCE + TIDAL Developer Portal approval + subscription | Official TIDAL API (pending app approval) | Official TIDAL API (pending app approval) | Official TIDAL API (pending app approval) | `Unavailable` (`OfficialSdk` via TIDAL SDK Player is sole permitted 3rd-party path; Windows host & approval pending; currently BLOCKED) | No (SDK audio must not enter custom DSP) | No | No (pending terms & approval verification) | [ADR-005](docs/adr/ADR-005-tidal.md) |
| **SoundCloud** (`SoundCloud`) | `requires-approval` | OAuth 2.1 + PKCE (approved SoundCloud API app required) | Official API (pending app access & rate-limit test) | Official API (pending app access & entitlements) | Official API (pending app access) | `Unavailable` (`Preview` / `OfficialSdk` widget / `ExternalLink` per track entitlement; previews never presented as full tracks; currently BLOCKED) | No on widget/restricted streams | No | No (pending API approval & terms verification) | [ADR-006](docs/adr/ADR-006-soundcloud.md) |
| **Deezer** (`Deezer`) | `blocked` | OAuth 2.0 (new third-party app registrations closed per Deezer Community Manager; partner access required) | Blocked for new app registrations | Blocked (closed app registration) | Blocked (closed app registration) | `Unavailable` (full playback requires partner SDK; 30 s preview never advertised as full playback) | No | No | No | [ADR-007](docs/adr/ADR-007-deezer.md) |
| **Qobuz** (`Qobuz`) | `blocked` | Partner credentials only (no public self-service developer API) | Blocked (partner agreement required) | Blocked (partner agreement required) | Blocked (partner agreement required) | `Unavailable` (audio quality tiers & playback rights unconfirmed without partner access) | No | No | No | [ADR-008](docs/adr/ADR-008-qobuz.md) |
| **Amazon Music** (`AmazonMusic`) | `blocked` | Login with Amazon (LWA) + Amazon Music Web API v2 Business Development approval | Blocked (BD onboarding required) | Blocked (BD onboarding required) | Blocked (BD onboarding required) | `Unavailable` (authorized playback, device limits, and subscription terms require BD approval) | No | No | No | [ADR-009](docs/adr/ADR-009-amazon-music.md) |

---

## 3. Blocking & Policy Gate Summary

No external developer applications, partner onboarding requests, or test accounts are created on behalf of the client (`Auftraggeber`) without explicit authorization. Current commercial gates:

1. **YouTube Music (`blocked`, [ADR-002](docs/adr/ADR-002-youtube-music.md)):** No generally available public API exists for native full-track Premium audio streaming. YouTube Data API v3 is not a streaming endpoint and does not guarantee full YouTube Music library parity. Extracting isolated audio streams, bypassing ads/DRM, or caching YouTube audio violates YouTube Developer Policies. Only verified `https://` browser handoff (`ExternalLink`) is unconditionally permitted; an optional visible official embed requires an explicit stakeholder decision on an isolated WebView2 host.
2. **Spotify (`requires-approval`, [ADR-003](docs/adr/ADR-003-spotify.md)):** Spotify Developer Policy III.5 prohibits combining Spotify content/streams with other music services, III.7 prohibits audio mixing/overlapping/EQ/DSP on Spotify content, and III.11 prohibits replicating core Spotify experiences without prior written consent. Spotify Connect (`RemoteControl`) controls official Spotify clients rather than streaming native audio. Therefore, Spotify is kept policy-gated in `multi-service` builds and isolated in the `spotify-standalone` Cargo profile pending written approval.
3. **Apple Music (`requires-approval`, [ADR-004](docs/adr/ADR-004-apple-music.md)):** Requires an active Apple Developer Program membership, an ES256 developer token (whose private key must never be distributed inside a desktop binary, creating a direct conflict with the no-cloud constraint that must be resolved by stakeholder decision), a Music User Token, and an isolated MusicKit JS host on Windows. Currently surfaces as `Blocked`.
4. **TIDAL (`requires-approval`, [ADR-005](docs/adr/ADR-005-tidal.md)):** Official TIDAL documentation designates the TIDAL SDK Player as the only permitted third-party playback path; Windows host compatibility and developer portal approval must be verified before activation. Currently surfaces as `Blocked`.
5. **SoundCloud (`requires-approval`, [ADR-006](docs/adr/ADR-006-soundcloud.md)):** Requires approved developer application credentials and per-track entitlement verification. Preview streams must always display the `Preview Only` badge and never masquerade as full tracks. Currently surfaces as `Blocked`.
6. **Deezer (`blocked`, [ADR-007](docs/adr/ADR-007-deezer.md)):** New third-party app registrations are closed according to Deezer's Community Manager; partner onboarding is required before any full-streaming integration can be evaluated.
7. **Qobuz (`blocked`, [ADR-008](docs/adr/ADR-008-qobuz.md)) & Amazon Music (`blocked`, [ADR-009](docs/adr/ADR-009-amazon-music.md)):** Both require formal partnership / Business Development approval before API access, playback rights, device limits, and Swiss (`CH`) regional entitlements can be verified.
8. **Bandcamp (`external-only`, [ADR-010](docs/adr/ADR-010-bandcamp.md)):** No full consumer streaming API is assumed. Users play purchased Bandcamp downloads natively through the `Local` provider ([ADR-011](docs/adr/ADR-011-internet-radio-and-local.md)) and open remote Bandcamp catalog links via verified `https://` browser handoff.

---

## 4. Compile-Time Distribution Profile Matrix

| Build Profile | Cargo Feature (`nmp-providers`) | Registered Providers | Notes |
|---|---|---|---|
| Default MIT Release | `multi-service` (default) | `Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp` (`external-only`), plus policy-gated / blocked roadmap adapters for commercial services | Spotify remains strictly non-mixing and approval-gated; zero cross-service queue/search/DSP with Spotify. |
| Isolated Spotify Candidate | `--no-default-features --features spotify-standalone` | `Spotify` adapter only | Competing commercial providers omitted at compile time; zero multi-service queue/search; DSP bypassed. |
| Post-Approval Combined Gate | `spotify-approved-combined` | Multi-service + Spotify (disabled by default) | Must never be enabled without documented written approval from Spotify (`ADR-003`). |

---

## 5. Audio Codec Support Matrix (`nmp-audio` / Symphonia 0.5.4)

Native decoding uses pure-Rust `symphonia` `0.5.4` with `opt-simd` enabled (`Cargo.toml`). All codecs below run strictly on the CPU for `PlaybackBackend::NativeAuthorized` sources.

| Codec / Container | Cargo / Symphonia Features | Status | Seeking | Gapless Playback | Metadata & ReplayGain Tags | Notes |
|---|---|---|---|---|---|---|
| **FLAC** (`.flac`) | `flac` | `ready` | Exact sample-accurate | Yes | Vorbis Comments (`REPLAYGAIN_TRACK_GAIN`, embedded cover art) | Lossless reference format; 16-bit and 24-bit PCM normalized to `f32`. |
| **MP3** (`.mp3`, MPEG-1/2 Layer III) | `mp3` | `ready` | Yes (CBR & VBR with Xing/LAME header) | Yes (LAME encoder delay/padding aware) | ID3v2.3 / ID3v2.4 (`TXXX` ReplayGain, APIC cover art) | Full native decode without external `libmpg123` or FFmpeg. |
| **AAC** (`.m4a`, `.mp4`, `.aac` ADTS) | `aac`, `isomp4` | `ready` | Yes (ISOMP4 sample table; approximate on raw ADTS) | Yes (ISOMP4 edit list where present) | MP4 atoms (`©nam`, `©ART`, `©alb`, `covr`, ReplayGain freeform atoms) | Supports AAC-LC inside ISOMP4/M4A containers and ADTS streams. |
| **Ogg / Vorbis** (`.ogg`, `.oga`) | `ogg`, `vorbis` | `ready` | Yes (Ogg granule position) | Yes | Vorbis Comments (`METADATA_BLOCK_PICTURE`, ReplayGain) | Native decode for local files and authorized Ogg/Vorbis HTTP streams. |
| **WAV / PCM** (`.wav`) | `wav`, `pcm` | `ready` | Exact sample-accurate | Yes | RIFF INFO / embedded ID3 chunks | Supports uncompressed integer (8/16/24/32-bit) and IEEE float PCM. |
| **Opus** (`.opus`, Ogg Opus) | Not in Symphonia 0.5.4 default pure-Rust set | `planned` (decoder-dependent) | Pending decoder integration | Pending | Vorbis Comments / R128 output gain | Explicitly not claimed as `ready` until a license-compatible MIT/BSD Opus decoder crate is integrated and verified. |

---

## 6. OS, Audio & GPU Target Matrix

| Dimension | Windows 11 x64 (Primary Target) | Linux x64 (Secondary Target) |
|---|---|---|
| **Support Tier** | Primary (release gate target) | Secondary (verified after Windows 11 gate) |
| **Windowing / UI** | `eframe` / `winit` (Win32) + AccessKit (UI Automation) | `eframe` / `winit` (Wayland + X11) + AccessKit (AT-SPI) |
| **GPU Backends (`wgpu` 24.0)** | `DX12` (primary), `Vulkan` (secondary), `WARP` CPU fallback | `Vulkan` (primary), `OpenGL` (secondary), `llvmpipe` CPU fallback |
| **GPU Adapter Policy** | `IntegratedGpu` preferred (Intel UHD/Iris Xe/Arc iGPU, AMD Radeon iGPU); `DiscreteGpu` opt-in/fallback; `Cpu` fallback | `IntegratedGpu` preferred (Intel/AMD Mesa RADV/ANV); `DiscreteGpu` opt-in/fallback; `Cpu` fallback |
| **Audio Output (`cpal` 0.15)** | `WASAPI` (shared mode, device selection, USB/Bluetooth hotplug) | `PipeWire` / `PulseAudio` / `ALSA` (device selection, hotplug) |
| **OS Media Session & Keys** | Windows SMTC (`windows` crate), hardware media keys, taskbar/optional tray | MPRIS D-Bus interface, hardware media keys, optional tray |
| **Secret / Token Storage** | Windows Credential Manager (`keyring` 3.6) | Freedesktop Secret Service / `libsecret` (`keyring` 3.6) |
| **DPI Scaling Verified** | `100%`, `150%`, `200%` | `100%`, `150%`, `200%` (Wayland fractional + X11 DPI) |
| **Distribution Artifacts** | Portable `.zip` + per-user installer (MSI/NSIS, zero admin rights required, clean uninstall, optional data purge dialog) + SHA-256 + SBOM | `.tar.gz` binary archive / AppImage + SHA-256 + SBOM |
| **Optional SDK Host (Post-Approval Only)** | Isolated WebView2 child process (disabled by default; requires explicit stakeholder approval) | Not enabled in v0.1 |
| **Out of Scope (v0.1)** | Windows 7/8/32-bit x86 | macOS, ARM32, iOS, Android (not part of v0.1 release gate) |
