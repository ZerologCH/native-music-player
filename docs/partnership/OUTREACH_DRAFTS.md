# ZeroLog Music — Partner Outreach Drafts (`docs/partnership/OUTREACH_DRAFTS.md`)

> # DO NOT SEND — AWAITING OWNER APPROVAL & MERGED REMEDIATION
>
> **HARD STOP (GATE G7):** Neither draft below may be sent, queued, or copied into an outbound email client until **ALL** of the following preflight conditions are complete and explicitly signed off by the ZeroLog owner:
> 1. **Legacy `v0.2.0` (`dd0e871`) release binaries are withdrawn / unpublished** from GitHub Releases so no reviewer downloads pre-remediation artifacts.
> 2. **Hardened `feat/compliance-security-v021` (including Wave 2 fixes, fresh `v2.0.0` benchmarks, and Council Round 3 verification) is merged into `main`**, so the public repository matches every statement in these drafts verbatim.
> 3. **Maintainer verifies operator identity** (legal name, Swiss postal address if required, and live privacy notice at `https://zerolog.ch/music-player/privacy`).
> 4. **ZeroLog owner gives explicit written authorization** to send from `info@zerolog.ch`.

---

## Recipient Verification Note (Mandatory Before Sending)

- **`ytmusic-support@google.com`** and **`office@spotify.com`** are **general support / corporate intake contacts**, NOT dedicated API partnership or developer policy review inboxes.
- When authorized under Gate G7, the maintainer MUST:
  1. Explicitly request internal forwarding to the relevant **Developer Relations / API Partnerships / Platform Policy** team in the opening paragraph of each email; **AND**
  2. Submit the formal review requests in parallel through the **official developer review portals**:
     - **Google / YouTube:** Google Cloud Console OAuth Consent Screen Verification (`youtube.readonly`) + YouTube API Services Audit & Quota Extension Form (<https://support.google.com/youtube/contact/yt_api_form>).
     - **Spotify:** Spotify Developer Dashboard / Spotify Developer Support & Extended Quota Mode review (<https://developer.spotify.com/dashboard>).

---

## Draft 1 (Priority 1): YouTube Music / Google LLC

> **STATUS:** `DO NOT SEND — AWAITING OWNER APPROVAL & MERGED REMEDIATION`

- **To:** `ytmusic-support@google.com` *(General contact — politely request internal forwarding to YouTube Music Product Engineering / YouTube API Services Partnerships; submit Google Cloud OAuth Verification & YouTube API Audit form in parallel)*
- **From:** `ZeroLog <info@zerolog.ch>` *(Maintainer: verify operator legal name before sending)*
- **Subject:** Technical Partnership & API Permission Inquiry — Lightweight Native Rust Desktop Client Proposal for YouTube Music (ZeroLog Music)

```text
Dear YouTube Music & YouTube API Services Team,

(If this inbox is intended for consumer support, we would be very grateful if you could forward this technical partnership inquiry to the YouTube Music Desktop Engineering or YouTube API Services Partnerships team. We are also preparing our formal submission through the official Google Cloud OAuth Verification and YouTube API Services Audit channels.)

My name is [Maintainer Name], maintainer of ZeroLog Music (https://github.com/ZerologCH/native-music-player), an independent, MIT-licensed native music player written in pure Rust (egui/eframe, wgpu, Symphonia, SQLite FTS5) for Windows, Linux, and Android 16. ZeroLog operates with zero telemetry and zero cloud relay servers.

Why we are writing:
Many Windows and Linux listeners keep YouTube Music open all day on laptops and lower-powered machines where multi-process Chromium/PWA instances consume significant RAM, CPU wakeups, and battery. We have built a lightweight, memory-safe Rust UI engine engineered for sub-millisecond frame times, true 0 Hz render-on-demand idle behavior, and minimal resident memory, and we would like to explore whether a dedicated, policy-compliant native desktop pilot for YouTube Music is of interest to your team.

Our strict compliance posture in the current repository (main branch):
- Official authentication only: Google OAuth 2.0 Authorization Code with PKCE (S256) via the system browser / Android Chrome Custom Tabs using read-only scope (youtube.readonly). Zero embedded WebViews, zero cookie capture, zero User-Agent modification, and OS-native encrypted credential storage (Windows Credential Manager, Linux Secret Service, Android Keystore AES-256-GCM).
- Official APIs & playback integrity only: Documented YouTube Data API v3 endpoints (playlists, playlistItems, videos?myRating=like, explicit search) paired with the visible official YouTube IFrame Player (controls=1, >= 480x320 desktop / >= 220x220 dp mobile, pausing immediately on hide/background) and official YouTube Music app/web handoff.
- Zero circumvention: Zero third-party stream extractors (no Piped, no yt-dlp, no InnerTube), zero audio/video separation, zero background audio extraction, zero ad modification, zero offline downloading, zero local EQ/DSP on YouTube playback, and full adherence to the Google API Services User Data Policy (Limited Use) and 30-day data freshness rules.

What we are requesting:
1. Guidance on Google OAuth consent screen verification (youtube.readonly) and YouTube API Services Audit / quota extension for an open-source desktop client.
2. Feedback on a bounded, reversible 8-week technical pilot evaluating a dedicated single-provider YouTube Music desktop shell built on our Rust engine (preserving 100% of Google auth, ads, YouTube Premium entitlements, DRM, and attribution).
3. Written permission to execute and publish reproducible, apples-to-apples performance benchmarks comparing ZeroLog Music against YouTube Music Web on agreed, equivalent workloads. Until written permission is granted, our public benchmark reports intentionally mark YouTube Music Web comparison cells as "BLOCKED / NOT VERIFIED" and our default benchmark scripts do not launch YouTube Music Web.

Our public repository, architecture dossier, threat model, privacy notice, and compliance registry are available for full inspection at:
- Repository: https://github.com/ZerologCH/native-music-player
- Partnership Brief & Pilot Proposal: docs/partnership/EXECUTIVE_BRIEF.md & docs/partnership/PILOT_PROPOSAL.md
- Compliance Registry & Threat Model: policy/PROVIDER_COMPLIANCE.md & docs/THREAT_MODEL.md
- Privacy Notice: https://zerolog.ch/music-player/privacy (also PRIVACY.md)

Thank you for your time and consideration. We would welcome a brief technical review or written guidance on the appropriate next steps.

Kind regards,
[Maintainer Name]
ZeroLog (info@zerolog.ch)
[Verified Swiss Legal Entity / Address]
```

---

## Draft 2 (Priority 2): Spotify AB

> **STATUS:** `DO NOT SEND — AWAITING OWNER APPROVAL & MERGED REMEDIATION`

- **To:** `office@spotify.com` *(General corporate contact — politely request internal forwarding to Spotify Platform / Developer Policy & Partnerships; submit via official Spotify Developer Dashboard & Developer Support channels in parallel)*
- **From:** `ZeroLog <info@zerolog.ch>` *(Maintainer: verify operator legal name before sending)*
- **Subject:** Spotify Developer Policy Review, Standalone Pilot & Benchmarking Permission Inquiry (ZeroLog Music — Native Rust Client)

```text
Dear Spotify Platform & Developer Policy Team,

(If this corporate address is not the appropriate intake channel for developer platform reviews, we would appreciate your help forwarding this message to the Spotify Developer Policy / Platform Partnerships team. We are also tracking submission through the official Spotify Developer Dashboard and Developer Support channels.)

My name is [Maintainer Name], maintainer of ZeroLog Music (https://github.com/ZerologCH/native-music-player), an independent, MIT-licensed native music player written in pure Rust (egui/eframe, wgpu, Symphonia, SQLite FTS5) for Windows, Linux, and Android 16, with zero ZeroLog telemetry.

We are writing to request written policy guidance and explore a bounded technical pilot before enabling any public multi-user Spotify integration or publishing comparative performance benchmarks.

How we respect Spotify Developer Terms & Policy structurally in our current repository (main branch):
- Compile-time Policy §III.5 isolation: We provide a dedicated single-provider build profile (--no-default-features --features spotify-standalone) that compiles SpotifyProvider exclusively and excludes all competing commercial music services at compile time (combining multi-service and spotify-standalone fails closed at build time unless explicitly approved). In our gated workspace build, Spotify remains strictly separated in its own workspace with zero cross-provider search, queue, or catalog mixing, and defaults to truthful https://open.spotify.com/ handoff without a compiled public Client ID.
- Official OAuth 2.0 PKCE & minimal scopes only: System browser / Android Chrome Custom Tabs Authorization Code + PKCE (S256) using explicit loopback IP redirects (http://127.0.0.1:<port>/callback, rejecting localhost), zero embedded client_secret, zero sp_dc cookie capture, OS-native encrypted token storage (Windows Credential Manager, Linux Secret Service, Android Keystore AES-256-GCM), and only 4 minimal scopes (playlist-read-private, user-library-read, user-read-playback-state, user-modify-playback-state).
- Strict Policy §III.7 & Terms §IV/§V playback and caching integrity: Official Spotify Web API v1 + Spotify Connect device control (PUT /v1/me/player/play) and direct https://open.spotify.com/track/{id} backlinks only. Zero raw audio stream extraction, zero librespot, zero Spotify audio caching, local 10-band EQ/DSP hard-blocked on Spotify playback, 429 Retry-After backoff, and full token/session deletion on Disconnect or HTTP 401.
- Strict Policy §III (3.13) benchmarking compliance: Our default benchmark scripts do NOT launch, profile, or benchmark Spotify Desktop, and our public benchmark reports explicitly mark Spotify Desktop comparison cells as "BLOCKED / NOT VERIFIED (pending written Spotify benchmarking permission)".

What we are requesting written confirmation on:
1. Policy §III.5 & §III.11 review: Whether a dedicated, lightweight, WCAG 2.2 AA native Rust desktop build (Edition 4: spotify-standalone) using official Spotify Web API v1 + Spotify Connect (or a future partner-reviewed official Web Playback SDK host) can be evaluated under an authorized technical pilot, and what independent added-value / branding criteria Spotify requires.
2. Quota pathway: We recognize that Development Mode is capped at 5 allowlisted users (requiring a Premium developer account) and that Extended Quota Mode targets registered commercial services at 250,000 MAU. We would appreciate guidance on whether any pilot or open-source evaluation quota pathway exists, or whether Spotify integration should remain permanently gated to official open.spotify.com handoff.
3. Policy §III (3.13) written benchmarking permission: Whether Spotify grants written permission to run and publish reproducible same-machine desktop efficiency benchmarks comparing ZeroLog Music against Spotify Desktop on agreed, equivalent, permitted workloads.

Full source code, architecture documentation, machine-readable compliance registry, and threat model are openly auditable at:
- Repository: https://github.com/ZerologCH/native-music-player
- Partnership Brief & Pilot Proposal: docs/partnership/EXECUTIVE_BRIEF.md & docs/partnership/PILOT_PROPOSAL.md
- Compliance Matrix & Registry: policy/PROVIDER_COMPLIANCE.md & policy/approval-registry.json
- Privacy Notice: https://zerolog.ch/music-player/privacy (also PRIVACY.md)

We will keep public multi-user Spotify integration and comparative benchmarking strictly blocked unless and until we receive written confirmation from Spotify. Thank you for your time and review.

Kind regards,
[Maintainer Name]
ZeroLog (info@zerolog.ch)
[Verified Swiss Legal Entity / Address]
```
