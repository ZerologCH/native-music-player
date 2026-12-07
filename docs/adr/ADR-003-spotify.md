# ADR-003: Spotify Provider Feasibility and Integration Gate

## 1. Date & Gate Status

- **ADR ID:** `ADR-003`
- **Provider:** Spotify (`ProviderId::Spotify`, module `crates/providers/spotify`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `BLOCKED` (multi-service product integration, co-distribution, and live playback release pending written Spotify approval under Developer Policy **III.5**, **III.7**, and **III.11**)
- **Contract Mapping (Default Multi-Service Build):**
  - `PolicyStatus`: `PolicyStatus::Blocked`
  - `PlaybackBackend`: `PlaybackBackend::Unavailable`
  - `AccountStatus`: `AccountStatus::Blocked { reason, adr_ref: "ADR-003" }`
  - `PlaybackSource`: `PlaybackSource::Blocked { reason, adr_ref: "ADR-003" }`

### Decision Summary

Integrating Spotify into the multi-service ZeroLog Native Music Player binary is **`BLOCKED`** pending explicit prior written approval from Spotify. Spotify Developer Policy **Section III.5** prohibits creating any product or service integrated with streams or content from another service; **Section III.7** prohibits segueing, mixing, re-mixing, or overlapping Spotify content with any other audio content; and **Section III.11** prohibits mimicking, replicating, or attempting to replace a core user experience of Spotify without prior written permission (requiring independent added value).

In addition, Spotify does not provide a native third-party audio streaming API for Rust desktop applications. Official playback paths are limited to **Spotify Connect remote device control** (Web API) and the browser/EME-dependent **Spotify Web Playback SDK** (requiring Premium and a supported DRM browser context). Unofficial reverse-engineered clients such as `librespot` violate Spotify Developer Terms Section IV and are prohibited.

Until written Spotify approval is obtained, the default multi-service distribution excludes live Spotify integration at build/compile time (feature flags alone are not a legal clearance), generic layouts (`Library`, `Discovery`, `Classic`) are developed solely with local and mock data, and any standalone Spotify candidate profile (`spotify-standalone`) remains isolated and unreleased pending documented policy review.

---

## 2. Official Sources

- **Spotify Developer Policy (Effective May 15, 2025):**
  - https://developer.spotify.com/policy
- **Spotify Developer Terms:**
  - https://developer.spotify.com/terms
- **Spotify Compliance Tips:**
  - https://developer.spotify.com/compliance-tips
- **Spotify Design & Branding Guidelines:**
  - https://developer.spotify.com/documentation/design
- **Spotify Web API Documentation & Playback Reference:**
  - https://developer.spotify.com/documentation/web-api
  - https://developer.spotify.com/documentation/web-api/reference/start-a-users-playback
- **Spotify Web API Authorization Code with PKCE Tutorial:**
  - https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow
- **Spotify Web API Redirect URI Requirements:**
  - https://developer.spotify.com/documentation/web-api/concepts/redirect_uri
- **Spotify Web Playback SDK Documentation:**
  - https://developer.spotify.com/documentation/web-playback-sdk
- **Spotify Quota Modes & Development Mode Policy:**
  - https://developer.spotify.com/documentation/web-api/concepts/quota-modes
- **Internal Architecture and Policy Contract:**
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::Spotify`, `PolicyGate`, `MultiServicePolicy`, `PlaybackBackend`, `ProviderRegistry`)
  - `docs/adr/ADR-001-architecture-and-policy-gate.md`

---

## 3. Authentication (Auth)

- **Current Status:** `BLOCKED` for multi-service live integration pending written Spotify approval and client authorization to register an application.
- **Official Authentication Architecture (Post-Approval Only):**
  - **OAuth 2.0 Authorization Code Flow with PKCE (`S256`)** via the system browser (`nmp-auth::PkceChallenge`). Implicit Grant (`response_type=token`) was retired by Spotify on November 27, 2025 and MUST NOT be used.
  - **Mandatory Loopback Redirect URI Rules (Enforced Since November 27, 2025):**
    - The hostname `localhost` is **rejected** by Spotify.
    - Unencrypted `http://` is permitted ONLY for explicit IPv4 or IPv6 loopback literals: `http://127.0.0.1:<port>/callback` or `http://[::1]:<port>/callback` (dynamic ports are supported when registered without a port, e.g., `http://127.0.0.1/callback`, enforced by `nmp-auth::validate_loopback_redirect`).
    - CSRF `state` verification is mandatory (`verify_oauth_callback`).
  - **Zero Embedded Client Secrets:** Public desktop binaries MUST NEVER contain a Spotify `client_secret`; PKCE authenticates with `client_id` and per-session `code_verifier`/`code_challenge`.
  - **Minimal Scopes:** Request strictly the minimum scopes required for verified, permitted features (e.g., `user-read-playback-state`, `user-modify-playback-state`, `user-read-currently-playing`, `user-library-read`, `playlist-read-private`; `streaming` only if an approved SDK host is explicitly enabled).
  - **Security Code Isolation (Policy VII):** Each Spotify Developer Application (SDA) must use its own dedicated Client ID ("Security Code"); never reuse another project's Client ID. No Spotify developer app may be created on behalf of the client without explicit authorization.
- **Strict Prohibitions:**
  - NEVER prompt for or store Spotify user passwords.
  - NEVER scrape browser cookies (`sp_dc`) or official Spotify client session files.
- **Token Storage & Lifecycle:**
  - Store access and refresh tokens exclusively in the OS credential store (`OsKeyringTokenStore`), wrapped in `SecretString`, partitioned strictly under `(ProviderId::Spotify, AccountId)`.
  - Refresh tokens before the 60-minute access token expiry; transition cleanly to `AccountStatus::NeedsRefresh` on revocation/expiry; redact all tokens and `Authorization` headers from logs and UI state; completely delete all tokens on `Disconnect`.

---

## 4. Metadata & Library

- **Official Capabilities (Spotify Web API, Subject to Quota Mode & Approval):**
  - Search, user playlists, saved tracks and albums, paginated library browsing (`PageRequest` / `Page<T>`), and user-initiated likes/playlist edits strictly where scopes and live endpoints are verified.
- **2026 Development Mode Endpoint Changes:**
  - Starting February/March 2026, Spotify tightened Development Mode endpoint availability: entity-specific library mutation endpoints (`PUT/DELETE /me/tracks`, `/me/albums`, etc.) were replaced by unified `/me/library` URI endpoints, search limits were tightened (capped at 10 in new Development Mode apps), and several bulk/browse endpoints were restricted or removed for new Development Mode apps.
  - Every endpoint MUST be verified live against the granted quota mode prior to exposing the corresponding `CapabilitySet` flag — never assume deprecated or restricted endpoints remain available.
- **Display and Backlink Requirements (Policy II.4 & II.8):**
  - Metadata and cover art MUST remain visible whenever Spotify content is displayed or played.
  - Metadata, cover art, and any preview clips MUST include a direct link back to the applicable track, album, or playlist on Spotify (`Track.external_url`).
  - Spotify metadata, cover art, and previews MUST NOT be offered as a standalone metadata/catalog service.
- **Current Adapter Behavior & Identity Isolation:**
  - In the default multi-service build (`BLOCKED`), `search()`, `library_tracks()`, and `playlists()` return `ProviderError::Blocked { reason, adr_ref: "ADR-003" }` with zero network requests.
  - Never merge Spotify tracks with tracks from any other provider; always scope with `TrackRef { provider: ProviderId::Spotify, account_scope, opaque_id }`.
  - Zero automatic synchronization or mutation without explicit user action.

---

## 5. Playback Backend

- **Direct Native Spotify Audio Streaming: NOT AVAILABLE / PROHIBITED.**
  - Spotify Web API is a control and metadata API; it does NOT supply raw audio streams.
  - Unofficial reverse-engineered Rust libraries (e.g., `librespot`) violate Spotify Developer Terms Section IV (prohibiting reverse-engineering, unauthorized service access, and DRM circumvention), are blocked by newer Spotify DRM/key-delivery enforcement (PlayPlay / Widevine on newer accounts and lossless streams), and are **strictly prohibited** in ZeroLog Native Music Player.
- **Official Playback Paths (Only After Written Spotify Approval & Gate Verification):**
  1. **Spotify Connect Remote Control (`PlaybackBackend::RemoteControl` / `PlaybackSource::RemoteDevice`):**
     - Enumerates available Spotify Connect devices and controls playback (device transfer, Play/Pause, Next/Previous, Seek, Shuffle/Repeat, Volume where supported by the target device) via the official Web API (`GET /v1/me/player/devices`, `PUT /v1/me/player/play`, etc.).
     - **Authoritative Device State:** Actual playback occurs on the external Spotify Connect device. `PlayerActor` must reconcile state and position from confirmed device responses (`ReconcileRemoteState`) with timeouts — never declare optimistic playback as confirmed success, and **never represent Connect remote control as native playback**.
     - **Missing Device UX:** When no active Connect device is available, display an unambiguous prompt instructing the user to open an official Spotify client.
  2. **Spotify Web Playback SDK (`PlaybackBackend::OfficialSdk` — Optional Separate Adapter, Post-Approval Only):**
     - Browser-based JavaScript SDK that registers a browser context as a local Spotify Connect device using Encrypted Media Extensions (EME) and proprietary DRM (e.g., Widevine in Chrome/Edge/Firefox).
     - Requires an active Spotify Premium subscription (mobile-only Premium tiers excluded), a secure context (`HTTPS` or loopback), supported EME/DRM, and explicit user gesture activation (`player.activateElement()`). Barebones Chromium wrappers lacking Widevine fail with `EMEError` / `initialization_error`.
     - Non-commercial use only without written Spotify authorization.
     - Main GUI MUST remain native Rust/`egui`/`wgpu` (no WebView main UI). An isolated SDK host (e.g., WebView2) is strictly optional, requires written Spotify approval, explicit client sign-off, live Windows 11 EME compatibility testing, and separate RAM/CPU telemetry.
  3. **Audio Preview Clips (`PlaybackBackend::Preview` — Promotional Only):**
     - Where `preview_url` is returned (not guaranteed across the catalog), clips are 30-second promotional previews subject to Policy V.2 (available only in territories where the full track is available, accompanied by a Spotify backlink, never offered standalone, and never misrepresented as full-track playback).

---

## 6. Background Mode & Media Keys

- **Current Status:** Disabled (`capability.background_playback = false`) while `BLOCKED`.
- **Post-Approval Constraints:**
  - Under `PlaybackBackend::RemoteControl`, audio runs inside the user's external official Spotify Connect device, which independently owns background audio lifecycle and OS media sessions. ZeroLog Native Music Player MUST NOT conflict with the official Spotify desktop client over Windows SMTC or Linux MPRIS hooks while acting purely as a remote controller, and MUST stop status polling when idle or minimized.
  - Under any optional future approved `OfficialSdk` host, background lifecycle, sleep/resume recovery, and OS media key behavior must be explicitly tested and compliant with Spotify terms.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Assessment:**
  - Spotify Free and Spotify Premium are commercially available in Switzerland (`CH`).
  - Market availability (`CH` / authenticated user market) controls track playability and Audio Preview Clip eligibility (Policy V.2).
  - Circumventing territory, market, or IP restrictions is strictly prohibited (Spotify Developer Terms Section IV).
  - Consumer availability in `CH` does not exempt the project from Spotify Developer Policy III.5, III.7, or III.11.

---

## 8. Subscription

- **End-User Subscription Requirement (Policy IV.1):**
  - Full-track music streaming and playback control through the Spotify Platform (Web API playback endpoints and Web Playback SDK) are restricted exclusively to **Spotify Premium** subscribers (mobile-only Premium tiers excluded).
  - Free-tier users receive `403 FORBIDDEN` / Premium-required errors on playback endpoints; the adapter MUST surface a clear `AccountStatus::Restricted` state and never fabricate playback.
- **Developer Account Premium Requirement (2026 Policy):**
  - Effective February/March 2026, the Spotify developer account owning a Development Mode application must maintain an active Spotify Premium subscription (Individual, Duo, or Family); if the subscription lapses, the app ceases functioning until resubscribed.
- **Commercial Use Prohibition for Streaming SDAs (Policy IV.2):**
  - Streaming SDAs may NOT be used commercially (no sale of the app or access to it, no in-app e-commerce/monetization, no ads/sponsorships). While ZeroLog Native Music Player is free and MIT-licensed, any downstream commercial redistribution of a Spotify-enabled streaming build would violate Spotify policy and must be documented explicitly.

---

## 9. Quotas & Rate Limits

- **Development Mode Constraints (2026 Policy):**
  - Strictly capped at **5 authorized users** per Client ID (configured manually in the Spotify Developer Dashboard), making Development Mode unusable for public desktop distribution.
  - Up to 25 Client IDs per developer account (updated July 2026).
  - Reduced endpoint surface and stricter request quotas compared to Extended Quota Mode.
- **Extended Quota Mode Eligibility (Policy VII):**
  - Public multi-user access requires formal Spotify Extended Quota Mode review and approval. Current Spotify eligibility requirements target established commercial/organizational services (including organizational email and substantial active user thresholds, reported at 250,000 MAU) and strict use-case review. Approval is neither automatic nor guaranteed.
  - Granted quotas are bound to the reviewed use case and approved scopes; scope or product changes require prior notification/re-review.
- **API Rate Limits & Client Safeguards:**
  - Spotify enforces rolling-window rate limits returning HTTP `429 Too Many Requests` with a `Retry-After` header.
  - Mandatory safeguards: strictly honor `Retry-After`, respect `Cache-Control` and `ETag`/`If-None-Match` (`304 Not Modified`), apply bounded exponential backoff with jitter (zero unbounded retry loops), enforce request timeouts, fail fast on `401`/`403`, and perform zero background polling when idle.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache (`allows_audio_cache = false`):**
  - Strictly prohibited. No local audio caching, recording, downloading, or stream-ripping of Spotify audio (Spotify Developer Terms Section IV).
- **Metadata & Cover Art Cache (Data Freshness & Deletion):**
  - Spotify Developer Terms Section IV prohibits storing, aggregating, or building indefinite databases of Spotify content. Temporary caching of metadata and cover art is allowed strictly as necessary for SDA performance, using `Cache-Control` / `ETag` to keep displayed data current and deleting stale entries.
  - All cached metadata and cover art must reside in `(ProviderId::Spotify, AccountId)` partitioned tables (`nmp-storage`) under bounded LRU/TTL (`CoverCachePolicy`).
  - **Mandatory Disconnect Purge (Policy I & Terms Section V):** Disconnecting a Spotify account MUST immediately delete all stored Spotify personal data, tokens, metadata caches, and artwork caches via `Storage::purge_provider_account` and `TokenStore::clear_provider`.
- **DSP Pipeline, Mixing, Analysis & AI Prohibitions (`allows_dsp_pipeline = false`):**
  - `MultiServicePolicy::can_apply_dsp` MUST return `false` for `ProviderId::Spotify`.
  - **Policy III.7:** Prohibits segueing, mixing, re-mixing, or overlapping Spotify content with any other audio content (including other Spotify tracks — prohibiting crossfade and mixed playback).
  - **Policy III.13:** Prohibits analyzing Spotify content or the Spotify service (no audio analysis, benchmarking, derived listenership metrics, or user profiling).
  - **Policy III.14:** Prohibits ingesting Spotify content into machine learning or AI models.
  - Zero EQ, zero crossfade, zero ReplayGain processing, and zero audio analysis may be applied to Spotify content; native DSP applies exclusively to approved local, self-hosted, and authorized radio sources.
- **Branding & Attribution (`requires_attribution = true`):**
  - Comply strictly with Spotify Design & Branding Guidelines (`Policy II.4`, `II.8`, `VI`): attribute Spotify content with required Spotify Marks, keep cover art and metadata visible and unaltered during playback, and link back to Spotify.
  - Application name must never start with "Spot" or imply Spotify endorsement or co-branding.
  - The `Library` layout is an independent original UI design — not a pixel-exact clone of Spotify; "Spotify Style" is strictly an internal reference.

---

## 11. Multi-Service Product Admissibility

- **Blocking Clauses (Spotify Developer Policy Section III):**
  - **III.5 (No Multi-Service Integration):** *"Do not create any product or service which is integrated with streams or content from another service."*
  - **III.7 (No Audio Mixing or Overlap):** *"Do not permit any device or system to segue, mix, re-mix, or overlap any Spotify Content with any other audio content (including other Spotify Content)."*
  - **III.9 (No Data Transfer to Other Services):** Prohibits building an SDA that transfers data to another service, except user-initiated transfer of their own personal data or playlist metadata.
  - **III.11 (No Replicating Core Spotify Experiences):** *"Do not build products or services that mimic, or replicate or attempt to replace a core user experience of Spotify or its group companies without our prior written permission. Your product or service must add independent value or functionality that improves users' interactions with Spotify."*
  - **No Blanket Private-Use Exemption:** Private, personal, or MIT open-source distribution does NOT override Policy III.5, III.7, or III.11.

- **Policy Gate Configuration (Default Multi-Service Build):**

| Field | Value | Rationale |
| --- | --- | --- |
| `provider` | `ProviderId::Spotify` | Static workspace provider ID |
| `status` | `PolicyStatus::Blocked` | Blocked pending written Spotify approval (III.5, III.7, III.11) |
| `allows_multi_service_search` | `false` | Prohibited by Policy III.5 without written approval |
| `allows_multi_service_queue` | `false` | Prohibited by Policy III.5 & III.7 without written approval |
| `allows_audio_cache` | `false` | Prohibited by Spotify Developer Terms Section IV |
| `allows_dsp_pipeline` | `false` | Prohibited by Policy III.7 & III.13 |
| `requires_attribution` | `true` | Mandatory Spotify Marks, visible cover/metadata, and backlinks |
| `requires_written_approval` | `true` | Written Spotify approval required for multi-service & core-UX integration |
| `adr_ref` | `"ADR-003"` | Links UI and error states to this ADR |

- **Compile-Time Profile Separation:**
  - Feature flags alone do NOT constitute legal approval. Unapproved multi-service bundling with Spotify MUST be prevented at compile/distribution time via `ProviderRegistry` Cargo profiles:
    - **Default `multi-service` profile:** Registers `ProviderId::Spotify` strictly as `PolicyStatus::Blocked` / `PlaybackBackend::Unavailable` with zero live Spotify network calls or co-mingled content.
    - **Isolated `spotify-standalone` profile:** Separate build profile excluding other music streaming services, usable ONLY after documented Policy III.11 independent-value review and compliance verification.
  - Even if Spotify later grants written multi-service approval, Spotify data, tokens, search, and queues remain strictly partitioned (`MultiServicePolicy::can_combine_queue == false`, `can_combine_search == false`) unless cross-service combination is expressly approved in writing, and only a single active `PlaybackLease` may run at any time with zero audio overlap.

---

## 12. Implementation Boundary & Release Gate

### Current Implementation Boundary

- In the default multi-service workspace build, `crates/providers/spotify` registers `ProviderId::Spotify` as `PolicyStatus::Blocked` and `PlaybackBackend::Unavailable`.
- All live operations (`search`, `library_tracks`, `playlists`, `resolve_playback`) return `ProviderError::Blocked { reason, adr_ref: "ADR-003" }` with zero network requests.
- The UI displays Spotify honestly as `Blocked` / Roadmap referencing `ADR-003` (Policy III.5, III.7, III.11), with no controls suggesting active Spotify playback.
- All three layouts (`Library`, `Discovery`, `Classic`) are developed, tested, and benchmarked exclusively with local and mock data until approval is granted.

### Release Gate Conditions (All Mandatory Before Unblocking)

1. **Client Authorization:** Explicit client approval before registering any Spotify Developer App or contacting Spotify for review.
2. **Written Spotify Approval:** Prior written authorization from Spotify explicitly covering:
   - Multi-service integration alongside other music providers (Policy **III.5**);
   - Planned desktop layouts and independent added value (Policy **III.11**);
   - Playback architecture (Spotify Connect Remote Control and, if proposed, isolated Web Playback SDK host) confirming zero audio mixing/overlap (Policy **III.7**);
   - Distribution and quota clearance (Extended Quota Mode or written equivalent overcoming the 5-user Development Mode cap) compatible with MIT open-source distribution.
3. **Live Verification in Switzerland (`CH`):** End-to-end tests using an expressly authorized Swiss Spotify Premium test account (never production credentials in CI) covering:
   - OAuth Authorization Code with PKCE over `http://127.0.0.1:<port>/callback`, OAuth cancellation, token refresh, and full `Disconnect` purge of tokens and cached data;
   - Search, library, and playlist pagination against live permitted endpoints;
   - Spotify Connect device discovery, missing-device guidance, external device switching, remote state reconciliation (`ReconcileRemoteState`), and minimum 30 minutes verified playback (8 h soak if promoted to primary provider);
   - Free-tier account restriction (`403`), token expiry (`401`), rate limiting (`429` + `Retry-After`), `5xx`, network drop/recovery, and 100 provider-switch stress tests verifying zero audio overlap or token leakage.
4. **CI Policy Regression:** Automated tests verifying compile-time profile separation (`multi-service` vs. `spotify-standalone`), `PolicyGate` flags, `MultiServicePolicy` exclusions, DSP bypass, attribution metadata, and `Disconnect` purge.
