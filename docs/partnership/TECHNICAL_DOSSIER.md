# ZeroLog Music — Technical Partnership Dossier (`docs/partnership/TECHNICAL_DOSSIER.md`)

**Prepared By:** ZeroLog (`info@zerolog.ch`)  
**Date:** 2026-12-08  
**Target Engineering Reviewers:** **1. YouTube Music / Google Engineering** · **2. Spotify Platform & Developer Policy Engineering**  
**Primary Architectural References:** [`docs/ARCHITECTURE.md`](../ARCHITECTURE.md) · [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)

---

## 1. Architecture Summary for Partner Engineering Review

ZeroLog Music is implemented as a modular Rust Cargo workspace (`rust-version = "1.81"`, `Cargo.lock` pinned, MIT licensed for ZeroLog-authored code) targeting Windows 10/11 `x86_64`, Linux `x86_64` (Wayland/X11), and Android 16 (API 36, `arm64-v8a`, 16 KB ELF page-size aligned).

### Core Technology Choices
- **UI & Graphics:** `egui` / `eframe` `0.31.1` on `wgpu` `24.0` (DX12 / Vulkan / GL fallback) with explicit `IntegratedGpu`-first adapter selection (`crates/gpu`) and **render-on-demand** (`0 FPS` when idle or minimized).
- **Visual System:** Council-selected **Concept A ("ZeroLog Swiss Console")** (`docs/design/COUNCIL.md`) with WCAG 2.2 AA contrast, AccessKit accessibility, collapsible Queue Drawer, and opt-in OKLCH-clamped artwork tint — zero brand-clone palettes or foreign trademarks.
- **Data Layer:** Embedded SQLite (`rusqlite` `0.32`) in WAL mode with strict `(provider_id, account_id)` row partitioning, SQLite **FTS5** full-text search scaling to **100,000 tracks**, and `O(visible_rows)` virtualized UI scrolling.
- **Networking & TLS:** `reqwest` `0.12` using pure-Rust `rustls-tls` (`danger_accept_invalid_certs` prohibited), explicit timeouts, `429 Retry-After` + jitter backoff, and strict SSRF URL validation across redirect hops.
- **Secrets & Auth (`crates/auth`):** `SecretString` (unconditional `[REDACTED]` formatting + zeroize on drop), OAuth 2.0 Authorization Code with PKCE (`S256`), strict callback URI + CSRF `state` + single-use replay rejection, and OS-native encrypted credential storage with zero plaintext fallback.

---

## 2. Priority 1: YouTube Music Technical Integration Blueprint

### 2.1 Strictly Compliant Authentication & Scopes
- **Flow:** Google OAuth 2.0 Authorization Code + PKCE (`S256`) launched exclusively in the system browser (Desktop: `http://127.0.0.1:<port>/callback`) or Android Chrome Custom Tabs (`zerologmusic://callback`, roadmap migration to verified HTTPS Android App Links prior to public store release).
- **Scope:** Strictly read-only `https://www.googleapis.com/auth/youtube.readonly`.
- **Prohibitions Verified in Code:** Zero embedded WebView Google sign-in, zero `; wv` User-Agent modification, zero `SAPISID` cookie capture, zero `/ytm-connect` cookie-paste endpoint, zero embedded Google `client_secret`.

### 2.2 Documented API Endpoints & Quota Stewardship
| Endpoint | Purpose | Quota Discipline |
| --- | --- | --- |
| `GET /youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25` | User's own playlists | On explicit connect/refresh only; zero background polling |
| `GET /youtube/v3/playlistItems?part=snippet&maxResults=50&playlistId=...` | Tracks inside an opened playlist | Lazy-loaded strictly when user opens a playlist |
| `GET /youtube/v3/videos?part=snippet&myRating=like&maxResults=50` | User's liked videos | On explicit connect/refresh only |
| `GET /youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults=25` | Explicit music video search | Submitted only on explicit user Enter/click (never keystroke spam) |

### 2.3 Playback Integrity & RMF Compliance
- **Zero Stream Extraction:** Undocumented InnerTube (`WEB_REMIX`), `Piped`, and `BYO yt-dlp` are completely removed from Rust, Android, ADRs, and web UI.
- **Visible Official YouTube IFrame Player (`https://www.youtube.com/iframe_api`):**
  - Enforces `controls: 1`, unobstructed visible viewport (`>= 480x320` on Desktop; `>= 220x220 dp` on Android), and untouched YouTube ads/branding/links.
  - **Immediate Pause on Background/Hide:** Pauses on `document.hidden` (`visibilitychange` on Desktop) and immediately on `onPause()`, `onStop()`, or viewport hide/shrink below `220x220 dp` on Android (`MainActivity.java`).
  - **DSP & Cache Lock:** `PlaybackDomain::YouTube` sets `allows_local_dsp() == false`, `allows_offline_audio_cache() == false`, and `allows_background_audio() == false`.
