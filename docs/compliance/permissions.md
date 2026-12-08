# Provider Permissions, Unresolved Constraints & Release Gate Decision

**Branch:** `feat/compliance-security-v021` (remediation of baseline `v0.2.0` / `dd0e871`)  
**Date:** 2026-12-08  
**Maintainer Contact:** ZeroLog (`info@zerolog.ch`)  
**Machine-Readable Registry:** [`policy/approval-registry.json`](../../policy/approval-registry.json) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)

> **Important Distinction:** Code hardening in `feat/compliance-security-v021` fixes technical compliance violations present in `v0.2.0` (embedded WebView auth, cookie capture, hidden WebView playback, Piped/`yt-dlp` extraction, plaintext token storage, dataset mixing, provider-named themes, and unauthorized default competitor benchmarking). **Technical fixes alone do NOT constitute written provider permission.** Maintainer approval alone is not provider permission.

> **URGENT MAINTAINER ESCALATION — LEGACY `v0.2.0` BINARY WITHDRAWAL RECOMMENDED:**
> The publicly tagged `v0.2.0` (`dd0e871`) GitHub release artifacts (`ZeroLogMusic-v0.2.0-arm64-v8a.apk` and `ZeroLogMusic-v0.2.0-windows-x86_64.exe`) still contain pre-remediation non-compliant behaviors verified below (hidden `alpha=0.01f` Android YouTube playback, `; wv` User-Agent stripping, `SAPISID`/`sp_dc` cookie capture, desktop `/ytm-connect` cookie paste, plaintext token storage, and cross-provider dataset mixing). **Engineering strongly recommends that the maintainer immediately unpublish / withdraw the downloadable `v0.2.0` release binaries** (while preserving git history cleanly and marking `v0.2.0` superseded/withdrawn) **before** initiating any developer review, OAuth consent verification, or partnership outreach to Google/YouTube or Spotify.

---

## 1. Per-Provider Integration Availability & Permission Manifest

| Provider | Technical Remediation in `feat/compliance-security-v021` | Documented Public API & Quota Reality (2026-12-08) | Written Provider Permission Status | Public Release Readiness |
|---|---|---|---|---|
| **Local Audio, Public Radio & Self-Hosted** | Native Symphonia + 10-band EQ + WASAPI/AAudio + SQLite FTS5; strict workspace isolation; SSRF & TLS verification | N/A (user-owned files, public HTTPS radio, user-operated servers) | Not required | **READY** *(Edition 1: ZeroLog Music Core — pending owner release approval G8)* |
| **Spotify** | Official OAuth 2.0 PKCE (`S256`) via system browser / Custom Tabs with exact 4 minimal scopes (`playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`); OS Keyring / Android Keystore (`AES-256-GCM`, `sec_spotify_oauth_token.enc`); Spotify Web API v1 + Spotify Connect device control + official app handoff; zero stream extraction; DSP/EQ blocked (`PlaybackDomain::Spotify`); strict `ActiveWorkspace` & compile-time `spotify-standalone` isolation; neutral Concept A Swiss Console identity; Gate G5 benchmark harness lock | Official Web API v1 & Spotify Connect exist, **but** new apps default to **Development Mode (hard cap of 5 allowlisted users + active Premium developer account)**. Public multi-user distribution requires **Extended Quota Mode**, whose eligibility targets **registered businesses operating a launched commercial/organizational service with at least 250,000 MAU**, plus strict Policy review. | **BLOCKED — NOT YET APPROVED.** Requires written Spotify permission regarding Developer Policy **§III.5** (competing services), **§III.11** (replicating/replacing core UX), **§III (3.13)** (benchmarking the Spotify Service), and **Extended Quota Mode** (or partner-equivalent agreement). | **GATED / BLOCKED** for public multi-user Spotify integration and competitor benchmarking |
| **YouTube / YouTube Music** | Embedded WebView auth, `; wv` UA stripping, `SAPISID` capture, desktop `/ytm-connect` cookie paste, InnerTube `WEB_REMIX` runtime, hidden `alpha=0.01f` `Song` mode, Piped, and **all `BYO yt-dlp` code/docs/web UI purged**. Migrated to Google OAuth 2.0 PKCE (`youtube.readonly`) via system browser / Custom Tabs + official YouTube Data API v3 + visible official YouTube IFrame Player (`controls=1`, `>= 220x220 dp` mobile / `>= 480x320` desktop, pauses immediately on `onPause`/`onStop`/`visibilitychange`) + official YouTube Music handoff. | Official YouTube Data API v3 (`playlists`, `playlistItems`, `videos?myRating=like`, `search`) + official IFrame Player API exist (`10,000` default units/day; `search.list` heavily capped). **No public documented YouTube Music API** exists for YTM Home feeds, Quick Picks, Speed Dial, Mood Chips, or native audio-only/background playback. | **BLOCKED — NOT YET APPROVED.** Public multi-user OAuth requires Google OAuth consent screen verification (`youtube.readonly`) + YouTube API Services audit/quota extension; any future YouTube Music-specific API, native playback pilot, or competitor benchmarking requires express Google/YouTube written permission. | **GATED / BLOCKED** for public multi-user OAuth caps and partner-specific YTM features; truthful official handoff works cleanly |

