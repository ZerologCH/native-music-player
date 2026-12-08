# ZeroLog Music — Transfer Compliance, Policy & Security Analysis (`docs/transfer/COMPLIANCE.md`)

**Review & Verification Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Native Import & Export Addendum)  
**Owner / Maintainer:** ZeroLog (`info@zerolog.ch`)  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`CAPABILITIES.md`](CAPABILITIES.md) · [`USER_GUIDE.md`](USER_GUIDE.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) · [`policy/approval-registry.json`](../../policy/approval-registry.json) · [`PRIVACY.md`](../../PRIVACY.md) · [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md)

> ### Legal & Non-Fabrication Notice
> This document is an **engineering policy analysis and compliance audit record** verified against official provider documentation on **2026-12-08**. It is **not** formal legal advice and **not** a third-party certification or provider endorsement. Code-level compliance with a provider clause never substitutes for required external **written provider permissions, OAuth app verification, Extended Quota Mode approval, or YouTube API Services Audit** — all of which remain explicitly **`BLOCKED`** under Gate `G4` and Gate `T5`.

---

## 1. Spotify Developer Policy & Terms Analysis (Verified 2026-12-08)

### 1.1 Official Spotify References
- **Spotify Developer Policy:** <https://developer.spotify.com/policy>
- **Spotify Developer Terms:** <https://developer.spotify.com/terms>
- **Spotify Compliance Tips:** <https://developer.spotify.com/compliance-tips>
- **Spotify Quota Modes (Development Mode & Extended Quota Mode):** <https://developer.spotify.com/documentation/web-api/concepts/quota-modes>
- **Spotify Web API Reference & 2026 Changelog:** <https://developer.spotify.com/documentation/web-api> · <https://developer.spotify.com/documentation/web-api/references/changes> · <https://developer.spotify.com/blog>
- **Spotify Authorization Code with PKCE & Redirect URI Rules:** <https://developer.spotify.com/documentation/web-api/tutorials/code-pkce-flow> · <https://developer.spotify.com/documentation/web-api/concepts/redirect_uri>
- **Spotify Design & Branding Guidelines:** <https://developer.spotify.com/documentation/design>

### 1.2 Balancing Policy §III.9 (Data Portability Allowance) Against Adjacent Restrictions

Spotify Developer Policy **Section III.9** prohibits building a Spotify Developer Application (SDA) that transfers Spotify data to another service, **except** for the specific purpose of enabling an individual user to transfer **their own personal data or the metadata of the user's playlists** to another service.

ZeroLog Music treats §III.9 as a **narrow, user-initiated portability allowance — never a blanket waiver of the rest of the Spotify Developer Policy**. Every adjacent clause is explicitly balanced and enforced in code and packaging:

| Spotify Policy / Terms Clause | Core Restriction | How ZeroLog Balances §III.9 Against This Clause | Current Gate Status |
| --- | --- | --- | :---: |
| **Policy §III.9** *(Data Transfer Exception)* | Prohibits transferring Spotify data to another service **except** user-initiated transfer of the user's own personal data or playlist metadata. | Every transfer is strictly user-initiated, limited to minimal playlist/library metadata (`LibraryExport` v1.0.0: title, artist, album, duration, ISRC, provider ID/URL), and processed 100% locally on the user's device with zero ZeroLog cloud aggregation. | Code design aligned; live multi-user review **`BLOCKED`** (`G4`/`T5`) |
| **Policy §III.5** *(No Competing Streaming Service Integration)* | Prohibits creating a product or service integrated with streams or content from another streaming service. | §III.9 does **not** permit a combined multi-service streaming player. ZeroLog therefore ships **two independently installable single-provider streaming apps** — **ZeroLog Music S** (Spotify streaming only, compiled with `spotify-standalone`) and **ZeroLog Music Y** (YouTube Music streaming only, compiled with `youtube-standalone`) — with zero shared playback engine and zero merged listening queue. Even for a transfer-only portability peer inside `ZeroLog Music S`, **written Spotify confirmation** is required before unblocking live multi-user direct transfer. | Compile-time playback separation implemented; written Spotify §III.5/§III.9 confirmation **`BLOCKED`** (`G4`/`T5`) |
| **Policy §III.11** *(Independent Value / No Replicating Core UX)* | Prohibits mimicking, replicating, or replacing a core Spotify experience without prior written permission; products must add independent value. | Native offline backup (`LibraryExport` JSON/CSV/M3U8), lossless library portability, and user-controlled metadata transfer add independent portability value outside Spotify's core playback shell — **but** written Spotify approval remains mandatory for `ZeroLog Music S` streaming + transfer distribution. | **`BLOCKED`** (`G4`/`T5`) |
| **Policy §III.13** *(No Content Analysis, Profiling or Benchmarking)* | Prohibits analyzing Spotify content or the Spotify Service (no audio analysis, derived listenership metrics, user profiling, or unapproved benchmarking). | The matching engine reads strictly the user's own track metadata transiently on-device to execute an explicit user transfer — zero audio analysis, zero user profiling, zero cross-user aggregation, and zero competitor benchmarking (Gate `G5` remains hard-locked until written Spotify permission). | Code/harness lock **`PASS`**; benchmarking permission **`BLOCKED`** (`G5`) |
| **Policy §III.14** *(No ML / AI Training or Ingestion)* | Prohibits ingesting Spotify content or metadata into machine learning or AI models. | ZeroLog's matching engine (`transfer-core`) is **100% deterministic algorithmic logic** (exact ISRC, Unicode NFKC normalization, inverted token index, Jaro-Winkler/Jaccard scoring, explicit version-tag rules). **Zero ML, zero embeddings, zero LLMs, zero model training.** | **`PASS`** *(by architecture)* |
| **Developer Terms §IV & §V** *(No Audio Caching, No Indefinite DB, Mandatory Deletion)* | Prohibits audio stream capture/caching, scraping (`sp_dc`), building indefinite Spotify metadata databases, and retaining data after disconnect. | `transfer-spotify` has zero dependency on `nmp-audio` or audio streams; `LibraryExport` rejects media stream URLs and binary cover data URIs (`schema.rs`); app-managed temporary transfer journals/caches purge automatically and **immediately on Disconnect or HTTP `401`**. | Code contract defined; live purge verification **`NOT TESTED`** (`T3`/`T5`) |

