# ADR-008: Qobuz Provider Feasibility and Integration Gate

## 1. Date & Gate Status

- **ADR ID:** `ADR-008`
- **Provider:** Qobuz (`ProviderId::Qobuz`, module `crates/providers/qobuz`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `BLOCKED`
- **Contract Mapping:**
  - `PolicyStatus`: `PolicyStatus::Blocked`
  - `PlaybackBackend`: `PlaybackBackend::Unavailable`
  - `AccountStatus`: `AccountStatus::Blocked { reason, adr_ref: "ADR-008" }`
  - `PlaybackSource`: `PlaybackSource::Blocked { reason, adr_ref: "ADR-008" }`

### Decision Summary

Qobuz integration is **BLOCKED** for implementation and release. Qobuz does not provide an open public third-party streaming API or self-service developer app registration for desktop players. Official partner access must be requested and approved directly by Qobuz before any API authentication, metadata retrieval, playback integration, Hi-Res audio quality claim, or usage right may be confirmed.

No partner application or account registration has been submitted on behalf of the client, and none may be submitted without explicit client authorization. Zero unofficial endpoints, reverse-engineered client secrets, or DRM/access bypasses are permitted.

---

## 2. Official Sources

- Qobuz Partnerships / Official Partner Access Portal (Spec Section 06):
  - https://www.qobuz.com/us-en/page/annonceurs-partenariats
- Internal Architecture and Policy Contract:
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::Qobuz`, `PolicyGate`, `MultiServicePolicy`, `PlaybackBackend::Unavailable`)

No public Qobuz streaming API reference URL exists in Spec Section 06. Any third-party reverse-engineered documentation or unofficial client libraries are explicitly excluded as non-authoritative and non-compliant.

---

## 3. Authentication (Auth)

- **Current Status:** `BLOCKED` (no approved partner credentials or documented public OAuth specification).
- **Target Requirements (Post-Approval Only):**
  - Use only the official authentication architecture specified in signed Qobuz partner documentation (preferring OAuth 2.0 Authorization Code flow with PKCE via the system browser if provided by Qobuz).
  - Never capture or store raw Qobuz user passwords unless explicitly mandated and permitted by an audited partner protocol; never scrape browser cookies.
  - Never embed confidential partner app secrets or signing keys in the MIT-licensed desktop binary. If Qobuz partner authentication mandates a confidential server-side app secret or request-signing key, that requirement creates a direct architectural conflict with the project's no-mandatory-cloud and open-source binary constraints and must be escalated to the client prior to implementation.
  - Store all granted tokens exclusively in the OS credential store (`OsKeyringTokenStore` in `nmp-auth`), wrapped in `SecretString`, partitioned strictly under `(ProviderId::Qobuz, AccountId)`.
  - Redact all tokens, signatures, and authorization headers from logs, crash dumps, and UI state.
  - Enforce clean token refresh, expiry handling (`AccountStatus::NeedsRefresh`), and full credential deletion on `Disconnect`.

---

## 4. Metadata

- **Current Status:** `BLOCKED`.
- **Constraints:**
  - Do not assume catalog search, artist/album/track metadata, editorial content (e.g., booklets/reviews), user library, favorites, or playlist read/write endpoints exist for third-party desktop clients prior to receiving official Qobuz partner API specifications.
  - While `BLOCKED`, `search()`, `library_tracks()`, and `playlists()` on the Qobuz adapter MUST return `ProviderError::Blocked { reason, adr_ref: "ADR-008" }` without making network requests.
  - Post-approval metadata ingestion must use opaque provider IDs (`TrackRef { provider: ProviderId::Qobuz, account_scope, opaque_id }`), support cursor/offset pagination (`PageRequest` / `Page<T>`), validate JSON schemas and image payload limits, and enforce TLS certificate verification via `reqwest`/`rustls`.
  - Never merge Qobuz metadata identities with tracks from other providers based on song title or artist name heuristics.

---

## 5. Playback Backend

- **Current Status:** `PlaybackBackend::Unavailable` (`PlaybackSource::Blocked { reason, adr_ref: "ADR-008" }`).
- **Audio Quality & Hi-Res Policy:**
  - **Do NOT confirm or promise Hi-Res (e.g., 24-bit/96 kHz, 24-bit/192 kHz), CD-quality FLAC, or lossless playback rights prior to signed partner access and verified technical documentation.**
  - Actual permitted formats, bit depths, sample rates, stream signing mechanisms, DRM requirements, and whether native CPU decoding (Symphonia + CPAL) or an official partner SDK is required can only be established after partner onboarding.
- **UI Presentation While Blocked:**
  - Qobuz appears only as a clearly marked `Blocked` / Roadmap entry in the Accounts and Provider views, referencing `ADR-008`.
  - No playback controls, Play buttons, or Hi-Res badges may suggest functional Qobuz streaming while `BLOCKED`.
  - Switching to Qobuz in the UI must never initiate unexpected playback or interrupt an active `PlaybackLease` without explicit user action.

---

## 6. Background Mode

- **Current Status:** Disabled (`capability.background_playback = false`) while `BLOCKED`.
- **Post-Approval Requirements:**
  - Background playback, OS media key integration (Windows SMTC, Linux MPRIS), minimize-to-tray (opt-in), and sleep/resume recovery may be enabled only to the extent permitted by the signed Qobuz partner agreement.
  - No background polling or persistent network tasks may run for a blocked or disconnected Qobuz provider.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Assessment:**
  - Commercial availability of Qobuz consumer subscriptions in Switzerland does not grant third-party API distribution or streaming rights in `CH`.
  - Territory coverage (including `CH`), regional catalog restrictions, store-front/locale headers, and geo-entitlement error responses must be verified explicitly in the partner contract and tested live with an authorized Swiss (`CH`) test account before unblocking.
  - Never bypass regional or catalog restrictions.

---

## 8. Subscription

- **Current Status:** Unconfirmed pending official partner documentation.
- **Constraints:**
  - Paid Qobuz subscription requirements (e.g., Studio/Sublime tiers vs. free/trial accounts), entitlement verification behavior, and preview-vs-full-track boundaries must be confirmed in writing by Qobuz before implementation.
  - Preview streams, if ever provided under partner terms, must be modeled strictly as `PlaybackBackend::Preview` (`PlaybackSource::PreviewStream { url, max_duration_ms }`) and never represented as full-track playback.
  - Expired or downgraded subscriptions must surface clear `AccountStatus::Restricted` / `ProviderError::Forbidden` states without fabricating playback.

---

## 9. Quotas & Rate Limits

- **Current Status:** Unknown / not publicly published.
- **Mandatory Client Safeguards (Upon Approval):**
  - Respect all partner-assigned QPS, concurrency, and daily request quotas.
  - Handle HTTP `401`, `403`, `429`, and `5xx` deterministically:
    - Honor `Retry-After` headers on `429`.
    - Apply bounded exponential backoff with jitter; never enter unbounded retry loops.
    - Fail fast on `401`/`403` and transition account state appropriately.
  - Enforce strict connection/read timeouts and response size caps; zero background polling when idle.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache (`allows_audio_cache = false`):**
  - Persistent local caching or offline storage of Qobuz audio streams is prohibited unless explicitly granted in a signed Qobuz partner agreement with audited DRM/encryption rules.
  - Only transient in-memory playback buffering is contemplated post-approval, and only if permitted by the approved playback backend.
- **Metadata & Cover Art Cache:**
  - Any future metadata or artwork cache must obey partner-specified TTLs, reside in `(ProviderId::Qobuz, AccountId)` partitioned tables in `nmp-storage`, respect bounded byte/LRU limits (`CoverCachePolicy`), and be completely erased on `Disconnect` via `purge_provider_account`.
- **DSP Pipeline (`allows_dsp_pipeline = false`):**
  - `MultiServicePolicy::can_apply_dsp` MUST return `false` for Qobuz while `BLOCKED` and by default unless signed partner terms explicitly allow local DSP processing (10-band EQ, ReplayGain, crossfade) on an authorized native stream.
  - If an official SDK playback backend is mandated post-approval, SDK audio must never be routed through the app's custom DSP pipeline unless explicitly permitted.
- **Branding & Attribution (`requires_attribution = true`):**
  - Do not use Qobuz trademarks, logos, or Hi-Res badges as application branding or prior to written brand-guideline review.
  - Preserve required attribution, editorial credits, and backlinks once approved.
  - All three native layouts (`Library`, `Discovery`, `Classic`) remain independent original designs, never pixel-accurate brand clones.

---

## 11. Multi-Service Admissibility

- **Policy Gate Configuration (Current):**

| Field | Value | Rationale |
| --- | --- | --- |
| `provider` | `ProviderId::Qobuz` | Static workspace provider ID |
| `status` | `PolicyStatus::Blocked` | No signed Qobuz partner access |
| `allows_multi_service_search` | `false` | Requires explicit written partner permission |
| `allows_multi_service_queue` | `false` | Requires explicit written partner permission |
| `allows_audio_cache` | `false` | No offline/persistent audio cache rights |
| `allows_dsp_pipeline` | `false` | DSP prohibited without explicit partner rights |
| `requires_attribution` | `true` | Partner attribution and brand rules required |
| `requires_written_approval` | `true` | Signed Qobuz partner agreement mandatory |
| `adr_ref` | `"ADR-008"` | Links UI and error states to this ADR |

- **Isolation Rules:**
  - `MultiServicePolicy::can_combine_queue` and `MultiServicePolicy::can_combine_search` strictly exclude Qobuz.
  - Even after potential future partner approval, co-shipping Qobuz alongside competing commercial music services in a single multi-service binary requires explicit written permission in the Qobuz partner contract; feature flags do not substitute for contractual clearance.
  - Separate database partition `(ProviderId::Qobuz, AccountId)`, separate keyring namespace, single active `PlaybackLease` with `GenerationId`, and explicit user-triggered provider switching with cancellation and zero audio overlap.

---

## 12. Release Gate

Qobuz remains **`BLOCKED`** and MUST NOT be reported as an integrated or playable provider in any release artifact, capability matrix, or user documentation until **all** of the following gate conditions are satisfied and documented in a superseding ADR revision:

1. **Client Authorization:** Explicit client sign-off to initiate a partner inquiry via https://www.qobuz.com/us-en/page/annonceurs-partenariats.
2. **Signed Partner Agreement:** Written Qobuz partner approval covering:
   - Desktop distribution (Windows 11 x64 first, Linux second) under the project's licensing/distribution model.
   - Multi-service coexistence (or a documented separate build profile if multi-service bundling is disallowed).
   - Permitted audio quality tiers (including whether Hi-Res/FLAC is granted), playback backend, caching, DSP, and branding rules.
3. **Architecture Compliance:** Verified auth and secret-handling design compatible with zero embedded confidential secrets in the open-source binary (or an explicitly client-approved architectural exception).
4. **Live Verification in Switzerland (`CH`):** End-to-end tests using an expressly authorized Swiss test account (never production credentials in CI) covering:
   - Login, token refresh, logout, and complete `Disconnect` data/credential purge.
   - Search, pagination, library, playlists, and allowed mutations.
   - Verified authorized playback (Play/Pause/Seek/Next as permitted), minimum 30 minutes continuous live playback.
   - Token expiry, subscription-tier restrictions, regional (`CH`) entitlement checks, `401`/`403`/`429`/`5xx`, network drop/recovery, and 100 provider-switch stress tests with zero audio overlap or token leaks.
5. **CI Policy Regression:** Automated policy-gate tests confirming `PolicyGate`, `MultiServicePolicy`, and DSP bypass constraints match the signed partner terms.
