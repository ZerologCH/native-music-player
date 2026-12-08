# ZeroLog Music — Feature Parity & Edition Inventory (`v0.2.0` vs. `feat/compliance-security-v021`)

**Date:** 2026-12-08  
**Baseline Tag:** `v0.2.0` (`dd0e871`)  
**Hardened Branch:** `feat/compliance-security-v021` (base `d414a86` + Wave 2 remediation)  
**Zero Silent Removals Guarantee:** Every capability present in `v0.2.0` is accounted for explicitly below across all four auditable product editions. No feature has been silently dropped; every restriction or removal is justified with its exact policy clause and compliant alternative.

---

## 1. Status Taxonomy

| Status Badge | Exact Meaning |
| --- | --- |
| **`Available`** | Fully functional, verified, and policy-compliant without third-party commercial approval. |
| **`Gated / Approval Pending`** | Implemented using documented official APIs behind strict policy/compile gates; unrestricted multi-user distribution requires written provider approval, quota extension, or OAuth verification. |
| **`Official Handoff`** | Launches the provider's official web service or native app via strictly validated `https://` OS handoff (zero scraping, zero shell execution). |
| **`Removed Non-Compliant`** | Intentionally deleted from executable paths because the `v0.2.0` implementation conflicted with provider Terms of Service, OAuth security standards, or privacy rules. |

---

## 2. The Four Auditable Product Editions

| Edition | Cargo Profile / Scope | Target Audience | Commercial Streaming Providers Active by Default? |
| --- | --- | --- | --- |
| **Edition 1: ZeroLog Music Core** | `core` / local-first default posture | Public MIT open-source users (Windows, Linux, Android 16) | **No.** 100% local audio (`FLAC`/`MP3`/`AAC`/`OGG`/`WAV`), public HTTPS radio, self-hosted servers (Subsonic/Jellyfin/Plex), and Bandcamp `ExternalLink`. |
| **Edition 2: ZeroLog Music Multi-Provider [Gated]** | `multi-service` (workspace default with strict fail-closed gates) | Evaluators & users with self-configured or future-approved credentials | **Gated.** Strict `ActiveWorkspace` isolation (`Local & Radio`, `Spotify`, `YouTube`). No cross-provider search/queue/DSP mixing. Unconfigured commercial providers perform truthful `Official Handoff`. |
| **Edition 3: YouTube Music Integration Proposal** | Dedicated single-provider partner evaluation profile (YouTube Music only) | Google / YouTube Music engineering & partner review | **Proposal / Gated.** Official Google OAuth 2.0 PKCE (`youtube.readonly`), YouTube Data API v3, visible official YouTube IFrame Player (`controls=1`, pauses on hide/background), plus partner-approved native/SDK playback path if authorized. |
| **Edition 4: Spotify Integration Proposal** | `--no-default-features --features spotify-standalone` (Spotify only) | Spotify engineering & developer policy review | **Proposal / Gated.** Compiles `SpotifyProvider` exclusively (zero competing streaming services per Policy III.5/III.11), official PKCE (`127.0.0.1`), Web API v1 + Spotify Connect device control, zero DSP/EQ/caching. |

---

## 3. Complete Feature Parity Matrix (`v0.2.0` vs. All 4 Hardened Editions)

### 3.1 Core Audio Engine, Local Library, Radio & Self-Hosted

