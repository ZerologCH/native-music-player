# ADR-007: Deezer Provider Feasibility and Architecture Gate

## 1. Date and Gate Status

| Field | Value |
| --- | --- |
| **ADR ID** | `ADR-007` |
| **Provider** | Deezer (`ProviderId::Deezer`, module `crates/providers/src/deezer`) |
| **Date** | `2026-12-07` |
| **Test Region** | Switzerland (`CH`) |
| **Target Platforms** | Windows 11 x64 (primary), Linux (secondary) |
| **Project License** | MIT (`ZeroLog Native Music Player`) |
| **Gate Status** | **BLOCKED** |
| **Current `PolicyStatus`** | `PolicyStatus::Blocked` |
| **Current `PlaybackBackend`** | `PlaybackBackend::Unavailable` |
| **Blocking Reasons** | 1. New self-service Deezer API application registrations are currently **closed** per official Deezer Community Manager confirmation. 2. Full-length audio streaming is unavailable via public API and requires a formal Deezer Partner agreement and official Partner SDK. 3. Distribution terms, MIT open-source compatibility with proprietary Partner SDKs, and multi-service admissibility are unapproved. |

### Decision Summary

Deezer integration is formally marked **BLOCKED**. Official Deezer Community Manager confirmation establishes that Deezer is not currently accepting new application registrations for public API access. Obtaining authenticated user access or full-length playback requires formal **Deezer Partner access** and written authorization.

ZeroLog Native Music Player MUST **NOT** promise full Deezer streaming, MUST **NOT** embed unauthorized scraping or cookie-based (`arl`) private-API workarounds, and MUST **NOT** present Deezer as an active or ready integration. In the current build, `ProviderId::Deezer` MUST surface solely as Roadmap/Blocked via `PolicyStatus::Blocked`, `AccountStatus::Blocked`, and `PlaybackBackend::Unavailable` (`PlaybackSource::Blocked { reason, adr_ref: "docs/adr/ADR-007-deezer.md" }`).

---

## 2. Official Sources

All requirements and architectural constraints in this ADR are grounded in the official Deezer sources defined in Specification Section 06:

- Deezer for Developers Portal: <https://developers.deezer.com/>
- Official Registration Status Statement (Deezer Community Manager `Jaime.Deezer`, confirming *"Deezer is currently not accepting new application registrations for API access."*): <https://en.deezercommunity.com/features-feedback-44/request-for-permission-to-use-the-deezer-api-for-a-commercial-web-application-83619?postid=269448>

---

## 3. Auth

### 3.1 Registration Closure and Partner Prerequisite

- **Current Status:** Self-service creation of new Deezer OAuth applications is closed. Without a registered and approved application ID (`App ID`), ZeroLog cannot initiate authorized user OAuth flows.
- **Partner Path:** Authenticated user access requires a formal Deezer Partner onboarding agreement approved by Deezer Business Development / Partnerships.
- **No Unauthorized Outreach:** Do not submit partner applications, create developer accounts, or negotiate terms on behalf of the client without explicit written authorization.

### 3.2 Mandatory Auth Security Invariants (If Unblocked in Future)

- **Zero Credential/Cookie Extraction:** Never prompt users for Deezer account passwords, never extract browser session cookies (including `arl` cookies), and never impersonate official Deezer desktop/web clients.
- **Public Desktop Client Security:** Any future Partner OAuth integration MUST use system-browser authorization with CSRF `state` verification and PKCE (if supported). Client secrets MUST NEVER be embedded in MIT-licensed desktop binaries; if a partner flow mandates a confidential client secret, escalate the No-Cloud conflict to the client before proceeding.
- **Isolated Storage:** Persist tokens wrapped in `SecretString` strictly per `(ProviderId::Deezer, AccountId)` in `OsKeyringTokenStore`, with complete credential and local data removal on Disconnect (`Storage::purge_provider_account`).

---

## 4. Metadata

