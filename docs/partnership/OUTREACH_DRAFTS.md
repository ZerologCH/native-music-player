# ZeroLog Music — Partner Outreach Drafts (`docs/partnership/OUTREACH_DRAFTS.md`)

> # OUTREACH DISPATCH RECORD (CONSOLIDATED INITIAL INQUIRIES SENT 2026-12-08 — GATE G4/G5/O5 REMAIN STRICTLY BLOCKED)
>
> Both consolidated initial partnership inquiries below were dispatched via `info@zerolog.ch` on **2026-12-08** after all 6 preflight checks passed (`D1` legacy `v0.2.0` withdrawn `0` assets, `D2` PR #1 merged to `main` `a19d41cf7d65`, `D4` live `https://zerolog.ch/music-player/privacy/` `HTTP/2 200` via Deployzug 695 `bbeb42ec5`, `0` prior sends verified, Final Council `9.4/10` PASS, explicit Owner authorization by Gian-Luca Luongo). **Sending an inquiry or receiving a forwarding/support ticket is NOT provider permission — Gates `G4`, `G5`, `T5`, `O5-S`, `O5-Y`, `O6-S`, `O6-Y`, and `G8` remain strictly `BLOCKED` / `PROVIDER APPROVAL REQUIRED`.**
>
> | Priority | Provider | Recipient | Timestamp (UTC) | Message-ID | Delivery / Sent Folder | Authorisation Status |
> | :---: | --- | --- | --- | --- | :---: | :---: |
> | 1 | **YouTube Music / Google LLC** | `ytmusic-support@google.com` | `2026-12-08T12:27:12Z` | `<a6b5843e-2b21-05c5-48dc-4955eadccf65@zerolog.ch>` | **`SENT`** (`Sent` UID 165, `0` rejected) | **`PROVIDER APPROVAL REQUIRED`** |
> | 2 | **Spotify AB** | `office@spotify.com` | `2026-12-08T12:27:13Z` | `<c2ad4aa0-b0db-cff7-8418-8fb2f6ee3947@zerolog.ch>` | **`SENT`** (`Sent` UID 166, `0` rejected) | **`PROVIDER APPROVAL REQUIRED`** |
>
> - [x] **D1 — Legacy `v0.2.0` (`dd0e871`) Binary Withdrawal:** Completed 2026-12-08 (`0` remaining assets, git tag `dd0e871` intact, containment notice live).
> - [x] **D2 — Hardened Remediation Merged to `main`:** Completed 2026-12-08 (GitHub PR #1 merged `a19d41cf7d65bf24996b94d919898953fbd89467`; `PRIVACY.md` live at `HTTP/2 200`).
> - [x] **D4 — Verified Operator Identity & Live Public Legal URLs:** Confirmed live 2026-12-08 (`https://zerolog.ch/music-player/privacy/` `HTTP/2 200`, live `/music-player/` scrubbed via Deployzug 695 `bbeb42ec5`, verified natural-person imprint).
> - [x] **Independent Preflight Review:** Final Council & Section 9 audit (`9.4/10` — PASS) completed on 2026-12-08; consolidated initial drafts below integrate both base client & Premium offline playback / Conditional Downloads inquiries per owner directive (`zerolog-music-offline-playback-agent-plan.md`, Section 12.3).
> - [x] **Explicit Owner Dispatch Approval:** Owner-authorized by **Gian-Luca Luongo** (`info@zerolog.ch`) on 2026-12-08 (`zerolog-music-final-remediation-and-outreach-plan.md` & `zerolog-music-offline-playback-agent-plan.md` Section 12).

---

## Recipient & Portal Submission Note (Mandatory Before Sending)

- **`ytmusic-support@google.com`** and **`office@spotify.com`** are general support / corporate intake addresses, **not** dedicated API partnership review inboxes.
- Once Gate `G7` preflight is complete and Gian-Luca authorizes dispatch:
  1. Keep the polite internal-forwarding request in the opening paragraph of each email; **AND**
  2. Submit formal review applications in parallel through the official developer portals:
     - **Google / YouTube:** Google Cloud Console OAuth Consent Screen Verification (`youtube.readonly`) + YouTube API Services Audit & Quota Extension Form (<https://support.google.com/youtube/contact/yt_api_form>).
     - **Spotify:** Spotify Developer Dashboard & Spotify Developer Support (<https://developer.spotify.com/dashboard>).

---

## Draft 1 (Priority 1): YouTube Music / Google LLC

> **STATUS:** `SENT 2026-12-08T12:27:12Z (Message-ID: <a6b5843e-2b21-05c5-48dc-4955eadccf65@zerolog.ch>) — PROVIDER APPROVAL REQUIRED (O5-Y / G4 / G5 BLOCKED)`

- **To:** `ytmusic-support@google.com` *(Request internal forwarding to YouTube Music Product Engineering / Developer Relations / Platform Partnerships; submit official Google Cloud OAuth & YouTube API Audit forms in parallel)*
- **From:** `Gian-Luca Luongo (ZeroLog) <info@zerolog.ch>`
- **Subject:** Technical Inquiry: Native Rust Desktop Proposal (ZeroLog Music Y), Authorised Premium Offline Playback, Portability, MIT SDK & Benchmarking Permission

```text
Dear YouTube Music Team,

If this inbox is intended for consumer support, I would be grateful if you could forward this technical inquiry to the YouTube Music product engineering, developer relations, or platform partnerships team. In parallel, I am tracking formal submissions through the official Google Cloud OAuth verification and YouTube API Services audit channels.

I am Gian-Luca Luongo, an independent developer based in Switzerland maintaining ZeroLog Music (https://github.com/ZerologCH/native-music-player), an open-source, MIT-licensed native music player written in Rust (egui/eframe, wgpu, Symphonia, SQLite FTS5) for Windows, Linux, and Android 16, with zero ZeroLog telemetry and zero cloud relay servers.

Overview of the proposal:
- Independent native Rust client proposal (ZeroLog Music Y): A compile-time isolated, single-provider desktop shell (`edition-youtube-proposal`) engineered for low resource usage, true 0 Hz render-on-demand idle behavior, and older or constrained hardware (including a lightweight 1 GiB Linux RAM envelope).
- Local-first transfer & data portability: A local-only import/export library (`transfer-core` / `transfer-formats`) handling canonical JSON, sanitized CSV, M3U8, and Google Takeout archives locally on the user's device without cloud relays or stored secrets in transfer journals.
- Accessibility & low-resource focus: Built around WCAG 2.2 Level AA via W3C WCAG2ICT (`AccessKit` -> Windows UIA, macOS VoiceOver, Linux AT-SPI2, plus Android TalkBack and 200% text scaling) and adaptive power profiles (`Automatic`, `Balanced`, `Eco`, `Extreme Performance`).
- Provider-neutral MIT SDK: A reusable native Rust desktop SDK (`music-sdk`) covering local playback, FTS5 library indexing, adaptive power budgets, and accessibility primitives, kept strictly separate from third-party provider SDKs, APIs, tokens, or trademarks.

Compliance remediation and honest status disclosure:
- Legacy `v0.2.0` binaries were withdrawn from GitHub Releases on 8 December 2026 due to compliance and security concerns (embedded WebView auth, hidden playback, unofficial extractors, and plaintext token persistence) and replaced by hardened `v0.2.1` remediation on `main`: official Google OAuth 2.0 PKCE (`S256`) via the system browser / Android Chrome Custom Tabs (`youtube.readonly`), OS-native encrypted credential storage (Windows Credential Manager, Linux Secret Service, Android Keystore AES-256-GCM with zero plaintext fallback), documented YouTube Data API v3 endpoints only, visible official YouTube IFrame Player (`controls=1`, pausing immediately on hide/background, zero audio/video separation, zero ad modification, zero local DSP/EQ), complete removal of Piped, InnerTube, and `yt-dlp`, and adherence to the Google API Services User Data Policy (Limited Use). Live commercial routes remain gated pending authorisation.
- Performance disclosures: Our 20–50x comparative desktop efficiency goal is strictly an engineering target — not an achieved or published comparison against YouTube Music Web (no unauthorized comparative benchmarks have been executed). Likewise, sustained 1,000 FPS physical iGPU rendering and 1 GiB whole-system Linux verification are currently pending real-device hardware testing; only headless Linux single-host measurements exist so far.

Authorised Premium offline playback & partner playback interface inquiry:
- In addition to base online client guidance, I would also like to explore whether an officially authorised offline playback integration could be made available for eligible YouTube Music Premium subscribers — particularly for users on older hardware or with intermittent internet connectivity — while fully preserving YouTube's subscription, licensing, DRM, and playback requirements.
- Any proposed offline architecture would rely exclusively on Google/YouTube-approved content delivery, DRM, and licence enforcement, with secure, device-bound local storage where permitted. It would never offer exportable audio files, unrestricted downloads, ad bypass, or access outside the user's entitlement, and would follow all Google/YouTube requirements for offline licence renewal, expiry, revocation, and playback reporting.
- I explicitly understand that standard YouTube API Developer Policies (Section III.E.1) restrict storing audiovisual copies and prohibit offline playback for ordinary API clients, and that a YouTube Premium subscription does not itself grant third-party offline or background-audio rights. I will not activate offline storage or background playback for YouTube Music content unless an explicit partner interface or written exception covering both storage and offline playback (and any audio-only/background rights needed) is granted.

What I would appreciate written guidance or a discussion on (requested separately; none is assumed to exist today):
1. Base client authorisation: Authorised desktop client / technical pilot pathway and guidance on permitted one-click OAuth, library browsing, and official playback mechanisms (including low-latency official playback SDK options) for YouTube Music on Windows, Linux, and Android.
2. Authorised Premium offline playback rights: Whether a supported partner interface or written exception covering both storage and offline playback (plus any permitted background/audio-only rights) could be available for our proposed edition, including supported platforms, authentication, content delivery and DRM requirements, subscription verification, offline licensing, playback reporting, and partner review process.
3. Native data portability: Guidance on permitted scopes, app verification / approval requirements (YouTube Data API v3 and Google Data Portability API), quota limits, and data-retention rules.
4. Licensing & branding: Written guidance on MIT open-source distribution boundaries (keeping any proprietary provider SDK strictly separate), YouTube branding rules, and official player / Required Minimum Functionality (RMF) expectations.
5. Permitted comparative benchmarking: Written permission to execute and publish defined, non-invasive, reproducible comparative desktop benchmarks against YouTube Music Web on agreed equivalent workloads.
6. Technical meeting or demo: A brief technical meeting or live demo using synthetic or approved test data.

Full documentation and legal notices are publicly available for review:
- Repository (`main`): https://github.com/ZerologCH/native-music-player
- Technical Dossier & Pilot Proposal: docs/partnership/TECHNICAL_DOSSIER.md & docs/partnership/PILOT_PROPOSAL.md
- Compliance Registry & Threat Model: policy/PROVIDER_COMPLIANCE.md & docs/THREAT_MODEL.md
- Privacy Notice: https://zerolog.ch/music-player/privacy/ (also https://zerolog.ch/legal#privacy and PRIVACY.md on main)
- Operator Imprint: https://zerolog.ch/legal#impressum

Thank you for your time and consideration. I will keep live multi-user routes, offline YouTube functionality, and comparative benchmarking strictly gated unless and until written guidance or authorisation is granted.

Kind regards,
Gian-Luca Luongo
ZeroLog (independent natural person; not a registered company)
Dorfstrasse 77, 5430 Wettingen, Switzerland
info@zerolog.ch
https://zerolog.ch/music-player/
```

---

## Draft 2 (Priority 2): Spotify AB

> **STATUS:** `SENT 2026-12-08T12:27:13Z (Message-ID: <c2ad4aa0-b0db-cff7-8418-8fb2f6ee3947@zerolog.ch>) — PROVIDER APPROVAL REQUIRED (O5-S / G4 / G5 BLOCKED)`

- **To:** `office@spotify.com` *(Request internal forwarding to Spotify Developer Platform / Platform Partnerships / Developer Policy; submit via Spotify Developer Dashboard & Developer Support in parallel)*
- **From:** `Gian-Luca Luongo (ZeroLog) <info@zerolog.ch>`
- **Subject:** Spotify Developer Platform Inquiry: Dedicated Music S Architecture (§III.5/§III.11), Premium Conditional Downloads (IV.3.2), Portability (§III.9), Benchmarking (§III.13) & Pilot Review

```text
Dear Spotify Developer Platform & Partnerships Team,

If this corporate address is not the right intake channel for developer platform and policy inquiries, I would greatly appreciate your help forwarding this message to the Spotify Developer Platform, Developer Relations, or Partnerships team. I am also tracking formal review through the Spotify Developer Dashboard and Developer Support channels.

I am Gian-Luca Luongo, an independent developer based in Switzerland maintaining ZeroLog Music (https://github.com/ZerologCH/native-music-player), an open-source, MIT-licensed native music player written in Rust (egui/eframe, wgpu, Symphonia, SQLite FTS5) for Windows, Linux, and Android 16, with zero ZeroLog telemetry.

Personal motivation:
In my own day-to-day desktop listening, startup time, UI responsiveness, and system resource usage motivated me to build a lightweight native Rust music client focused on low memory consumption, true 0 Hz idle behavior, WCAG 2.2 AA accessibility, and support for older hardware. I am reaching out transparently to ask for written policy guidance and explore whether an authorised technical pilot is possible, rather than shipping an unapproved client or publishing unauthorized benchmarks.

Revised dedicated Spotify-only architecture (ZeroLog Music S) and remediation status:
- Separate single-provider architecture (`edition-spotify-proposal` / `spotify-standalone`): Strictly separated at compile time from our separate YouTube proposal (ZeroLog Music Y) and from all competing commercial streaming services, with compile-time mutual-exclusion guards (`compile_error!`), zero shared playback engine, and zero merged catalogs or queues.
- Explicit Policy §III.5 and §III.11 clarity: I explicitly recognize that separating Music S into a dedicated single-provider architecture addresses competing-service playback integration under Policy §III.5, but does NOT by itself authorise a replacement client under Policy §III.11 or imply any Spotify affiliation or endorsement.
- Locally processed permitted metadata transfer only: Transfer tooling (`transfer-core` / `transfer-formats`) processes user-exported metadata strictly locally with zero audio extraction, zero `librespot`, zero Spotify audio caching, and local EQ/DSP hard-blocked on Spotify playback (`PlaybackDomain::Spotify`). Live commercial routes remain gated where required (no compiled public Client ID; Feb 2026 `/items` and `/me/library` endpoints stay behind Gate G4/T5).
- Remediation and security hardening: Legacy `v0.2.0` binaries were withdrawn from GitHub Releases on 8 December 2026 due to compliance and security concerns (embedded WebView cookie capture, plaintext token storage, and cross-provider mixing) and replaced by hardened `v0.2.1` remediation on `main` using official OAuth 2.0 Authorization Code + PKCE (`S256`) in the system browser / Android Chrome Custom Tabs with explicit loopback IP literals (`http://127.0.0.1:<port>/callback`, rejecting `localhost`), 4 minimal scopes (`playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`), OS-native encrypted token storage (Windows Credential Manager, Linux Secret Service, Android Keystore AES-256-GCM with zero plaintext fallback), and immediate wipe on Disconnect or HTTP 401.
- Honest performance & Policy §III (3.13) posture: Default benchmark scripts do NOT launch or profile Spotify Desktop, and no comparative benchmarks against Spotify Desktop have been executed or published. Our comparative performance goal is strictly an engineering target, and physical iGPU 1,000 FPS and 1 GiB whole-system verification are currently pending real-device testing.

Authorised Premium Conditional Downloads & offline playback inquiry:
- I am also interested in extending the native experience to authorised offline playback for eligible Spotify Premium subscribers, particularly for users on older computers, battery-powered devices, or unreliable internet connections.
- I noted that Spotify Developer Terms Section IV.3.2 address time-limited Conditional Downloads for Premium subscribers. I explicitly understand that this provision does not itself establish that a third-party desktop or Android client may independently obtain, copy, or play offline recordings, and I would like to clarify which supported implementation, if any, could be available to our dedicated Spotify edition.
- Any proposed design would rely exclusively on Spotify-approved content delivery, DRM, and licence enforcement, with encrypted, device-bound storage only where permitted. It would respect subscription requirements, device limits, licence expiry and revocation, and any required playback reporting, and would never offer exportable audio files, unrestricted downloads, subscription bypass, or circumvention of Spotify's protections. If direct offline storage is not available to third-party applications, I would also welcome guidance on any supported provider-managed offline playback approach (analogous to how Spotify's official iOS App Remote SDK delegates playback/caching to the official Spotify app where supported).

What I am requesting written guidance or permission on (requested separately; none is assumed to exist today):
1. Base client authorisation: Written alternative-client review / approval under Policy §III.11 (and confirmation on Policy §III.5), including what independent added value Spotify would require, and guidance on permitted one-click authentication and official playback mechanisms (Spotify Connect and/or any approved official playback SDK path).
2. Premium Conditional Downloads & offline playback rights: Whether Spotify would be open to discussing a supported offline playback integration (or a supported provider-managed offline playback approach) for our dedicated Spotify edition, including any applicable SDK or partner interface, technical/DRM/reporting requirements, and written authorisation.
3. Metadata portability: Guidance on permitted user-directed metadata portability scopes and Policy §III.9 boundaries.
4. Branding, open-source & quota pathway: Guidance on Spotify branding and design requirements, MIT open-source distribution boundaries (keeping any proprietary Spotify SDK strictly separate), and whether any bounded pilot or evaluation quota pathway exists for an independent natural-person developer (given Development Mode's 5-user cap and Extended Quota Mode's commercial business / 250,000 MAU criteria).
5. Permitted comparative benchmarking: Written permission under Policy §III (3.13) to run and publish defined, non-invasive, reproducible comparative desktop benchmarks on agreed equivalent workloads.
6. Technical pilot or demo: A limited technical pilot or brief technical meeting/demo using synthetic or approved test data.

All source code, compliance records, and legal notices are openly auditable:
- Repository (`main`): https://github.com/ZerologCH/native-music-player
- Technical Dossier & Pilot Proposal: docs/partnership/TECHNICAL_DOSSIER.md & docs/partnership/PILOT_PROPOSAL.md
- Compliance Matrix & Registry: policy/PROVIDER_COMPLIANCE.md & policy/approval-registry.json
- Privacy Notice: https://zerolog.ch/music-player/privacy/ (also https://zerolog.ch/legal#privacy and PRIVACY.md on main)
- Operator Imprint: https://zerolog.ch/legal#impressum

Public multi-user Spotify integration, independent Spotify offline downloads, live direct transfer, and comparative benchmarking will remain strictly blocked unless and until written permission is granted by Spotify. Thank you for your time and review.

Kind regards,
Gian-Luca Luongo
ZeroLog (independent natural person; not a registered company)
Dorfstrasse 77, 5430 Wettingen, Switzerland
info@zerolog.ch
https://zerolog.ch/music-player/
```