| Feature / Capability | `v0.2.0` (`dd0e871`) | Ed. 1: ZeroLog Music Core | Ed. 2: Multi-Provider `[Gated]` | Ed. 3: YouTube Music Proposal | Ed. 4: Spotify Proposal | Notes & Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| Local Audio Decode (`FLAC`, `MP3`, `AAC/M4A`, `Ogg/Vorbis`, `WAV`) via Symphonia | Present | **`Available`** | **`Available`** | N/A (single-provider build) | N/A (single-provider build) | Pure-Rust CPU decode (`crates/audio`); zero change in core capability. |
| Real-Time Audio Output (WASAPI / PipeWire / ALSA / Oboe AAudio) | Present | **`Available`** | **`Available`** | Provider-owned player | Provider-owned Connect / SDK | Lock-free `SpscRingBuffer`; zero alloc/lock in audio callback. |
| 10-Band Biquad EQ & ReplayGain DSP | Present | **`Available`** | **`Available`** *(Local/Radio/Self-Hosted only)* | Disabled (YouTube ToS §III.E) | Disabled (Spotify Policy III.7/III.13) | Enforced by `PlaybackDomain::allows_local_dsp()` & `MultiServicePolicy::can_apply_dsp()`. |
| Local Folder Scan (Desktop) & MediaStore Scan (Android 16) | Present | **`Available`** | **`Available`** | N/A | N/A | Zero network egress; Android 16 `READ_MEDIA_AUDIO`. |
| 100,000-Track SQLite FTS5 Search & Virtualized Track Table | 10k LIKE scan | **`Available`** *(Upgraded to 100k FTS5)* | **`Available`** *(Upgraded to 100k FTS5)* | **`Available`** *(Session metadata)* | **`Available`** *(Session metadata)* | Upgraded from `v0.2.0` for 20x/50x performance target. |
| Local Playlist Import (`.m3u` / `.m3u8` / `.pls`) with Traversal & SSRF Guard | Present | **`Available`** | **`Available`** | N/A | N/A | `nmp-core::playlist_io::validate_local_playlist_path`. |
| Curated Public HTTPS Internet Radio (SRG SSR, FluxFM, SomaFM) | Present | **`Available`** | **`Available`** | N/A | N/A | Direct broadcaster HTTPS streams; zero ZeroLog relay. |
| Self-Hosted Servers (OpenSubsonic/Navidrome, Jellyfin, Plex) | Present in `crates/providers` | **`Available`** *(User-operated server)* | **`Available`** *(User-operated server)* | N/A | N/A | User-supplied server URL & OS-keyring credentials (`ADR-012`). |
| Bandcamp Integration | External-only | **`Official Handoff`** | **`Official Handoff`** | N/A | N/A | Purchased local FLAC/MP3 play via Local; web catalog via `https://` (`ADR-010`). |
| Background Audio Playback (Local & Public Radio) | Present | **`Available`** | **`Available`** *(Local/Radio only)* | Disabled (YouTube RMF) | Delegated to Spotify Connect device | Strictly scoped to `PlaybackDomain::Local`. |

### 3.2 UI, Ergonomics, Accessibility & Architecture

| Feature / Capability | `v0.2.0` (`dd0e871`) | Ed. 1: ZeroLog Music Core | Ed. 2: Multi-Provider `[Gated]` | Ed. 3: YouTube Music Proposal | Ed. 4: Spotify Proposal | Notes & Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| Three Instant-Switch Layouts (`Library`, `Discovery`, `Classic`) | Named `"Spotify"`, `"YT Music"`, `"VLC"` | **`Available`** *(Neutral Swiss Console)* | **`Available`** *(Neutral Swiss Console)* | **`Available`** *(Brand-compliant theme)* | **`Available`** *(Spotify Guidelines compliant)* | Saved `v0.2.0` layout preferences migrate seamlessly without data loss. |
| Zero-Interruption Live Layout Switch (`Ctrl+1/2/3`, `Alt+1/2/3`, 1-tap mobile) | `Ctrl+1/2/3` desktop, 1-tap mobile | **`Available`** | **`Available`** | **`Available`** | **`Available`** | Preserves playback position, queue, and search query. |
| Collapsible Queue Drawer (Concept A + Concept C Borrowing) | Not present in desktop shell | **`Available`** *(New)* | **`Available`** *(New)* | **`Available`** *(New)* | **`Available`** *(New)* | Added per Council Round 1/2 resolution (`docs/design/COUNCIL.md`). |
| Opt-In OKLCH-Clamped Artwork Tint (Concept A + Concept B Borrowing) | Unclamped RGB wash | **`Available`** *(OKLCH-clamped)* | **`Available`** *(OKLCH-clamped)* | **`Available`** *(OKLCH-clamped)* | **`Available`** *(OKLCH-clamped)* | Guarantees WCAG 2.2 AA text contrast and `0 FPS` idle GPU budget. |
| Provider-Imitation Emblems (Red Play Circle, VLC Cone, Brand Hex Accents) | Present | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Replaced with original ZeroLog geometric marks & Concept A Swiss Console palette. |
| True Render-on-Demand (`0 FPS` Idle) & iGPU-Preferred `wgpu` | 500 ms idle timer bug | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | Eliminates unnecessary idle repaints and GPU wakeups. |
| WCAG 2.2 AA Contrast, Visible Focus Rings & AccessKit | Incomplete desktop focus/hover | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | Restores desktop hover, visible focus outlines, keyboard navigation. |
| Zero ZeroLog Telemetry & Offline-First Startup | Present | **`Available`** | **`Available`** | **`Available`** | **`Available`** | Verified `startup_network_calls = 0`, `telemetry_enabled = false`. |