---

## 2. Spotify Policy Constraints (§III.5, §III.11, §III 3.13 & Quota Modes Reality)

1. **Spotify Developer Policy §III.5 (No Competing Services Integration):** Prohibits creating a product or service integrated with streams or content from another streaming service. Even with strict `ActiveWorkspace` separation, zero cross-provider queues, and explicit manual switching in `feat/compliance-security-v021`, **neither free MIT licensing, separate tabs, user accounts, nor disclaimers automatically waive §III.5**. Consequently, ZeroLog Music also ships a compile-time isolated single-provider profile (`--no-default-features --features spotify-standalone`) for Edition 4 (`Spotify Integration Proposal`).
2. **Spotify Developer Policy §III.11 (No Replicating/Replacing Core Experiences):** Prohibits apps that mimic, replicate, or attempt to replace a core Spotify client experience without prior written permission; products must add independent value.
3. **Spotify Developer Policy §III (3.13) (No Unapproved Benchmarking / Service Analysis):** Prohibits analyzing or benchmarking the Spotify Service without written Spotify permission.
   - **Mandatory Enforcement (Gate G5):** Default benchmark harnesses (`scripts/bench/run-benchmarks.ps1` and `scripts/bench/run-benchmarks.sh`) **MUST NOT** launch, profile, or benchmark `Spotify.exe` (or YouTube Music Web). Default runs measure ZeroLog Music and synthetic reference workloads only; any future competitor mode in `run-benchmarks.ps1` is hard-locked behind `-WrittenProviderPermissionGranted` plus explicit written-permission confirmation. All competitor comparison cells in `docs/BENCHMARKS.md` and `docs/PERFORMANCE_REPORT.md` MUST state **`BLOCKED / NOT VERIFIED (pending written Spotify & Google/YouTube benchmarking permission)`**.
4. **Spotify Development Mode & Extended Quota Mode Reality (2026 Policy):**
   - **Development Mode:** Strictly capped at **5 allowlisted test users** per Client ID (configured manually in the Spotify Developer Dashboard), reduced endpoint/search limits, and requires the developer account owner to maintain an active **Spotify Premium** subscription.
   - **Extended Quota Mode:** Public multi-user distribution requires formal Extended Quota Mode approval. Spotify's current eligibility criteria target **established, registered business entities** operating a **launched service** with substantial active usage (**250,000 MAU** threshold) and non-conflicting use-case review. An independent MIT open-source desktop client does **not** automatically qualify for Extended Quota Mode.
   - ZeroLog Music does **not** pool client IDs, rotate credentials, or circumvent quota restrictions (`COMPILED_SPOTIFY_CLIENT_ID` is unset by default).
