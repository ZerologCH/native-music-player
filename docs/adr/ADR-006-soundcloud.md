# ADR-006: SoundCloud Provider Feasibility and Architecture Gate

## 1. Date and Gate Status

| Field | Value |
| --- | --- |
| **ADR ID** | `ADR-006` |
| **Provider** | SoundCloud (`ProviderId::SoundCloud`, module `crates/providers/src/soundcloud`) |
| **Date** | `2026-12-07` |
| **Test Region** | Switzerland (`CH`) |
| **Target Platforms** | Windows 11 x64 (primary), Linux (secondary) |
| **Project License** | MIT (`ZeroLog Native Music Player`) |
| **Gate Status** | **BLOCKED** |
| **Current `PolicyStatus`** | `PolicyStatus::Blocked` |
| **Current `PlaybackBackend`** | `PlaybackBackend::Unavailable` |
| **Blocking Reasons** | 1. No approved SoundCloud developer application registered with client authorization. 2. Official SoundCloud API currently treats all OAuth 2.1 clients as confidential (`client_secret` required for token exchange and refresh), creating an unresolved conflict with the project's No-Cloud and no-embedded-secrets security invariants. 3. Live endpoint behavior, track entitlement distribution (`playable` vs. `preview` vs. `blocked`) in Switzerland (`CH`), and production quota limits have not yet been verified against an approved application. |

### Decision Summary

SoundCloud integration is formally marked **BLOCKED** pending explicit client authorization for application registration, resolution of the confidential OAuth client secret conflict, and live verification of official API endpoints and track entitlements in Switzerland (`CH`).

A core non-negotiable architectural invariant applies to SoundCloud: tracks whose API entitlement is `preview` (such as 30-second monetized/Go+ previews) MUST strictly map to `PlaybackBackend::Preview` (`PlaybackSource::PreviewStream`) and **MUST NEVER be presented, queued, or misrepresented as full tracks**. Tracks with `access = "blocked"` MUST NEVER be bypassed via unofficial web-client endpoints.

In the current build, `ProviderId::SoundCloud` MUST remain `PolicyStatus::Blocked`, `AccountStatus::Blocked`, and `PlaybackBackend::Unavailable` (`PlaybackSource::Blocked { reason, adr_ref: "docs/adr/ADR-006-soundcloud.md" }`).

---

## 2. Official Sources

All requirements and architectural constraints in this ADR are grounded in the official SoundCloud sources defined in Specification Section 06:

- SoundCloud API Guide: <https://developers.soundcloud.com/docs/api/guide>
- SoundCloud API Rate Limits: <https://developers.soundcloud.com/docs/api/rate-limits>

---

## 3. Auth

### 3.1 Official OAuth 2.1 + PKCE Model

Per <https://developers.soundcloud.com/docs/api/guide>:

- **API Base URL:** `https://api.soundcloud.com`
- **Auth Base URL:** `https://secure.soundcloud.com`
- **Authorization Header:** `Authorization: OAuth <ACCESS_TOKEN>` (missing/invalid header returns `401 Unauthorized`).
- **Flows:**
  - **Authorization Code Flow with mandatory PKCE (`S256`):** Opens `https://secure.soundcloud.com/authorize` in the system browser with `client_id`, `redirect_uri`, `response_type=code`, `code_challenge`, `code_challenge_method=S256`, and CSRF `state`. Exchanges the authorization code at `POST https://secure.soundcloud.com/oauth/token`.
  - **Client Credentials Flow:** Uses HTTP Basic authentication (`Authorization: Basic Base64(client_id:client_secret)`) at `POST https://secure.soundcloud.com/oauth/token` for public resources only.
- **Desktop Redirect URI:** Official guide specifies custom protocol schemes (e.g., `<app-scheme>://soundcloud/callback`); verify during app registration whether loopback `127.0.0.1` redirects (`nmp-auth::validate_loopback_redirect`) are also permitted or whether a validated custom URI scheme handler is required on Windows/Linux.
- **Token Lifetime and Single-Use Refresh Tokens:**
  - Access tokens expire after approximately 1 hour.
  - Refresh tokens are **single-use**. Refresh handling MUST perform atomic, serialized persistence of the newly issued refresh token to `OsKeyringTokenStore` (`SecretString`), preventing concurrent refresh races that would permanently invalidate the user's session.
