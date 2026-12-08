# ZeroLog Music — Transfer Capabilities Matrix (`docs/transfer/CAPABILITIES.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Native Import & Export Addendum)  
**Owner / Maintainer:** ZeroLog (`info@zerolog.ch`)  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`COMPLIANCE.md`](COMPLIANCE.md) · [`USER_GUIDE.md`](USER_GUIDE.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)

> ### Truthfulness & Anti-Deception Rules (Non-Negotiable)
> 1. **Local File Fallback != Direct Migration:** Offering an offline JSON/CSV/M3U8 or Google Takeout file workflow does **NOT** make a blocked live provider route `PASS`. Blocked direct API routes remain explicitly marked **`BLOCKED`** until external provider permissions, OAuth verification, and quota approvals pass under Gate `G4` / `T5`.
> 2. **Liked Songs Are Never Silently Faked as an Ordinary Playlist:** `liked_tracks` is a distinct canonical data type in `LibraryExport` v1.0.0. If a format or provider does not support native Liked Songs reads/writes (or write access is blocked), ZeroLog reports **`UNSUPPORTED`** or **`BLOCKED`** — it **never** silently writes Liked Songs into a generic playlist without explicit user opt-in and unmistakable backup labeling.
> 3. **Zero Fabricated Approvals or Quotas:** Every endpoint, quota unit cost, and policy constraint below reflects official documentation verified on **2026-12-08**.

---

## 1. Status Legend

Every cell in the capability matrices distinguishes **technical/API feasibility** from **current release-gate verification**:

| Status Badge | Exact Meaning |
| --- | --- |
| **`OFFLINE_TARGET (Pending T1/T2)`** | 100% local/offline route requiring zero third-party OAuth, zero API quota, and zero external provider approval. Currently in Addendum implementation; advances to `PASS` only after Gate `T1`–`T4` automated tests pass. |
| **`BLOCKED (External Gate G4/T5)`** | Official documented API exists, **but** public multi-user direct migration is **blocked** pending external provider OAuth verification, Extended Quota Mode, YouTube API Audit, Data Portability verification, or written policy review. **NEVER reported as `PASS` while `G4`/`T5` is open.** |
| **`UNSUPPORTED_BY_API`** | The provider's documented public API does not offer a compliant endpoint for this data type or direction. ZeroLog does not scrape, reverse-engineer, or fabricate this capability. |
| **`NOT_APPLICABLE`** | Data type or direction does not conceptually apply to this file format or archive-only interface. |
| **`NOT IMPLEMENTED (P1 / P2)`** | Roadmap commercial provider explicitly unimplemented pending API feasibility, No-Cloud secret-key resolution, and written policy/partner review (`ADR-004`, `ADR-005`, `ADR-007`, `ADR-009`). |

---

## 2. Master Per-Provider × Direction × Data-Type Matrix

### 2.1 Offline & User-Owned File Formats (Zero Cloud Account, Zero API Quota)

