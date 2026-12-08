# ZeroLog Music — Offline Provider Capabilities & Official Policy Matrix (`docs/offline/PROVIDER_CAPABILITIES.md`)

**Verification Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Operator / Owner:** Gian-Luca Luongo (ZeroLog — natural person, Dorfstrasse 77, 5430 Wettingen, Switzerland; `info@zerolog.ch`; not entered in the commercial register)  
**Machine-Readable Compliance Source of Truth:** [`policy/approval-registry.json`](../../policy/approval-registry.json) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`docs/compliance/permissions.md`](../compliance/permissions.md)

> ### Legal & Compliance Honesty Notice
> This document is an engineering policy-verification matrix and compliance audit trail, **not** legal advice, external certification, or provider authorization.
> - A **Spotify Premium** or **YouTube Premium** end-user subscription grants offline rights inside the provider's **own official applications** — it does **not** grant a third-party application permission to download, cache, decrypt, or play protected media offline.
> - Local encryption (`ZLOF` v1) is a security control for owner-authorized local/synthetic fixtures — **not** permission to cache commercial streams.
> - Every unapproved commercial provider route fails closed as **`ApprovalRequired`** or **`Unsupported`** until written authorization covering exact product, platform, SDK/interface, DRM, and rights scope is verified and recorded.

---

## 1. Verified Official Policy Sources (Checked `2026-12-08`)

All seven primary official references were re-checked on **2026-12-08** (no stale policy snapshots relied upon):

