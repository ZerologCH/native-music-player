# ADR-004: Apple Music Provider Feasibility and Architecture Gate

## 1. Date and Gate Status

| Field | Value |
| --- | --- |
| **ADR ID** | `ADR-004` |
| **Provider** | Apple Music (`ProviderId::AppleMusic`, module `crates/providers/src/apple`) |
| **Date** | `2026-12-07` |
| **Test Region** | Switzerland (`CH`, Apple storefront `ch`) |
| **Target Platforms** | Windows 11 x64 (primary), Linux (secondary), macOS (future native MusicKit bridge) |
| **Project License** | MIT (`ZeroLog Native Music Player`) |
| **Gate Status** | **BLOCKED** |
| **Current `PolicyStatus`** | `PolicyStatus::Blocked` |
| **Current `PlaybackBackend`** | `PlaybackBackend::Unavailable` |
| **Blocking Reasons** | 1. No active Apple Developer Program registration or Media ID authorized by the client. 2. Unresolved architectural conflict between Apple Media Services Private Key (`.p8`) JWT signing and the project's No-Cloud / Zero Mandatory Backend constraint. 3. Optional isolated WebView2 SDK host for MusicKit JS on Windows requires explicit client approval and live DRM/EME compatibility testing. |

### Decision Summary

Apple Music integration is formally marked **BLOCKED**. No live Apple Music endpoints, developer tokens, or MusicKit playback hosts may be enabled in production builds until the client resolves the developer-key signing architecture conflict, authorizes Apple Developer Program registration, approves the optional isolated Windows WebView2 SDK host (or restricts Apple Music playback to native Apple platforms), and completes live verification in Switzerland (`CH`).

In the current build, `ProviderId::AppleMusic` MUST surface as a roadmap/blocked provider via `AccountStatus::Blocked` and `PlaybackSource::Blocked { reason, adr_ref: "docs/adr/ADR-004-apple-music.md" }`. No UI control may imply available full-track playback.

---

## 2. Official Sources

All requirements and architectural constraints in this ADR are grounded in the official Apple sources defined in Specification Section 06:

- Apple MusicKit Overview: <https://developer.apple.com/musickit/>
- Apple Music API Documentation: <https://developer.apple.com/documentation/applemusicapi>
- Apple Developer Program License Agreement: <https://developer.apple.com/support/terms/apple-developer-program-license-agreement/>

---

## 3. Auth

### 3.1 Token Model

Authenticated access to Apple Music API and MusicKit requires two distinct credentials:

1. **Developer Token (ES256-Signed JWT):**
   - Requires an active paid Apple Developer Program membership, a registered MusicKit **Media ID**, a 10-character Team ID (`iss`), a 10-character Key ID (`kid`), and an Apple Media Services Private Key (`.p8`).
   - Signed with `ES256` (ECDSA using P-256 and SHA-256). Unsecured JWTs or non-ES256 algorithms are rejected with `HTTP 401`.
   - Maximum token lifetime is `15777000` seconds (6 months) from `iat` (`exp - iat <= 15777000`).
   - Web/MusicKit JS deployments should restrict tokens with the `origin` claim to prevent unauthorized third-party reuse.
2. **Music User Token:**
   - Issued per user after explicit Apple ID sign-in and user consent through MusicKit (MusicKit JS `authorize()` on Web/Windows or the native MusicKit framework on Apple platforms).
   - Required to read the user's storefront, iCloud Music Library, playlists, favorites, and to authorize subscription playback.
   - ZeroLog Native Music Player MUST NEVER collect Apple ID passwords, render fake Apple login forms, or extract browser cookies.
   - All user tokens MUST be wrapped in `SecretString` (redacted in `Debug`/`Display` and logs) and persisted strictly per `(ProviderId::AppleMusic, AccountId)` in the OS keyring (`OsKeyringTokenStore`).

### 3.2 Escalation: Private Key Security vs. No-Cloud Constraint

**CRITICAL ARCHITECTURAL CONFLICT — CLIENT DECISION REQUIRED:**

- **Absolute Security Invariant:** The Apple Media Services Private Key (`.p8`) MUST NEVER be embedded, obfuscated, bundled, committed, or distributed inside ZeroLog desktop binaries, installers, or MIT-licensed source repositories. Shipping a `.p8` key in a desktop client allows trivial extraction, violates Apple Developer Program security obligations, and exposes the developer account to immediate revocation.
- **Project No-Cloud Invariant:** Specification Section 0 and Section 04 mandate *no mandatory cloud backend* ("keine Cloud-Pflicht") and zero silent introduction of a required remote signing server.
- **Why This Blocks Implementation:** Without either a local user-supplied key or an external token-minting service, a standalone Windows desktop binary cannot mint fresh ES256 Developer Tokens on its own. (Even pre-signing a 6-month JWT into a binary creates a hard expiration cliff, prevents origin binding for arbitrary desktop installs, and exposes the token for abuse across the entire install base.)