| Provider / Format | Direction | Playlists (Order + Duplicates) | Liked Songs / Favorites | Saved Albums | Followed Artists | Route Type & Current Gate Status | Notes & Integrity Semantics |
| --- | :---: | --- | --- | --- | --- | --- | --- |
| **Local Canonical JSON** (`LibraryExport` v1.0.0) | **Export (Write)** | Supported (lossless, preserves `occurrence_index`) | Supported (dedicated `liked_tracks[]` array) | Supported (`albums[]`) | Optional minor `1.x` extension (`NOT IMPLEMENTED` in v1.0 core struct; preserved if present) | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | **Recommended lossless backup format.** Zero tokens/cookies/stream URLs (`assert_no_secrets_in_text`). Forward-compatible across `1.x`. |
| **Local Canonical JSON** (`LibraryExport` v1.0.0) | **Import (Read)** | Supported (validated `major == 1`) | Supported (kept distinct from playlists) | Supported | Forward-compatible optional | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | Validates schema major version, max field size (`4,096` bytes), zero control bytes, zero forbidden secret patterns. |
| **Local CSV** (RFC 4180, UTF-8) | **Export (Write)** | Supported (flat table or per-playlist bundle with `playlist_name` column) | Supported **only** with explicit `collection_type=liked_tracks` column or separate `liked_tracks.csv` file | Supported (separate `albums.csv` or explicit type column) | `NOT_APPLICABLE` (unless explicit separate CSV) | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | **OWASP CSV formula neutralization enabled by default** (`'=` / `'+` / `'-` / `'@` prefixing). Human/spreadsheet-safe; use Canonical JSON for strict lossless round-trips. |
| **Local CSV** (RFC 4180, UTF-8) | **Import (Read)** | Supported (column mapping + normalization) | Supported when `collection_type=liked_tracks` or user explicitly selects Liked Songs import | Supported when album schema selected | `NOT_APPLICABLE` | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | Enforces max file/row/field caps; never auto-merges into existing playlists silently. |
| **Local Extended M3U8** (`#EXTM3U` / `#EXTINF`) | **Export (Write)** | Supported (1 `.m3u8` file per playlist, relative/canonical paths or safe HTTPS URLs) | **`NOT_APPLICABLE`** natively *(never silently faked as a normal playlist; user may explicitly export a standalone labeled `Liked_Songs.m3u8`)* | **`NOT_APPLICABLE`** | **`NOT_APPLICABLE`** | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | Reuses `nmp-core::playlist_io` path-traversal & SSRF rules; rejects NUL bytes, UNC `\\...` paths, and unsafe URL schemes. |
| **Local Extended M3U8** (`#EXTM3U` / `#EXTINF`) | **Import (Read)** | Supported (parsed via `nmp-core::playlist_io::parse_m3u`) | **`NOT_APPLICABLE`** natively | **`NOT_APPLICABLE`** | **`NOT_APPLICABLE`** | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | Validates local paths (`validate_local_playlist_path`) and remote URLs (`validate_remote_audio_url` blocking `file://`, loopback, RFC 1918, link-local). |
| **Google Takeout Archive** (`YouTube and YouTube Music` ZIP / Folder) | **Import (Read)** | Supported (reads Takeout playlist CSVs; parses Video IDs + timestamps + playlist metadata) | Supported distinctly where Takeout includes `Liked videos` / music library songs CSVs *(never silently mixed into ordinary playlists)* | Partial / Archive-dependent (parsed where Music Library CSV includes album metadata) | Partial / Archive-dependent (`subscriptions.csv` is YouTube channels, labeled transparently — never faked as YTM-only artists) | **Local File / Offline** — **`OFFLINE_TARGET (Pending T1)`** | **Zero Google OAuth or API quota required.** Hardened ZIP reader blocks ZIP-slip (`../`, absolute/UNC paths, symlinks) and zip-bombs (entry count, single-entry, cumulative-size, compression-ratio limits). Note: Takeout playlist CSVs often contain **Video IDs only** without track titles/artists; offline matching uses available metadata or optional user-approved enrichment. |
| **Google Takeout Archive** | **Export (Write)** | **`NOT_APPLICABLE`** | **`NOT_APPLICABLE`** | **`NOT_APPLICABLE`** | **`NOT_APPLICABLE`** | **Read-Only Archive Format** | Google Takeout archives are generated exclusively by Google at `https://takeout.google.com/`. |

---

### 2.2 Direct Commercial Provider APIs (All Live Multi-User Routes Currently `BLOCKED` Under `G4` / `T5`)

