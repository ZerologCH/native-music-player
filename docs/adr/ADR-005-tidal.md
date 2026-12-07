# ADR-005: TIDAL Provider Feasibility and Architecture Gate

## 1. Date and Gate Status

| Field | Value |
| --- | --- |
| **ADR ID** | `ADR-005` |
| **Provider** | TIDAL (`ProviderId::Tidal`, module `crates/providers/src/tidal`) |
| **Date** | `2026-12-07` |
| **Test Region** | Switzerland (`CH`, ISO 3166 alpha-2 country code `CH`) |
| **Target Platforms** | Windows 11 x64 (primary), Linux (secondary) |
| **Project License** | MIT (`ZeroLog Native Music Player`) |
| **Gate Status** | **BLOCKED** |
| **Current `PolicyStatus`** | `PolicyStatus::Blocked` |
| **Current `PlaybackBackend`** | `PlaybackBackend::Unavailable` |
| **Blocking Reasons** | 1. No registered TIDAL developer application or written partner/use-case approval authorized by the client. 2. Official TIDAL SDK Player is the ONLY permitted third-party playback path, with no native Rust/Win32 desktop SDK (requires explicit approval and compatibility testing of an isolated Windows SDK host). 3. Public SDK Player full-playback vs. 30-second preview restrictions and non-commercial / multi-service Developer Terms require explicit partner approval for a distributed MIT multi-service desktop player. |

### Decision Summary

TIDAL integration is formally marked **BLOCKED**. TIDAL strictly mandates that third-party playback use only an official, unmodified TIDAL SDK Player (or approved TIDAL Embed path); direct audio stream extraction, custom decryption, or unofficial clients are prohibited. Because ZeroLog Native Music Player is a Windows-first Rust/egui/wgpu desktop application distributed under the MIT license as a multi-service player, TIDAL cannot be enabled without explicit client authorization to register an app, written TIDAL partner/use-case approval, and an explicit decision on an optional isolated Windows SDK host.

In the current build, `ProviderId::Tidal` MUST remain `PolicyStatus::Blocked`, `AccountStatus::Blocked`, and `PlaybackBackend::Unavailable` (`PlaybackSource::Blocked { reason, adr_ref: "docs/adr/ADR-005-tidal.md" }`).

---

## 2. Official Sources

All requirements and architectural constraints in this ADR are grounded in the official TIDAL source defined in Specification Section 06:

- TIDAL API and SDK Overview: <https://developer.tidal.com/documentation/api-sdk/api-sdk-overview>

---

## 3. Auth

### 3.1 OAuth 2.1 with Mandatory PKCE

- **Protocol:** TIDAL Developer Platform implements **OAuth 2.1** with mandatory **PKCE (`S256`)** for user authorization (`Authorization Code + PKCE`).
- **Official Auth Endpoints (Verify Against Active Dashboard Docs Before Use):**
  - Authorization endpoint: `https://login.tidal.com/authorize`
  - Token endpoint: `https://auth.tidal.com/v1/oauth2/token`
- **System Browser Flow:** Launch the user's system browser with `code_challenge` (`S256`), CSRF `state`, minimal requested scopes, and a validated loopback redirect URI (`nmp-auth::validate_loopback_redirect`, `verify_oauth_callback`). Never collect TIDAL credentials inside the desktop app and never scrape browser cookies.
- **Client Secret Boundary (No-Cloud Check):**
  - Public catalog `Client Credentials` grant requires `Client ID` + `Client Secret` via HTTP Basic auth; **Client Secrets MUST NEVER be embedded in distributed desktop binaries or MIT repositories.**
  - Before unblocking, verify in the TIDAL Developer Dashboard that public desktop clients using Authorization Code + PKCE can obtain and refresh user tokens **without** a `Client Secret`. If TIDAL requires a `Client Secret` for desktop user-token exchange, escalate the No-Cloud architectural conflict to the client rather than embedding a secret or introducing a silent backend proxy.
- **Token Storage and Isolation:** Store `OAuthTokenSet` values using `SecretString` strictly per `(ProviderId::Tidal, AccountId)` inside the OS keyring (`OsKeyringTokenStore`). Never log `Authorization: Bearer ...` headers or raw tokens.
- **No Unauthorized Registration:** Do not create TIDAL developer accounts or register apps in the client's name without explicit authorization.

---

## 4. Metadata

- **Official TIDAL API:** RESTful server-side Web API conforming to **JSON:API** (supporting compound documents and typed resource relationships), authorized with `Authorization: Bearer <ACCESS_TOKEN>`.
- **Intended Scope (Subject to Live Verification After Approval):**
  - Catalog search and lookup for tracks, albums, artists, and playlists scoped to the user's authorized country (`CH` for Switzerland tests).
  - User library, favorites, and playlists strictly within approved OAuth scopes.
  - Playlist/favorite mutations only where explicitly permitted by granted scopes and triggered by explicit user action (zero background auto-sync).