### 3.3 Authentication, Security & Privacy

| Feature / Capability | `v0.2.0` (`dd0e871`) | Ed. 1: ZeroLog Music Core | Ed. 2: Multi-Provider `[Gated]` | Ed. 3: YouTube Music Proposal | Ed. 4: Spotify Proposal | Notes & Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| System Browser / Custom Tabs OAuth 2.0 PKCE (`S256`) | Present (optional) | N/A | **`Gated / Approval Pending`** | **`Gated / Approval Pending`** | **`Gated / Approval Pending`** | Strict `state`, redirect URI, single-use replay, and `?error=access_denied` checks. |
| OS-Backed Encrypted Credential Storage (Windows Credential Manager, Linux Secret Service, Android Keystore `AES-256-GCM` `sec_<key>.enc`) | Plaintext `desktop_prefs.json` / `mobile_prefs.json` | **`Available`** *(Self-hosted tokens)* | **`Available`** | **`Available`** | **`Available`** | Zero plaintext fallback; legacy `ytm_session.json` purged on upgrade. |
| Embedded WebView Google/Spotify Sign-In & `; wv` User-Agent Stripping | Present (`MainActivity.java`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Violates Google OAuth Embedded WebView policy & Spotify Developer Terms §IV. |
| Browser Cookie Capture (`SAPISID`, `sp_dc`) & Desktop `/ytm-connect` Cookie Paste | Present (`MainActivity.java`, `local_bridge.rs`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Violates OAuth security best practices & provider Terms of Service. |
| In-App First-Connect Disclosure, Privacy Sheet & 1-Click Disconnect Purge | Missing | **`Available`** | **`Available`** | **`Available`** | **`Available`** | Immediately deletes provider tokens, session lists, active queue, and artwork/cookies. |
| Automatic `401` Expiry Credential Wipe & Explicit Re-Auth | Error toast only | N/A | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | **`Available`** *(Hardened)* | Prevents retaining stale/revoked tokens. |

### 3.4 YouTube / YouTube Music Capabilities

| Feature / Capability | `v0.2.0` (`dd0e871`) | Ed. 1: ZeroLog Music Core | Ed. 2: Multi-Provider `[Gated]` | Ed. 3: YouTube Music Proposal | Ed. 4: Spotify Proposal | Notes & Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| 1-Click Entry (`Connect YouTube Music`) | Present (cookie/WebView) | Not included | **`Official Handoff`** / **`Gated / Approval Pending`** | **`Gated / Approval Pending`** | Excluded (Policy III.5) | Launches Google OAuth PKCE if verified Client ID configured; otherwise truthful `https://music.youtube.com/` handoff. |
| User Playlists, Playlist Tracks, Liked Videos & Search via YouTube Data API v3 | InnerTube `WEB_REMIX` | Not included | **`Gated / Approval Pending`** | **`Gated / Approval Pending`** | Excluded | Official `youtube.readonly` Data API v3 (`playlists`, `playlistItems`, `videos?myRating=like`, `search`). |
| Visible Official YouTube IFrame Player (`controls=1`, `>=220x220 dp` mobile / `>=480x320` desktop) | Present on desktop; hidden `Song` mode on mobile | Not included | **`Gated / Approval Pending`** | **`Gated / Approval Pending`** | Excluded | Strictly visible, pauses immediately on `onPause`/`onStop`/`visibilitychange`, ads & attribution intact. |
| Hidden `alpha=0.01f` / `View.INVISIBLE` Mobile `Song` Mode (Background YT Audio) | Present (`MainActivity.java:601-603`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Excluded | Violates YouTube RMF & Developer Policies §III.E; replaced by explicit **Open in YouTube Music** `Official Handoff`. |
| Undocumented InnerTube (`music.youtube.com/youtubei/v1/*`) Home / Quick Picks / Mood Chips | Present (`innertube.rs`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Official Handoff`** *(Partner API requested)* | Excluded | Undocumented API removed from active paths; partner-authorized YTM API explicitly proposed in `docs/partnership/`. |
| Third-Party Stream Extractors (`Piped` & `BYO yt-dlp` Opt-In) | Present (`connectors.rs`, `youtube.rs`, `web/`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Excluded | Completely purged from Rust, Android, ADRs, and web UI. |

### 3.5 Spotify Capabilities

| Feature / Capability | `v0.2.0` (`dd0e871`) | Ed. 1: ZeroLog Music Core | Ed. 2: Multi-Provider `[Gated]` | Ed. 3: YouTube Music Proposal | Ed. 4: Spotify Proposal | Notes & Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| 1-Click Entry (`Connect Spotify`) | Present (PKCE + `sp_dc` fallback) | Not included | **`Official Handoff`** / **`Gated / Approval Pending`** | Excluded | **`Gated / Approval Pending`** | PKCE (`S256`) with 4 minimal scopes if approved Client ID present; otherwise `https://open.spotify.com/` handoff. |
| Playlists, Liked Tracks & Search via Spotify Web API v1 | Present (mixed with YT/Local) | Not included | **`Gated / Approval Pending`** *(Isolated workspace)* | Excluded | **`Gated / Approval Pending`** | Strictly isolated workspace; `429 Retry-After` + jitter backoff; subject to Dev Mode (5 users) / Extended Quota Mode. |
| Playback via Spotify Connect (`PUT /v1/me/player/play`) + Official App Handoff | Present | Not included | **`Gated / Approval Pending`** | Excluded | **`Gated / Approval Pending`** | Zero raw audio extraction; local EQ/DSP blocked (`PlaybackDomain::Spotify`). |
| Cross-Provider Combined Catalog, Search & Queue Mixing | Present (`all_tracks_cloned`) | **`Removed Non-Compliant`** | **`Removed Non-Compliant`** | Excluded | Excluded (Compile-time) | Violates Spotify Policy III.5 & III.7; replaced by strict `ActiveWorkspace` & compile-time `spotify-standalone`. |
| Other Commercial Providers (Apple Music, TIDAL, SoundCloud, Deezer, Qobuz, Amazon Music) | Blocked / Roadmap | Not included | **`Gated / Approval Pending`** / Blocked | Excluded | Excluded | Remain fail-closed referencing `ADR-004` through `ADR-009`. |

---

## 4. Verification Summary

- **Zero Silent Feature Loss:** All local audio, 10-band EQ, radio, self-hosted server, 3-layout live switching, and honest provider entry-point capabilities are preserved or upgraded (`100k` FTS5, Queue Drawer, OKLCH tint, WCAG AA, true `0 Hz` idle).
- **Zero Non-Compliant Carryover:** Every P0 compliance defect identified in `v0.2.0` (embedded WebView auth, `SAPISID`/`sp_dc` cookie capture, hidden YouTube playback, InnerTube runtime, Piped, `BYO yt-dlp`, plaintext tokens, cross-provider mixing, brand-clone themes) has been explicitly removed and replaced by either an official API path or truthful `Official Handoff`.
