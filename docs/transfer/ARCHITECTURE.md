# ZeroLog Music — Native Import & Export Transfer Architecture (`docs/transfer/ARCHITECTURE.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Native Import & Export Addendum)  
**License:** 100% MIT (`LICENSE`) for ZeroLog-authored code  
**Owner / Maintainer:** ZeroLog (`info@zerolog.ch`)  
**Related Documents:** [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`CAPABILITIES.md`](CAPABILITIES.md) · [`COMPLIANCE.md`](COMPLIANCE.md) · [`USER_GUIDE.md`](USER_GUIDE.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md)

> **Architectural & Honesty Notice:** This document specifies the technical architecture for the **ZeroLog Music — Native Import & Export Addendum** across the shared `transfer-*` Rust crates and ZeroLog's independently installable apps. Technical architecture alone does **not** grant third-party provider approval, OAuth verification, or quota extensions; external live provider gates remain explicitly **`BLOCKED`** as tracked in [`RELEASE_GATES.md`](RELEASE_GATES.md) and [`policy/approval-registry.json`](../../policy/approval-registry.json).

---

## 1. Architectural Thesis: Pure-Rust Local-Device Portability Without Compromising Single-Provider Isolation

ZeroLog Music implements library import, export, backup, and user-initiated metadata migration **100% locally on the user's device** in pure Rust — with zero ZeroLog cloud servers, zero hosted transfer queues, zero subscriptions, zero artificial track caps, and zero ZeroLog telemetry (`startup_network_calls == 0`, `telemetry_enabled == false`).

The transfer subsystem is designed around **five non-negotiable architectural invariants**:

1. **Five Modular Shared Transfer Crates (`crates/transfer-*`):** All schema, format, matching, journaling, rate-limiting, and provider-portability logic lives in isolated, playback-free Rust crates (`transfer-core`, `transfer-formats`, `transfer-provider-api`, `transfer-spotify`, `transfer-youtube`).
2. **Two Independently Installable Single-Provider Streaming Apps:** Both **ZeroLog Music S** (Spotify streaming) and **ZeroLog Music Y** (YouTube Music streaming) integrate the shared transfer crates while maintaining **zero shared playback engine** across competing commercial streaming services and **zero merged listening queue**.
3. **Strict Lazy Initialization (`0 ms` Startup / `0 Hz` Idle Regression):** No transfer state, HTTP client, matching index, journal file handle, or background worker is allocated at app launch or while idle — preserving the non-negotiable **20x minimum / 50x stretch** master performance mission ([`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md)).
4. **Canonical Lossless Interchange (`LibraryExport` v1.0.0) + Deterministic Local Matching (`>= 99%` Precision Target):** All routes pass through a strictly data-minimized, zero-secret canonical schema and a 100% deterministic, zero-ML/AI indexed local matching engine with explicit human review for ambiguous candidates.
5. **Crash-Safe, Zero-Secret Atomic Journaling & Reconcile-Before-Retry Idempotency:** Every long-running or quota-constrained transfer persists checkpoint state atomically on disk with zero embedded secrets and reconciles target state before re-issuing uncertain writes, preventing duplicate playlists and duplicate tracks.

---

## 2. Crate Topology & Strict Separation from Playback (`crates/transfer-*`)

The transfer crate graph is strictly decoupled from audio decoding (`nmp-audio`), GPU rendering (`nmp-gpu`), and playback orchestration (`nmp-core::PlayerActor`, `PlaybackLease`, `nmp-providers::MusicProvider`).

```text
+========================================================================================+
|                        SHARED TRANSFER CRATE LAYER (100% MIT)                          |
|         ZERO dependency on nmp-audio, nmp-gpu, PlayerActor, or PlaybackLease           |
+========================================================================================+
|                                                                                        |
|  +----------------------------------------------------------------------------------+  |
|  | transfer-core                                                                    |  |
|  | - Canonical LibraryExport v1.0.0 schema + strict data-minimization validator     |  |
|  | - Deterministic indexed local matching engine (>= 99% precision target)          |  |
|  | - Atomic resumable local journal (temp -> fsync -> rename, 0600, ZERO secrets)   |  |
|  | - Reconcile-before-retry idempotency engine + dry-run diff planner               |  |
|  | - Deterministic RateLimitScheduler (429 Retry-After, single 401 refresh,         |  |
|  |   permanent 403 abort, clean QuotaExhausted pause, SplitMix64 bounded jitter)    |  |
|  +----------------------------------------+-----------------------------------------+  |
|                                           |                                            |
|              +----------------------------+----------------------------+               |
|              v                                                         v               |
|  +------------------------------------+       +-------------------------------------+  |
|  | transfer-formats                   |       | transfer-provider-api               |  |
|  | - Canonical JSON (LibraryExport)   |       | - TransferSource / TransferTarget   |  |
|  | - RFC 4180 CSV + OWASP formula     |       |   traits (metadata portability ONLY)|  |
|  |   injection neutralization         |       | - TransferCapabilities & QuotaModel |  |
|  | - Extended M3U8 (#EXTM3U/#EXTINF)  |       | - Reconcile hooks & cursor paging   |  |
|  |   + path traversal / SSRF guards   |       | - Explicit PolicyGate / Blocked     |  |
|  | - Google Takeout ZIP/dir reader    |       |   fail-closed states                |  |
|  |   (ZIP-slip + zip-bomb ceilings)   |       +------------------+------------------+  |
|  +------------------------------------+                          |                     |
|                                               +------------------+------------------+  |
|                                               v                                     v  |
|                                    +---------------------+   +----------------------+  |
|                                    | transfer-spotify    |   | transfer-youtube     |  |
|                                    | - Feb 2026 Web API  |   | - Data API v3        |  |
|                                    |   /me/playlists     |   |   playlists/items    |  |
|                                    |   /playlists/{id}   |   |   videos.rate (50u)  |  |
|                                    |     /items          |   |   quota accounting   |  |
|                                    |   /me/library       |   | - Data Portability   |  |
|                                    |   /me/library/      |   |   API (EEA + verif.  |  |
|                                    |     contains        |   |   gated)             |  |
|                                    | - ZERO playback/SDK |   | - ZERO IFrame/audio  |  |
|                                    +---------------------+   +----------------------+  |
+========================================================================================+
```

### Crate Responsibilities & Dependency Invariants

| Crate | Purpose | Allowed Dependencies | Forbidden Dependencies (CI-Enforced) |
| --- | --- | --- | --- |
| **`transfer-core`** | Canonical `LibraryExport` v1.0.0 schema (`schema.rs`), validation & secret-leak scanner (`assert_no_secrets_in_text`), deterministic indexed matcher, atomic resumable journal, reconcile-before-retry state machine, `RateLimitScheduler` (`scheduler.rs`), `TransferError` (`error.rs`). | `serde`, `serde_json`, `chrono`, `sha2`, `uuid`, `thiserror`, `parking_lot`, `tracing` | `nmp-audio`, `nmp-gpu`, `nmp-providers`, `reqwest`, `tokio` (pure sync core logic) |
| **`transfer-formats`** | Offline parsers & serializers for Canonical JSON (`LibraryExport` v1.0.0), OWASP-sanitized CSV, Extended M3U8, and Google Takeout archives (ZIP / extracted folder). | `transfer-core`, `nmp-core` (path/URL SSRF validation reuse), pure-Rust CSV/ZIP parsers | `nmp-audio`, `nmp-providers`, `reqwest`, shell execution |
| **`transfer-provider-api`** | Metadata-only `TransferSource`, `TransferTarget`, `TransferCapabilities`, `QuotaEstimate`, `ReconcileSnapshot`, and fail-closed `TransferProviderStatus` (`OfflineAvailable`, `GatedBlocked`, `NotImplemented`). | `transfer-core`, `async-trait`, `serde` | `nmp-audio`, `nmp-gpu`, `PlayerActor`, `PlaybackLease`, `MusicProvider` |
| **`transfer-spotify`** | Transfer-only Spotify Web API v1 adapter implementing February 2026 endpoints (`/me/playlists`, `/playlists/{id}/items`, `/me/library`, `/me/library/contains`, `/search`) with `ETag`, `429 Retry-After`, minimal scoped OAuth tokens via `nmp-auth`, and hard Development Mode / Extended Quota gating. | `transfer-core`, `transfer-provider-api`, `nmp-auth`, `reqwest` (`rustls-tls`) | `nmp-audio`, Spotify Connect playback endpoints (`/me/player/*`), Web Playback SDK, `librespot` |
| **`transfer-youtube`** | Transfer-only YouTube Data API v3 adapter (`playlists`, `playlistItems`, `videos`, `videos.rate`, budgeted `search.list`) + optional region/verification-gated **Google Data Portability API** archive client (`portabilityArchive.*`). | `transfer-core`, `transfer-provider-api`, `nmp-auth`, `transfer-formats`, `reqwest` (`rustls-tls`) | `nmp-audio`, YouTube IFrame Player, Android WebView, InnerTube, `Piped`, `yt-dlp` |

---

## 3. Dual Single-Provider App Integration (`ZeroLog Music S` & `ZeroLog Music Y`)

To strictly honor **Spotify Developer Policy §III.5** (no product integrated with streams/content from competing streaming services), **§III.7** (no audio mixing/overlap), **§III.11** (independent added value), and **YouTube API Services Developer Policies**, ZeroLog packages its streaming products as **two independently installable single-provider apps** alongside the 100% local **ZeroLog Music Core** edition:

```text
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
|          ZeroLog Music Core              |   |           ZeroLog Music S                |   |           ZeroLog Music Y                |
|      (Local-First, Unrestricted MIT)     |   |     (Spotify Single-Provider App)        |   |   (YouTube Music Single-Provider App)    |
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
| App ID:   ch.zerolog.music.core          |   | App ID:   ch.zerolog.music.s             |   | App ID:   ch.zerolog.music.y             |
| Cargo:    edition-core                   |   | Cargo:    edition-spotify-proposal       |   | Cargo:    edition-youtube-proposal       |
|           + transfer-offline             |   |           (nmp-providers/                |   |           (nmp-providers/                |
|                                          |   |            spotify-standalone)           |   |            youtube-standalone)           |
|                                          |   |           + transfer-lazy                |   |           + transfer-lazy                |
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
| PLAYBACK ENGINE (nmp-providers):         |   | PLAYBACK ENGINE (nmp-providers):         |   | PLAYBACK ENGINE (nmp-providers):         |
|  - Local audio (Symphonia + 10-band EQ)  |   |  - Local audio (isolated workspace)      |   |  - Local audio (isolated workspace)      |
|  - Public Radio & Self-Hosted            |   |  - SpotifyProvider ONLY                  |   |  - YouTubeProvider ONLY                  |
|  - ZERO commercial streaming code        |   |    (Connect remote / open.spotify.com)   |   |    (Visible official IFrame / YTM link)  |
|                                          |   |  - ZERO YouTube playback code compiled   |   |  - ZERO Spotify playback code compiled   |
|                                          |   |  - ZERO IFrame WebView / Edge bridge     |   |  - ZERO Spotify Connect / Web SDK code   |
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
| TRANSFER LAYER (Lazy-Initialized):       |   | TRANSFER LAYER (Lazy-Initialized):       |   | TRANSFER LAYER (Lazy-Initialized):       |
|  - transfer-core                         |   |  - transfer-core                         |   |  - transfer-core                         |
|  - transfer-formats                      |   |  - transfer-formats                      |   |  - transfer-formats                      |
|    (JSON v1.0, CSV, M3U8, Takeout)       |   |    (JSON v1.0, CSV, M3U8, Takeout)       |   |    (JSON v1.0, CSV, M3U8, Takeout)       |
|  - ZERO cloud provider transfer crates   |   |  - transfer-provider-api                 |   |  - transfer-provider-api                 |
|                                          |   |  - transfer-spotify (gated until G4/T5)  |   |  - transfer-youtube (gated until G4/T5)  |
|                                          |   |  - transfer-youtube (portability-only    |   |  - transfer-spotify (portability-only    |
|                                          |   |    peer, strictly gated until G4/T5;     |   |    peer, strictly gated until G4/T5;     |
|                                          |   |    ZERO playback, ZERO browse, ZERO Q)   |   |    ZERO playback, ZERO browse, ZERO Q)   |
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
| Data Dir: .../ZeroLogMusicCore           |   | Data Dir: .../ZeroLogMusicS              |   | Data Dir: .../ZeroLogMusicY              |
| Keyring:  ch.zerolog.music.core          |   | Keyring:  ch.zerolog.music.s             |   | Keyring:  ch.zerolog.music.y             |
+------------------------------------------+   +------------------------------------------+   +------------------------------------------+
```

### Proof of Non-Negotiable Isolation Boundaries

| Isolation Requirement | Architectural & Compile-Time Proof |
| --- | --- |
| **Zero Shared Playback Engine Across Competing Services** | `ZeroLog Music S` compiles `nmp-providers` exclusively with `spotify-standalone` (`provider-youtube` excluded at compile time; `multi-service + spotify-standalone` triggers a hard `compile_error!`). `ZeroLog Music Y` compiles `nmp-providers` exclusively with `youtube-standalone` (`provider-spotify` excluded at compile time). Neither binary can instantiate or play streams from the competing commercial service. |
| **Zero Merged Listening Queue** | `crates/transfer-*` have zero dependency on `nmp-core::PlayerActor`, `PlaybackLease`, `PlaybackDomain`, `nmp-audio`, or queue mutation APIs. Transfer jobs operate strictly on `LibraryExport` metadata snapshots and isolated destination API/file writes. Tracks from a portability peer are never inserted into the active listening queue or unified search bar. |
| **Distinct Installation, Storage & Credential Scopes** | `ZeroLog Music S` and `ZeroLog Music Y` install as separate desktop executables / Android application IDs with separate data directories, separate SQLite databases, separate transfer journal folders, and separate OS keyring / Android Keystore namespaces. |
| **User-Initiated Portability Only (No Background Sync)** | Transfer adapters never poll in the background, never synchronize libraries automatically, and never cache a remote peer's catalog as a browsable streaming source. When a transfer peer is used (post-G4/T5 approval), its token is requested solely for the user's explicit export/import action and can be disconnected independently with immediate token & journal purge. |

---

## 4. Lazy Initialization & Zero Startup / Idle Performance Regression

The transfer subsystem MUST NEVER degrade ZeroLog Music's core **20x minimum / 50x stretch** native performance budget ([`docs/BENCHMARKS.md`](../BENCHMARKS.md), [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md)):

1. **Zero Startup Cost (`startup_overhead == 0 ms`):**
   - At application boot (`apps/desktop` and `apps/mobile`), `TransferController` is stored as `Option<Box<TransferSession>> = None`.
   - Zero journal directory scans, zero JSON/CSV/ZIP parsers, zero matching inverted indices, zero transfer `reqwest::Client` instances, and zero background Tokio tasks are constructed during startup.
   - `startup_network_calls` remains strictly `0`.
2. **Zero Idle Cost (`idle_repaint_count == 0`, `0 Hz` Idle):**
   - While no transfer job is actively executing, `RepaintPolicy` stays in true `0 Hz` render-on-demand idle mode. No timers poll for transfer status.
   - Only while an active transfer job is running does the worker emit throttled progress notifications (at most `4–10 Hz` UI updates, waking the event loop on state delta only) and return immediately to `0 Hz` idle upon pause, completion, or cancellation.
3. **Bounded Memory Footprint & Teardown:**
   - The inverted matching index is allocated lazily in Step 4 (Local Matching & Dry-Run Review) and dropped immediately when matching finishes or the Transfer view is closed with no active job.
   - Large archives (e.g., Google Takeout ZIP files) are parsed via bounded streaming readers with hard entry-size and cumulative-byte limits rather than loading unbounded blobs into RAM.
   - Verification of `0 ms` startup delta and `0 Hz` idle behavior is enforced under Gate **`T4`** ([`RELEASE_GATES.md`](RELEASE_GATES.md)) using the frozen `v2.0.0` benchmark suite.

---

## 5. Canonical `LibraryExport` v1.0.0 Schema

All offline exports, offline imports, Takeout normalizations, and direct provider transfers pass through a single canonical, strictly data-minimized JSON schema defined in `crates/transfer-core/src/schema.rs`:

- **Schema Version Semantics:** Major version `1` (`CURRENT_SCHEMA_VERSION = "1.0"`, semver `1.0.0` family). Readers validate `major == 1` (`SUPPORTED_MAJOR_VERSION = 1`), reject unsupported major versions (`UnsupportedSchemaVersion`), and ignore unknown optional fields on future minor versions (`1.x`) for clean forward compatibility.
- **Strict Data Minimization & Secret Rejection (`FORBIDDEN_SECRET_PATTERNS`):**
  - Permitted fields: minimal transfer metadata ONLY (`title`, `artists`, `album`, `duration_ms`, `isrc`, `upc`, `release_year`, `provider_ref { provider, id, uri, canonical_url }`, `occurrence_index`, playlist `name`/`description`/`is_public`).
  - Hard-rejected fields & substrings: OAuth tokens (`Bearer `, `ya29.`, `access_token`, `refresh_token`), `client_secret`, session cookies (`SAPISID=`, `__Secure-3PAPISID`, `__Secure-1PSID`, `HSID=`, `SSID=`, `sp_dc=`, `sp_key=`), embedded cover-art/media data URIs (`data:image/`, `data:audio/`, `data:video/`), protected media stream URLs (`googlevideo.com`, `audio-ak`), prohibited ASCII control bytes (`< 0x20`, `0x7F`), and fields exceeding `MAX_FIELD_LEN = 4_096` bytes.
- **Canonical Preservation of Order, Duplicates, and Liked Songs:**
  - Every `TransferTrack` carries a 0-based `occurrence_index` so playlists containing intentional repeated tracks preserve exact ordering and duplicate occurrences, while `content_fingerprint()` computes a deterministic truncated SHA-256 over normalized track metadata for reconciliation.
  - **`liked_tracks` is a first-class top-level collection separate from `playlists`.** Liked Songs are NEVER silently flattened or disguised as an ordinary playlist.

### Canonical `LibraryExport` v1.0.0 Example

```json
{
  "schema_version": "1.0",
  "exported_at": "2026-12-08T09:30:00Z",
  "source": {
    "provider": "local",
    "export_method": "local_library_export",
    "app_version": "0.2.0"
  },
  "playlists": [
    {
      "id": "pl-swiss-ambient-01",
      "name": "Late Night Focus",
      "description": "Instrumental study tracks",
      "is_public": false,
      "tracks": [
        {
          "title": "Nuvole Bianche",
          "artists": ["Ludovico Einaudi"],
          "album": "Una Mattina",
          "duration_ms": 357000,
          "isrc": "ITB210400012",
          "provider_ref": {
            "provider": "local",
            "id": "track-0001"
          },
          "occurrence_index": 0
        }
      ]
    }
  ],
  "liked_tracks": [
    {
      "title": "Avril 14th",
      "artists": ["Aphex Twin"],
      "album": "Drukqs",
      "duration_ms": 125500,
      "isrc": "GBBPW0100067",
      "occurrence_index": 0
    }
  ],
  "albums": [
    {
      "title": "Una Mattina",
      "artists": ["Ludovico Einaudi"],
      "release_year": 2004
    }
  ]
}
```

---

## 6. Deterministic Indexed Local Matching Engine (`>= 99%` Precision Target)

To guarantee reproducibility, offline privacy, and compliance with **Spotify Developer Policy §III.14** (no ML/AI ingestion of Spotify content) and **Google Limited Use** (no AI/ML model training on Google user data), ZeroLog's track matching engine is **100% deterministic, purely algorithmic, and executed entirely on-device**.

### Multi-Stage Indexed Matching Cascade (`crates/transfer-core/src/matcher.rs`)

```text
Source TransferTrack
        |
        v
  [Normalization & QualifierMask Extraction]
   - Unicode NFKC + lowercase + diacritic folding + punctuation normalization
   - ISRC normalization (strip '-', whitespace; uppercase 12-char ISO 3901)
   - Split featured artists ("feat.", "ft.", "with", "&", ",")
   - Extract 14-bit QualifierMask WITHOUT silently discarding edition semantics:
       HARD_MASK (NEVER silently substituted):
         LIVE | ACOUSTIC | REMIX | INSTRUMENTAL | CLEAN | EXPLICIT |
         SPED_UP | SLOWED | KARAOKE | COVER | MUSIC_VIDEO | DEMO
       Soft qualifiers:
         REMASTERED | RADIO_EDIT
        |
        +---> Stage 1: Exact Known Destination Provider ID
        |              ==> Auto-Accept (Exact)
        |
        +---> Stage 2: Exact Normalized ISRC
        |              + mandatory artist, title, duration & QualifierMask sanity checks
        |              ==> Auto-Accept (Exact / HighConfidence)
        |
        +---> Stage 3: Indexed Normalized Metadata Lookup (compact u64-hashed posting lists Vec<u32>)
                       - Exact normalized key fast path + posting-list candidate retrieval (NOT O(N*M))
                       - Deterministic weighted scoring (title, primary/multi artists, album, duration)
                       - Hard QualifierMask mismatch rejection (Studio vs Live/Remix/Clean/Explicit/
                         SpedUp/Slowed/Karaoke/Cover/MusicVideo/Demo)
                       - Conservative precision-first bands:
                           HighConfidence (clear margin, zero HARD_MASK conflict) -> Auto-Accept
                           Ambiguous (close runner-up or qualifier/duration doubt) -> User Review (Step 4)
                           Unmatched                                              -> Explicit Report (Step 7)
```

### Precision & Performance Targets (Honesty Boundary)

- **Targets:** **`>= 99.0%` precision** on auto-accepted matches and **sub-5-second local matching at 100,000 tracks** via compact `u64`-hashed posting lists (`Vec<u32>`), prioritizing **zero silent wrong-track imports** over aggressive guessing. When in doubt (close runner-up, `HARD_MASK` qualifier mismatch, or missing metadata), the engine routes the track to **Needs Review (`Ambiguous`)** or the **Unmatched** report.
- **Verification Status:** Actual measured precision, recall, and 10k/100k matching runtime remain explicitly **`NOT TESTED`** under Gate **`T2`** ([`RELEASE_GATES.md`](RELEASE_GATES.md)) until the curated golden fixture suite and scale tests execute in CI. **Zero benchmark or precision figures are fabricated prior to test execution.**

---

## 7. Atomic Resumable Local Journal (Zero Secrets) & Reconcile-Before-Retry Idempotency

### 7.1 Atomic Crash-Safe Local Journal (Zero Secrets)

Transfer jobs can span hundreds or thousands of tracks — or pause across days under YouTube's daily quota limits or HTTP `429 Retry-After` windows. Every job persists its checkpoint state locally using strict atomic filesystem semantics:

1. **Storage Location & OS Permissions:**
   - Stored inside the app-private data directory (`<app_data_dir>/transfer_journals/<job_id>.json`), isolated per app edition (`ZeroLog Music Core`, `ZeroLog Music S`, `ZeroLog Music Y`).
   - Unix/Linux files created with `0o600` (owner read/write only); Android stored inside `Context.getFilesDir()` with `android:allowBackup="false"`.
2. **Atomic Write Sequence:**
   - Serialize JSON -> scan serialized payload with `assert_no_secrets_in_text()` (**abort write immediately if any forbidden token/cookie pattern is ever detected**) -> write to `<job_id>.json.tmp` -> `File::sync_all()` (`fsync`) -> atomic `rename` onto `<job_id>.json` -> `fsync` parent directory where supported.
   - Guarantees a power cut, OOM kill, or app crash never leaves a torn or half-written journal file.
3. **Zero-Secret Invariant:**
   - Journals store ONLY: `job_id` (UUID v4), `schema_version`, source/target `ProviderKind`, safe write options (`create_private_default`, `write_mode`, `replace_confirmed`), playlist/item checkpoints (`Pending`, `Matched`, `NeedsReview`, `InFlight`, `Verified`, `SkippedDuplicate`, `FailedRetryable`, `FailedTerminal`), confirmed destination playlist IDs, destination playlist snapshot IDs (`etag` / `snapshot_id` for concurrent-edit detection), retry counts, and non-secret error codes.
   - **ZERO OAuth access tokens, refresh tokens, PKCE verifiers, cookies, or `Authorization` headers are ever written to a journal.** Credentials remain exclusively in `nmp-auth::OsKeyringTokenStore` (Windows Credential Manager / Linux Secret Service) or Android Keystore `AES-256-GCM` (`sec_<key>.enc`).

### 7.2 Job State Machine (`JobPhase`) & Deterministic Fault Handling (`RateLimitScheduler`)

```text
Reading -> Matching -> Writing -> Verifying -> Completed
   |          |           |           |
   +----------+-----------+-----------+---> AwaitingQuota (QuotaExhausted; reset_at=None if unknown)
   +----------+-----------+-----------+---> Paused        (manual pause, long 429 backoff, or 401 re-auth)
   +----------+-----------+-----------+---> Cancelled     (terminal user cancel — safe partial state)
   +----------+-----------+-----------+---> Failed        (terminal or retryable via reconcile-before-retry)
```

*(Defined in `crates/transfer-core/src/job.rs::JobPhase`; invalid phase transitions fail closed with `TransferError::InvalidStateTransition`.)*

- **Rate-Limit & Fault Rules (`crates/transfer-core/src/scheduler.rs`):**
  - **HTTP `429 Too Many Requests`:** Strictly honors `Retry-After` (integer seconds or RFC 2822 HTTP-date). If `Retry-After > max_inline_retry_after_secs` (default `300 s`), checkpoints immediately and transitions to `PausedLongBackoff` instead of blocking worker threads. If `Retry-After` is absent, computes bounded exponential backoff (`base * 2^(attempt-1) <= max_backoff_ms`) with deterministic `[0%, 25%]` SplitMix64 jitter.
  - **HTTP `401 Unauthorized`:** Permits at most **one** token-refresh attempt per logical request (`SchedulerAction::RefreshTokenOnce`); a second `401` transitions cleanly to `AbortPermanent(TransferError::Unauthorized)`, wipes invalid tokens per ZeroLog's auth hardening policy, and preserves the journal so the user can re-authenticate and resume.
  - **HTTP `403 Forbidden` (non-quota):** Stops immediately (`AbortPermanent`) with zero retry storms.
  - **Provider Quota Exhausted:** Transitions cleanly to `AwaitingQuota` (`PauseForQuota`). If the provider does not supply an authoritative reset timestamp, `reset_at` stays `None` — ZeroLog **never** invents or guesses a quota reset time.

### 7.3 Reconcile-Before-Retry Idempotency Protocol

Network drops, proxy timeouts, and HTTP `502`/`504` responses after a write request (`POST /v1/playlists/{id}/items` or `playlistItems.insert`) leave uncertain commit state. Blind retries create duplicate playlists and duplicate tracks. ZeroLog enforces **reconcile-before-retry** on every resume and uncertain failure:

1. **Before Writing (Write-Ahead Checkpoint):**
   - Mark the target batch/item `InFlight` in the atomic journal *before* transmitting the HTTP mutation.
2. **On Resume or Uncertain Failure (`timeout`, `5xx`, app crash with `InFlight` items):**
   - Enter `Reconciling` phase BEFORE issuing any new write request.
   - **Playlist Creation Reconciliation:** If a playlist creation was `InFlight` without a saved `target_playlist_id`, list the user's destination playlists and check for an existing private playlist matching the job's exact title and creation window before creating a new one.
   - **Playlist Item & Library Reconciliation:** Read current destination contents (`GET /v1/playlists/{id}/items`, `GET /v1/me/library/contains`, or `playlistItems.list` with pagination). Compare confirmed destination track IDs / URIs and occurrence counts against the journal's `InFlight` and `Pending` items.
   - **Concurrent Edit Guard:** If a destination playlist's `snapshot_id` / `etag` changed externally in a way that conflicts with an explicit user-confirmed `Replace` mode, fail safely with `TransferError::ConcurrentDestinationEdit` instead of silently clobbering user edits.
   - **Advance Confirmed Items:** Any `InFlight` item already present on the destination advances directly to `Verified` (or `SkippedDuplicate` if already present before the job started). Only genuinely missing items proceed to `Executing`.

### 7.4 Safe Write Defaults (Enforced in `crates/transfer-core/src/job.rs`)

| Policy Rule | Default Behavior | Override Requirement |
| --- | --- | --- |
| **Playlist Visibility & Creation** | **`WriteMode::CreatePrivate`** — always creates a new **Private** playlist (`public: false` on Spotify, `privacyStatus: "private"` on YouTube) | Explicit opt-in per job by user |
| **Existing Playlist Handling** | Never overwrites or deletes an existing playlist silently; detects concurrent external edits (`TransferError::ConcurrentDestinationEdit`) | Destructive `WriteMode::Replace` fails closed with `TransferError::ReplaceConfirmationRequired` unless `replace_confirmed == true` via explicit confirmation dialog |
| **Intentional Source Duplicates vs. Retry Duplicates** | Intentional repeated tracks inside a source playlist are preserved by default (`deduplicate: false` via `occurrence_index`), while **reconcile-before-retry** guarantees interrupted network writes never create accidental duplicate writes | User may opt into `deduplicate: true` in Step 3 |
| **Liked Songs Semantics** | Mapped strictly to target's native Liked Songs / Favorites API when permitted | NEVER silently created as an ordinary playlist; if target lacks a permitted native Likes write path, report `UNSUPPORTED` / `BLOCKED` or require explicit user opt-in to create a clearly labeled backup playlist |
| **Destructive Deletions** | Zero automatic deletions from source or destination libraries | Not supported in automated transfer jobs |