5. **Required Maintainer Action:** Only after withdrawing `v0.2.0` binaries and merging `feat/compliance-security-v021` to `main`, submit a transparent partnership & permission inquiry (see [`docs/partnership/OUTREACH_DRAFTS.md`](../partnership/OUTREACH_DRAFTS.md)) via Spotify's official developer review channels + contact point, explicitly requesting written guidance on:
   - Edition 4 (`Spotify Integration Proposal`) standalone pilot eligibility and Policy §III.11 / §III.5 boundaries;
   - Quota / pilot test-user pathway given Development Mode's 5-user cap and Extended Quota's registered-business + 250k MAU requirements; and
   - Written permission for reproducible performance benchmarking against Spotify Desktop on agreed, equivalent workloads (§III 3.13).
   - **No response is NOT approval.**

---

## 3. YouTube Capability-by-Capability Migration Matrix

Undocumented YouTube Music InnerTube (`music.youtube.com/youtubei/v1/*`), cookie auth (`SAPISIDHASH`), `Piped`, and `BYO yt-dlp` have been **removed** from active runtime paths, ADRs, and web UI in `feat/compliance-security-v021`.

| Capability | `v0.2.0` (`dd0e871`) Mechanism (Non-Compliant) | `feat/compliance-security-v021` Mechanism (Documented Official APIs Only) | Gap / What Requires Express Google/YouTube Permission |
|---|---|---|---|
| **Authentication** | Embedded WebView + `; wv` UA stripping (`MainActivity.java:459, 600`) + `SAPISID` capture (`MainActivity.java:475-486`) / desktop `/ytm-connect` cookie paste (`local_bridge.rs:317-351`) | System browser / Chrome Custom Tabs Google OAuth 2.0 PKCE (`youtube.readonly`, RFC 8252 `127.0.0.1:<port>/callback` / Android `zerologmusic://callback`) | Google OAuth consent screen verification required for unrestricted public user counts; Android App Links migration recommended before public Play release |
| **User Playlists** | InnerTube `browse` (`FEmusic_liked_playlists`) | Official YouTube Data API v3 `GET /youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25` | Returns user's YouTube playlists; does not expose YTM-exclusive auto-generated shelves |
| **Playlist Tracks** | InnerTube `browse` (`VL<playlistId>`) | Official YouTube Data API v3 `GET /youtube/v3/playlistItems?part=snippet&maxResults=50&playlistId=...` | Supported cleanly via official Data API v3 |
| **Liked Music / Videos** | InnerTube `browse` (`FEmusic_liked_videos` / `VLLM`) | Official YouTube Data API v3 `GET /youtube/v3/videos?part=snippet&myRating=like&maxResults=50` | Returns liked YouTube videos generally (not restricted solely to YTM audio-only catalog) |
| **Search** | InnerTube `search` / Piped (`apps/mobile/src/connectors.rs:398-454`) / `BYO yt-dlp` (`crates/providers/src/youtube.rs`) | Official YouTube Data API v3 `GET /youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults=25` | Quota-metered (`100` units/call; strict daily cap); lazy-loaded on explicit user search only; quota extension requires YouTube API Services Audit |
| **Home Feed / Quick Picks / Speed Dial / Mood Chips** | InnerTube `browse` (`FEmusic_home`) | **Unavailable via documented public API.** Replaced cleanly by user's authorised YouTube playlists, liked videos, explicit search, and labelled **Open YouTube Music** official handoff | No documented public YouTube Data API v3 endpoint exists for personalized YTM Home/Quick Picks/Mood Chips; proposed as bounded partner pilot (`docs/partnership/PILOT_PROPOSAL.md`) |
| **Playback** | Hidden `alpha=0.01f` WebView in Android `Song` mode (`MainActivity.java:754`) with `controls:0` (`MainActivity.java:675`); Piped / `yt-dlp` extraction | **Visible official YouTube IFrame Player** (`youtube.com/iframe_api`, `controls:1`, `>= 220x220 dp` mobile / `>= 480x320` desktop) pausing immediately on `onPause`/`onStop`/`visibilitychange`, plus explicit **Open in YouTube Music** handoff | Background audio-only YouTube playback, ad removal, DSP modification, and audio stream extraction are **intentionally not implemented** — prohibited by YouTube API Terms |