| Ref ID | Provider | Official URL | Retrieval Date | Exact Section(s) Verified | Verified Scope & Binding Rule Summary | Engineering Decision in ZeroLog Music | Unresolved Questions for Written Provider Clarification |
| :---: | --- | --- | :---: | --- | --- | --- | --- |
| **`POL-SP-01`** | Spotify | <https://developer.spotify.com/terms> | `2026-12-08` | **Section IV.3 / IV.3.2** (*Storing Spotify Content* & *Local Caching / Conditional Downloads*); **Section V** & **Data Protection Appendix** (*Users & Data*) | Prohibits storing, aggregating, or indefinitely caching Spotify Content except as strictly necessary to operate an SDA. Local caching is strictly limited to: (1) temporary caching of metadata and cover art, or (2) **Conditional Downloads** of sound recordings — defined as **time-limited offline syncing** — which **must only be available to subscribers to the Spotify Premium Service**. Section V / Data Protection Appendix mandate GDPR/privacy compliance, clear user disclosures, up-to-date data refresh, and full deletion of Spotify Content on termination or prohibition. | Keep Spotify offline strictly **`ApprovalRequired` (BLOCKED)** in `ZeroLog Music S` and `Multi-Gated`. Section IV.3.2 recognizes Conditional Downloads conceptually under the Developer Terms, **but does not grant a public desktop download API or any right to copy files from official Spotify clients**. | 1. Which product, platform, delivery interface, and DRM mechanism (if any) are permitted for third-party Conditional Downloads on desktop (Windows/Linux/macOS) and Android?<br>2. What exact license renewal, expiry window, device limit, revocation, and offline playback reporting specs apply? |
| **`POL-SP-02`** | Spotify | <https://developer.spotify.com/policy> | `2026-12-08` | **Streaming & Application Experience**, **§I (Data/Caching)**, **§III.5 (No Competing/Multi-Service Integration)**, **§III.7 (No Audio Modification/DSP)**, **§III.11 (Non-Replacement)**, **§III (3.13) (No Unauthorized Benchmarking)**, **§III.14 (No AI/ML Training)**, **§VII (Quota Modes)** | Streaming requires Premium (Web Playback SDK excludes mobile-only tiers) and synchronous display of cover art & metadata; prohibits ripping/permanent downloads/DRM bypass; prohibits combining Spotify content with competing services (§III.5), applying local EQ/DSP (§III.7), replacing core Spotify UX without permission (§III.11), unauthorized benchmarking (§III 3.13), and ML/AI training (§III.14). Public scale requires Extended Quota Mode (beyond 5-user Dev Mode). | Maintain separate single-provider **`ZeroLog Music S`** (`edition-spotify-proposal`), disable local DSP/EQ on `PlaybackDomain::Spotify`, enforce `G5` benchmark lock, and require written permission before any live multi-user or offline activation. | 1. Confirm written eligibility of standalone `ZeroLog Music S` under §III.5, §III.11, and Quota Modes (pilot / Extended Quota path).<br>2. Confirm whether any offline playback UI requires specific Spotify attribution/controls beyond standard Design Guidelines. |
| **`POL-SP-03`** | Spotify | <https://developer.spotify.com/compliance-tips> | `2026-12-08` | **Streaming, Attribution, Links & Standalone Content Rules** | Requires clear Spotify attribution with official marks per Branding Guidelines, direct backlinks to corresponding tracks/albums/playlists on the Spotify Service, synchronous cover art/metadata during playback, and prohibits offering Spotify metadata, cover art, or preview clips as a standalone product. | Preserve direct `https://open.spotify.com/...` backlinks and neutral Swiss Console UI with zero copied Spotify trade dress; never expose Spotify metadata or audio in standalone offline exports. | Confirm mandatory attribution and backlink display requirements while a device is temporarily offline (where external link navigation is unavailable). |
| **`POL-SP-04`** | Spotify | <https://github.com/spotify/ios-sdk> *(and Android App Remote SDK docs)* | `2026-12-08` | **App Remote SDK Architecture & Offline Support** | **Mobile-only (iOS & Android); NO desktop App Remote SDK exists.** App Remote SDK acts as a lightweight controller delegating audio streaming, networking, relinking, and **offline caching/playback** entirely to the installed official Spotify mobile app. Offline auth/reconnection works only when the official Spotify app is installed, the user authenticated online previously, the device has been offline `<= 24 hours`, and exact same `client ID`, `redirect URI`, and `scopes` are used. Web API calls remain online-only. | Classify App Remote SDK strictly as a potential future **`ProviderManagedOffline`** complementary mobile route (currently **`ApprovalRequired`** until SDK eligibility, platform permissions, and product approval are confirmed). **NEVER** treat App Remote as an API for downloading tracks into ZeroLog's vault, and **NEVER** claim desktop parity. | 1. Is `ZeroLog Music S` eligible to use Android/iOS App Remote SDK for provider-managed offline control?<br>2. Does Spotify offer any equivalent provider-managed local playback bridge on Windows/Linux/macOS desktop? |
| **`POL-YT-01`** | YouTube / YouTube Music | <https://developers.google.com/youtube/terms/developer-policies> | `2026-12-08` | **Section III.E.1** (*Handling YouTube Data and Content — Caching, Storage & Offline Playback*), **Player Integrity / Audio-Video Separation**, **Undocumented Services**, **§III.E.4 (30-Day Data Freshness)** | Explicitly prohibits API clients from **"download[ing], import[ing], backup, cach[ing], or stor[ing] copies of YouTube audiovisual content without YouTube's prior written approval"** and explicitly prohibits **"mak[ing] content available for offline playback"**. Also prohibits separating/isolating audio from video, background playback via standard API clients, and using/reverse-engineering undocumented services (e.g., InnerTube). | Keep YouTube Music offline strictly **`ApprovalRequired` (BLOCKED)** in `ZeroLog Music Y` and `Multi-Gated`. Require an explicit partner arrangement or written exception covering **BOTH audiovisual storage AND offline playback** (plus any audio-only/background rights needed). **Written approval to cache alone is insufficient.** | 1. Is a partner interface or written III.E.1 exception available for eligible YouTube Music Premium subscribers covering **both storage and offline playback**?<br>2. What platforms, auth, DRM, subscription verification, offline licensing, audio-only/background rules, playback/ad reporting, and partner review steps apply? |
| **`POL-YT-02`** | YouTube / YouTube Music | <https://www.youtube.com/t/terms> | `2026-12-08` | **Permissions and Restrictions** | Permits personal, non-commercial listening/viewing only; prohibits accessing, reproducing, **downloading**, distributing, altering, or otherwise using Service or Content *"except: (a) as expressly authorized by the Service; or (b) with prior written permission of YouTube and, if applicable, the respective rights holders."* | Reaffirms that **YouTube Premium** authorizes offline downloads solely inside official YouTube/YouTube Music apps — never via unauthorized third-party clients, stream extractors, or local vault caching. | Confirm whether any partner exception requires separate rights-holder clearance or is covered under Google/YouTube's partner licensing framework. |
| **`POL-YT-03`** | YouTube / YouTube Music | <https://support.google.com/youtube/contact/yt_api_form> | `2026-12-08` | **YouTube API Services — Audit and Quota Extension Form** | Official portal for submitting Google Cloud Project IDs for initial YouTube API Services compliance audits, daily quota extensions above the default `10,000` units/day, periodic re-audits, and subsequent quota increases. Requires accurate operator identity and full use-case disclosures. | Record as the official compliance/quota submission portal alongside direct YouTube Music partnership outreach (`ytmusic-support@google.com` / verified correspondence thread). Verify applicability before filing: standard quota extensions do **not** automatically confer III.E.1 offline storage/playback exceptions. | Verify whether III.E.1 offline playback exceptions are routed via a separate YouTube Music Product/Platform Partnerships intake rather than `yt_api_form`. |