Do **NOT** silently introduce a mandatory cloud token signer. The client must explicitly select one of the following paths before unblocking:

| Option | Description | Trade-Off |
| --- | --- | --- |
| **Option A: Bring-Your-Own-Key (BYOK) Local Mode** | Preserves strict No-Cloud. Users or organizations with their own Apple Developer Program membership configure their own `.p8` key or developer token locally (stored in OS keyring). | Zero backend required; unsuitable for mainstream non-developer end users. |
| **Option B: Explicitly Approved Stateless Token Signer** | Client grants a documented exception to No-Cloud strictly for a minimal, open-source, auditable, stateless ES256 Developer Token minter (zero user accounts, zero telemetry, strict rate limits). | Enables turnkey Windows MusicKit JS login; introduces operational server dependency and abuse-protection duties. |
| **Option C: Apple-Platforms-Only Native MusicKit** | Keep Windows strictly `Blocked` or `ExternalLink`-only; enable native MusicKit only on macOS builds signed under an Apple Developer Team (where Apple's native MusicKit framework manages developer authentication without embedding raw `.p8` keys). | Preserves No-Cloud and avoids Windows WebView2 SDK host; leaves Windows 11 primary target without Apple Music playback. |

No Apple Developer account enrollment or Media ID creation may be submitted on the client's behalf without explicit written authorization.

---

## 4. Metadata

When authorized by both a valid Developer Token and (for personal data) a Music User Token, the official Apple Music API (`https://developer.apple.com/documentation/applemusicapi`) covers:

- **Catalog Metadata (Storefront-Scoped):** Search and lookup for catalog songs, albums, artists, playlists, stations, charts, and genres using the user's storefront identifier (e.g., `ch` in `/v1/catalog/ch/...`).
- **Personal iCloud Music Library:** Access to the authenticated user's library songs, albums, playlists, recently played history, recommendations, and storefront lookup (`GET https://api.music.apple.com/v1/me/storefront`).
- **Authorized Mutations (Opt-In Only):** Adding catalog items to the user's library, favoriting/rating resources, and creating or editing user playlists — strictly triggered by explicit user action, never via background auto-sync.
- **Pagination and Identity Rules:**
  - Respect official Apple Music API paginated resource collections (`next` page links) mapped into `Page<T>` in `nmp-providers`.
  - Represent every item with `TrackRef { provider: ProviderId::AppleMusic, account_scope, opaque_id }` using Apple's opaque catalog/library IDs. Never merge Apple Music items with other providers based on title/artist heuristics.
  - All exact request/response schemas and endpoint parameters MUST be verified live against the official Apple Music API documentation after unblock; no endpoints may be guessed or hardcoded from unofficial clients.

---

## 5. Playback Backend

### 5.1 Permitted Playback Architecture

Apple Music streams are DRM-protected (FairPlay / Encrypted Media Extensions). Apple does **not** offer a public raw-audio streaming API for custom Rust audio decoders (`Symphonia` + `CPAL`).

| Platform | Target Backend | `PlaybackBackend` / `PlaybackSource` | Constraints |
| --- | --- | --- | --- |
| **Windows 11 x64 (Primary)** | Apple Music API + **MusicKit JS** (`MusicKit on the Web`) hosted in an **optional, isolated WebView2 SDK host** | `PlaybackBackend::OfficialSdk` / `PlaybackSource::OfficialSdkToken` | Permitted **only** after explicit client decision and live verification of EME/DRM playback in WebView2 on Windows 11. Main GUI MUST remain 100% Rust + `egui`/`eframe` + `wgpu`. |
| **macOS (Future Secondary)** | **Native MusicKit framework** via narrow Rust/Swift FFI bridge | `PlaybackBackend::OfficialSdk` / `PlaybackSource::OfficialSdkToken` | Native Apple platform integration; respects `PlayerActor` lease boundaries. |
| **Linux (Secondary)** | No official native MusicKit SDK; evaluate whether official MusicKit JS in an isolated host is supported or remain `ExternalLink` / `Unavailable` | `PlaybackBackend::Unavailable` (default) | Do not ship unofficial web wrappers or DRM workarounds. |
| **Current State (Blocked)** | Disabled | `PlaybackBackend::Unavailable` / `PlaybackSource::Blocked` | Exposed as Roadmap/Blocked only. |

### 5.2 Isolated WebView2 SDK Host Guardrails (Windows)

If the client explicitly approves the optional isolated WebView2 SDK host for MusicKit JS on Windows:

1. **Main GUI Separation:** The primary desktop UI remains exclusively native Rust (`egui`/`eframe` + `wgpu`, iGPU-preferred). WebView2 is NEVER used for the main application shell, library views, or navigation.
2. **Process and Origin Isolation:** Run the SDK host in a dedicated, isolated child process with a locked origin. Lazy-load the process only when the user actively initiates Apple Music auth or playback; never spawn it at startup for local-only users.
3. **Strict Allowlists:** Allowlist navigation exclusively to required official Apple MusicKit CDN and Apple authentication origins. Deny arbitrary web navigation, popups outside the auth flow, and arbitrary script injection.
4. **Strict IPC Boundary:** Expose a narrow, typed command/event IPC bridge between Rust's `PlayerActor` and the SDK host (`play`, `pause`, `seek`, `stop`, state/position reconciliation). Never pass other providers' tokens or local filesystem access into the SDK host.
5. **Exclusive Lease and Cancellation:** `PlayerActor` enforces a single `PlaybackLease` with `GenerationId`. Switching away from Apple Music immediately cancels the lease, halts MusicKit JS playback, and tears down idle host resources so zero audio overlap or orphaned processes occur.
6. **Confirmed State Only:** Playback position and state transitions (`Loading`/`Playing`/`Paused`/`Buffering`/`Error`) must reflect confirmed SDK callbacks via `ReconcileRemoteState`, never optimistic local assumptions.
7. **Zero Bypass Rule:** FairPlay/EME DRM bypass, stream decryption, audio loopback ripping, or unofficial private Apple Music endpoints are strictly forbidden.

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

- **Windows (Isolated WebView2 SDK Host):** Background audio playback when the main Rust window is minimized or unfocused depends on Chromium/WebView2 background throttling and media pipeline suspension rules. Must be verified live on Windows 11 across window minimize, lock screen, and sleep/resume transitions.
- **OS Media Controls (SMTC):** Ensure Windows System Media Transport Controls (`nmp-platform`) do not conflict with WebView2's built-in Chromium SMTC registration (prevent duplicate OS media sessions and conflicting hardware media-key handling).
- **Apple Platforms (macOS):** Background audio and Now Playing integration are governed by native MusicKit and macOS system media APIs.
- `CapabilitySet.background_playback` MUST remain `false` until live background and sleep/resume verification succeeds.

---

## 7. Region (`CH`)

- **Test Region:** Switzerland (`CH`).
- **Storefront Mapping:** Apple Music uses lowercase ISO 3166 alpha-2 storefront codes; Switzerland maps to storefront `ch`.
- **Storefront Resolution:** For authenticated accounts, query the user's actual storefront (`GET /v1/me/storefront` or `MusicKit` storefront state) rather than hardcoding `us`. For unauthenticated/pre-login catalog tests (if ever permitted), default to `ch`.
- **Localization:** Inspect `defaultLanguageTag` and `supportedLanguageTags` for storefront `ch` (e.g., `de-CH`, `fr-CH`, `it-CH`) and pass the `l` query parameter only with verified supported tags.
- **Territorial Compliance:** Catalog availability, explicit content ratings, and regional licensing restrictions in `CH` MUST be enforced as returned by Apple. Never spoof storefronts or bypass geographic restrictions.

---

## 8. Subscription

- **Full Playback and Personal Library:** Requires an active paid Apple Music subscription associated with the authenticated Apple ID.
- **Non-Subscribers / Expired Subscriptions:**
  - Cannot stream full-length catalog tracks or access full iCloud Music Library playback.
  - Apple Music catalog objects may include short preview URLs (`Preview` dictionary). If catalog previews are ever surfaced in a future approved release, they MUST be typed as `PlaybackBackend::Preview` / `PlaybackSource::PreviewStream` with explicit UI labeling and MUST NEVER be presented as full tracks.
- **Entitlement Handling:** Handle mid-session subscription expiration cleanly by transitioning `AccountStatus` to `AccountStatus::Restricted` (or `NeedsRefresh` on token expiry) and halting playback without retry storms.

---

## 9. Quotas

- **Published Rate-Limit Model:** Apple Music API does not publish a fixed public requests-per-second table; Apple enforces dynamic per-developer-key and per-user rate limiting and returns `HTTP 429 Too Many Requests`.
- **Required Client Behavior:**
  - Honor `Retry-After` headers when present.
  - Apply bounded exponential backoff with jitter on `429` and transient `5xx` responses; never implement infinite retry loops.
  - Eliminate continuous background polling; fetch library/catalog pages strictly on demand.
  - Handle `401 Unauthorized` (expired Developer Token or Music User Token) by triggering controlled token refresh or transitioning to `AccountStatus::NeedsRefresh`.
  - Handle `403 Forbidden` (missing subscription, revoked key, or disallowed origin) by stopping retries and surfacing a clear user-facing error.
  - Enforce strict TLS certificate validation, request timeouts, and bounded response/artwork payload size limits (`nmp-audio` / `nmp-storage` security policy).

---

## 10. Cache, DSP, and Branding Rules

| Area | Policy Rule | Workspace Enforcement |
| --- | --- | --- |
| **Audio Caching / Offline Storage** | **Strictly Prohibited.** Never cache, record, or persist decrypted Apple Music audio streams or DRM segments outside the official MusicKit runtime. | `PolicyGate.allows_audio_cache = false`; `CapabilitySet.offline_cache = false` |
| **Metadata and Artwork Cache** | Policy-aware, TTL-bounded local cache only. Strictly partitioned by `(ProviderId::AppleMusic, AccountId)`. | `nmp-storage` partitioned SQLite tables + `CoverCachePolicy`; full deletion via `purge_provider_account` on Disconnect |
| **DSP Pipeline (EQ / ReplayGain / Crossfade / Analysis)** | **Strictly Prohibited on SDK Audio.** MusicKit JS and native MusicKit audio MUST NEVER be tapped, routed through `TenBandEq`, `ReplayGain`, crossfade, audio mixing, or analysis pipelines. Native DSP remains exclusively for `NativeAuthorized` local/permitted audio. | `PolicyGate.allows_dsp_pipeline = false`; `CapabilitySet.dsp_allowed = false`; enforced by `MultiServicePolicy::can_apply_dsp` |
| **Branding and Attribution** | Must follow Apple Music Identity Guidelines and the Apple Developer Program License Agreement. Display clear Apple Music attribution and links to Apple Music where required. Never use Apple logos as ZeroLog app branding and never create a pixel-exact clone of the Apple Music app. | `PolicyGate.requires_attribution = true`; `Track.attribution` and `Track.external_url` populated |

---

## 11. Multi-Service Admissibility

- **Default Stance:** `allows_multi_service_search = false`, `allows_multi_service_queue = false`, `requires_written_approval = true`.
- **Legal and Policy Gate:** Before allowing Apple Music to participate in any unified cross-service search, combined queue, or playlist transfer, review the Apple Developer Program License Agreement and MusicKit terms to verify multi-service coexistence is permitted, AND confirm that **every** other active provider permits the combination (`MultiServicePolicy::can_combine_queue`, `MultiServicePolicy::can_combine_search`).
- **Strict Isolation Guarantees:**
  - Separate accounts, OS keyring entries, SQLite partitions, UI provider views, and queues.
  - Zero silent fallback from Apple Music to another provider (or vice versa) when a track is unavailable.
  - Zero automatic cross-provider synchronization or library mutation without explicit user action.
  - Single active playback lease (`PlayerActor`) prevents simultaneous audio mixing with any other service.
  - Build/distribution policy gates prevent shipping unapproved multi-service combinations; feature flags alone do not substitute for legal/contractual approval.

---

## 12. Release Gate

Apple Music remains **BLOCKED** and MUST NOT be marketed or enabled as an integrated provider until all of the following release-gate criteria are satisfied and documented:

1. **Client Authorization for Developer Enrollment:** Written client approval to enroll in the Apple Developer Program and provision a MusicKit Media ID (zero third-party registrations without explicit consent).
2. **Key-Signing Architecture Decision:** Explicit written client selection among Option A (BYOK local mode), Option B (approved stateless minimal token signer exception to No-Cloud), or Option C (Apple-platforms-only native MusicKit). Verification that zero `.p8` private keys exist in source or binaries.
3. **Windows SDK Host Approval and Benchmark Isolation:** If targeting Windows 11 playback via MusicKit JS, explicit client sign-off for the optional isolated WebView2 SDK host, plus separate RAM, CPU, GPU, and startup benchmarks (reported both individually and in aggregate without distorting the native `< 100 MB` RAM / `< 1 s` cold start core budget).
4. **License and Multi-Service Compliance Review:** Documented legal check of the Apple Developer Program License Agreement against MIT-licensed distribution and multi-service product rules.
5. **Live Switzerland (`CH`) End-to-End Verification (Never in CI):**
   - Authorized Apple Music test account login, storefront `ch` detection, and clean Disconnect (verifying complete token revocation/deletion and `purge_provider_account` removal of cached user data).
   - Live catalog search, pagination, personal library read, and explicitly allowed playlist actions.
   - Live playback verification (Play, Pause, Seek, Next/Previous) for at least 30 continuous minutes in `CH`.
   - Verified failure-mode handling: expired Developer Token (`401`), expired User Token (`401`), expired/missing subscription (`403`), rate limit (`429` with `Retry-After`), upstream `5xx`, network disconnect/reconnect, and isolated SDK host process crash recovery.
   - 100 rapid provider-switch soak test with simulated network faults confirming zero audio overlap, zero token leaks, and zero orphaned WebView2 child processes.
   - Verification across all three native UI layouts (`Library`, `Discovery`, `Classic`) without audio interruption or state loss on layout switch.