---

## 4. Outreach Email Preflight Decision (`BLOCKED` Until Remediation Merged & `v0.2.0` Withdrawn)

During Preflight review, both draft outreach emails were checked against the published public `v0.2.0` codebase (`dd0e871`) and **STOPPED (`BLOCKED`) — 0 emails sent**:

1. **YouTube Music Email — `BLOCKED` on `v0.2.0` (`dd0e871`):**
   - Public `v0.2.0` contained: hidden `alpha=0.01f` Android YouTube WebView (`apps/mobile/android/src/ch/zerolog/musicplayer/MainActivity.java:754`) and `controls:0` (`MainActivity.java:675`), `; wv` UA stripping (`MainActivity.java:459, 600`) + `SAPISID` cookie capture (`MainActivity.java:475-486`), desktop `/ytm-connect` cookie-paste page (`apps/desktop/src/local_bridge.rs:317-351`), Piped stream extraction functions (`apps/mobile/src/connectors.rs:398-490`), and `BYO yt-dlp` resolver (`crates/providers/src/youtube.rs`, `docs/adr/ADR-002-youtube-music.md`, `web/`).
2. **Spotify Email — `BLOCKED` on `v0.2.0` (`dd0e871`):**
   - Public `v0.2.0` contained: `sp_dc` cookie capture via embedded WebView (`apps/mobile/android/src/ch/zerolog/musicplayer/MainActivity.java:499-508`), plaintext `spotify_token` in `mobile_prefs.json` / `desktop_prefs.json`, provider-named theme `"Spotify"` + mixed provider catalog/queue, and competitor-launching benchmark scripts (added in `d414a86`, remediated in Wave 2).

### Mandatory Conditions to Unblock Outreach Emails (Gate G7)
1. Maintainer **unpublishes / withdraws non-compliant `v0.2.0` binaries** from public release downloads.
2. Maintainer reviews and merges hardened `feat/compliance-security-v021` (including Wave 2 fixes and Round 3 Council verification) into `main` so the public repository matches every claim in the partnership dossier verbatim.
3. Maintainer verifies the operator legal name, postal address, and live privacy URL (`https://zerolog.ch/music-player/privacy`) and approves sending the drafts in [`docs/partnership/OUTREACH_DRAFTS.md`](../partnership/OUTREACH_DRAFTS.md) via both official developer review portals and verified outreach contacts.

---

## 5. Release Gate Decision (`HOLD FOR MAINTAINER REVIEW`)

- **Current Status:** **HOLD FOR MAINTAINER REVIEW (DO NOT AUTO-PUBLISH, DO NOT AUTO-SEND EMAILS).**
- **Recommended Maintainer Sequence:**
  1. Immediately withdraw / unpublish `v0.2.0` (`dd0e871`) release binaries.
  2. Complete Wave 2 builds, fresh `v2.0.0` benchmark verification runs, and Round 3 Council re-review.
  3. Decide whether to tag `v0.2.1` as **Edition 1 (`ZeroLog Music Core`) + compliance-hardened gated multi-provider build** (clearly stating that Spotify Extended Quota, Spotify §III.5/§III.11/§III 3.13, and Google OAuth verification remain `BLOCKED / PENDING`), or hold `v0.2.1` until partner outreach responses arrive.
  4. Only after `main` reflects all merged remediations, authorize Gate G7 outreach using [`docs/partnership/OUTREACH_DRAFTS.md`](../partnership/OUTREACH_DRAFTS.md).