- **Current Access:** Disabled (`Blocked`). Although `https://developers.deezer.com/` documents public API concepts and plugins, unauthenticated metadata scraping without an approved application registration and verified usage license MUST NOT be shipped as a production provider integration.
- **Future Partner Scope (Unverified Until Approved):**
  - Catalog search, artist/album/track metadata, and user library/playlist access depend entirely on the granted Partner API specification and OAuth permissions.
  - All endpoints, pagination mechanics, and response schemas MUST be verified directly against official Partner documentation upon approval; zero invented or reverse-engineered endpoints.
  - All items must be scoped with `TrackRef { provider: ProviderId::Deezer, account_scope, opaque_id }`; never merge tracks across services by title/artist matching.

---

## 5. Playback Backend

### 5.1 Do Not Promise Full Streaming

- **No Public Native Full-Streaming API:** The public Deezer API does not provide authorized full-length audio streams for third-party desktop players.
- **Permitted Future Playback Modes (Strictly Contingent on Written Partner Approval):**
  1. **Official Partner SDK (`PlaybackBackend::OfficialSdk` / `PlaybackSource::OfficialSdkToken`):** The only lawful path for in-app full-length streaming, subject to Windows 11 x64 platform support, explicit client approval of any required isolated SDK host process (never replacing the Rust/egui/wgpu main GUI), and compatibility with ZeroLog's MIT distribution model.
  2. **Preview-Only (`PlaybackBackend::Preview` / `PlaybackSource::PreviewStream`):** If a future license permits only 30-second catalog previews, they MUST be strictly typed as `PlaybackBackend::Preview` with explicit UI badges and duration caps, and MUST NEVER be represented as full tracks.
  3. **External Link (`PlaybackBackend::ExternalLink` / `PlaybackSource::ExternalOnly`):** Opening verified `https://` Deezer links in the user's system browser via `nmp-platform::open_external_https_url`.
- **Zero Bypass Rule:** Decrypting private Deezer streams, bypassing DRM or ads, extracting audio via private web endpoints, or using unofficial reverse-engineered download/streaming libraries is strictly prohibited.

### 5.2 Current `CapabilitySet` (Blocked)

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

- `CapabilitySet.background_playback` is `false` while `BLOCKED`.
- If an official Deezer Partner SDK or approved embedded widget is ever licensed for Windows 11 x64, background audio continuity, window-minimize lifecycle, sleep/resume recovery, and Windows SMTC media-key routing (`nmp-platform`) MUST comply with the Partner SDK contract and be live-verified before enabling background mode.

---

## 7. Region (`CH`)

- **Test Region:** Switzerland (`CH`).
- Deezer operates commercially in Switzerland, with catalog availability and subscription tiers governed by Swiss territory licensing.
- Live regional availability checks in `CH` cannot be performed until partner API credentials are granted. Never spoof geographic headers or bypass territory blocks.

---

## 8. Subscription

- **Full Playback (Future Partner SDK Only):** Requires an active paid Deezer subscription tier (e.g., Premium / Duo / Family / Student) as enforced by Deezer's backend entitlement checks.
- **Free-Tier / Expired Accounts:** Free accounts are ad-supported and restricted; ZeroLog MUST NEVER bypass audio advertisements, skip limits, or subscription gates.
- Any future integration must handle mid-session subscription expiration or revocation gracefully via `AccountStatus::Restricted` / `NeedsRefresh`.

---

## 9. Quotas

- Exact rate limits and concurrent-request quotas for Partner API access are governed by the applicable Deezer Partner Agreement and Developer Terms of Use (`https://developers.deezer.com/`) and cannot be live-verified while registrations are closed.
- Any future authorized client MUST implement:
  - Strict request pacing, zero continuous background polling, and bounded response/artwork payload sizes.
  - Bounded exponential backoff with jitter on `HTTP 429 Too Many Requests` (honoring `Retry-After`) and transient `5xx` responses.
  - Clean handling of `401`/`403` auth/entitlement failures and strict TLS certificate verification.

---

## 10. Cache, DSP, and Branding Rules