- **Identity and Pagination Discipline:**
  - Map TIDAL resource IDs to `TrackRef { provider: ProviderId::Tidal, account_scope, opaque_id }`. Never merge identities with other providers by song title.
  - Respect JSON:API pagination links mapped into `Page<T>`.
  - Exact v2 resource paths, include parameters, and response shapes MUST be verified live against the official TIDAL Developer Portal documentation after application registration; zero invented endpoints.

---

## 5. Playback Backend

### 5.1 Official SDK Player Requirement

- **Only Permitted Playback Path:** Per TIDAL's official API/SDK overview and Developer Terms, using an **official, unmodified TIDAL SDK Player module** (or authorized TIDAL Embed Player where explicitly permitted) is the **only** allowed path for third-party audio playback.
- **Prohibited Approaches:** Direct streaming of raw audio URLs into Rust `Symphonia` / `CPAL`, reverse-engineered TIDAL APIs, manifest scraping, DRM/token circumvention, and stream ripping are strictly forbidden.
- **Preview vs. Full-Length Playback Distinction:**
  - Public TIDAL documentation distinguishes between **30-second previews** (via standard third-party SDK Player integrations outside embeds) and **full-length subscriber playback** (restricted to TIDAL Embed Player or explicitly authorized partner SDK entitlements).
  - If an integration only has access to 30-second previews, it MUST strictly report `PlaybackBackend::Preview` / `PlaybackSource::PreviewStream { url, max_duration_ms: 30_000 }` and clearly inform the user. Previews MUST NEVER be presented as full-length streaming.
  - Full-length playback (`PlaybackBackend::OfficialSdk` / `PlaybackSource::OfficialSdkToken`) may only be claimed after written partner confirmation and live verification of full-track playback.

### 5.2 Windows 11 Host Compatibility Constraint

- TIDAL provides official SDKs for Web, iOS, and Android, with no native Rust/Win32 desktop playback SDK.
- Supporting the official TIDAL Web SDK Player on Windows 11 x64 would require an **optional, isolated WebView2 SDK host process**:
  - Allowed **only** after explicit client approval and verified EME/DRM + playback compatibility of the unmodified TIDAL SDK Player inside WebView2.
  - **Main GUI MUST remain 100% native Rust (`egui`/`eframe` + `wgpu`).**
  - Isolate process/origin, allowlist navigation and IPC strictly to required TIDAL SDK/auth origins, lazy-start only on explicit user playback, and enforce clean process teardown on provider switch or disconnect.
  - `PlayerActor` holds the exclusive `PlaybackLease` (`GenerationId`) and reconciles remote/SDK playback state via confirmed callbacks (`ReconcileRemoteState`), never reporting optimistic state as success.

### 5.3 Current `CapabilitySet` (Blocked)

```text
search: false
library: false
playlists: false
likes: false
playlist_mutations: false
seek: false
background_playback: false
quality_selection: false
offline_cache: false
dsp_allowed: false
playback_backend: PlaybackBackend::Unavailable
```

---

## 6. Background Mode

- Background playback continuity on Windows depends on the approved host environment for the unmodified TIDAL SDK Player (e.g., isolated WebView2 child process behavior when the main window is minimized, unfocused, or entering system sleep/resume).
- Media-key and Windows SMTC integration (`nmp-platform`) must be coordinated with any WebView2 host so hardware media keys do not fire twice or desynchronize `PlayerActor` state.
- `CapabilitySet.background_playback` remains `false` until live verification confirms compliant, stable background playback under TIDAL's terms.

---

## 7. Region (`CH`)

- **Test Region:** Switzerland (`CH`).
- All catalog lookups, search requests, and track availability checks MUST pass the user's authorized country code (`CH` during Switzerland test verification).
- Respect regional track availability, release-date embargoes, and explicit content flags returned by TIDAL. Never spoof region codes or bypass territorial restrictions.

---

## 8. Subscription

- **Paid Subscription Requirement:** Authorized full-length TIDAL playback (where enabled under partner/embed approval) requires an active paid TIDAL subscription. Non-subscribers or lapsed subscriptions are limited to metadata or 30-second previews (if permitted).
- **Audio Quality Tiers:** Lossless / HiRes FLAC playback availability depends on both the user's TIDAL subscription tier and what the official unmodified SDK Player exposes in the approved Windows host environment. Do **not** promise Lossless or HiRes playback until live-verified in the target host.
- **Expiry Handling:** Detect token expiration (`401`) and subscription/entitlement loss (`403`) cleanly, updating `AccountStatus` to `NeedsRefresh` or `Restricted` without silent retries.

---

## 9. Quotas

- TIDAL enforces per-application rate limits across API and OAuth endpoints; specific production quota tiers depend on application approval status in the TIDAL Developer Dashboard.
- Required error and quota discipline:
  - Detect `HTTP 429 Too Many Requests`, honor `Retry-After`, and apply bounded exponential backoff with jitter.
  - No continuous background polling or bulk catalog scraping (explicitly prohibited by TIDAL Developer Terms).
  - Handle `401`, `403`, `429`, and `5xx` deterministically with redacted structured logs (`tracing`), strict TLS verification, and bounded timeouts/response sizes.