- **Official Service Handoff:** Features without a documented public Data API v3 equivalent (e.g., personalized YTM Home/Quick Picks/Mood Chips, background audio playback) hand off transparently to `https://music.youtube.com/`.
- **Data Retention & Limited Use:** Volatile in-memory session data (strictly `<= 30`-day YouTube ceiling; zero restart persistence), artwork LRU `<= 96` GPU textures (`24h` SQLite cover cap), immediate wipe on Disconnect or HTTP `401`, and explicit Google Limited Use compliance (`PRIVACY.md`).

### 2.4 Potential Partner-Authorized Pilot Architecture (Subject to Google/YouTube Approval)
If Google/YouTube wishes to explore a lightweight native desktop companion pilot, our shared Rust shell (`Edition 3: YouTube Music Integration Proposal`) can host either:
1. An isolated, official visible YouTube IFrame/WebView2 playback surface paired with an approved quota-extended Data API v3 / YTM metadata contract; or
2. Any partner-specified official YouTube playback SDK that preserves DRM, ads, Premium entitlements, and telemetry directly to YouTube while keeping the desktop navigation chrome pure Rust (`< 35 MiB` native shell footprint).

---

## 3. Priority 2: Spotify Technical Integration Blueprint

### 3.1 Compile-Time Edition Isolation (Policy §III.5 & §III.11)
- **Edition 4 (`Spotify Integration Proposal`):** Built with `cargo build --release --locked --no-default-features --features spotify-standalone`.
- `ProviderRegistry` compiles **only** `SpotifyProvider`; all competing commercial streaming services are absent from the binary.
- Attempting to compile `multi-service` + `spotify-standalone` together triggers a hard `compile_error!` unless an explicitly approved `spotify-approved-combined` gate is unlocked after written Spotify consent.

### 3.2 Authentication, Scopes & Endpoints
- **Flow:** OAuth 2.0 Authorization Code + PKCE (`S256`) via system browser using explicit loopback IP literal `http://127.0.0.1:<port>/callback` (`localhost` hostname strictly rejected per Spotify's Nov 2025 redirect URI rules) or Android Chrome Custom Tabs (`zerologmusic://callback`). Zero `client_secret` in binaries; zero `sp_dc` cookie capture.
- **Exact 4 Minimal Scopes:** `playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`.
- **Endpoints:** `GET /v1/me/playlists`, `GET /v1/me/tracks`, `GET /v1/playlists/{id}/tracks`, `GET /v1/search?type=track`, and `PUT /v1/me/player/play` (Spotify Connect device control) with `429 Retry-After` + jitter backoff and truthful `403` (Dev Mode / Premium required) and `404` (no active Connect device) UX handling.

### 3.3 Playback, DSP, Caching & Attribution Controls
- **Zero Audio Extraction / Zero `librespot`:** No Spotify audio bytes ever enter `crates/audio`.
- **Zero DSP / Mixing (Policy §III.7 & §III.13):** `PlaybackDomain::Spotify` and `MultiServicePolicy::can_apply_dsp()` hard-block the 10-band EQ, ReplayGain, and crossfade; exclusive `PlaybackLease` guarantees zero audio overlap (`lease_overlaps_detected == 0` verified across 100-switch stress runs).
- **Cache & Deletion (Terms §IV & §V):** Zero Spotify audio cached; volatile session metadata (`SPOTIFY_METADATA_MAX_TTL_SECS = 24h`), SQLite cover cap `24h`, GPU LRU `<= 96` textures; Disconnect or `401` immediately wipes OS Keyring / Android Keystore (`sec_spotify_oauth_token.enc`) tokens, in-memory lists, and queues.
- **Attribution & Backlinks (Policy §II.4, §II.8):** Every Spotify track preserves original metadata, cover art, Spotify attribution, and a direct `https://open.spotify.com/track/{id}` backlink.

---

## 4. Security, Supply Chain & Audit Artifacts

| Audit Artifact | Repository Path | Verification Method |
| --- | --- | --- |
| Full Desktop + Android 16 Threat Model | [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) | 7-category review (ATO, Callback, Token Theft, WebView Bridge, Media/Metadata, Cache, Supply Chain) |
| Machine-Readable Compliance Registry | [`policy/approval-registry.json`](../../policy/approval-registry.json) | JSON schema validated; explicit `PASS`/`BLOCKED` status per clause |
| Provider Compliance Matrix | [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) | Clause-by-clause mapping with exact file/function citations |
| Dependency & License Gate | [`deny.toml`](../../deny.toml) | `cargo deny check` + `cargo audit` + `--locked` builds |
| Software Bill of Materials (SBOM) | [`sbom/generate-sbom.mjs`](../../sbom/generate-sbom.mjs) | CycloneDX 1.5 JSON (`sbom/sbom.cdx.json`) |
| Reproducible Benchmark Protocol (Gate G5 Safe) | [`benchmarks/README.md`](../../benchmarks/README.md) · [`benchmarks/schema-v2.json`](../../benchmarks/schema-v2.json) | ZeroLog-only + synthetic workloads by default; competitor runs blocked without written permission |
