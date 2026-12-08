# ZeroLog Music — Technical Partnership Dossier (`docs/partnership/TECHNICAL_DOSSIER.md`)

**Prepared By:** Gian-Luca Luongo (ZeroLog — independent natural person, not entered in the commercial register; not a company; not liable for Swiss VAT per Art. 10(2)(a) VAT Act)  
**Address:** Dorfstrasse 77, 5430 Wettingen, Switzerland  
**Email:** `info@zerolog.ch`  
**Verified Live Public Legal URLs:** <https://zerolog.ch/music-player/privacy/> · <https://zerolog.ch/legal#privacy> (<https://zerolog.ch/privacy>) · <https://zerolog.ch/legal#impressum> (<https://zerolog.ch/impressum>) · <https://zerolog.ch/music-player/>  
**Date:** 2026-12-08  
**Target Engineering Reviewers:** **1. YouTube Music / Google Engineering** · **2. Spotify Platform & Developer Policy Engineering**  
**Primary Architectural References:** [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) · [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)

---

## 1. Architecture Summary & Remediation Disclosure

ZeroLog Music is implemented as a modular Rust Cargo workspace (`rust-version = "1.81"`, `Cargo.lock` pinned, MIT licensed for ZeroLog-authored code) targeting Windows 10/11 `x86_64`, Linux `x86_64` (Wayland/X11), and Android 16 (API 36, `arm64-v8a`, 16 KB ELF page-size aligned).

### Legacy `v0.2.0` Withdrawal & Hardened Remediation Disclosure
- Pre-remediation **`v0.2.0` (`dd0e871`) binaries** contained non-compliant authentication, playback, and storage patterns (embedded WebView auth, cookie scraping, hidden playback, unofficial extractors, plaintext tokens) and were **withdrawn from GitHub Releases on 2026-12-08 (Gate `G7` / D1)** (`0` remaining assets, git tag `dd0e871` intact, factual containment notice published).
- Hardened `v0.2.1` remediation on `main` replaces those paths with official OAuth 2.0 PKCE (`S256`), OS-native encrypted credential stores, compile-time 4-edition isolation, zero stream extractors, SQLite columnar sliding-window pagination (`<= 512` rows cached in RAM), streaming chunked Symphonia audio decoding (`73 KiB` working scratch buffer), and fail-closed live commercial routes pending written provider authorization.

### Core Technology & Modularity
- **4 Auditable Editions (Compile-Time Mutual Exclusion):** `edition-core` (local/radio/self-hosted only; zero commercial provider code), `edition-youtube-proposal` (**ZeroLog Music Y** — isolated YouTube proposal; zero Spotify code), `edition-spotify-proposal` (**ZeroLog Music S** — isolated Spotify proposal; zero YouTube/IFrame/Edge code), and `edition-multi-gated` (fail-closed without explicit written approval flags). Verified via `compile_error!` guards and `strings -a` binary proofs (`0` forbidden hits).
- **UI & Graphics:** `egui` / `eframe` `0.31.1` on `wgpu` `24.0` (DX12 / Vulkan / GL fallback) with `IntegratedGpu`-first adapter selection (`crates/gpu`), **true `0 Hz` render-on-demand** idle discipline, and adaptive `music-power` profiles (`Automatic`, `Balanced`, `Eco`, `Extreme Performance` with explicit battery/thermal warning).
- **Visual System & Accessibility:** Council-selected **Concept A ("ZeroLog Swiss Console")** (`docs/design/COUNCIL.md`) with WCAG 2.2 AA contrast targets (`AccessKit`, `MAX_FONT_SCALE = 2.00`, collapsible Queue Drawer, opt-in OKLCH-clamped artwork tint, Android `48 dp` touch targets & 4-inset rotation) — zero third-party brand-clone palettes. *(Remaining WCAG2ICT code items and manual Narrator/NVDA/VoiceOver/Orca/TalkBack sessions remain honestly tracked as `IN_PROGRESS` / `PENDING MANUAL HARDWARE TEST` under Gate `A6`.)*
- **Data Layer & Local-First Transfer:** Embedded SQLite (`rusqlite` `0.32`) WAL mode with strict `(provider_id, account_id)` partitioning, **SQLite FTS5** trigram search scaling to **100,000 tracks**, `O(visible_rows)` virtualized UI, and hardened local-first transfer (`crates/transfer-core`, `crates/transfer-formats`: lossless `LibraryExport` v1.0.0 JSON, RFC 4180 CSV neutralizing `=`, `+`, `-`, `@`, `\t`, `\r`, `\n`, and Unicode full-width `＝`/`＋`/`－`/`＠`, M3U8 SSRF/traversal guards, Google Takeout ZIP-slip/symlink/zip-bomb guards, zero-secret atomic `0o600` journals, lazy `0 ms` startup overhead).
- **Provider-Neutral MIT SDK (`crates/music-sdk`):** Clean MIT facade crate covering local audio playback, FTS5 indexing, adaptive `music-power` budgets, shortcut conflict detection, and accessibility primitives (`minimal_local_player` release demo verified at `3.4 MiB` RSS) — strictly excluding all third-party provider SDKs, APIs, tokens, content, and trademarks.
- **Networking, Auth & Secrets:** `reqwest` `0.12` over pure-Rust `rustls-tls` (`danger_accept_invalid_certs` prohibited), strict SSRF redirect validation, `SecretString` (unconditional `[REDACTED]` + zeroize on drop), OAuth 2.0 PKCE (`S256`), CSRF `state` + single-use replay rejection, and OS-native credential storage (Windows Credential Manager, Linux Secret Service, Android Keystore `AES-256-GCM` with key-name AAD binding, zero plaintext fallback).

