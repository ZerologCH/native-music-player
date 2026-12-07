# Provider Feasibility Gate and Master Matrix

- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Target Platforms:** Windows 11 x64 (primary), Linux (secondary)
- **Architectural Baseline:** [`ADR-001: Native Architecture, Stack, GPU/Audio Design, and Multi-Service Policy Gate`](adr/ADR-001-architecture-and-policy-gate.md)
- **Workspace Contract:** [`INTERNAL_CONTRACT.md`](INTERNAL_CONTRACT.md)

---

## 1. Executive Summary

This document is the binding **Provider Feasibility Gate** for all 14 providers in ZeroLog Native Music Player. Per the V3 specification and [`ADR-001`](adr/ADR-001-architecture-and-policy-gate.md), **no provider is considered integrated until genuine, authorized playback has been verified live in Switzerland (`CH`) under documented contractual and technical rights.**

### Current Gate Posture (`2026-12-07`)

- **Ready / Implementable (6 of 14 providers):**
  - **Native Approved (2):** `Local` and `Internet Radio` ([`ADR-011`](adr/ADR-011-internet-radio-and-local.md)) — full native CPU audio playback (`Symphonia` + `CPAL`) with strict URL/TLS/path hardening.
  - **User-Authorized Self-Hosted Servers (3):** `OpenSubsonic/Navidrome`, `Jellyfin`, and optional `Plex` ([`ADR-012`](adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md)) — native playback from user-owned and user-authorized servers.
  - **External Link + Local Purchased Files (1):** `Bandcamp` ([`ADR-010`](adr/ADR-010-bandcamp.md)) — user-downloaded local files played via `Local` plus clearly marked `https://` external browser handoff; no assumed streaming API.
- **Blocked (8 of 14 providers):**
  - **YouTube Music (`BLOCKED` — [`ADR-002`](adr/ADR-002-youtube-music.md)):** Native third-party audio streaming is **`BLOCKED`**. YouTube provides no public native streaming API; YouTube Data API v3 is metadata/management only; YouTube API Services Developer Policies prohibit separating audio from video, background playback, ad/DRM circumvention, and offline audio caching. **The primary project goal of native YouTube Music streaming remains OPEN / BLOCKED.**
  - **Spotify (`BLOCKED` — [`ADR-003`](adr/ADR-003-spotify.md)):** Multi-service integration and co-distribution are **`BLOCKED`** pending explicit prior written approval from Spotify under **Spotify Developer Policy III.5** (no integration with streams or content from another service), **III.7** (no audio segueing, mixing, or overlapping), and **III.11** (no mimicking or replacing core Spotify user experiences without prior written permission and independent value). Spotify Web API provides remote control (Spotify Connect) rather than native audio streams, and 2026 Development Mode restricts apps to 5 authorized users and requires a Premium developer account. Disallowed multi-service combinations are blocked at compile/build time; feature flags do not substitute for written approval.
  - **Commercial SDK / Secret-Conflict / Partner-Gated Providers (`BLOCKED` — [`ADR-004`](adr/ADR-004-apple-music.md) through [`ADR-009`](adr/ADR-009-amazon-music.md)):** `Apple Music`, `TIDAL`, `SoundCloud`, `Deezer`, `Qobuz`, and `Amazon Music` are all currently **`BLOCKED`** pending client authorization for developer/partner applications, resolution of confidential-key vs. no-cloud conflicts (`Apple Music`, `SoundCloud`), official SDK host decisions (`Apple Music`, `TIDAL`), closed self-service registration (`Deezer`), or partner/Business Development contracts (`Qobuz`, `Amazon Music`).

### Compliance Invariants

- **Zero fabricated approvals and zero fake endpoints.**
- **Zero DRM, ad, token, age, region, or access-control bypasses.** Unofficial reverse-engineered clients (`librespot`, `Innertube`/`ytmusicapi`, `arl` cookie scrapers) are prohibited.
- **Zero third-party passwords captured and zero browser cookies scraped.**
- **Zero developer accounts, partner requests, or OAuth apps submitted on behalf of the client** without explicit client authorization.

---

## 2. Master Provider Feasibility Matrix (All 14 Providers)