---

## 10. Cache, DSP, and Branding Rules

| Area | Policy Rule | Workspace Enforcement |
| --- | --- | --- |
| **Audio Caching / Downloading** | **Strictly Prohibited.** Never download, capture, rip, or cache TIDAL audio streams or segments locally. | `PolicyGate.allows_audio_cache = false`; `CapabilitySet.offline_cache = false` |
| **Metadata and Artwork Cache** | Policy-aware, short TTL-bounded cache only for active UI rendering, strictly partitioned by `(ProviderId::Tidal, AccountId)`. No bulk harvesting, data mining, or analytics storage. | `nmp-storage` partitioned tables + `CoverCachePolicy`; complete deletion via `purge_provider_account` on Disconnect |
| **DSP Pipeline (EQ / ReplayGain / Mixing / Crossfade)** | **Strictly Prohibited on SDK Audio.** TIDAL Developer Terms explicitly prohibit modifying, mixing, remixing, or processing TIDAL audio streams. SDK Player audio MUST NEVER pass through ZeroLog's `TenBandEq`, `ReplayGain`, crossfade, or audio analysis pipelines. | `PolicyGate.allows_dsp_pipeline = false`; `CapabilitySet.dsp_allowed = false`; enforced by `MultiServicePolicy::can_apply_dsp` |
| **AI / ML Prohibition** | TIDAL Developer Terms prohibit using TIDAL content or metadata with AI/ML technologies or data mining. ZeroLog includes zero telemetry, zero scraping, and zero AI/ML processing on TIDAL data. | Architectural invariant |
| **Branding and Attribution** | Must display official TIDAL branding/logo attribution and link back to the TIDAL service per TIDAL Developer and Design Guidelines. Never imply TIDAL or artist endorsement; never obscure official SDK/Embed attribution. | `PolicyGate.requires_attribution = true`; `Track.attribution` and `Track.external_url` populated |

---

## 11. Multi-Service Admissibility

- **Contractual Restrictions:** TIDAL's standard Developer Terms of Service restrict public Developer Tools to **non-commercial private use**, prohibit combining or mixing TIDAL audio streams with streams from other music services, prohibit facilitating data/playlist transfers to competing services, and tie approval to the specific submitted use case.
- **MIT Distribution Impact:** Distributing a public MIT-licensed multi-service desktop music player requires **written TIDAL partner/use-case approval** confirming admissibility of both the open-source distribution model and coexistence alongside other music providers.
- **Default `PolicyGate`:**
  - `status: PolicyStatus::Blocked`
  - `allows_multi_service_search: false`
  - `allows_multi_service_queue: false`
  - `allows_audio_cache: false`
  - `allows_dsp_pipeline: false`
  - `requires_attribution: true`
  - `requires_written_approval: true`
- **Isolation Enforcement:** Even if approved for coexistence in the same application, TIDAL accounts, tokens, SQLite rows, search views, favorites, and queues remain strictly isolated unless **all** participating providers grant explicit written permission (`MultiServicePolicy`). Never cross-match tracks by title, never silently fall back to another provider, and enforce exclusive playback via `PlayerActor`'s `PlaybackLease`.

---

## 12. Release Gate

TIDAL remains **BLOCKED** until every release-gate requirement below is satisfied and recorded:

1. **Client Authorization and App Registration:** Explicit client approval to register a TIDAL Developer application and submit the concrete ZeroLog Native Music Player use case for review.
2. **Written Partner and Multi-Service Approval:** Written confirmation from TIDAL covering:
   - Permitted playback scope (full-length subscriber playback vs. 30-second previews).
   - Public MIT-licensed desktop distribution and coexistence in a multi-service player.
   - Public OAuth 2.1 PKCE client support without embedding a `Client Secret` in desktop binaries.
3. **Windows SDK Host Decision and Compatibility Proof:** Explicit client approval for the optional isolated WebView2 SDK host on Windows 11 x64, with verified playback using the unmodified TIDAL SDK Player and separate RAM/CPU/GPU/startup benchmark reporting (never conflated with the native core `< 100 MB` RAM / `< 1 s` cold start budgets).
4. **Live Switzerland (`CH`) End-to-End Verification (Never in CI):**
   - Authorized TIDAL test account login via system browser PKCE, token refresh, and full Disconnect purge (`purge_provider_account` + keyring deletion).
   - Live catalog search, pagination, library/playlist listing, and verified `CH` regional availability handling.
   - Live unmodified SDK Player playback verification (Play, Pause, Seek, Next/Previous) for at least 30 continuous minutes, confirming zero DSP bypass/routing and intact TIDAL attribution.
   - Failure-mode tests: expired token (`401`), revoked/unentitled subscription (`403`), rate limit (`429` + `Retry-After`), `5xx`, network loss/recovery, and SDK host process crash recovery.
   - 100 rapid provider-switch soak test with simulated network faults verifying zero audio overlap, zero token leaks, and zero orphaned host processes across all three layouts (`Library`, `Discovery`, `Classic`).