| Provider | Direction | Playlists (Order + Duplicates) | Liked Songs / Favorites | Saved Albums | Followed Artists | Official Endpoints & Scopes (Verified 2026-12-08) | Route Type & Current Gate Status |
| --- | :---: | --- | --- | --- | --- | --- | --- |
| **Spotify Web API v1** *(Feb 2026 API Model)* | **Export (Read)** | Supported by official API (`GET /v1/me/playlists` + `GET /v1/playlists/{playlist_id}/items`) | Supported by official API (`GET /v1/me/tracks`) | Supported by official API (`GET /v1/me/albums`) | Supported by official API (`GET /v1/me/following?type=artist`) | Scopes: `playlist-read-private`, `playlist-read-collaborative` *(optional)*, `user-library-read`, `user-follow-read` *(optional)*. Note: `/playlists/{id}/items` replaces legacy `/tracks` (Feb 2026). | **Direct API Migration** — **`BLOCKED (External Gate G4/T5)`** *(Dev Mode 5-user + Premium cap; Extended Quota 250k MAU + §III.5/§III.9/§III.11 review required)* |
| **Spotify Web API v1** *(Feb 2026 API Model)* | **Import (Write)** | Supported by official API (`POST /v1/me/playlists` with `public: false` default + `POST /v1/playlists/{playlist_id}/items`, max 100 URIs/batch) | Supported by official API (`GET /v1/me/library/contains` + `PUT /v1/me/library` with `spotify:track:...` URIs) | Supported by official API (`GET /v1/me/library/contains` + `PUT /v1/me/library` with `spotify:album:...` URIs) | Supported by official API (`GET /v1/me/library/contains` + `PUT /v1/me/library` with `spotify:artist:...` URIs) | Scopes (opt-in write only): `playlist-modify-private`, `playlist-modify-public` *(only if user chooses public)*, `user-library-modify`, `user-follow-modify` *(optional)*. Uses Feb 2026 `POST /v1/me/playlists` (replacing removed `POST /users/{id}/playlists`), `/items`, and `/me/library` (replacing removed `PUT /me/tracks`, `/me/albums`, `/me/following`). Matching lookup via `GET /v1/search` (`limit <= 10` in Feb 2026 Dev Mode!). | **Direct API Migration** — **`BLOCKED (External Gate G4/T5)`** *(Dev Mode 5-user cap + Extended Quota 250k MAU + written policy confirmation required)* |
| **YouTube Data API v3** | **Export (Read)** | Supported by official API (`playlists.list?mine=true` [1 unit/page] + `playlistItems.list` [1 unit/page]) | Supported with caveat (`videos.list?myRating=like` [1 unit/page] — returns **all** liked YouTube videos, not strictly YTM-only audio) | **`UNSUPPORTED_BY_API`** *(no public YTM Saved Albums endpoint)* | **`UNSUPPORTED_BY_API`** *(YouTube `subscriptions.list` returns general YouTube channels, not YTM Artist Library — never silently mislabeled as Followed Artists)* | Scope: `https://www.googleapis.com/auth/youtube.readonly`. Low read quota cost (`1` unit/page). | **Direct API Migration** — **`BLOCKED (External Gate G4/T5)`** *(Google OAuth verification for `youtube.readonly` + YouTube API Audit required for multi-user release)* |
| **YouTube Data API v3** | **Import (Write)** | Supported by official API, **heavily quota-constrained** (`playlists.insert` = **50 units**, `privacyStatus: "private"` default + `playlistItems.insert` = **50 units/track**) | Supported with strict caveats & high quota cost (`videos.rate?rating=like` = **50 units/track**; affects general YouTube Liked Videos, not YTM-exclusive). **NEVER silently faked as an ordinary playlist** if write scope is absent or user declines! | **`UNSUPPORTED_BY_API`** | **`UNSUPPORTED_BY_API`** *(channel subscriptions != YTM Artist Library)* | Scope (opt-in write only): `https://www.googleapis.com/auth/youtube`. Track resolution via `search.list` (**100 units/call** classic model; **100 calls/day** dedicated bucket under June 2026 split). See §3 quota math below! | **Direct API Migration** — **`BLOCKED (External Gate G4/T5)`** *(Google OAuth verification for write scope `youtube` + YouTube API Services Audit & Quota Extension required)* |
| **Google Data Portability API** | **Export (Read Archive)** | Supported by official API (`portabilityArchive.initiate` with separate calls for `dataportability.youtube.public_playlists`, `private_playlists`, `unlisted_playlists`) | Schema/scope-dependent (`youtube` activity/library archives subject to Google's active Data Portability resource groups; verified dynamically — never assumed) | **`UNSUPPORTED_BY_API`** *(not exposed as structured YTM Saved Albums collection)* | Channel subscriptions only where exposed by resource group (labeled truthfully) | Scopes: `https://www.googleapis.com/auth/dataportability.youtube.{public,private,unlisted}_playlists`. **Region-gated (EEA / DMA eligible regions)** & **18+ accounts only** (non-EEA regions including Switzerland `CH` must check Google's live country availability list and fall back cleanly to Google Takeout). | **Portability Archive API** — **`BLOCKED (External Gate G4/T5)`** *(Region-gated + mandatory Google Data Portability App Verification: brand, use case, demo video, security review)* |
| **Google Data Portability API** | **Import (Write)** | **`UNSUPPORTED_BY_API`** *(read/export archive API only)* | **`UNSUPPORTED_BY_API`** | **`UNSUPPORTED_BY_API`** | **`UNSUPPORTED_BY_API`** | N/A | **`UNSUPPORTED_BY_API`** |

