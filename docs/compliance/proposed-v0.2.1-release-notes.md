# Proposed Release Notes — ZeroLog Music `v0.2.1` (DRAFT — PENDING MAINTAINER APPROVAL)

> **DO NOT PUBLISH AUTOMATICALLY.** This draft is prepared for maintainer review alongside `feat/compliance-security-v021`, [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md), and [`docs/compliance/permissions.md`](permissions.md).  
> **Legacy Release Notice:** Maintainer is strongly advised to withdraw/unpublish `v0.2.0` (`dd0e871`) release binaries prior to publishing `v0.2.1` or initiating provider reviews.

## Summary

ZeroLog Music `v0.2.1` is a **security, privacy, architecture, and provider-compliance hardening release** built on the **Concept A ("ZeroLog Swiss Console")** original visual identity. It preserves the pure-Rust native architecture (`egui`/`eframe` + `wgpu` + `Symphonia` + WASAPI/PipeWire/Oboe), scales local library search and scrolling to **100,000 tracks** (SQLite FTS5 + virtualized track table), enforces **true `0 Hz` render-on-demand idle behavior**, adds a collapsible **Queue Drawer** and opt-in **OKLCH-clamped artwork tint**, and removes all unauthorized authentication, cookie harvesting, hidden WebViews, third-party stream extractors, and default competitor-benchmarking scripts.

---

## Security & Compliance Changes

### Authentication & Credential Storage
- **System Browser / Android Chrome Custom Tabs OAuth 2.0 PKCE (`S256`) only:** Removed embedded WebView login flows, `; wv` User-Agent stripping, `SAPISID`/`sp_dc` cookie capture, and the desktop `/ytm-connect` cookie-paste page.
- **Minimal Verified Scopes:**
  - Spotify: exact 4 scopes (`playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`).
  - Google / YouTube: read-only scope (`https://www.googleapis.com/auth/youtube.readonly`).
- **Strict OAuth Callback Validation & `401` Auto-Wipe:** Enforced exact redirect URI, CSRF `state`, single-use replay protection, explicit `?error=access_denied` cancellation handling, and automatic credential/session cleanup on HTTP `401` expiry or Disconnect.
- **OS-Backed Encrypted Credential Storage (Zero Plaintext Fallback):**
  - **Android 16:** Tokens encrypted exclusively via **Android Keystore (`AES-256-GCM`, alias `zerolog_music_token_aes256`)** written to app-private `sec_<key>.enc` files with `android:allowBackup="false"`.
  - **Windows / Linux:** Stored via `nmp-auth::OsKeyringTokenStore` (`ch.zerolog.native-music-player` -> Windows Credential Manager / Linux Secret Service / KWallet); if no desktop keyring daemon is available, tokens stay RAM-only for the session and are never written to plaintext JSON.

### Playback Integrity, Extractor Purge & Provider Separation
- **Complete Stream-Extractor Purge (`Piped` & `BYO yt-dlp`):** Permanently purged `Piped` and `BYO yt-dlp` ("Connect at your own risk") code, ADRs, and companion-website widgets (`ADR-002`, `crates/providers/src/youtube.rs`, `crates/ui`, `web/`).
- **Official YouTube Data API v3 & Visible YouTube IFrame Player:** Removed runtime InnerTube (`WEB_REMIX`). YouTube playback uses the **visible official YouTube IFrame Player** (`controls:1`, `>= 220x220 dp` on Android, `>= 480x320` on Desktop) pausing immediately on `onPause`/`onStop`/`visibilitychange`, plus explicit **Open in YouTube Music** handoff.
- **Spotify Web API v1 & Spotify Connect:** Preserves official OAuth PKCE library browsing and Spotify Connect device control with official app handoff; zero raw audio extraction and hard-blocked local EQ/DSP on `PlaybackDomain::Spotify`.
- **Strict Workspace & Edition Isolation:** Separated `Local & Radio`, `Spotify`, and `YouTube` into isolated `ActiveWorkspace` namespaces and documented four auditable editions (`ZeroLog Music Core`, `Multi-Provider [Gated]`, `YouTube Music Integration Proposal`, and `Spotify Integration Proposal` via `spotify-standalone`).
- **Rate-Limit Backoff & Bounded Caches:** `429 Retry-After` + jitter backoff; GPU artwork LRU capped at `96` textures (`<= 4 MiB` fetch, `<= 320 px` decode); SQLite cover cache capped at `64 MiB` total / `2 MiB` item with a 24-hour TTL ceiling for commercial streaming providers.

