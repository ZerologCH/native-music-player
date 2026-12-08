# ADR-002: YouTube Music Provider Feasibility and Integration Gate

## 1. Date & Gate Status

- **ADR ID:** `ADR-002`
- **Provider:** YouTube Music (`ProviderId::YouTubeMusic`, module `crates/providers/youtube`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `BLOCKED` (native audio streaming and full YouTube Music library integration)
- **Contract Mapping (Current Baseline):**
  - `PolicyStatus`: `PolicyStatus::Blocked`
  - `PlaybackBackend`: `PlaybackBackend::Unavailable`
  - `AccountStatus`: `AccountStatus::Blocked { reason, adr_ref: "ADR-002" }`
  - `PlaybackSource`: `PlaybackSource::Blocked { reason, adr_ref: "ADR-002" }`

### Decision Summary

Full native YouTube Music audio streaming is **`BLOCKED`**. YouTube does not provide a public third-party API for native audio-only streaming of YouTube or YouTube Music catalogs. The official YouTube Data API v3 is strictly a metadata and resource-management API and does not return authorized audio stream URLs or guarantee parity with YouTube Music-specific library features.

Furthermore, YouTube API Services Developer Policies explicitly prohibit separating or isolating audio from video, playing YouTube content in a background/hidden player, modifying or obscuring the official embedded player, bypassing advertisements or DRM/access controls, or caching/downloading audio for offline use. A consumer YouTube Premium subscription does not authorize third-party clients to bypass these restrictions.

The primary project objective of native YouTube Music streaming remains **OPEN / BLOCKED** and MUST NOT be reported as achieved. Any reduced-scope compliant alternative (external system-browser playback or an isolated, visible official YouTube IFrame Player embed) requires explicit client approval prior to implementation.

---

## 2. Official Sources

- **YouTube API Services — Developer Policies:**
  - https://developers.google.com/youtube/terms/developer-policies
- **Complying with YouTube's Developer Policies (Policy Guide):**
  - https://developers.google.com/youtube/terms/developer-policies-guide
- **YouTube API Services — Required Minimum Functionality (RMF):**
  - https://developers.google.com/youtube/terms/required-minimum-functionality
- **YouTube API Services — Terms of Service:**
  - https://developers.google.com/youtube/terms/api-services-terms-of-service
- **YouTube Data API v3 Overview & Quota Cost Reference:**
  - https://developers.google.com/youtube/v3
  - https://developers.google.com/youtube/v3/determine_quota_cost
- **YouTube IFrame Player API Reference:**
  - https://developers.google.com/youtube/iframe_api_reference
- **Google OAuth 2.0 for Mobile & Desktop Apps:**
  - https://developers.google.com/identity/protocols/oauth2/native-app
- **Non-Authoritative Feasibility Reference Only (Explicitly NOT an approval or shipping dependency):**
  - https://ytmusicapi.readthedocs.io/en/latest/faq.html
- **Internal Architecture and Policy Contract:**
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::YouTubeMusic`, `PolicyGate`, `MultiServicePolicy`, `PlaybackBackend`)
  - `docs/adr/ADR-001-architecture-and-policy-gate.md`

---

## 3. Authentication (Auth)

- **Current Status:** `BLOCKED` for live shipping integration until client selects a compliant reduced-scope mode (if any) and OAuth verification/client-config rules are resolved.
- **Official Authentication Architecture (If Reduced-Scope API Access Is Approved):**
  - **OAuth 2.0 Authorization Code Flow with PKCE (`S256`)** via the user's default system browser and a loopback IP redirect URI (`http://127.0.0.1:<port>`), with CSRF `state` verification (`nmp-auth::PkceChallenge`, `validate_loopback_redirect`, `verify_oauth_callback`).
  - **Minimal Scopes:** Request only the minimum scopes necessary (e.g., `https://www.googleapis.com/auth/youtube.readonly` for read-only metadata/playlists; write scopes such as `https://www.googleapis.com/auth/youtube` only if user-initiated playlist mutations are explicitly enabled and audited). Note that Google does not support incremental authorization for installed desktop apps, so scope selection must be minimized up front.
  - **Desktop OAuth `client_secret` Constraint:** Google Cloud Console "Desktop app" OAuth clients issue both a `client_id` and a `client_secret`, and Google's token endpoint expects `client_secret` on token exchange even when PKCE is enabled. Because ZeroLog Native Music Player is a 100% MIT-licensed distributed desktop binary, **no project-owned confidential client secret may be embedded in the distributed binary**. Any future official YouTube Data API adapter must either use documented user-supplied OAuth client configuration (bring-your-own Google Cloud OAuth credentials) or receive an explicit client-approved architecture decision (no silent cloud token proxy).
  - **OAuth Consent Screen Verification:** External Google OAuth apps left in Testing mode expire refresh tokens after 7 days and cap test users; public distribution of a shared client requires Google OAuth app verification for sensitive YouTube scopes.
- **Strict Prohibitions:**
  - NEVER capture or request Google account passwords.
  - NEVER scrape browser cookies (e.g., `SAPISID`, browser profile databases) or extract session tokens from `music.youtube.com`.
  - NEVER register Google Cloud projects or OAuth apps on behalf of the client without explicit authorization.
- **Token Hygiene:** Store tokens exclusively in the OS keyring (`OsKeyringTokenStore`), wrapped in `SecretString`, strictly namespaced under `(ProviderId::YouTubeMusic, AccountId)`, redacted from all logs/UI state, and completely deleted on `Disconnect`.

---

## 4. Metadata & Library

- **Official Capabilities (YouTube Data API v3):**
  - General YouTube catalog search (`search.list`), video metadata (`videos.list`), user playlists (`playlists.list`, `playlistItems.list`), and liked videos (`videos.list` with `myRating=like`), using page-token pagination (`PageRequest` / `Page<T>`).
- **Confirmed Gaps Relative to YouTube Music:**
  - YouTube Data API v3 is not a dedicated YouTube Music API. It does not guarantee access to YouTube Music-specific library surfaces, including user-uploaded music libraries, dedicated Music album/artist library views, personalized YouTube Music mixes/radios, mood/genre shelves, or complete parity with `music.youtube.com` search results.
- **Unofficial Interfaces (`Innertube` / `ytmusicapi`):**
  - Unofficial libraries rely on undocumented internal web/mobile/TV endpoints and/or browser cookies/spoofed client headers. They lack contractual authorization, break without notice, and violate the project's policy gate. They MUST NOT be represented as guaranteed, supported, or compliant functionality.
- **Current Adapter Behavior:**
  - While `BLOCKED`, `search()`, `library_tracks()`, and `playlists()` on `crates/providers/youtube` MUST return `ProviderError::Blocked { reason, adr_ref: "ADR-002" }` without performing network calls.
  - Track references remain opaque (`TrackRef { provider: ProviderId::YouTubeMusic, account_scope, opaque_id }`) and MUST NEVER be merged with other providers by song title or artist name.

---

## 5. Playback Backend

- **Native Audio Streaming: `BLOCKED` (`PlaybackBackend::Unavailable` / `PlaybackSource::Blocked { reason, adr_ref: "ADR-002" }`).**
  - YouTube Data API v3 provides zero audio streaming endpoints.
  - Under **YouTube API Services Developer Policies** (Section III.E and Policy Guide), API clients MUST NOT:
    - Separate, isolate, or modify the audio or video components of any YouTube audiovisual content (prohibiting audio-only stream extraction or feeding extracted YouTube audio into Symphonia/CPAL);
    - Promote audio and video components separately;
    - Circumvent advertisements, DRM, tokens, age gates, regional locks, or access controls;
    - Download or persist YouTube media for offline playback.
- **Only Policy-Compliant Alternatives (Require Explicit Client Approval Before Implementation):**
  1. **External System Browser Handoff (`PlaybackBackend::ExternalLink` / `PlaybackSource::ExternalOnly`):**
     - Open the canonical `https://music.youtube.com/watch?v=<id>` or `https://www.youtube.com/watch?v=<id>` URL in the user's default system browser via `nmp-platform::open_external_https_url` (strict `https://` validation, zero shell interpolation).
     - Clearly marked in UI as external playback; requires no WebView and preserves the native core memory budget.
  2. **Official Embedded YouTube IFrame Player (`PlaybackBackend::OfficialSdk` — Optional Isolated Host Only After Client Sign-Off):**
     - Must use the official YouTube IFrame Player API in a visibly rendered viewport meeting all **Required Minimum Functionality (RMF)** rules:
       - Minimum visible viewport of **200px x 200px** (large enough to display controls without shrinking the video below 200px x 200px); recommended 16:9 size of at least **480px x 270px**.
       - Playback-initiating thumbnails must be at least **120px x 70px**.
       - Zero overlays, frames, or UI elements obscuring any part of the embedded player or its controls.
       - Must not block, disable, or alter player links, metadata, thumbnails, or advertisements.
       - Scripted/auto playback prohibited unless more than 50% of the player is visible on screen; at most one auto-playing YouTube player on screen.
     - Because the main GUI MUST remain native Rust/`egui`/`wgpu`, an IFrame embed on Windows requires an optional, isolated WebView2 host process with strict origin/navigation/IPC allowlists, no arbitrary browsing, no token sharing, and separate RAM/CPU measurement. It MUST NOT be silently introduced as a browser-app pivot.

---

## 6. Background Mode & Media Keys

- **Background Playback: PROHIBITED (`capability.background_playback = false`).**
  - YouTube API Services Developer Policies explicitly prohibit creating, including, or promoting features that play YouTube content (audio or video) from a background player — defined as any player not displayed in the page, tab, or screen currently viewed by the user, including continuing playback when the application window is minimized or closed.
  - Minimize-to-tray background continuation and headless audio playback MUST remain disabled for YouTube content.
- **OS Media Keys (Windows SMTC / Linux MPRIS):**
  - Disabled while `BLOCKED`.
  - If an approved visible official IFrame Player adapter is ever added, media key commands may only control the player while the player viewport remains visible and compliant (never to start or continue hidden/background playback).
- **Idle Discipline:** Zero background polling or persistent network tasks may execute for YouTube Music when blocked, disconnected, or idle.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Assessment:**
  - YouTube and YouTube Music consumer services are commercially available in Switzerland (`CH`), and YouTube Data API v3 accepts `regionCode=CH`.
  - Commercial availability in `CH` does not grant third-party native streaming rights or relax YouTube Developer Policies on audio/video separation or background playback.
  - Any territory restrictions, age restrictions, or embed-disabled flags (`embeddable = false`) returned for `CH` must be honored without geo/proxy/access circumvention.

---

## 8. Subscription

- **YouTube Premium / YouTube Music Premium Does Not Authorize Native Third-Party Streaming:**
  - A user's active YouTube Premium subscription grants ad-free and background playback features exclusively inside official YouTube applications and websites.
  - Premium status does NOT authorize third-party desktop apps to extract audio streams, bypass the official player, or run background audio playback via YouTube APIs.
  - In an official embedded IFrame Player, authentication state and ad behavior are governed by YouTube's embed policies and browser cookie isolation; ad-free playback cannot be guaranteed or promised in third-party embeds.

---

## 9. Quotas & Rate Limits

- **YouTube Data API v3 Default Project Quotas (Resets Daily at Midnight Pacific Time):**
  - **General endpoints:** `10,000` units/day shared project-wide across all users of a given Google Cloud project (e.g., `videos.list` = 1 unit, `playlists.list` = 1 unit, `playlistItems.list` = 1 unit, `playlistItems.insert` = 50 units; invalid requests still cost at least 1 unit; each paginated page incurs another call cost).
  - **`search.list`:** Heavily constrained (historically 100 units/call; split under Google's June 2026 quota model into a dedicated **100 calls/day** default bucket). A single shared unextended project quota is therefore insufficient for multi-user desktop distribution.
  - **Quota Extension:** Higher limits require submitting the **YouTube API Services Audit and Quota Extension Form** and completing a YouTube compliance audit.
- **Mandatory Client Safeguards (If API Access Is Approved):**
  - Handle HTTP `401`, `403` (`quotaExceeded` / `dailyLimitExceeded`), `429`, and `5xx` deterministically.
  - Honor `Retry-After` headers where present; apply bounded exponential backoff with jitter; never enter infinite retry loops.
  - Enforce strict connect/read timeouts and payload size limits; zero idle background polling.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache (`allows_audio_cache = false`):**
  - Strictly prohibited. Zero local audio file caching, zero offline downloads, and zero stream capture of YouTube content.
- **Metadata & Thumbnail Cache (30-Day Policy Rule — Section III.E.4):**
  - Non-Authorized API data and public statistics may be cached temporarily only as needed and for **no longer than 30 calendar days**, after which they must be deleted or refreshed.
  - Authorized API data must likewise be refreshed or deleted within **30 calendar days** (and immediately deleted upon token revocation or `Disconnect`).
  - Clients must display the most updated API data available and must not compute prohibited derived metrics or replace API statistics (e.g., like counts).
  - Any future metadata/thumbnail cache must reside in `(ProviderId::YouTubeMusic, AccountId)` partitioned tables in `nmp-storage`, enforce `TTL <= 30 days` and bounded byte/LRU limits (`CoverCachePolicy`), and be completely wiped on `Disconnect` via `purge_provider_account`.
- **DSP Pipeline (`allows_dsp_pipeline = false`):**
  - `MultiServicePolicy::can_apply_dsp` MUST return `false` for `ProviderId::YouTubeMusic`.
  - Routing YouTube audio through the native 10-band EQ, ReplayGain, crossfade, or audio analysis violates YouTube's prohibition on isolating or modifying audio components. Native DSP remains exclusively for approved local, self-hosted, and authorized radio sources.
- **Branding & Attribution (`requires_attribution = true`):**
  - Display required YouTube attribution and preserve original video/track titles, channel attribution, and thumbnails without alteration or obscuring overlays.
  - Do not use YouTube or YouTube Music trademarks/logos as ZeroLog Native Music Player app branding.
  - The `Discovery` layout is an independent original UI inspired by discovery workflows, never a pixel-accurate YouTube Music clone.

---

## 11. Multi-Service Product Admissibility

- **Policy Gate Configuration (Current Baseline):**

| Field | Value | Rationale |
| --- | --- | --- |
| `provider` | `ProviderId::YouTubeMusic` | Static workspace provider ID |
| `status` | `PolicyStatus::Blocked` | No public native audio streaming API; audio isolation and background playback prohibited |
| `allows_multi_service_search` | `false` | Strictly partitioned; no unapproved cross-service commingling |
| `allows_multi_service_queue` | `false` | Strictly partitioned; no mixed playback queue |
| `allows_audio_cache` | `false` | Offline downloads and audio caching prohibited by YouTube Developer Policies |
| `allows_dsp_pipeline` | `false` | Audio separation/modification prohibited by YouTube Developer Policies |
| `requires_attribution` | `true` | YouTube attribution and unmodified metadata/player branding mandatory |
| `requires_written_approval` | `true` | Client decision required for any reduced-scope adapter; YouTube audit required for shared quota extensions |
| `adr_ref` | `"ADR-002"` | Links UI and error states to this ADR |

- **Isolation Rules:**
  - `MultiServicePolicy::can_combine_queue` and `MultiServicePolicy::can_combine_search` strictly exclude `ProviderId::YouTubeMusic`.
  - Separate SQLite partition `(ProviderId::YouTubeMusic, AccountId)` and separate OS keyring namespace.
  - Exclusive `PlaybackLease` with `GenerationId` cancellation; zero silent fallback to or from another provider.

---

## 12. Implementation Boundary & Release Gate

### Current Implementation Boundary

- `crates/providers/youtube` registers `ProviderId::YouTubeMusic` with `PolicyStatus::Blocked` and `PlaybackBackend::Unavailable`.
- All live API methods (`search`, `library_tracks`, `playlists`, `resolve_playback`) return `ProviderError::Blocked { reason, adr_ref: "ADR-002" }` without issuing network requests.
- The UI lists YouTube Music transparently as `Blocked` / Roadmap referencing `ADR-002`, with no play button implying native full-track streaming.
- Local playback and all other approved providers operate completely independently of YouTube Music's blocked status.

### Required Client Decision (If Reduced-Scope Integration Is Desired)

Before implementing any live YouTube adapter, the client must explicitly select one of the following paths:

1. **Option A (Current Default — Keep Blocked):** Keep YouTube Music `BLOCKED` until Google publishes an official native third-party audio streaming API permitting desktop playback.
2. **Option B (Metadata + External Browser):** Authorize an official YouTube Data API v3 read-only metadata/playlist browser with `PlaybackBackend::ExternalLink` (opening `https://music.youtube.com/watch?v=...` in the system browser), using documented user-supplied OAuth credentials or an audited/verified OAuth client.
3. **Option C (Optional Isolated Visible Official Embed):** Authorize an opt-in, isolated WebView2 host rendering the official YouTube IFrame Player (`PlaybackBackend::OfficialSdk`, >= 200x200 px visible viewport, zero overlays, zero background playback, zero DSP, separate memory/CPU reporting), while keeping the main UI strictly Rust/`egui`/`wgpu`.

### Release Gate Conditions

1. **Honest Primary Goal Reporting:** Full native YouTube Music streaming MUST remain reported as **`BLOCKED`** (not achieved) in all release documentation, capability matrices, and UI unless an official native streaming API is published, contractually cleared, and verified live.
2. **Reduced-Scope Gate (Only If Option B or C Is Explicitly Approved):**
   - Supersede this ADR with the client's signed scope decision.
   - Complete Google OAuth verification and YouTube API compliance audit if distributing a shared OAuth client ID / quota extension.
   - Run live end-to-end verification in Switzerland (`CH`) with an expressly authorized test account (never production credentials in CI): PKCE login, token refresh, logout and full `Disconnect` data/credential purge, pagination, `401`/`403`/`429`/`5xx`, quota exhaustion, network drop/recovery, RMF visibility compliance (Option C), minimum 30 minutes continuous live playback (Option C), and 100 provider-switch stress tests with zero audio overlap, orphaned processes, or token leaks.
   - Maintain CI policy-gate regression tests confirming `allows_audio_cache == false`, `allows_dsp_pipeline == false`, `background_playback == false`, and `TTL <= 30 days`.

### Remediation Update (`2026-12-08`, `feat/compliance-security-v021`): Complete Stream-Extractor Purge

- **Zero Third-Party Stream Extractors:** All prior experimental/opt-in `BYO local yt-dlp` and `Piped` resolver paths, risk-opt-in widgets, and undocumented InnerTube (`WEB_REMIX`) runtime calls have been **permanently removed** from ZeroLog Music (desktop, Android 16, ADRs, and companion web UI).
- **Documented Official Surfaces Only:** Native YouTube Music audio streaming remains **`BLOCKED`**. Only documented official paths are permitted:
  1. **Official Handoff:** Direct validated `https://music.youtube.com/` and `https://www.youtube.com/watch?v=<id>` system-browser / official-app handoff.
  2. **Official Data API v3 + Visible Official IFrame Player (Verification/Quota-Gated):** Read-only Google OAuth 2.0 PKCE (`youtube.readonly`) in the system browser / Android Chrome Custom Tabs + visible official YouTube IFrame Player (`controls=1`, `>= 220x220 dp` mobile / `>= 480x320` desktop, pausing immediately on hide/background, ads & attribution unmodified).
- **Strict Non-Bypass Invariants:** `allows_dsp_pipeline = false`, `allows_audio_cache = false`, `background_playback = false`, `TTL <= 30 days`, and strict workspace isolation remain permanently enforced. Any future YouTube Music-specific API or native playback capability requires express written Google/YouTube partner authorization ([`docs/compliance/permissions.md`](../compliance/permissions.md), [`docs/partnership/PILOT_PROPOSAL.md`](../partnership/PILOT_PROPOSAL.md)).
