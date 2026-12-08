# Provider Permissions, Unresolved Constraints & Release Gate Decision

**Branch:** `feat/compliance-security-v021` (remediation of baseline `v0.2.0` / `dd0e871`)  
**Date:** 2026-12-08  
**Maintainer Contact:** ZeroLog (`info@zerolog.ch`)

> **Important Distinction:** Code hardening in `feat/compliance-security-v021` fixes technical compliance violations present in `v0.2.0` (embedded WebView auth, cookie capture, hidden WebView playback, Piped/`yt-dlp` extraction, plaintext token storage, dataset mixing, provider-named themes). **Technical fixes alone do NOT constitute written provider permission.** Maintainer approval alone is not provider permission.

---

## 1. Per-Provider Integration Availability & Permission Manifest

| Provider | Technical Remediation in `feat/compliance-security-v021` | Documented Public API Status | Written Provider Permission Status | Public Release Readiness |
|---|---|---|---|---|
| **Local Audio & Public Radio** | Unchanged native Symphonia + 10-band EQ + WASAPI/AAudio; strict workspace isolation | N/A (local files & user-selected public HTTPS radio) | Not required | **READY** |
| **Spotify** | Official OAuth 2.0 PKCE (`S256`) via system browser / Custom Tabs; OS Keyring / Android Keystore (`AES-256-GCM`); Spotify Web API v1 + Spotify Connect device control + official app handoff; zero stream extraction; DSP/EQ blocked (`PlaybackDomain::Spotify`); strict workspace isolation; neutral theme naming (`Library`) | Official Web API v1 & Spotify Connect exist, **but** new apps default to Development Mode (strict user cap) and require Extended Quota Mode approval for public multi-user distribution | **PENDING — NOT YET APPROVED.** Requires written Spotify permission/confirmation regarding Developer Policy **III.5** (competing music services in the same app) and **III.11** (replicating/replacing core Spotify experience), plus Extended Quota Mode approval | **GATED (requires Spotify written response before claiming public multi-user Spotify integration)** |
| **YouTube / YouTube Music** | Embedded WebView auth, `; wv` UA spoofing, `SAPISID` capture, InnerTube `WEB_REMIX` runtime, hidden `alpha=0.01f` WebView, Piped, and `yt-dlp` **removed** from executable paths. Migrated to Google OAuth 2.0 PKCE (`youtube.readonly`) via system browser / Custom Tabs + official YouTube Data API v3 + visible official YouTube IFrame Player (`controls=1`, `>= 220x220 dp` mobile / `>= 480x320` desktop, pauses on background/hide) + official YouTube Music app handoff | Official YouTube Data API v3 (`playlists`, `playlistItems`, `videos?myRating=like`, `search`) + official IFrame Player API exist. **No public documented YouTube Music API** exists for Music-only home feeds, Quick Picks, Speed Dial, Mood Chips, or background audio-only playback | **PENDING — NOT YET APPROVED.** Google OAuth consent screen verification (`youtube.readonly`) + YouTube API audit / independent-value check required for broad public user caps; any future YouTube Music-specific API access requires express Google/YouTube authorisation | **GATED for broad Google OAuth user caps until consent screen verification completes; official handoff + user-provided/verified OAuth client work within documented Data API v3 & IFrame rules** |

---

## 2. Spotify Policy Constraints (III.5, III.11 & Quota Modes)

1. **Spotify Developer Policy III.5 (No Competing Services Integration):** Restricts integrating Spotify alongside competing music streaming services in a way that mixes or equates them. Even with strict `ActiveWorkspace` separation, zero cross-provider queues, and explicit manual switching in `feat/compliance-security-v021`, **neither free MIT distribution, separate tabs, user accounts, nor disclaimers automatically waive III.5**.
2. **Spotify Developer Policy III.11 (No Replicating/Replacing Core Experiences):** Restricts apps that replicate or replace the core Spotify client experience without written permission.
3. **Spotify Quota Modes:** Without Extended Quota Mode approval, a Spotify client ID operates in Development Mode (allowlisted test users only). ZeroLog Music does **not** pool client IDs, rotate credentials, or bypass quota limits.
4. **Required Maintainer Action:** Send a truthful written permission & Extended Quota Mode inquiry to Spotify **only after** `feat/compliance-security-v021` is reviewed and published (see §4 below), explicitly asking whether:
   - Spotify Connect / Web API v1 integration may coexist in separate workspaces alongside a local audio player and optional YouTube Data API v3 workspace; and
   - The neutral `Library` / `Discovery` / `Classic` layouts and screenshots meet Spotify Design & Branding Guidelines.
   - **No response is NOT approval.**

---

## 3. YouTube Capability-by-Capability Migration Matrix

Undocumented YouTube Music InnerTube (`music.youtube.com/youtubei/v1/*`) calls and cookie auth (`SAPISIDHASH`) have been **removed** from active runtime paths in `feat/compliance-security-v021` (historical reference preserved on git tag `v0.2.0` / `dd0e871`).