---

## 2. Complete Provider Offline Capability Matrix

| Origin / Provider | Editions Included | Current `OfflineCapability` | Uses ZeroLog `ZLOF` v1 Vault? | Playable Without Cloud Account? | Current Engineering Status (`2026-12-08`) | Exact Scope & Blocking Condition |
| --- | --- | :---: | :---: | :---: | :---: | --- |
| **User-Owned Local Files** (`FLAC`, `MP3`, `AAC/M4A`, `OGG/Vorbis`, `WAV`) | All 4 editions (`core`, `youtube-proposal`, `spotify-proposal`, `multi-gated`) | **`LocalOnly`** | Optional *(native local files play directly from user folders; optional local vault import for owner-authorized local assets)* | **Yes** | **`IMPLEMENTED` (Direct Local)** / **`SPECIFIED` (Local Vault O1–O2)** | Unrestricted user-owned media; never deleted by provider logout or vault purge. |
| **Synthetic Offline Demo Fixtures** *(generated sine/chirp PCM/FLAC/OGG + `SyntheticEntitlementAuthority`)* | Internal / test / `--features offline-synthetic-demo` builds ONLY | **`LocalOnly`** *(labelled `Synthetic Demo — Simulated Licence`)* | **Yes** (`ZLOF` v1 AES-256-GCM streaming container) | **Yes** | **`SPECIFIED` (`O1`–`O2` implementation target)** | Provider-independent test/demo corpus ONLY. Strictly rejects live Spotify/YouTube IDs; never presented as live provider downloads. |
| **Self-Hosted User Servers** (`OpenSubsonic/Navidrome`, `Jellyfin`, `Plex`) | `core`, `multi-gated` | **`Unsupported`** *(v1 offline addendum; future local-vault opt-in only per user server policy)* | No *(out of current O1–O4 scope; online streaming active)* | N/A *(user server auth)* | **`OUT OF SCOPE (CURRENT ADDENDUM)`** | Remains online user-server streaming; no unverified offline sync claimed. |
| **Public Internet Radio** (`SRG SSR`, `FluxFM`, `SomaFM`) | `core`, `multi-gated` | **`Unsupported`** | **No** | Yes *(streaming only)* | **`PASS` (Hard Blocked from Offline)** | Live broadcasts (`allows_audio_cache == false` in `crates/core/src/policy.rs:57`); download actions hidden. |
| **Bandcamp** | `core`, `multi-gated` | **`Unsupported`** | **No** | Yes *(external link)* | **`PASS` (ExternalLink Only)** | Users download their own purchased files via Bandcamp directly and play them as **Local Files**. |
| **Spotify — Desktop (`ZeroLog Music S` Windows/Linux/macOS)** | `spotify-proposal`, `multi-gated` | **`ApprovalRequired`** | **No (Prohibited)** | No | **`PROVIDER APPROVAL REQUIRED` (`O5-S`, `G4`)** | Developer Terms IV.3.2 recognizes Premium Conditional Downloads, but no public desktop download API or permission to copy official Spotify cache files exists. UI shows non-actionable blocked state. |
| **Spotify — Mobile (`iOS` / `Android` App Remote SDK Complementary Path)** | Future mobile `Music S` evaluation | **`ApprovalRequired`** *(target: `ProviderManagedOffline` if authorized)* | **No (Provider-Managed Only)** | No *(official Spotify app + `<= 24h` offline auth rule)* | **`PROVIDER APPROVAL REQUIRED` (`O5-S`)** | Delegates caching/playback to installed official Spotify app; never copies bytes into ZeroLog vault; requires platform/SDK/product eligibility confirmation. No desktop equivalent. |
| **YouTube Music (`ZeroLog Music Y` Desktop & Android 16)** | `youtube-proposal`, `multi-gated` | **`ApprovalRequired`** | **No (Prohibited)** | No | **`PROVIDER APPROVAL REQUIRED` (`O5-Y`, `G4`)** | YouTube API Developer Policies III.E.1 explicitly prohibit both storing audiovisual copies AND offline playback without prior written approval. YouTube Premium does not grant third-party client rights. |
| **Other Commercial Providers** (`Apple Music`, `TIDAL`, `SoundCloud`, `Deezer`, `Qobuz`, `Amazon Music`) | `multi-gated` | **`ApprovalRequired`** / **`Unsupported`** | **No (Prohibited)** | No | **`BLOCKED` (`CMP-OTH-01`)** | All 6 remain fail-closed (`Blocked` / `RequiresApproval`), zero network calls, zero offline functionality. |