---

### 2.3 Roadmap P1 & P2 Commercial Providers (`NOT IMPLEMENTED`)

All additional commercial streaming transfer adapters are strictly **`NOT IMPLEMENTED`** and remain fail-closed until API feasibility, No-Cloud key constraints, and written provider/partner policy reviews are completed:

| Priority | Provider | ADR Reference | Export (Read) | Import (Write) | Status & Explicit Blocking Reasons (Verified 2026-12-08) |
| :---: | --- | :---: | :---: | :---: | --- |
| **P1** | **Apple Music** | [`ADR-004`](../adr/ADR-004-apple-music.md) | `NOT IMPLEMENTED` | `NOT IMPLEMENTED` | **`BLOCKED / NOT IMPLEMENTED`** — Requires paid Apple Developer Program enrollment, MusicKit Media ID, resolution of the `.p8` ES256 private-key signing vs. No-Cloud architectural conflict (zero embedded `.p8` keys permitted), and Apple Music API transfer policy review. |
| **P1** | **Deezer** | [`ADR-007`](../adr/ADR-007-deezer.md) | `NOT IMPLEMENTED` | `NOT IMPLEMENTED` | **`BLOCKED / NOT IMPLEMENTED`** — Self-service Deezer API application registrations are closed per official Deezer confirmation; requires formal Deezer Partner onboarding agreement. Zero `arl` cookie scraping permitted. |
| **P2** | **TIDAL** | [`ADR-005`](../adr/ADR-005-tidal.md) | `NOT IMPLEMENTED` | `NOT IMPLEMENTED` | **`BLOCKED / NOT IMPLEMENTED`** — Requires registered TIDAL Developer application, live verification that OAuth 2.1 PKCE desktop flows require zero embedded `client_secret`, and written TIDAL use-case/partner review. |
| **P2** | **Amazon Music** | [`ADR-009`](../adr/ADR-009-amazon-music.md) | `NOT IMPLEMENTED` | `NOT IMPLEMENTED` | **`BLOCKED / NOT IMPLEMENTED`** — Amazon Music Web API v2 & Login with Amazon (LWA) require explicit Amazon Music Business Development approval and contractual grant. |

---

## 3. Provider Quota & Endpoint Reality (Deterministic Arithmetic — Zero Fabricated Benchmarks)

### 3.1 YouTube Data API v3 Quota Cost Breakdown