### Benchmark Compliance Gate (Gate G5)
- Removed default automated launching/benchmarking of `Spotify.exe` and YouTube Music browser instances from `scripts/bench/run-benchmarks.ps1` and `scripts/bench/run-benchmarks.sh` in compliance with Spotify Developer Policy §III (3.13).
- Upgraded reproducible benchmarking to protocol `v2.0.0` (ZeroLog-only + synthetic reference workloads, 30–100 trials with warmup & 10,000-resample bootstrap 95% CI, 1k/10k/100k fixtures, all-thread `/proc/<pid>/task/*/status` wakeup accounting, single-run JSON->Markdown).

### Design System, Accessibility & Documentation
- **Concept A — "ZeroLog Swiss Console":** Replaced legacy provider-imitation hex accents and emblems with neutral Swiss Console surfaces, WCAG 2.2 AA contrast, restored desktop hover and keyboard focus rings, collapsible **Queue Drawer**, and opt-in **OKLCH-clamped artwork tint**.
- **Complete Governance & Legal Package:** Corrected all 6 factual statements in [`PRIVACY.md`](../../PRIVACY.md), added [`LEGAL.md`](../../LEGAL.md), [`TERMS.md`](../../TERMS.md), [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md), [`policy/approval-registry.json`](../../policy/approval-registry.json), Desktop+Android 16 [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md), [`docs/FEATURE_PARITY.md`](../FEATURE_PARITY.md), [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md), and [`docs/design/COUNCIL.md`](../design/COUNCIL.md).

---

## Preserved & Upgraded Features

- Local `FLAC` / `MP3` / `AAC` / `Ogg Vorbis` / `WAV` playback with real-time 10-band biquad EQ, ReplayGain, queue, and background playback.
- Curated live HTTPS public radio streams and optional self-hosted Subsonic/Navidrome, Jellyfin, and Plex servers.
- All three neutral layouts (`Library`, `Discovery`, `Classic`) with instant live switching (`Ctrl+1/2/3` and `Alt+1/2/3` on desktop; 1-tap switcher on Android) and zero playback interruption.
- 100,000-track SQLite FTS5 search and virtualized UI track table.

---

## Known Provider Restrictions & Pending External Gates

- **Spotify (`BLOCKED` for public multi-user integration):** Development Mode is capped at 5 allowlisted test users (and requires a Premium developer account); Extended Quota Mode requires a registered business, launched service, and 250,000 MAU eligibility; multi-service coexistence (§III.5), core UX (§III.11), and competitor benchmarking (§III 3.13) require written Spotify approval ([`docs/compliance/permissions.md`](permissions.md)).
- **Google / YouTube (`BLOCKED` for unrestricted public OAuth caps):** Broad multi-user Google OAuth requires consent screen verification (`youtube.readonly`) and YouTube API Services audit for quota extension. Features without a documented public YouTube Data API v3 equivalent (personalized YTM Home/Quick Picks/Mood Chips and background audio-only playback) remain intentionally excluded in favor of official YouTube Music app handoff.
- **Competitor Benchmarks (`BLOCKED / NOT VERIFIED`):** Same-machine Spotify Desktop and YouTube Music Web measurements remain intentionally withheld pending written benchmarking permission.
- **Independent Project:** ZeroLog Music is not affiliated with or endorsed by Spotify AB, Google LLC, YouTube, or VideoLAN.