---

## 3. Fail-Closed Governance & Documentary Approval Registry Contract

### 3.1 Absolute Prohibition on Informal Activation
- **No Flag / Config / Env Bypass:** Setting an environment variable, editing `desktop_prefs.json`, compiling with debug assertions, or pasting a user-owned OAuth Client ID MUST NEVER enable Spotify or YouTube Music offline downloads.
- **No Auto-Enablement on Email Reply:** Receiving an automated acknowledgement, ticket number, forwarding confirmation, or informal email reply from Spotify or Google MUST NEVER flip any status in `policy/approval-registry.json` or activate code paths. Every provider response MUST be classified by the orchestrator and reviewed in full by the Owner (**Gian-Luca Luongo**) against the written legal/technical terms before any activation PR is created.
- **Per-Provider Independence:** Spotify (`O5-S`) and YouTube Music (`O5-Y`) approvals are completely independent. If one provider declines or remains silent, its offline route stays `ApprovalRequired` (or transitions to `Unsupported` / `Revoked`), while Local/Synthetic features and the other provider's inquiry continue unaffected.

### 3.2 Documentary Approval Registry Schema (Required Before `PartnerOfflineApproved` / `ProviderManagedOffline`)

When — and **only** when — explicit written authorization is received and reviewed by the Owner, an additive offline entry in [`policy/approval-registry.json`](../../policy/approval-registry.json) MUST record every field below before any adapter code may be enabled:

```json
{
  "id": "CMP-OFF-SP-01",
  "provider": "spotify",
  "category": "offline_playback_authorization",
  "offline_capability": "ApprovalRequired",
  "documentary_evidence": {
    "authorization_id": null,
    "issuing_entity": "Spotify AB / Spotify Developer Relations",
    "written_instrument_ref": "PENDING — NO WRITTEN AUTHORIZATION GRANTED",
    "effective_date": null,
    "expiration_date": null,
    "owner_legal_review_by": null,
    "owner_review_date": null
  },
  "approved_scope": {
    "product_edition": "edition-spotify-proposal (ZeroLog Music S)",
    "platforms_os": [],
    "sdk_or_interface": null,
    "sdk_version_pinned": null,
    "territories": [],
    "granted_rights": {
      "storage_permitted": false,
      "offline_playback_permitted": false,
      "audio_only_background_permitted": false,
      "playlist_auto_refresh_permitted": false
    },
    "license_lifecycle": {
      "subscription_tier_required": "Spotify Premium (verified by provider authority)",
      "expiry_and_grace_spec": "MUST come from written provider spec — zero hardcoded defaults",
      "device_limit_spec": "TBD by provider spec",
      "clock_trust_spec": "TBD by provider spec"
    },
    "storage_and_drm": {
      "mandated_drm": "TBD by provider spec",
      "provider_managed_store_required": true,
      "zerolog_supplementary_encryption_permitted": false
    },
    "playback_reporting_requirements": "TBD by provider spec — must never be blocked or fabricated",
    "revocation_and_termination_sla": "Immediate playback denial & provider-mandated cleanup on logout/revocation/termination"
  },
  "status": "BLOCKED",
  "review_date": "2026-12-08"
}
```

*(An analogous entry `CMP-OFF-YT-01` applies to YouTube Music, explicitly requiring **both** `storage_permitted: true` **and** `offline_playback_permitted: true` — plus `audio_only_background_permitted` where applicable — before `O5-Y` can be satisfied.)*

---

## 4. Alignment with Partnership Outreach (Section 12 of Owner Directive)

- **YouTube Music Inquiry Scope:** Requests guidance on whether a supported partner interface or written III.E.1 exception covering **both storage and offline playback** (plus supported platforms, authentication, DRM, subscription verification, offline licensing, playback reporting, and partner review process) can be made available for `ZeroLog Music Y`.
- **Spotify Inquiry Scope:** Explicitly acknowledges that Developer Terms IV.3.2 Conditional Downloads does **not** itself establish third-party desktop download rights, asks which supported implementation (if any) is available for `ZeroLog Music S` (including any approved SDK/partner interface or provider-managed offline playback approach), and confirms ZeroLog will not activate independent Spotify downloads without written authorization.
- **No Unverified Claims:** Neither outreach message may claim that provider offline playback already works, that approval exists, or cite unverified comparative performance numbers.