| Capability | `v0.2.0` Mechanism (Non-Compliant) | `feat/compliance-security-v021` Mechanism (Documented Official APIs Only) | Gap / What Cannot Be Done Without Express Google/YouTube Permission |
|---|---|---|---|
| **Authentication** | Embedded WebView + `; wv` UA stripping + `SAPISID` cookie capture / desktop cookie paste | System browser / Custom Tabs Google OAuth 2.0 PKCE (`youtube.readonly`, RFC 8252 loopback / Android deep link) | Requires Google Cloud OAuth consent screen verification for unrestricted public user counts |
| **User Playlists** | InnerTube `browse` (`FEmusic_liked_playlists`) | Official YouTube Data API v3 `GET /youtube/v3/playlists?part=snippet,contentDetails&mine=true` | Returns user's YouTube playlists; does not expose YouTube Music-exclusive auto-generated shelves |
| **Playlist Tracks** | InnerTube `browse` (`VL<playlistId>`) | Official YouTube Data API v3 `GET /youtube/v3/playlistItems?part=snippet,contentDetails&playlistId=...` | Supported cleanly via official Data API v3 |
| **Liked Music / Videos** | InnerTube `browse` (`FEmusic_liked_videos` / `VLLM`) | Official YouTube Data API v3 `GET /youtube/v3/videos?part=snippet,contentDetails&myRating=like` | Returns liked YouTube videos generally (not filtered solely to YTM audio-only catalog) |
| **Search** | InnerTube `search` / Piped `/search` / `yt-dlp ytsearch` | Official YouTube Data API v3 `GET /youtube/v3/search?part=snippet&type=video&videoCategoryId=10` | Quota-metered (`100 units` per search); lazy-loaded on explicit user search only |
| **Home Feed / Quick Picks / Speed Dial / Mood Chips** | InnerTube `browse` (`FEmusic_home`) | **Unavailable via documented public API.** Replaced cleanly by user's authorised YouTube playlists, liked videos, and explicit search, plus labelled **Open YouTube Music** official handoff | No documented public YouTube Data API v3 endpoint exists for personalized YTM Home/Quick Picks/Mood Chips; requires express YouTube API partnership |
| **Playback** | Hidden `alpha=0.01f` WebView in Android Song mode; Piped / `yt-dlp` stream extraction | **Visible official YouTube IFrame Player** (`youtube.com/embed/<id>?enablejsapi=1&controls=1`, `>= 220x220 dp` mobile / `>= 480x320` desktop) that pauses immediately on `onPause`/`onStop`/`visibilitychange`, plus explicit **Open in YouTube Music** handoff | Background audio-only YouTube playback, ad removal, and audio stream extraction are **intentionally not implemented** — prohibited by YouTube API Terms |

---

## 4. Outreach Email Preflight Decision (`BLOCKED` on `v0.2.0`)

During Preflight Step 2 of `zerolog-music-partnership-outreach.md`, both draft outreach emails (`ytmusic-support@google.com` and `office@spotify.com`) were checked against the currently published public `v0.2.0` codebase (`dd0e871`) and **STOPPED (`BLOCKED`)** — **0 emails sent, 0 drafts created**:

1. **YouTube Music Email (`ytmusic-support@google.com`) — `BLOCKED` on `v0.2.0`:**
   - Draft claimed *"zero scraping or circumvention"* and *"standard embedded playback"* with *"no audio stream extraction"*.
   - Public `v0.2.0` contained: hidden `alpha=0.01f / View.INVISIBLE` YouTube WebView (`apps/mobile/.../MainActivity.java:212-238`), `; wv` UA stripping + `SAPISID` capture (`MainActivity.java:256-314`), desktop `/ytm-connect` cookie paste (`apps/desktop/src/local_bridge.rs:58-221`), active Piped stream extraction (`apps/mobile/src/connectors.rs:550-650`), and `yt-dlp` execution (`crates/providers/src/youtube.rs`).
2. **Spotify Email (`office@spotify.com`) — `BLOCKED` on `v0.2.0`:**
   - Draft claimed *"standard Spotify authorisation flows"*, *"no circumvention"*, and implied pure official playback compliance.
   - Public `v0.2.0` contained: `sp_dc` cookie capture via embedded WebView (`MainActivity.java:301-326`), plaintext token JSON files (`mobile_prefs.json` / `desktop_prefs.json`), provider-named theme `Spotify` + mixed provider catalog/queue, and third-party extractors in the same repo.

### Conditions to Unblock Outreach Emails
1. Maintainer reviews and merges `feat/compliance-security-v021` to `main` (and publishes `v0.2.1` or updates the public repository branch referenced in the email).
2. Maintainer updates the YouTube Music outreach draft text so it accurately reflects `feat/compliance-security-v021`: official Google OAuth 2.0 PKCE + YouTube Data API v3 + visible official YouTube IFrame Player (and explicitly requests permission/partnership for any future YouTube Music-specific API capabilities rather than claiming InnerTube is currently active).
3. Maintainer verifies the operator/privacy URL (`https://zerolog.ch/music-player/privacy`) and approves sending both emails from `info@zerolog.ch`.

---

## 5. P0 Release Gate Decision

- **Status:** **HOLD FOR MAINTAINER REVIEW (DO NOT AUTO-PUBLISH).**
- **Do NOT** overwrite or silently mutate the existing `v0.2.0` GitHub release.
- **Recommended Maintainer Path:**
  1. Review commits on `feat/compliance-security-v021`, `docs/compliance/test-report.md`, and `docs/compliance/proposed-v0.2.1-release-notes.md`.
  2. Decide whether to publish `v0.2.1` immediately as a **security & compliance hardening release** (clearly marking Spotify Extended Quota & Google OAuth verification status in the release notes, with Local Audio + Radio + user-configured OAuth ready out of the box), or hold `v0.2.1` until Spotify/Google written responses arrive.
  3. Once `main` reflects `feat/compliance-security-v021`, authorise sending the revised partnership & permission inquiry emails to YouTube Music and Spotify.