- **Disconnect vs. Sign-Out:**
  - Disconnecting SoundCloud in ZeroLog MUST invoke `POST https://api.soundcloud.com/disconnect` (which revokes only the application's OAuth tokens without signing the user out of `soundcloud.com` in their browser) and immediately run `Storage::purge_provider_account` + `TokenStore::delete`.
  - Do **NOT** call `POST https://api.soundcloud.com/sign-out` for routine app disconnect, and do **NOT** call legacy `secure.soundcloud.com/sign-out`.

### 3.2 Escalation: Confidential Client Secret vs. No-Cloud Invariant

Per the official SoundCloud API Guide: *"All clients are currently treated as confidential rather than public, meaning a secret is required to obtain a token."* Both `authorization_code` token exchange and `refresh_token` rotation require `client_secret` in the token request body.

- **Security Invariant:** `client_secret` MUST NEVER be embedded in distributed MIT-licensed desktop binaries or committed to source control.
- **Resolution Required Before Unblock:** The client must explicitly decide between:
  1. Confirming with SoundCloud during app approval whether a public PKCE client mode (no `client_secret`) is available for native desktop applications;
  2. Supporting Bring-Your-Own-App credentials (users configure their own registered `client_id`/`client_secret` locally in OS keyring, preserving strict No-Cloud); or
  3. Explicitly approving an external minimal OAuth token-exchange proxy (narrow, documented exception to No-Cloud).

Never collect SoundCloud passwords, never read browser cookies, and never register SoundCloud apps without explicit client consent.

---

## 4. Metadata

Per <https://developers.soundcloud.com/docs/api/guide>, the official API exposes the following metadata capabilities (all subject to live verification with an approved app):

- **Authenticated Profile:** `GET https://api.soundcloud.com/me`.
- **Search and Filtering:** `GET https://api.soundcloud.com/tracks` with query `q`, `genres`, range filters (`bpm[from]`, `duration[from]`), and the `access` entitlement filter (`playable`, `preview`, `blocked`).
- **Playlists and URL Resolution:** `GET https://api.soundcloud.com/me/playlists`, `GET https://api.soundcloud.com/playlists/:id`, and `GET https://api.soundcloud.com/resolve?url=<permalink>`.
- **User Mutations (Explicit User Action Only):** Liking tracks/playlists (`POST /likes/tracks/:id`, `POST /likes/playlists/:id`), creating/updating playlists (`POST /playlists`, `PUT /playlists/:id`), and following users (`PUT /me/followings/:user_id`). Track upload (`POST /tracks`) is out of scope for ZeroLog Native Music Player.
- **Artist Metadata Mapping:** SoundCloud track responses distinguish `metadata_artist` (display artist name) from the uploader's profile name; map carefully into `Track.artist` while preserving uploader attribution per mandatory attribution guidelines.
- **Pagination:** Collection endpoints return up to 50 items by default (maximum 200) and require `linked_partitioning=true`, returning `next_href` cursors mapped cleanly into `Page<T>`.
- **Identity Isolation:** Map every resource to `TrackRef { provider: ProviderId::SoundCloud, account_scope, opaque_id }`. Never merge identities with other providers by song title.

---

## 5. Playback Backend

### 5.1 Permitted Playback Paths

Official SoundCloud documentation defines two authorized playback mechanisms:

1. **Official API Stream URLs (`GET /tracks/:id/stream` / `GET /tracks/:id/streams`):**
   - Returns transcoded streaming formats (such as AAC) for tracks authorized for off-platform playback.
   - Public `playable` tracks can be resolved via authorized API requests; private tracks require an authenticated user session and `secret_token`.
   - Subject to live verification of stream container/codec compatibility with `nmp-audio` (`Symphonia` + `AuthorizedHttpAudioStream`), TLS/redirect validation, and SoundCloud API Terms of Use compliance.
2. **Official HTML5 Widget / oEmbed (`https://developers.soundcloud.com/docs/api/html5-widget`):**
   - Browser-based embed player. On Windows desktop, hosting the Widget inside the app would require an **optional, isolated WebView2 host** (only with explicit client approval, allowlisted origins/IPC, never replacing the Rust/egui/wgpu main GUI), or opening the track externally via `open_external_https_url` (`PlaybackBackend::ExternalLink`).

### 5.2 Strict Track Entitlement Mapping (Mandatory Preview Separation)

Every SoundCloud track includes an explicit `access` entitlement field. ZeroLog MUST enforce strict type-level separation in `nmp-core`:

| SoundCloud `access` Value | Meaning | Required `PlaybackBackend` | Required `PlaybackSource` | UI and Queue Behavior |
| --- | --- | --- | --- | --- |
| `playable` | Full track authorized for off-platform streaming | `PlaybackBackend::NativeAuthorized` (if verified & Terms-compliant) or `PlaybackBackend::OfficialSdk` (Widget) | `AuthorizedHttpStream` (or `OfficialSdkToken`) | Full playback controls enabled according to verified capabilities. |
| `preview` | Only a short preview snippet (e.g., 30-second preview on Go+/monetized tracks) is authorized | **`PlaybackBackend::Preview`** | **`PlaybackSource::PreviewStream { url, max_duration_ms }`** | **MUST NEVER be presented as a full track.** Must display an explicit "Preview (30s)" badge, capped progress bar, and option to open full track externally on SoundCloud. |
| `blocked` | Creator-restricted, paywalled, or geo-blocked (`stream_url` absent) | `PlaybackBackend::ExternalLink` or `PlaybackBackend::Unavailable` | `ExternalOnly { url, reason }` or `Blocked` | Play button disabled for in-app streaming; clear explanation shown; optional external link to SoundCloud in system browser. |

**Zero Bypass Rule:** Unofficial `api-v2` scraping, client-id extraction from web bundles, ad bypass, paywall bypass, and geo-unblocking are strictly prohibited.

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

- **If Authorized Native HTTP Streaming (`playable` / `preview`) Is Approved:** Native Rust `AudioEngine` (`CPAL` / WASAPI on Windows) supports background audio playback and Windows SMTC media-key control (`nmp-platform`), subject to verifying that SoundCloud API Terms of Use do not prohibit background audio for custom players.
- **If Widget Playback Is Used:** Governed by Widget visibility requirements and isolated host process suspension rules.
- `CapabilitySet.background_playback` remains `false` until live verification and Terms review confirm compliance.

---

## 7. Region (`CH`)

- **Test Region:** Switzerland (`CH`).
- SoundCloud track entitlements (`playable`, `preview`, `blocked`) depend on territorial distribution rights and SoundCloud Go / Go+ licensing in Switzerland.
- Live E2E verification MUST test real tracks across all three entitlement states (`playable`, `preview`, `blocked`) from `CH` without VPNs, proxies, or geo-spoofing, verifying that `preview` and `blocked` states are accurately surfaced in all three UI layouts.

---

## 8. Subscription

- **Listener Accounts:** Free SoundCloud accounts can access public `playable` tracks. Monetized and SoundCloud Go / Go+ catalog tracks may be limited to `preview` (30 seconds) or `blocked` on the third-party API even if the user holds a consumer subscription, depending on rights-holder off-platform permissions. Do not promise full playback of Go+ catalog tracks unless verified live.
- **Developer Registration Prerequisite:** Official documentation notes that registering an API key via the recommended CLI workflow uses an Artist Pro account (or manual registration via `Your Apps` subject to SoundCloud approval). Account/subscription prerequisites for app registration require explicit client consent.

---

## 9. Quotas

Per <https://developers.soundcloud.com/docs/api/rate-limits>, SoundCloud enforces per-application (`client_id`) rate limits:

- **General API Budget:** Rolling 1-minute window across most of `https://api.soundcloud.com`, defaulting to on the order of **~100 requests per minute** per application.
- **Stricter Endpoint-Group Caps:** Additional separate-window caps apply on top of the general per-minute budget for:
  - `GET /tracks/:id/stream(s)` (playback/stream quota; official documentation shows an example `X-Ratelimit-Limit: 1500`)
  - `GET /search`
  - `GET /tracks/:id/download`
  - Write/mutation endpoints (`POST`, `DELETE`)
  - Approved higher-tier production apps may receive up to 10x default caps.
- **OAuth Client Credentials Token Limits (`https://secure.soundcloud.com/oauth/token`):**
  - 50 tokens per 12 hours per application
  - 30 tokens per 1 hour per IP address
- **Header-Driven Rate-Limit Handling:**
  - Inspect case-insensitive response headers: `X-Ratelimit-Limit`, `X-Ratelimit-Remaining`, `X-Ratelimit-Reset`.
  - On `HTTP 429 Too Many Requests`, honor `Retry-After` (seconds) and apply bounded backoff with jitter.
  - Do **NOT** parse legacy `errors[].meta.rate_limit` JSON body fields (explicitly documented as no longer returned).
- **Error Code Handling:** Handle `400`, `401`, `403`, `404`, `406`, `422`, `429`, `500`, `503`, and `504` (noting that `504` requires verifying resource state before retrying mutations). Never run continuous background polling.

---

## 10. Cache, DSP, and Branding Rules

| Area | Policy Rule | Workspace Enforcement |
| --- | --- | --- |
| **Audio Caching / Offline Downloads** | **Strictly Prohibited.** Never cache, persist, or download SoundCloud audio stream bytes locally. Stream URLs are ephemeral and fetched on demand. | `PolicyGate.allows_audio_cache = false`; `CapabilitySet.offline_cache = false` |
| **Metadata and Artwork Cache** | Short, policy-aware TTL cache strictly partitioned by `(ProviderId::SoundCloud, AccountId)` in `nmp-storage`. Completely removed on Disconnect. | `nmp-storage` partitioned SQLite tables + `CoverCachePolicy`; `purge_provider_account` on Disconnect |
| **DSP Pipeline (EQ / ReplayGain / Crossfade)** | **Disabled by Default (`false`).** Remains disabled until SoundCloud API Terms of Use explicitly confirm whether client-side audio processing is allowed on custom-player streams. If Widget playback is used, DSP on Widget audio is permanently prohibited. | `PolicyGate.allows_dsp_pipeline = false`; `CapabilitySet.dsp_allowed = false`; enforced via `MultiServicePolicy::can_apply_dsp` |
| **Branding and Attribution (Mandatory)** | Per <https://developers.soundcloud.com/docs/api/guide>, custom player streaming MUST satisfy all four attribution obligations: (1) credit the uploader as the track creator, (2) credit SoundCloud as the source using an approved SoundCloud logo, (3) link to the SoundCloud URL of the work, and (4) for private tracks, link to the creator's profile. | `PolicyGate.requires_attribution = true`; `Track.attribution` and `Track.external_url` mandatory; UI enforces attribution badge and verified `https://` link |

---

## 11. Multi-Service Admissibility

- **Default `PolicyGate`:**
  - `status: PolicyStatus::Blocked`
  - `allows_multi_service_search: false`
  - `allows_multi_service_queue: false`
  - `allows_audio_cache: false`
  - `allows_dsp_pipeline: false`
  - `requires_attribution: true`
  - `requires_written_approval: true`
- **Multi-Service Isolation:** SoundCloud search, playlists, likes, and queues MUST remain strictly separated from all other providers unless SoundCloud API Terms of Use AND **all** other participating providers explicitly permit combined views (`MultiServicePolicy::can_combine_queue`, `MultiServicePolicy::can_combine_search`).
- **Playback Isolation:** `PlayerActor` enforces a single active `PlaybackLease` (`GenerationId`) with immediate cancellation on provider switch, guaranteeing zero audio overlap and zero silent fallback to another service.

---

## 12. Release Gate

SoundCloud remains **BLOCKED** until all of the following release-gate criteria are met and verified:

1. **Client Authorization and App Approval:** Explicit client consent to register a SoundCloud application and obtain production approval (zero registrations in the client's name without consent).
2. **Confidential Client Secret Resolution:** Written architectural resolution confirming either public PKCE support without `client_secret`, BYO local app credentials, or an explicitly approved token-exchange architecture. Zero `client_secret` values embedded in binaries or source.
3. **Live Endpoint and Entitlement Verification (`CH`):**
   - Live verification against `https://api.soundcloud.com` from Switzerland (`CH`) with an authorized test account (never in CI).
   - Verified handling of `playable`, `preview`, and `blocked` tracks, proving that 30-second previews strictly map to `PlaybackBackend::Preview` / `PlaybackSource::PreviewStream` and are never shown or queued as full tracks.
   - Verified 4-point attribution UI (uploader credit, SoundCloud logo, track URL, private-track creator link).
4. **Auth, Quota, and Reliability Verification:**
   - Verified OAuth 2.1 PKCE login, atomic single-use refresh token rotation without session loss, and `POST /disconnect` revocation + `purge_provider_account` local data erasure.
   - Verified `X-Ratelimit-*` header tracking and `429` + `Retry-After` backoff, plus `401/403/404/5xx` and network-drop recovery.
   - Minimum 30-minute live playback verification (for `playable` tracks if approved) and 100 rapid provider-switch soak test across all three layouts (`Library`, `Discovery`, `Classic`) with zero audio overlap, zero token leaks, and zero orphaned processes.