Official YouTube Data API v3 quota rules (verified 2026-12-08 via <https://developers.google.com/youtube/v3/determine_quota_cost>):

| Operation | Method | Official Quota Cost | Quota Pool / Bucket |
| --- | --- | :---: | --- |
| List user playlists | `playlists.list` | **1 unit** / page (up to 50) | Main pool (`10,000` units/day default) |
| List playlist tracks | `playlistItems.list` | **1 unit** / page (up to 50) | Main pool (`10,000` units/day default) |
| List liked videos / lookup IDs | `videos.list` | **1 unit** / page (up to 50) | Main pool (`10,000` units/day default) |
| Create playlist | `playlists.insert` | **50 units** / playlist | Main pool (`10,000` units/day default) |
| Add track to playlist | `playlistItems.insert` | **50 units** / track | Main pool (`10,000` units/day default) |
| Like a video (Liked Songs) | `videos.rate` | **50 units** / track | Main pool (`10,000` units/day default) |
| Search catalog for track match | `search.list` | **100 units** / call *(classic model)*; **1 unit** against dedicated **100 calls/day** bucket *(June 2026 quota split)* | Separate `search.list` bucket (`100` calls/day default) |

#### Deterministic Quota Arithmetic Examples (Default Unextended Google Cloud Project: `10,000` units/day + `100` search calls/day)

These are **exact arithmetic bounds** from Google's published unit costs (NOT measured live API timings):

| Scenario | Operations Required | Main Pool Units | Search Calls | Outcome on Default Project Quota |
| --- | --- | :---: | :---: | --- |
| **Export (Read) 5,000 tracks** across 50 playlists | `2 × playlists.list` + `~100 × playlistItems.list` + `~100 × videos.list` | `~202` units | `0` | Fits easily within 1 day (`~2%` of default pool). |
| **Import (Write) 1 playlist of 200 tracks** *(Video IDs already known — e.g., from Takeout/JSON)* | `1 × playlists.insert (50)` + `200 × playlistItems.insert (10,000)` | **`10,050` units** | `0` | **Exceeds entire `10,000`-unit daily default quota on track #199!** Must checkpoint (`AwaitingQuota`) and resume after daily midnight PT reset. |
| **Import (Write) 1 playlist of 200 tracks** *(Requires `search.list` matching)* | `200 × search.list` + `1 × playlists.insert (50)` + `200 × playlistItems.insert (10,000)` | **`10,050` units** *(or `30,050` classic)* | **`200` calls** | Blocked by **both** the `100` calls/day `search.list` bucket (2 days minimum for searches alone) and the `10,000`-unit write pool (~2 days for inserts). |
| **Import (Write) 1,000 Liked Songs** via `videos.rate` *(IDs already known)* | `1,000 × videos.rate (50)` | **`50,000` units** | `0` | Requires **5 full quota days** on a default `10,000`-unit project (max `200` likes/day). |

**Engineering Implication:** Because default project quotas are shared across **all** users of a Google Cloud OAuth project, public multi-user direct YouTube imports are mathematically impossible without an approved **YouTube API Services Audit & Quota Extension** (Gate `G4` / `T5`). Even after extension, ZeroLog's Step 5 preflight ALWAYS displays deterministic unit/call estimates before writing, and its atomic resumable journal pauses cleanly on `quotaExceeded` without losing progress.

### 3.2 Spotify Web API v1 (February 2026) Endpoint & Quota Reality

Verified 2026-12-08 (<https://developer.spotify.com/documentation/web-api/references/changes>, <https://developer.spotify.com/documentation/web-api/concepts/quota-modes>):

- **Mandatory February 2026 Endpoint Migrations:**
  - Playlist creation: `POST /v1/me/playlists` (legacy `POST /v1/users/{user_id}/playlists` removed).
  - Playlist contents: `GET/POST/PUT/DELETE /v1/playlists/{playlist_id}/items` (legacy `/tracks` deprecated/removed; up to 100 URIs per `POST` batch).
  - Library saves/checks: `GET /v1/me/library/contains`, `PUT /v1/me/library`, `DELETE /v1/me/library` using Spotify URIs (legacy `PUT/DELETE /v1/me/tracks`, `/me/albums`, `/me/following` removed).
- **Development Mode vs. Extended Quota Mode Constraints:**
  - **Development Mode:** Hard cap of **5 allowlisted users** per Client ID; developer account owner MUST hold an active **Spotify Premium** subscription; `GET /v1/search` capped at **`limit <= 10`**; refresh tokens carry a **6-month** lifetime (June 2026 update).
  - **Extended Quota Mode:** Requires a **registered business entity**, a **launched commercial/organizational service**, **`>= 250,000 MAU`** eligibility criteria, and formal Policy review. Zero client-ID pooling or credential rotation is ever allowed.

---

## 4. Explicit Distinction: Local File Fallback vs. Direct API Migration

| Dimension | Local File Fallback (`JSON` / `CSV` / `M3U8` / `Google Takeout`) | Direct API Migration (`Spotify API <-> YouTube Data API v3`) |
| --- | --- | --- |
| **Account / OAuth Required?** | **None.** Works 100% offline with zero login. | **Yes.** Requires system-browser / Chrome Custom Tabs OAuth 2.0 PKCE (`S256`) for every connected provider. |
| **External Provider Gate (`G4` / `T5`)?** | **Not required.** Ready for release as soon as local engineering gates (`T0`–`T4`, `T7`, `G0`–`G3`, `G6`, `G8`) pass. | **Strictly `BLOCKED`.** Requires Spotify Extended Quota + written §III.5/§III.9/§III.11 clearance AND/OR Google OAuth verification + YouTube API Audit / Data Portability verification. |
| **API Quota Caps?** | **Zero.** Limited only by local disk and CPU. | **Strictly governed by provider quotas** (Spotify 5-user Dev Mode / `429` rolling window; YouTube `10,000` units/day, `50` units/write, `100` `search.list`/day). |
| **Can Fallback Mark Direct Route `PASS`?** | **NO — Strictly Prohibited.** Local file fallback is presented honestly as an offline portability workflow, never disguised as live direct migration. | Direct routes remain explicitly labeled **`BLOCKED`** in UI, docs, and `RELEASE_GATES.md` until written approvals are recorded and live-tested. |
| **Liked Songs Integrity** | Preserved as dedicated `liked_tracks[]` in Canonical JSON (`LibraryExport` v1.0.0) and labeled separately in CSV/Takeout. | Mapped strictly to native Likes API (`PUT /v1/me/library` or `videos.rate`) when authorized — **never** silently converted into an ordinary playlist. |

---

## 5. Official Reference Links (Verified 2026-12-08)

- **Spotify Web API Reference & Feb 2026 Changelog:** <https://developer.spotify.com/documentation/web-api> · <https://developer.spotify.com/documentation/web-api/references/changes>
- **Spotify Save Library Items (`/me/library`) & Add Playlist Items (`/items`):** <https://developer.spotify.com/documentation/web-api/reference/save-library-items> · <https://developer.spotify.com/documentation/web-api/reference/add-items-to-playlist>
- **Spotify Quota Modes:** <https://developer.spotify.com/documentation/web-api/concepts/quota-modes>
- **YouTube Data API v3 Overview & Quota Cost Calculator:** <https://developers.google.com/youtube/v3> · <https://developers.google.com/youtube/v3/determine_quota_cost>
- **YouTube Data API v3 Write Methods:** <https://developers.google.com/youtube/v3/docs/playlists/insert> · <https://developers.google.com/youtube/v3/docs/playlistItems/insert> · <https://developers.google.com/youtube/v3/docs/videos/rate>
- **Google Data Portability API & YouTube Schema:** <https://developers.google.com/data-portability> · <https://developers.google.com/data-portability/reference/youtube>
- **Google Takeout:** <https://takeout.google.com/>