### Honest Performance & Hardware Verification Disclosure
- **Comparative `20x–50x` Goal (`Gate A5 / G5`):** Strictly an **engineering target**, NOT an achieved or published comparison against Spotify Desktop or YouTube Music Web. Default benchmark and owner-validation scripts never launch competitor applications (`BLOCKED / NOT VERIFIED` pending written permission under Spotify Policy §III 3.13 and Google/YouTube authorization).
- **Pending Physical-Device Gates:** Headless Linux `v2.1.0` single-host benchmarks pass (`23.89 ms` warm startup, `0.00%` idle CPU / `1.0 ctx/s` all-thread wakeups, `12.68 MiB` idle RSS, **`16.00 MiB` 100k loaded steady-state RSS**, **`17.58 MiB` active streaming playback + 10-band EQ RSS**, `3,510.3 FPS` headless `CpuSceneThroughput` at `15.82 MiB` RSS, `0.735 s` 100k local transfer match at `100.00%` precision). Physical iGPU sustained `>= 1,000 FPS` (`Gate A3`), whole-system `1 GiB` Linux VM (`Gate A4`), manual AT (`Gate A6`), and physical energy (`Gate A7`) are **pending real-device hardware testing** ([`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md)).

---

## 2. Priority 1: YouTube Music Technical Integration Blueprint (`ZeroLog Music Y`)

### 2.1 Strictly Compliant Authentication & Scopes
- **Flow:** Google OAuth 2.0 Authorization Code + PKCE (`S256`) launched exclusively in the system browser (Desktop: `http://127.0.0.1:<port>/callback`) or Android Chrome Custom Tabs (`zerologmusic://callback`, roadmap migration to verified HTTPS Android App Links prior to public store distribution).
- **Scope:** Strictly read-only `https://www.googleapis.com/auth/youtube.readonly` for library browsing (any future playlist write or Google Data Portability scopes remain strictly gated behind Gate `G4` / `T5`).
- **Prohibitions Verified in Code:** Zero embedded WebView Google sign-in, zero `; wv` User-Agent modification, zero `SAPISID` cookie capture, zero `/ytm-connect` cookie-paste endpoint, zero embedded Google `client_secret`.

### 2.2 Documented API Endpoints & Quota Stewardship
| Endpoint | Purpose | Quota Discipline |
| --- | --- | --- |
| `GET /youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25` | User's own playlists | On explicit connect/refresh only; zero background polling |
| `GET /youtube/v3/playlistItems?part=snippet&maxResults=50&playlistId=...` | Tracks inside an opened playlist | Lazy-loaded strictly when user opens a playlist |
| `GET /youtube/v3/videos?part=snippet&myRating=like&maxResults=50` | User's liked videos | On explicit connect/refresh only |
| `GET /youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults=25` | Explicit music video search | Submitted only on explicit user Enter/click (never keystroke spam) |

### 2.3 Playback Integrity, RMF Compliance & Local Portability
- **Zero Stream Extraction:** Undocumented InnerTube (`WEB_REMIX`), `Piped`, and `BYO yt-dlp` are completely purged across Rust crates, desktop, Android, ADRs, and web UI (`0` active hits verified).
- **Visible Official YouTube IFrame Player (`https://www.youtube.com/iframe_api`):**
  - Enforces `controls: 1`, unobstructed visible viewport (`>= 480x320` on Desktop; `>= 220x220 dp` on Android), and untouched YouTube ads/branding/links.
  - **Immediate Pause on Background/Hide:** Pauses on `document.hidden` (`visibilitychange` on Desktop) and immediately on `onPause()`, `onStop()`, or viewport hide/shrink below `220x220 dp` on Android (`MainActivity.java`).
  - **DSP & Cache Lock:** `PlaybackDomain::YouTube` sets `allows_local_dsp() == false`, `allows_offline_audio_cache() == false`, and `allows_background_audio() == false`.
- **Official Service Handoff:** Features without a documented public Data API v3 equivalent (e.g., personalized YTM Home/Quick Picks/Mood Chips, background audio playback) hand off transparently to `https://music.youtube.com/`.
- **Data Retention & Limited Use:** Volatile in-memory session data (strictly `<= 30`-day YouTube ceiling; zero restart persistence), artwork LRU `<= 96` GPU textures (`24h` SQLite cover cap), immediate wipe on Disconnect or HTTP `401` (including provider-scoped artwork & Android WebView cookie purge), and explicit Google Limited Use compliance (`PRIVACY.md`, <https://zerolog.ch/legal#privacy>).
- **Data Portability (`transfer-youtube` — Gated under `T5`):** Offline Google Takeout ZIP/folder import works 100% locally today; any live YouTube Data API v3 playlist write or Google Data Portability API integration remains fail-closed pending OAuth verification, YouTube API Services Audit / quota guidance, and Data Portability app verification.

### 2.4 Potential Partner-Authorized Pilot Architecture (Subject to Google/YouTube Approval)
If Google/YouTube wishes to explore a lightweight native desktop companion pilot, our isolated single-provider Rust shell (`edition-youtube-proposal` / **ZeroLog Music Y**) can host either:
1. An isolated, official visible YouTube IFrame/WebView2 playback surface paired with an approved quota-extended Data API v3 / YTM metadata contract; or
2. Any partner-specified official YouTube playback SDK that preserves DRM, ads, Premium entitlements, and telemetry directly to YouTube while keeping desktop chrome native Rust.

---

## 3. Priority 2: Spotify Technical Integration Blueprint (`ZeroLog Music S`)

### 3.1 Compile-Time Edition Isolation & Explicit Policy §III.5 vs. §III.11 Distinction
- **Dedicated Single-Provider Build (`ZeroLog Music S`):** Built via `cargo build --release --locked --no-default-features --features edition-spotify-proposal` (or `spotify-standalone`).
- `ProviderRegistry` compiles **only** `SpotifyProvider` alongside local files; all competing commercial streaming services (including YouTube/IFrame/Edge code) are absent from the binary (`0` forbidden hits verified via `strings -a`).
- Combining multi-service or YouTube features with live Spotify triggers a hard `compile_error!` unless an explicitly approved `spotify-approved-combined` gate is unlocked after written Spotify consent.
- **Explicit Policy Boundary:** Separating **ZeroLog Music S** from **ZeroLog Music Y** addresses competing-service playback integration under **Spotify Developer Policy §III.5**, **but does NOT by itself authorize a replacement client under Policy §III.11 or imply any Spotify affiliation or endorsement**. Public multi-user distribution remains strictly **BLOCKED (Gate `G4` / `T5` / `A11`)** pending written Spotify approval.

### 3.2 Authentication, Scopes, Endpoints & Portability Alignment
- **Flow:** OAuth 2.0 Authorization Code + PKCE (`S256`) via system browser using explicit loopback IP literal `http://127.0.0.1:<port>/callback` (`localhost` hostname strictly rejected) or Android Chrome Custom Tabs (`zerologmusic://callback`). Zero `client_secret` in binaries; zero `sp_dc` cookie capture.
- **Exact 4 Minimal Playback/Library Scopes:** `playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`.
- **Endpoints:** `GET /v1/me/playlists`, `GET /v1/me/tracks`, `GET /v1/playlists/{id}/tracks`, `GET /v1/search?type=track`, and `PUT /v1/me/player/play` (Spotify Connect device control) with `429 Retry-After` + jitter backoff and truthful `403`/`404` handling.
- **Locally Processed Permitted Metadata Transfer (`transfer-spotify` — Gated under `T5`):** Aligned with Spotify's Feb 2026 `/v1/playlists/{id}/items` and `/v1/me/library` endpoints in unit-tested code (`3/3` mock tests), kept strictly gated pending written Spotify guidance on **Policy §III.9**, **§III.5**, **§III.11**, and **Extended Quota / pilot quota eligibility** (recognizing the operator's independent natural-person status vs Extended Quota's registered-business & 250,000 MAU criteria).

### 3.3 Playback, DSP, Caching & Attribution Controls
- **Zero Audio Extraction / Zero `librespot`:** No Spotify audio bytes ever enter `crates/audio`.
- **Zero DSP / Mixing (Policy §III.7 & §III.13):** `PlaybackDomain::Spotify` and `MultiServicePolicy::can_apply_dsp()` hard-block the 10-band EQ, ReplayGain, and crossfade; exclusive `PlaybackLease` guarantees zero audio overlap (`lease_overlaps_detected == 0`).
- **Cache & Deletion (Terms §IV & §V):** Zero Spotify audio cached; volatile session metadata (`SPOTIFY_METADATA_MAX_TTL_SECS = 24h`), SQLite cover cap `24h`, GPU LRU `<= 96` textures; Disconnect or `401` immediately wipes OS Keyring / Android Keystore (`sec_spotify_oauth_token.enc`) tokens, in-memory lists, provider-scoped artwork, and queues.
- **Attribution & Backlinks (Policy §II.4, §II.8):** Every Spotify track preserves original metadata, cover art, Spotify attribution, and a direct `https://open.spotify.com/track/{id}` backlink.

---

## 4. Security, Supply Chain & Audit Artifacts

| Audit Artifact | Repository Path | Verification Method |
| --- | --- | --- |
| Full Desktop + Android 16 Threat Model | [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) | 7-category review including transfer format/CSV/Takeout/journal hardening |
| Machine-Readable Compliance Registry | [`policy/approval-registry.json`](../../policy/approval-registry.json) | JSON schema validated; explicit `PASS`/`BLOCKED` status & verified operator identity |
| Provider Compliance Matrix | [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) | Clause-by-clause mapping with exact file/function citations |
| Canonical Acceptance & Release Gates | [`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md) · [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md) | Synchronized `G0`–`G8` × `T0`–`T7` × `A1`–`A11` ledger |
| Dependency & License Gate | [`deny.toml`](../../deny.toml) | `cargo deny check` + `cargo audit` + `--locked` builds |
| Software Bill of Materials (SBOM) | [`sbom/sbom.cdx.json`](../../sbom/sbom.cdx.json) | CycloneDX 1.5 JSON (`node sbom/generate-sbom.mjs --strict`: `815` components) |
| Automated Test & Benchmark Report | [`docs/compliance/test-report.md`](../compliance/test-report.md) | `283` automated Rust tests passing; non-run hardware & G4/G5 gates transparently disclosed |
| Turnkey Owner Real-Device Validation | [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md) | 100% local, privacy-redacted, Gate G5-compliant laptop & Android validation package |
