# ADR-009: Amazon Music Provider Feasibility and Integration Gate

## 1. Date & Gate Status

- **ADR ID:** `ADR-009`
- **Provider:** Amazon Music (`ProviderId::AmazonMusic`, module `crates/providers/amazon`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `BLOCKED`
- **Contract Mapping:**
  - `PolicyStatus`: `PolicyStatus::Blocked`
  - `PlaybackBackend`: `PlaybackBackend::Unavailable`
  - `AccountStatus`: `AccountStatus::Blocked { reason, adr_ref: "ADR-009" }`
  - `PlaybackSource`: `PlaybackSource::Blocked { reason, adr_ref: "ADR-009" }`

### Decision Summary

Amazon Music integration is **BLOCKED** for implementation and release. Official integration uses the Amazon Music Web API v2 with Login with Amazon (LWA) and an authorized playback integration, which requires explicit Amazon Music Business Development approval, contractual access grants, and verified compliance with Amazon device and subscription-tier limits.

No Business Development request, developer account registration, or application submission has been performed on behalf of the client, and none may be initiated without explicit client authorization. Zero fabricated approvals, unofficial APIs, credential scraping, or DRM/access bypasses are permitted.

---

## 2. Official Sources

- Amazon Music Web API v2 Overview (Spec Section 06):
  - https://developer.amazon.com/docs/music/API_web_overview_v2.html
- Amazon Music Web API — Login with Amazon (LWA) (Spec Section 06):
  - https://developer.amazon.com/docs/music/API_web_LWA.html
- Internal Architecture and Policy Contract:
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::AmazonMusic`, `PolicyGate`, `OAuthConfig`, `PlaybackBackend::Unavailable`)

---

## 3. Authentication (Auth)

- **Current Status:** `BLOCKED` pending Amazon Music Business Development approval and authorized LWA client registration.
- **Official Mechanism:** Login with Amazon (LWA) OAuth 2.0 flow as documented in the official Amazon Music Web API LWA guide.
- **Security & Architectural Requirements (Post-Approval Only):**
  - Execute LWA OAuth 2.0 in the user's default system browser with loopback redirect validation (`validate_loopback_redirect`), CSRF `state` verification (`verify_oauth_callback`), minimal requested scopes, and PKCE (`S256`) where supported by LWA for native desktop clients.
  - Never capture Amazon user passwords in-app and never extract browser cookies.
  - Never embed confidential LWA `client_secret` values or private partner signing keys inside the MIT-licensed desktop binary. If Amazon's approved LWA/API v2 desktop integration mandates a confidential client secret or backend token exchange, that conflict with the project's no-mandatory-cloud rule (Spec Section 04) must be escalated to the client for an explicit architectural decision before writing integration code.
  - Persist granted `OAuthTokenSet` credentials strictly in the OS keyring (`OsKeyringTokenStore`), isolated per `(ProviderId::AmazonMusic, AccountId)`, wrapped in `SecretString`, and never written to logs or UI state.
  - Support token refresh, expiry detection (`AccountStatus::NeedsRefresh`), and full token revocation/deletion on `Disconnect`.

---

## 4. Metadata

- **Current Status:** `BLOCKED`.
- **Planned Official Path (Post-Approval Only):**
  - Catalog search, track/album/artist metadata, user library, and playlist endpoints via the official Amazon Music Web API v2, restricted strictly to approved scopes and documented responses.
  - While `BLOCKED`, `search()`, `library_tracks()`, and `playlists()` MUST return `ProviderError::Blocked { reason, adr_ref: "ADR-009" }` with zero outbound network requests.
  - Post-approval implementation must use opaque provider IDs (`TrackRef { provider: ProviderId::AmazonMusic, account_scope, opaque_id }`), bounded pagination (`PageRequest` / `Page<T>`), strict TLS verification via `reqwest`/`rustls`, response and artwork size limits, and zero cross-provider track identity merging by title/artist.

---

## 5. Playback Backend

- **Current Status:** `PlaybackBackend::Unavailable` (`PlaybackSource::Blocked { reason, adr_ref: "ADR-009" }`).
- **Constraints:**
  - The Amazon Music Web API v2 documentation does not grant open, unrestricted raw audio stream URLs to unapproved third-party desktop applications.
  - Authorized playback requires explicit Business Development approval defining the exact permitted playback mechanism (authorized streaming endpoint, DRM/decryption constraints, or an official playback SDK / external device integration) for Windows 11 x64 and Linux.
  - If Amazon mandates an official web/browser-based or isolated SDK playback host, it may only be introduced as an optional, process-isolated adapter after explicit client approval and verified SDK compatibility; the main GUI remains Rust + egui/eframe + wgpu with no general WebView UI.
  - Native audio decoding (Symphonia + CPAL) must never be claimed for Amazon Music unless Amazon explicitly authorizes native audio stream playback in writing.
  - While `BLOCKED`, the UI displays Amazon Music strictly as a Blocked/Roadmap entry referencing `ADR-009` with no Play button implying available streaming.

---

## 6. Background Mode

- **Current Status:** Disabled (`capability.background_playback = false`) while `BLOCKED`.
- **Post-Approval Requirements:**
  - Background playback, OS media session controls (Windows SMTC, Linux MPRIS), minimize-to-tray (opt-in), and sleep/resume state reconciliation may be enabled only where explicitly permitted by the approved Amazon playback integration and device policy.
  - No background polling or hidden SDK processes may execute while disconnected, idle, or `BLOCKED`.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Regional Verification Requirements:**
  - Switzerland (`CH`) has distinct Amazon marketplace and regional licensing nuances (e.g., cross-border storefront mapping, catalog availability, and tier differences).
  - Business Development approval must explicitly confirm whether third-party Amazon Music API v2 access and playback are authorized for users in Switzerland (`CH`).
  - Territory eligibility, locale/marketplace parameters, and regional entitlement errors must be verified live with an authorized Swiss (`CH`) test account before unblocking.
  - Never circumvent regional or marketplace restrictions.

---

## 8. Subscription & Device Limits

- **Current Status:** Unconfirmed pending Business Development onboarding and technical terms.
- **Required Checks:**
  - **Subscription Tiers:** Amazon Music enforces strict differences across tiers (Free/ad-supported, Prime Music, Amazon Music Unlimited Individual/Family/Single-Device, HD/Ultra HD). Never assume Free or Prime accounts permit full on-demand playback, arbitrary seeking, or lossless quality.
  - **Device Limits:** Amazon enforces authorized device registration counts and concurrent streaming limits per account/tier. The adapter must verify how device registration, de-registration, and concurrent-stream rejection errors are surfaced and handled.
  - **UI Honesty:** Display required subscription status and device-limit errors transparently (`AccountStatus::Restricted` / `ProviderError::Forbidden`); never treat previews or shuffle-only restrictions as unrestricted full-track playback.

---

## 9. Quotas & Rate Limits

- **Current Status:** Partner-specific; assigned only upon Business Development approval.
- **Mandatory Client Safeguards (Upon Approval):**
  - Strictly enforce approved API rate limits, pagination limits, and concurrency bounds.
  - Implement deterministic HTTP `401`/`403`/`429`/`5xx` handling:
    - Honor `Retry-After` on HTTP `429`.
    - Use bounded exponential backoff with jitter; no infinite retry loops.
    - Transition to `AccountStatus::NeedsRefresh` on unrecoverable `401` and `AccountStatus::Restricted` on entitlement/device `403`.
  - Apply strict connection/read timeouts and avoid continuous background polling.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache (`allows_audio_cache = false`):**
  - Offline downloads and persistent caching of Amazon Music audio are prohibited unless explicitly authorized in writing by Amazon Music under audited DRM requirements.
- **Metadata & Cover Art Cache:**
  - Metadata and artwork caching post-approval must strictly adhere to Amazon Music API v2 caching TTL rules, live in `(ProviderId::AmazonMusic, AccountId)` partitioned SQLite tables (`nmp-storage`) with bounded byte/LRU limits, and be purged completely on `Disconnect` (`purge_provider_account`).
- **DSP Pipeline (`allows_dsp_pipeline = false`):**
  - `MultiServicePolicy::can_apply_dsp` MUST return `false` for Amazon Music. Never route Amazon Music audio (native or SDK) through `TenBandEq`, ReplayGain, crossfade, or audio analysis pipelines unless explicitly permitted in writing by Amazon.
- **Branding & Attribution (`requires_attribution = true`):**
  - Amazon Music marks, attribution text, album artwork display rules, and deep-link requirements must be reviewed against official Amazon brand guidelines prior to enablement.
  - Never use Amazon Music logos as application branding and never build a pixel-accurate Amazon Music UI clone; all three native layouts (`Library`, `Discovery`, `Classic`) remain independent original designs.

---

## 11. Multi-Service Admissibility

- **Policy Gate Configuration (Current):**

| Field | Value | Rationale |
| --- | --- | --- |
| `provider` | `ProviderId::AmazonMusic` | Static workspace provider ID |
| `status` | `PolicyStatus::Blocked` | Business Development approval required |
| `allows_multi_service_search` | `false` | Requires explicit written BD clearance |
| `allows_multi_service_queue` | `false` | Requires explicit written BD clearance |
| `allows_audio_cache` | `false` | No offline/persistent audio cache rights |
| `allows_dsp_pipeline` | `false` | DSP prohibited without written permission |
| `requires_attribution` | `true` | Amazon attribution and brand rules required |
| `requires_written_approval` | `true` | Amazon Business Development approval mandatory |
| `adr_ref` | `"ADR-009"` | Links UI and error states to this ADR |

- **Isolation Rules:**
  - `MultiServicePolicy::can_combine_queue` and `MultiServicePolicy::can_combine_search` strictly exclude Amazon Music.
  - Bundling Amazon Music alongside competing streaming providers in one multi-service desktop application requires explicit written Business Development authorization; compile-time feature flags do not substitute for contractual permission.
  - Partition all data and tokens strictly by `(ProviderId::AmazonMusic, AccountId)`; enforce a single active `PlaybackLease` with `GenerationId`; never switch providers silently or overlap audio.

---

## 12. Release Gate

Amazon Music remains **`BLOCKED`** and MUST NOT be advertised as integrated or playable in any release build until **all** of the following gate criteria are fulfilled and recorded in an updated ADR:

1. **Client Authorization:** Explicit client approval to engage Amazon Music Business Development.
2. **Written Business Development Approval:** Signed/written Amazon Music clearance covering:
   - Amazon Music Web API v2 + LWA production access for Windows 11 x64 and Linux desktop distribution.
   - Multi-service product admissibility (or an explicitly documented separate build profile).
   - Authorized playback backend, DRM, device limits, subscription-tier rules, caching TTLs, DSP restrictions, and branding guidelines.
3. **Auth & Secret Architecture Sign-Off:** Confirmed LWA authentication flow that does not embed confidential client secrets in the MIT-licensed desktop binary (or explicit client sign-off on any required exception).
4. **Live Verification in Switzerland (`CH`):** End-to-end tests with an explicitly authorized Swiss test account (never production credentials in CI) verifying:
   - LWA login, token refresh, logout, and complete `Disconnect` purge of tokens and cached data.
   - Search, pagination, library, and playlist retrieval.
   - Authorized playback (Play/Pause/Seek/Next as permitted), minimum 30 minutes live playback.
   - Device-limit and subscription-tier enforcement, regional (`CH`) behavior, `401`/`403`/`429`/`5xx`, network loss/recovery, SDK/host crash recovery (if applicable), and 100 provider switches without audio overlap or token leakage.
5. **CI Policy Regression:** Automated tests verifying `PolicyGate`, `MultiServicePolicy`, and DSP bypass constraints reflect the approved Amazon terms.