| Area | Policy Rule | Workspace Enforcement |
| --- | --- | --- |
| **Audio Caching / Offline Storage** | **Strictly Prohibited.** Never cache, record, or persist Deezer audio streams or decrypted segments locally. | `PolicyGate.allows_audio_cache = false`; `CapabilitySet.offline_cache = false` |
| **Metadata and Artwork Cache** | Zero Deezer data stored while `BLOCKED`. If unblocked under a Partner Agreement, only policy-aware TTL-bounded metadata/artwork caching strictly partitioned by `(ProviderId::Deezer, AccountId)` is allowed, with full deletion on Disconnect. | `nmp-storage` partitioned tables + `CoverCachePolicy`; `purge_provider_account` on Disconnect |
| **DSP Pipeline (EQ / ReplayGain / Crossfade / Analysis)** | **Strictly Prohibited on SDK Audio.** Partner SDK audio MUST NEVER be routed through ZeroLog's `TenBandEq`, `ReplayGain`, crossfade, mixing, or audio analysis pipeline. Native DSP applies exclusively to `NativeAuthorized` local/permitted audio. | `PolicyGate.allows_dsp_pipeline = false`; `CapabilitySet.dsp_allowed = false`; enforced by `MultiServicePolicy::can_apply_dsp` |
| **Branding and Attribution** | Must comply with Deezer Developer Guidelines (<https://developers.deezer.com/>) and Partner Branding Guidelines. Display required Deezer attribution and links back to Deezer; never use Deezer trademarks as ZeroLog app branding or imply endorsement. | `PolicyGate.requires_attribution = true`; `Track.attribution` and `Track.external_url` populated |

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
- **Multi-Service and Open-Source Licensing Gate:**
  - Combining Deezer search, favorites, playlists, or queues with other providers requires explicit written permission from Deezer **and** every co-enabled provider (`MultiServicePolicy::can_combine_queue`, `MultiServicePolicy::can_combine_search`).
  - **MIT Licensing Boundary:** ZeroLog Native Music Player is 100% MIT-licensed. Proprietary or NDA-governed Deezer Partner SDK binaries/headers MUST NOT be vendored into the MIT repository in violation of either the MIT license or Deezer's Partner NDA; any future Partner SDK integration requires an explicit licensing and distribution boundary review.
- **Isolation Enforcement:** Strict per-provider account, token, SQLite, queue, and view separation; exclusive `PlaybackLease` via `PlayerActor` (`GenerationId`) with zero silent fallback to other providers.

---

## 12. Release Gate

Deezer remains **BLOCKED** and MUST be displayed strictly as Roadmap/Blocked until every gate condition below is fulfilled and documented:

1. **Client Authorization for Partner Outreach:** Explicit written client decision to pursue a formal Deezer Partner inquiry (or verified official reopening of self-service API registration with terms permitting desktop players). No applications submitted without client consent.
2. **Written Partner Agreement and Scope Confirmation:** Signed/written Deezer approval specifying:
   - Authorized playback mechanism (Partner SDK vs. Preview-only vs. ExternalLink) — never promising full streaming without written SDK entitlement.
   - Windows 11 x64 host compatibility and approval of any isolated SDK host process (measured separately from native `< 100 MB` RAM / `< 1 s` cold start budgets).
   - MIT open-source distribution compatibility, caching/branding terms, and multi-service coexistence permissions.
3. **Security and No-Cloud Architecture Review:** Verification that authentication embeds zero client secrets in desktop binaries, collects zero passwords/cookies, and preserves the No-Cloud invariant (or has an explicitly approved exception).
4. **Live Switzerland (`CH`) End-to-End Verification (Never in CI):**
   - Authorized test account login, token refresh, and full Disconnect data/token purge (`purge_provider_account` + keyring deletion).
   - Live catalog search, pagination, library access, and `CH` regional availability checks.
   - Live playback verification (at least 30 continuous minutes if full Partner SDK playback is licensed; or verified `PlaybackBackend::Preview` cap if preview-only), confirming zero DSP routing and compliant Deezer attribution.
   - Failure-mode tests: `401`, `403`, `429` (`Retry-After`), `5xx`, expired subscription, network drop/recovery, and SDK crash recovery.
   - 100 rapid provider-switch soak test across all three layouts (`Library`, `Discovery`, `Classic`) verifying zero audio overlap, zero token leaks, and zero orphaned host processes.
