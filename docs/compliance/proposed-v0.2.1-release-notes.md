# Proposed Release Notes — ZeroLog Music `v0.2.1` (DRAFT — PENDING MAINTAINER APPROVAL)

> **DO NOT PUBLISH AUTOMATICALLY.** This draft is prepared for maintainer review alongside `feat/compliance-security-v021` and `docs/compliance/permissions.md`.

## Summary

ZeroLog Music `v0.2.1` is a **security, privacy, and provider-compliance hardening release** that keeps the fast, zero-Electron Rust architecture (`egui` + `wgpu` + `Symphonia` + WASAPI/AAudio), all three customizable layouts (`Library`, `Discovery`, `Classic`), and one-click connection entry points (`Connect Spotify`, `Connect YouTube Music`), while removing unauthorised authentication, cookie harvesting, hidden WebViews, and third-party stream extractors.

---

## Security & Compliance Changes

### Authentication & Credential Storage
- **System Browser / Android Custom Tabs OAuth 2.0 PKCE (`S256`) only:** Removed embedded WebView login flows, `; wv` User-Agent modification, `SAPISID`/`sp_dc` cookie capture, and the desktop `/ytm-connect` cookie-paste page.
- **Strict OAuth callback validation:** Added state binding, single-use replay rejection, provider mix-up rejection, redirect URI checks, and explicit cancellation handling (`?error=access_denied`).
- **OS-backed encrypted credential storage:**
  - **Android:** Tokens are encrypted exclusively via **Android Keystore (`AES-256-GCM`)**; zero plaintext tokens are written to `mobile_prefs.json`.
  - **Windows / Linux:** Enabled **`os-keyring`** (Windows Credential Manager / Linux Secret Service) by default; zero plaintext tokens are written to `desktop_prefs.json`.

### Playback Integrity & Provider Separation
- **Official YouTube Data API v3 & Visible YouTube IFrame Player:** Removed runtime InnerTube (`WEB_REMIX`), Piped stream extraction, and `yt-dlp` execution from active app paths. YouTube playback uses the **visible official YouTube IFrame Player** (`controls=1`, `>= 220x220 dp` on Android, `>= 480x320` on Desktop) that pauses immediately when backgrounded or hidden, plus explicit **Open in YouTube Music** handoff.
- **Spotify Web API v1 & Spotify Connect:** Preserves official OAuth PKCE library browsing and Spotify Connect device control with official app handoff; never extracts raw audio streams and blocks local EQ/DSP on Spotify playback (`PlaybackDomain::Spotify`).
- **Strict Workspace Isolation:** Local Audio/Radio, Spotify, and YouTube datasets and queues are strictly separated (`ActiveWorkspace`) — no cross-provider playlist/search mixing or cross-provider data transfer.
- **Rate-Limit Backoff:** Added `429 Retry-After` and bounded exponential backoff with jitter; zero quota-evasion fallbacks.

### Branding, Disclosures & Documentation
- **Neutral Layout Names & Original Marks:** Renamed layouts to **`Library`**, **`Discovery`**, and **`Classic`** (automatically migrating saved `v0.2.0` preferences cleanly without losing user choice) and replaced provider-imitation header icons with original ZeroLog vector marks.
- **In-App First-Connect Disclosures & Privacy Sheet:** Added clear non-affiliation disclosures, provider terms/privacy links, and 1-click Disconnect & local token/cache purge inside the app.
- **New Compliance & Benchmark Docs:** Added [`PRIVACY.md`](../../PRIVACY.md), [`THIRD_PARTY_SERVICES.md`](../../THIRD_PARTY_SERVICES.md), [`docs/BENCHMARKS.md`](../BENCHMARKS.md), and the `docs/compliance/` audit package.

---

## Preserved Features

- Local FLAC / MP3 / AAC / Ogg Vorbis / WAV playback with real-time 10-band biquad EQ, queue, and background playback (100% unchanged).
- Curated live HTTPS public radio streams.
- All three layouts (`Library`, `Discovery`, `Classic`) with instant live switching (`Alt+1` / `Alt+2` / `Alt+3` on desktop; 1-tap switcher on Android) and zero playback interruption.
- Both one-click connection buttons (`Connect Spotify`, `Connect YouTube Music`) with truthful status and official-service handoff.

---

## Known Provider Restrictions & Pending Approvals

- **Spotify:** Public multi-user distribution requires Spotify Extended Quota Mode and written Spotify confirmation under Developer Policy III.5 / III.11 (currently **pending**; see [`docs/compliance/permissions.md`](permissions.md)).
- **Google / YouTube:** Public multi-user Google OAuth requires Google OAuth consent screen verification for `youtube.readonly` (currently **pending**). Features without a documented public YouTube Data API v3 equivalent (such as personalized YouTube Music Quick Picks/Mood Chips and background audio-only YouTube playback) are intentionally omitted in favor of official YouTube Music app handoff.
- **Independent Project:** ZeroLog Music is not affiliated with or endorsed by Spotify, Google, YouTube, or VideoLAN.