### 1.3 Spotify Development Mode (5 Users) vs. Extended Quota Mode (250,000 MAU) & 2026 API Updates

Verified against official Spotify policy and 2026 changelogs (<https://developer.spotify.com/documentation/web-api/concepts/quota-modes>, <https://developer.spotify.com/documentation/web-api/references/changes>):

1. **Development Mode Hard Limits (Effective Feb 2026):**
   - Strictly limited to **5 manually allowlisted users** per Client ID.
   - Developer account owner MUST maintain an active **Spotify Premium** subscription (lapsing breaks API access).
   - Tightened endpoint surface: mandatory use of **`POST /v1/me/playlists`**, **`/v1/playlists/{id}/items`** (replacing deprecated `/tracks`), and unified **`/v1/me/library`** / **`/v1/me/library/contains`** URI endpoints (replacing removed entity-specific `/me/tracks`, `/me/albums`, `/me/following` mutation routes); `GET /v1/search` capped at **`limit <= 10`**.
   - Refresh tokens carry a **6-month** lifetime (June 2026 update), handled via single-retry `RefreshTokenOnce` + clean re-auth prompt.
2. **Extended Quota Mode Eligibility:**
   - Public multi-user distribution requires formal **Extended Quota Mode** review and approval.
   - Spotify's eligibility criteria target **registered business entities** operating a **launched commercial/organizational service** meeting substantial active-usage thresholds (**`>= 250,000 MAU`**) and passing strict Policy review.
   - **Zero Evasion Rule:** ZeroLog Music **never** pools Client IDs, rotates keys, embeds a shared secret, or instructs users to circumvent Spotify quota modes (`COMPILED_SPOTIFY_CLIENT_ID = None` by default). Public multi-user live Spotify transfers remain strictly **`BLOCKED`** under Gate `G4` / `T5`.

---

## 2. Google / YouTube API Services & Google Data Portability API Analysis (Verified 2026-12-08)

### 2.1 Official Google & YouTube References
- **YouTube API Services Terms of Service:** <https://developers.google.com/youtube/terms/api-services-terms-of-service>
- **YouTube API Services Developer Policies:** <https://developers.google.com/youtube/terms/developer-policies>
- **Complying with YouTube's Developer Policies (Policy Guide):** <https://developers.google.com/youtube/terms/developer-policies-guide>
- **YouTube Data API v3 Overview & Quota Cost Calculator:** <https://developers.google.com/youtube/v3> · <https://developers.google.com/youtube/v3/determine_quota_cost>
- **YouTube Data API v3 Write Methods:** <https://developers.google.com/youtube/v3/docs/playlists/insert> · <https://developers.google.com/youtube/v3/docs/playlistItems/insert> · <https://developers.google.com/youtube/v3/docs/videos/rate>
- **Google OAuth 2.0 for Mobile & Desktop Apps:** <https://developers.google.com/identity/protocols/oauth2/native-app>
- **Google API Services User Data Policy (Including Limited Use):** <https://developers.google.com/terms/api-services-user-data-policy>
- **Google Data Portability API Documentation & YouTube Schema:** <https://developers.google.com/data-portability> · <https://developers.google.com/data-portability/reference/youtube>
- **Google Data Portability API User Data & Developer Policy:** <https://developers.google.com/data-portability/policy>
- **Google Takeout (User Self-Export):** <https://takeout.google.com/>

### 2.2 YouTube API Services Developer Policies & OAuth Constraints

1. **Official Documented Endpoints Only (Zero Extractors / Zero Cookies):**
   - `transfer-youtube` calls exclusively official YouTube Data API v3 endpoints (`playlists.list`, `playlists.insert`, `playlistItems.list`, `playlistItems.insert`, `videos.list`, `videos.rate`, budgeted `search.list`).
   - Undocumented InnerTube (`WEB_REMIX`), `ytmusicapi`, `Piped`, `yt-dlp`, embedded WebView Google sign-in, `; wv` User-Agent stripping, and `SAPISID` cookie capture are **permanently banned** across the entire codebase (`CMP-EXT-01`, `CMP-YT-01`, `CMP-YT-02`).
2. **Quota Honesty & Audit Requirement:**
   - Default Google Cloud projects receive `10,000` units/day (`playlists.insert` = 50, `playlistItems.insert` = 50, `videos.rate` = 50) plus the dedicated `100` calls/day `search.list` bucket (June 2026 split; classic model 100 units/call).
   - ZeroLog strictly prohibits multi-project quota splitting or automated account rotation to evade daily quotas. Scaling beyond default quotas requires completing the **YouTube API Services Audit and Quota Extension** process (Gate `G4` / `T5`).
3. **Google OAuth Verification & No-Cloud `client_secret` Constraint:**
   - Both `https://www.googleapis.com/auth/youtube.readonly` (export) and `https://www.googleapis.com/auth/youtube` (write/import) are sensitive scopes requiring formal **Google OAuth consent screen verification** before public multi-user release (Testing mode caps test users and expires refresh tokens after 7 days).
   - Per [`ADR-002`](../adr/ADR-002-youtube-music.md), **no confidential Google `client_secret` may be embedded inside distributed MIT desktop binaries**. Public OAuth client architecture requires explicit maintainer resolution prior to unblocking Gate `G4` / `T5`.
4. **30-Calendar-Day Freshness & Deletion Ceiling (§III.E.4):**
   - Authorized and non-authorized YouTube API data cached by the app must be refreshed or deleted within **30 calendar days** — and deleted immediately upon token revocation or user Disconnect. ZeroLog caps app-managed temporary transfer metadata caches far below this ceiling (`<= 24 hours` metadata cache; `<= 7 days` paused journal auto-expiry; immediate purge on Disconnect or `401`).

### 2.3 Google API Services User Data Policy — Limited Use Commitment

> **Mandatory Limited Use Disclosure:** ZeroLog Music's use and transfer to any other app of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy) (and, where applicable, the [Google Data Portability API User Data and Developer Policy](https://developers.google.com/data-portability/policy)), including the **Limited Use** requirements.

Concretely, for every transfer operation:
- **Purpose Limitation:** Google/YouTube API data is processed solely on the user's device to execute the specific export, backup, or transfer explicitly requested by the user.
- **Zero Prohibited Uses:** ZeroLog NEVER transmits Google user data to ZeroLog servers or third-party brokers, NEVER sells or monetizes it, NEVER uses it for advertising or creditworthiness, NEVER uses it to train generalized AI/ML models, and NEVER allows human inspection (there is no ZeroLog backend).
- **Explicit User-Directed Transfer:** Transferring playlist metadata to a local file or another service occurs **only** when explicitly initiated and confirmed by the user in the guided 7-step flow.

### 2.4 Google Data Portability API Specific Policy & Regional Gates

Where `transfer-youtube` offers optional Google Data Portability API export (`portabilityArchive.initiate` for `dataportability.youtube.{public,private,unlisted}_playlists`):

1. **Policy Precedence:** The [Google Data Portability API User Data and Developer Policy](https://developers.google.com/data-portability/policy) governs and takes precedence over general Google API terms on any conflict.
2. **Regional & Age Eligibility:** Primarily available for eligible **adult (`18+`) users in the European Economic Area (EEA)** under DMA portability rules. Non-EEA regions (including Switzerland `CH` unless explicitly listed by Google's live country availability table) MUST NOT be assumed eligible; ineligible accounts degrade cleanly to offline **Google Takeout** import (`https://takeout.google.com/`).
3. **Mandatory App Verification (`BLOCKED` until granted):** Requires passing Google's Data Portability verification workflow: brand/developer identity verification, approved portability use-case description, live end-to-end OAuth consent & processing demo video, compliant live privacy policy URL (`https://zerolog.ch/music-player/privacy`), and any required security assessment.

---

## 3. Data Retention & Deletion Boundaries: User-Owned Export Files vs. App-Managed Temporary Data

A critical compliance boundary separates **files explicitly exported by the user onto their own filesystem** from **temporary operational state managed by ZeroLog**:

| Data Category | Examples & Storage Location | Owner & Control | Secrets Allowed? | Retention & Deletion Policy |
| --- | --- | --- | :---: | --- |
| **User-Owned Export Files** | `my-library.json` (`LibraryExport` v1.0.0), `playlists.csv`, `favorites.m3u8` written to a user-chosen path via the OS Save File dialog (e.g., `~/Documents/` or `Downloads/`), plus user-downloaded Google Takeout ZIPs. | **End User** | **NO** (`schema.rs` enforces `assert_no_secrets_in_text` before writing; zero tokens, cookies, stream URLs, or binary artwork). | User exercises their personal data portability right (GDPR / Spotify §III.9 / Google Takeout). The user owns, backs up, moves, or deletes these files directly via their OS. ZeroLog does **not** track or retroactively delete user-saved files outside its app directory. |
| **App-Managed Temporary Transfer Journals** | `<app_data_dir>/transfer_journals/<job_id>.json` (`0o600` Unix; Android `getFilesDir()` with `android:allowBackup="false"`). | **ZeroLog App** *(isolated per S / Y / Core edition)* | **NO** (strictly verified by `assert_no_secrets_in_text` prior to atomic `temp -> fsync -> rename`). | Retained solely to enable crash-safe pause/resume and reconcile-before-retry. **Auto-purged** after short retention ceiling (default `7 days` after completion/inactivity; always `< 30 days` for YouTube compliance). **Immediately wiped** on one-click **"Purge Transfer History"** OR on provider **Disconnect** / **HTTP `401`** token revocation. |
| **App-Managed Temporary API Pagination / Matching Caches** | Transient in-memory candidate index, `ETag` cache, or temporary Data Portability archive staging buffer. | **ZeroLog App** | **NO** | Held in RAM whenever possible; dropped immediately when matching or job completes or when the Transfer view closes. Any temporary Data Portability archive staging file uses `0o600` app-private storage and is **unlinked immediately** upon conversion, cancellation, completion, or Disconnect. Commercial API metadata cache TTL is hard-capped at `<= 24 hours` (Spotify) and strictly `< 30 days` (YouTube, default `<= 24 hours`). |
| **OAuth Credentials** | Windows Credential Manager, Linux Secret Service (`keyring` 3.6), Android Keystore `AES-256-GCM` (`sec_<key>.enc`). | **OS Credential Store** | Encrypted tokens only (RAM-only if keyring unavailable; zero plaintext disk fallback) | Scoped strictly per app (`ch.zerolog.music.{core,s,y}`) and `(provider, account)`. Wrapped in `nmp-auth::SecretString` (`[REDACTED]` in logs, zeroized on drop). Immediately deleted on **Disconnect** or **HTTP `401`**. |

---

## 4. Security & Input-Hardening Mitigations (CSV Injection, Archive Bombs & Path Safety)

The Transfer Addendum extends ZeroLog's seven-category threat model ([`docs/THREAT_MODEL.md`](../THREAT_MODEL.md)) with dedicated controls for untrusted metadata exports and user-supplied archive imports:

### 4.1 CSV Formula Injection (OWASP Mitigation)
- **Official Security Reference:** OWASP CSV Injection — <https://owasp.org/www-community/attacks/CSV_Injection> (verified 2026-12-08).
- **Threat:** Malicious or incidental track/playlist/artist metadata starting with formula trigger characters (`=`, `+`, `-`, `@`, horizontal tab `0x09`, carriage return `0x0D`, line feed `0x0A`, or locale-specific full-width equivalents `＝`, `＋`, `－`, `＠`) can trigger spreadsheet formula evaluation, data exfiltration (`HYPERLINK`, `WEBSERVICE`), or DDE command execution when opened in Excel, LibreOffice Calc, or Google Sheets.
- **Mandatory ZeroLog Control (`transfer-formats`):**
  1. **Default Neutralization on Export:** Every CSV field is trimmed-checked (including after leading ASCII/Unicode whitespace and across embedded newlines) against all formula-trigger characters (`=`, `+`, `-`, `@`, `\t`, `\r`, `\n`, `＝`, `＋`, `－`, `＠`). Any matching value is prefixed with a single quote (`'`) AND properly RFC 4180 double-quoted with internal `"` escaped as `""` (e.g., `=SUM(A1:A2)` -> `"'=SUM(A1:A2)"`).
  2. **Embedded Control-Char Rejection:** NUL bytes (`0x00`) and non-printable control characters (`< 0x20` except `\t`/`\r`/`\n`, plus `0x7F`) are rejected by `schema.rs` validation.
  3. **Lossless Alternative:** Because spreadsheet-safe prefixing alters leading trigger characters (e.g., artist/album names literally beginning with `+` or `=`), ZeroLog clearly guides users to **Canonical JSON (`LibraryExport` v1.0.0)** for 100% lossless backups and round-trip re-imports ([`USER_GUIDE.md`](USER_GUIDE.md)).

### 4.2 Archive, File & Parser Security (Google Takeout ZIP, M3U8, JSON, CSV)

| Attack Vector | Target Format | Mandatory Mitigation (`transfer-formats` & `transfer-core`) |
| --- | --- | --- |
| **ZIP-Slip / Path Traversal** | Google Takeout `.zip` archives | Never extract archives directly to disk with raw entry paths. Reject any ZIP entry containing `..`, leading `/` or `\`, Windows drive prefixes (`C:`), UNC paths (`\\server\share`), NUL/control bytes, or symlink/device file types (`unix_mode` check). Parse allowed `.csv` / `.json` entries in-memory through bounded readers. |
| **Zip-Bomb / Decompression DoS** | Google Takeout `.zip` archives | Enforce hard streaming decompression ceilings: max entry count (`<= 2,000`), max single decompressed entry size (`<= 32 MiB`), max cumulative decompressed bytes (`<= 128 MiB`), and compression-ratio circuit breaker (abort if expansion ratio exceeds `100:1` beyond `1 MiB` read). |
| **Oversized / Deeply Nested Payloads** | JSON / CSV / M3U8 | Enforce hard input file-size limits, JSON recursion depth limit, `MAX_FIELD_LEN = 4_096` bytes (`schema.rs`), strict UTF-8 decoding (stripping optional UTF-8 BOM `\u{feff}`), and bounded row/track counts. |
| **M3U8 Path Traversal, UNC NTLM Leak & SSRF** | Extended `.m3u8` | Reuse `nmp-core::playlist_io::validate_local_playlist_path()` (rejects `..` escapes, UNC `\\...`, NUL bytes) and `validate_remote_audio_url()` (allows only `http(s)://`, blocks `file://`, `user:pass@`, loopback, RFC 1918, link-local `169.254.0.0/16`, ULA, and IPv4-mapped IPv6). |
| **Credential Leakage into Exports or Journals** | JSON / CSV / Journals | Every `LibraryExport` and atomic journal write passes `assert_no_secrets_in_text()` blocking Bearer tokens, Google `ya29.` tokens, `SAPISID`/`sp_dc` cookies, `access_token`/`refresh_token`/`client_secret`, and embedded `data:` media URIs (`TransferError::SecretLeakDetected`). |
| **Transport & External Link Safety** | `transfer-spotify`, `transfer-youtube` | Pure-Rust `reqwest` + `rustls-tls` with certificate/hostname verification permanently enabled; strict timeouts; zero shell execution (`cmd /c`, `sh -c`, PowerShell) for opening files or external URLs. |

---

## 5. P1 / P2 Provider Compliance Gate Summary

Per [`CAPABILITIES.md`](CAPABILITIES.md) §2.3 and `docs/adr/`:

- **Apple Music (P1 — [`ADR-004`](../adr/ADR-004-apple-music.md)):** `NOT IMPLEMENTED` / `BLOCKED` (Apple Developer Program enrollment + `.p8` ES256 private key vs. No-Cloud architectural resolution required).
- **Deezer (P1 — [`ADR-007`](../adr/ADR-007-deezer.md)):** `NOT IMPLEMENTED` / `BLOCKED` (new public API app registrations closed; formal Partner agreement required; zero `arl` cookie scraping).
- **TIDAL (P2 — [`ADR-005`](../adr/ADR-005-tidal.md)):** `NOT IMPLEMENTED` / `BLOCKED` (developer registration + no-secret OAuth 2.1 PKCE check + partner/use-case approval required).
- **Amazon Music (P2 — [`ADR-009`](../adr/ADR-009-amazon-music.md)):** `NOT IMPLEMENTED` / `BLOCKED` (Amazon Music Business Development approval & LWA Web API v2 contract required).