| # | Provider | `ProviderId` | Gate Status | `PolicyStatus` | Playback Backend (Current / Target) | Auth Model | `CH` Region & Subscription Notes | Cache / DSP / Multi-Service (`audio_cache` / `dsp` / `search` / `queue`) | Primary Constraint or Scope Boundary | ADR |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | **Local** | `Local` | `READY` | `ApprovedNative` | `NativeAuthorized` / `NativeAuthorized` | None (local filesystem) | Offline-first; works in `CH` without internet or subscription | `N/A (local)` / `true` / `true` / `true` | Reference native implementation (FLAC, MP3, AAC, Ogg/Vorbis, WAV; Opus when MIT decoder verified); M3U/M3U8 path traversal protection | [`ADR-011`](adr/ADR-011-internet-radio-and-local.md) |
| 2 | **Internet Radio** | `Radio` | `READY` | `ApprovedNative` | `NativeAuthorized` / `NativeAuthorized` | None (public/user-authorized URLs) | Available in `CH`; user responsible for licensed/public stream URLs | `false` / `true` / `true` / `true` | Authorized HTTP(S) streams + M3U/M3U8/PLS; strict TLS, SSRF/private-IP & redirect blocking; bounded buffers | [`ADR-011`](adr/ADR-011-internet-radio-and-local.md) |
| 3 | **OpenSubsonic / Navidrome** | `Subsonic` | `READY` | `UserAuthorizedServer` | `NativeAuthorized` / `NativeAuthorized` | User-authorized server credentials/token in OS keyring (strict HTTPS) | Self-hosted in `CH` or user server; no vendor subscription | `false` / `true` / `false` (isolated) / `false` (isolated) | OpenSubsonic API; per-server `(ProviderId, AccountId)` isolation; zero bundled servers | [`ADR-012`](adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| 4 | **Jellyfin** | `Jellyfin` | `READY` | `UserAuthorizedServer` | `NativeAuthorized` / `NativeAuthorized` | User-authorized Jellyfin API token / Quick Connect in OS keyring | Self-hosted in `CH` or user server; no vendor subscription | `false` / `true` / `false` (isolated) / `false` (isolated) | Official Jellyfin REST API; strict TLS and per-server isolation | [`ADR-012`](adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| 5 | **Plex** (Optional) | `Plex` | `READY` | `UserAuthorizedServer` | `NativeAuthorized` / `NativeAuthorized` | User-owned Plex Media Server token in OS keyring | Self-hosted in `CH` or user server; optional user Plex account | `false` / `true` / `false` (isolated) / `false` (isolated) | Optional adapter for user's own server only; no Plex cloud relay dependency | [`ADR-012`](adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |
| 6 | **Bandcamp** | `Bandcamp` | `READY (ExternalLink + Local)` | `ExternalOnly` (links) / `ApprovedNative` (local files) | `ExternalLink` / `ExternalLink` (+ `Local` for purchased files) | None (zero scraping, zero password/cookie capture) | Available in `CH`; user's purchased downloads or public web links | `false` / `false` (links) / `false` / `false` | No full public streaming API assumed; web URLs open in system browser (`https://` only); purchased audio files played natively via `Local` | [`ADR-010`](adr/ADR-010-bandcamp.md) |
| 7 | **YouTube Music** | `YouTubeMusic` | **`BLOCKED`** | `Blocked` | `Unavailable` / `ExternalLink` or visible `OfficialSdk` (client decision required) | OAuth 2.0 PKCE (`127.0.0.1`); desktop `client_secret` conflict; no password/cookie scraping | Consumer service in `CH`, but Premium does NOT permit 3rd-party native streaming | `false` / `false` / `false` / `false` | **No public native audio streaming API.** Audio/video separation and background playback prohibited; `search.list` quota severely limited (100 calls/day bucket); metadata cache <= 30 days | [`ADR-002`](adr/ADR-002-youtube-music.md) |
| 8 | **Spotify** | `Spotify` | **`BLOCKED`** | `Blocked` | `Unavailable` / `RemoteControl` (Connect) or `OfficialSdk` (Web Playback SDK, post-approval) | OAuth 2.0 PKCE (`http://127.0.0.1` only; `localhost` disallowed); no embedded secret | Consumer service in `CH`; Premium required for playback & dev owner (2026) | `false` / `false` / `false` / `false` | **Blocked pending written Spotify approval (Policy III.5, III.7, III.11).** Connect is remote control only; Dev Mode capped at 5 users; no audio cache/DSP/mixing; compile-time profile isolation required | [`ADR-003`](adr/ADR-003-spotify.md) |
| 9 | **Apple Music** | `AppleMusic` | **`BLOCKED`** | `Blocked` | `Unavailable` / `OfficialSdk` (MusicKit JS via WebView2 on Windows; native MusicKit on macOS) | Developer JWT (`.p8` key) + Music User Token; **No-Cloud conflict** | Available in `CH` (storefront `ch`); Apple Music subscription required for full tracks | `false` / `false` / `false` / `false` | No Apple Developer registration authorized; `.p8` Private Key cannot be embedded in MIT binary (No-Cloud conflict); WebView2 MusicKit JS host requires client sign-off & EME test | [`ADR-004`](adr/ADR-004-apple-music.md) |
| 10 | **TIDAL** | `Tidal` | **`BLOCKED`** | `Blocked` | `Unavailable` / `OfficialSdk` (TIDAL SDK Player only) | OAuth 2.0 PKCE (`127.0.0.1`) upon app approval | Available in `CH`; paid TIDAL tier required for full playback | `false` / `false` / `false` / `false` | Official TIDAL SDK Player is the ONLY permitted playback path; no native Rust/Win32 desktop SDK; app registration, Windows SDK host sign-off, and multi-service approval pending | [`ADR-005`](adr/ADR-005-tidal.md) |
| 11 | **SoundCloud** | `SoundCloud` | **`BLOCKED`** | `Blocked` | `Unavailable` / `NativeAuthorized` or `Preview` (entitlement-dependent) | OAuth 2.1 requires confidential `client_secret` (**No-Cloud conflict**) | Available in `CH`; track entitlements (`playable`/`preview`/`blocked`) vary | `false` / `false` / `false` / `false` | No approved app; confidential `client_secret` cannot be embedded in MIT binary; live `CH` entitlements & rate limits unverified; previews must NEVER be treated as full tracks | [`ADR-006`](adr/ADR-006-soundcloud.md) |
| 12 | **Deezer** | `Deezer` | **`BLOCKED`** | `Blocked` | `Unavailable` / `OfficialSdk` (Partner SDK only) | OAuth 2.0 (partner-gated; self-service closed); zero `arl` cookie scraping | Consumer service in `CH`; full streaming requires paid tier + Partner SDK | `false` / `false` / `false` / `false` | **New self-service app registrations currently closed** per Deezer Community Manager; Partner access required; no full streaming promised | [`ADR-007`](adr/ADR-007-deezer.md) |
| 13 | **Qobuz** | `Qobuz` | **`BLOCKED`** | `Blocked` | `Unavailable` / Partner-defined post-approval | Official Partner auth only (no public OAuth spec) | Consumer service in `CH`; Hi-Res/FLAC rights unconfirmed | `false` / `false` / `false` / `false` | No public streaming API; formal partner access required before confirming audio quality tiers, endpoints, or usage rights | [`ADR-008`](adr/ADR-008-qobuz.md) |
| 14 | **Amazon Music** | `AmazonMusic` | **`BLOCKED`** | `Blocked` | `Unavailable` / Authorized playback integration post-approval | Login with Amazon (LWA) + Amazon Music Web API v2 | Consumer availability in `CH` does not grant API rights; Prime/Unlimited tier & device limits unverified | `false` / `false` / `false` / `false` | Requires Amazon Music Business Development approval and signed partner access; device and subscription limits unverified | [`ADR-009`](adr/ADR-009-amazon-music.md) |

---

## 3. Complete ADR Index (`ADR-001` through `ADR-012`)

| ADR ID | Title | Providers Covered | Status (`2026-12-07`) | File |
| --- | --- | --- | --- | --- |
| `ADR-001` | Native Architecture, Stack, GPU/Audio Design, and Multi-Service Policy Gate | Platform & All 14 Providers | `ACCEPTED` | [`adr/ADR-001-architecture-and-policy-gate.md`](adr/ADR-001-architecture-and-policy-gate.md) |
| `ADR-002` | YouTube Music Provider Feasibility and Integration Gate | `YouTube Music` | `BLOCKED` | [`adr/ADR-002-youtube-music.md`](adr/ADR-002-youtube-music.md) |
| `ADR-003` | Spotify Provider Feasibility and Integration Gate | `Spotify` | `BLOCKED` | [`adr/ADR-003-spotify.md`](adr/ADR-003-spotify.md) |
| `ADR-004` | Apple Music Provider Feasibility and Architecture Gate | `Apple Music` | `BLOCKED` | [`adr/ADR-004-apple-music.md`](adr/ADR-004-apple-music.md) |
| `ADR-005` | TIDAL Provider Feasibility and Architecture Gate | `TIDAL` | `BLOCKED` | [`adr/ADR-005-tidal.md`](adr/ADR-005-tidal.md) |
| `ADR-006` | SoundCloud Provider Feasibility and Architecture Gate | `SoundCloud` | `BLOCKED` | [`adr/ADR-006-soundcloud.md`](adr/ADR-006-soundcloud.md) |
| `ADR-007` | Deezer Provider Feasibility and Architecture Gate | `Deezer` | `BLOCKED` | [`adr/ADR-007-deezer.md`](adr/ADR-007-deezer.md) |
| `ADR-008` | Qobuz Provider Feasibility and Integration Gate | `Qobuz` | `BLOCKED` | [`adr/ADR-008-qobuz.md`](adr/ADR-008-qobuz.md) |
| `ADR-009` | Amazon Music Provider Feasibility and Integration Gate | `Amazon Music` | `BLOCKED` | [`adr/ADR-009-amazon-music.md`](adr/ADR-009-amazon-music.md) |
| `ADR-010` | Bandcamp Provider (Local Purchased Files and External Links) | `Bandcamp` | `READY (ExternalLink + Local)` | [`adr/ADR-010-bandcamp.md`](adr/ADR-010-bandcamp.md) |
| `ADR-011` | Local Music Library and Internet Radio Providers | `Local`, `Internet Radio` | `READY (NativeAuthorized)` | [`adr/ADR-011-internet-radio-and-local.md`](adr/ADR-011-internet-radio-and-local.md) |
| `ADR-012` | Self-Hosted Music Servers (OpenSubsonic/Navidrome, Jellyfin, Optional Plex) | `OpenSubsonic/Navidrome`, `Jellyfin`, `Plex` | `READY (UserAuthorizedServer)` | [`adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md`](adr/ADR-012-self-hosted-subsonic-jellyfin-plex.md) |

---

## 4. Prioritized Implementation Roadmap

Aligned with V3 Specification Section 02:

1. **Wave 1 — Core Native Shell & Approved Providers (Proceed Immediately):**
   - Complete the native Rust/`egui`/`eframe`/`wgpu` shell with iGPU preference, render-on-demand, and all three switchable layouts (`Library`, `Discovery`, `Classic`) rendered from a single `AppViewModel`.
   - Deliver complete native `Local` playback (`FLAC`, `MP3`, `AAC`, `Ogg/Vorbis`, `WAV`, M3U/M3U8, 10-band EQ, ReplayGain, gapless) and `Internet Radio` (`ADR-011`).
   - Deliver `Bandcamp` external links + local purchased file workflow (`ADR-010`).
   - Register all blocked providers statically in `ProviderRegistry` with accurate `PolicyGate`, `AccountStatus::Blocked`, and `PlaybackSource::Blocked` references so UI and CI policy tests enforce all boundaries from day one.
2. **Wave 2 — Independent Self-Hosted Providers (Parallel Track):**
   - Implement `OpenSubsonic/Navidrome`, `Jellyfin`, and optional `Plex` (`ADR-012`) with strict TLS validation, OS keyring token storage, and per-server SQLite partitioning.
3. **Wave 3 — Primary Commercial Gates (Escalated for Client Decision):**
   - `YouTube Music` (`ADR-002`): Keep native streaming `BLOCKED`; await explicit client choice on whether to keep blocked (Option A), add read-only metadata + external browser handoff (Option B), or approve an optional isolated visible IFrame embed (Option C).
   - `Spotify` (`ADR-003`): Keep multi-service integration `BLOCKED` at build time pending written Spotify approval under Policy III.5, III.7, and III.11. Keep any experimental standalone evaluation strictly segregated in a separate `spotify-standalone` Cargo profile.
4. **Wave 4 — Second Commercial Group (Post-Client-Decision & Registration):**
   - `Apple Music` (`ADR-004`), `TIDAL` (`ADR-005`), and `SoundCloud` (`ADR-006`) — unblock individually only after resolving confidential-key signing / no-cloud conflicts, SDK host decisions, and live `CH` verification.
5. **Wave 5 — Partner-Gated Commercial Services (Parallel Inquiries Only With Client Authorization):**
   - `Deezer` (`ADR-007`), `Qobuz` (`ADR-008`), and `Amazon Music` (`ADR-009`) — remain `BLOCKED` until formal partner/Business Development agreements are signed by the client.

---

## 5. Cross-Cutting Multi-Service Policy & Security Controls

1. **Multi-Service Combination (`MultiServicePolicy`):** Cross-provider search, favorites, playlist transfer, and shared queues are enabled ONLY where **all** participating providers explicitly allow them. All commercial streaming providers default to `allows_multi_service_search = false` and `allows_multi_service_queue = false`.
2. **DSP Pipeline Isolation (`can_apply_dsp`):** Local 10-band EQ, ReplayGain, and future crossfade are strictly restricted to `PlaybackBackend::NativeAuthorized` providers with `allows_dsp_pipeline == true` (`Local`, `Radio`, and user-authorized self-hosted servers). Audio from any official SDK or remote playback backend MUST bypass custom DSP.
3. **Exclusive Playback Lease (`PlayerActor`):** Only one active `PlaybackLease` with a monotonic `GenerationId` may hold playback at any time. Provider switching cancels pending operations from prior generations with zero audio overlap and zero silent fallback to another provider.
4. **Compile-Time Build Isolation:** Feature flags alone do not satisfy Spotify Policy III.5 or III.11. The default `multi-service` build enforces `Spotify = Blocked` at compile/distribution time; any future standalone Spotify build uses an isolated Cargo profile.
5. **No Embedded Confidential Secrets & No-Cloud Escalation:** Distributed MIT binaries MUST NEVER embed confidential developer signing keys or OAuth client secrets (affecting `Apple Music`, `SoundCloud`, and `YouTube Data API` desktop clients). Any provider requiring server-side secret signing must be escalated to the client rather than introducing an undisclosed backend dependency.
6. **Optional Official SDK Host Isolation:** Any future client-approved SDK host (e.g., WebView2 for MusicKit JS, TIDAL SDK, or visible YouTube IFrame) must run as an isolated opt-in host with strict origin/navigation/IPC allowlists, zero token leakage, separate RAM/CPU measurement, and zero impact on the native Rust/`egui`/`wgpu` main GUI.
7. **Storage Partitioning & Disconnect Purge:** All database tables (`nmp-storage`) and OS keyring entries (`nmp-auth`) are strictly partitioned by `(ProviderId, AccountId)`. Calling `Disconnect` purges all provider-scoped tokens, cached metadata, cover art, and playback session state.

---

## 6. Open Client Decisions Required

No external accounts, OAuth clients, or partner inquiries have been created. The following explicit client decisions are required to progress any blocked commercial provider:

1. **YouTube Music (`ADR-002`):** Confirm Option A (keep `BLOCKED`), Option B (metadata + external system browser), or Option C (optional isolated visible WebView2 YouTube IFrame embed, >= 200x200 px, no background playback).
2. **Spotify (`ADR-003`):** Authorize contacting Spotify for written multi-service and UX approval (Policy III.5, III.7, III.11) and Extended Quota Mode eligibility, or confirm keeping Spotify `BLOCKED` in the multi-service distribution.
3. **Confidential-Key / No-Cloud Architectural Tradeoff (`ADR-002`, `ADR-004`, `ADR-006`):** Decide whether to require user-supplied credentials (where permitted), maintain `BLOCKED` status to preserve strict zero-cloud architecture, or approve a dedicated minimal token-signing service for Apple Music / SoundCloud.
4. **Optional Isolated Windows SDK Host (`ADR-002`, `ADR-003`, `ADR-004`, `ADR-005`):** Decide whether an optional, lazy-loaded WebView2 SDK host is acceptable for providers whose terms mandate browser/JS SDK playback, knowing its RAM/CPU footprint must be reported separately from the native `< 100 MB` core budget.
5. **Partner Inquiries (`ADR-007`, `ADR-008`, `ADR-009`):** Authorize formal partner/Business Development applications to Deezer, Qobuz, and Amazon Music if those services remain on the roadmap.

---

## 7. Release Gate Summary

A release of ZeroLog Native Music Player may only ship when:

1. Native `Local` playback and core UI (`Library`, `Discovery`, `Classic` layouts, iGPU selection, diagnostics, security hardening, `Disconnect` purge) are complete and verified with zero open critical defects.
2. Every provider marked available/playable in the release notes and UI has passed live end-to-end verification in Switzerland (`CH`) with an expressly authorized test account (never CI credentials), including >= 30 minutes continuous playback (8-hour soak for the approved primary provider) and 100 provider-switch stress tests with zero audio overlap, token leaks, or orphaned processes.
3. All `BLOCKED` providers — explicitly including **YouTube Music native streaming** and **Spotify multi-service integration** until unblocked by superseding ADRs — are clearly reported as `BLOCKED` in UI, README, and release capability tables.
4. CI passes `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release --locked`, `PolicyGate` / `MultiServicePolicy` regression tests, and `cargo deny` / SBOM / license checks.
