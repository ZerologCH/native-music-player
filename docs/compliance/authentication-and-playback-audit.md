# ZeroLog Music — Authentication, Playback & Artefact Audit (Baseline: v0.2.0)

**Audit Date:** 8 December 2026  
**Baseline:** `v0.2.0` (`dd0e871`)  
**Platforms Covered:** Android 16 (`arm64-v8a`), Windows `x86_64` (`x86_64-pc-windows-msvc`), Linux `x86_64`

---

## 1. Executive Summary of `v0.2.0` Findings

An audit of the live `v0.2.0` source code and built artefacts identified **six P0 compliance/security gaps** that must be remediated before publishing a hardened release or sending provider partnership/authorisation outreach referencing the public repository:

1. **Hidden / Invisible Android YouTube Playback (`MainActivity.java:601-603`):**
   - In `v0.2.0`, toggling `Song` mode inside the Android Now Playing view calls `ytOverlayHost.setAlpha(0.01f); ytOverlayHost.setVisibility(View.INVISIBLE);` while the embedded YouTube IFrame Player keeps playing audio, and `playerVars` sets `controls: 0`.
   - **Risk:** Violates YouTube Required Minimum Functionality (visible player `>= 200×200 CSS px`, no obscured/hidden playback, no audio-only extraction/emulation of background playback).
2. **Embedded WebView Login & Cookie Capture (`MainActivity.java:459-508`, `local_bridge.rs:321-351`):**
   - Android strips `; wv` from the WebView User-Agent to load Google Sign-In in an embedded WebView and writes `SAPISID` cookies to `ytm_session.json`.
   - When no `spotify_client_id` is configured (the `v0.2.0` default), Android opens an embedded WebView to `accounts.spotify.com` and writes `sp_dc` cookies to `spotify_web_session.json`.
   - Desktop `/ytm-connect` asks the user to paste their browser `Cookie` header (`SAPISID=...`).
   - **Risk:** Conflicts with Google OAuth embedded-WebView prohibition, Spotify Terms §IV, and ZeroLog's no-cookie-copying / no-bypass standard.
3. **Plaintext Token Storage (`lib.rs:531-539`, `app.rs:344-348`):**
   - `spotify_token` is persisted as plaintext JSON inside `mobile_prefs.json` and `desktop_prefs.json`.
   - **Risk:** Tokens must reside exclusively in OS-backed secure storage (Android Keystore AES-256-GCM; Windows Credential Manager / Linux Secret Service via `keyring`) with zero silent plaintext fallback.
4. **Undocumented InnerTube Endpoints & Legacy Stream Extractors (`innertube.rs`, `connectors.rs`, `crates/providers/src/youtube.rs`):**
   - `innertube.rs` calls undocumented `music.youtube.com/youtubei/v1/browse` & `/search` with `WEB_REMIX` + `SAPISIDHASH`.
   - `connectors.rs` retains unused `fetch_piped_search` and `resolve_piped_audio_stream`; `crates/providers/src/youtube.rs` retains the opt-in `BYO yt-dlp` resolver.
   - **Risk:** Undocumented APIs require express written permission; Piped / `yt-dlp` stream extraction must be removed/isolated from publicly executable provider paths.
5. **Cross-Provider Dataset & Queue Mixing (`lib.rs`, `app.rs`):**
   - `all_tracks_cloned()`, `all_playlists_cloned()`, and `run_unified_search()` combine Spotify, YouTube, and Local items into unified views and a single playback queue.
   - **Risk:** Conflicts with Spotify Policy III.5 separation expectations and blurs attribution boundaries.
6. **Provider Branding Imitation (`ui_looks.rs`, `ui_desktop.rs`, `widgets.rs`, `README.md`):**
   - Layout modes are labelled `"Spotify"`, `"YT Music"`, and `"VLC"`, accompanied by a red circle-play header emblem and orange VLC cone mark, and README positioning implies replacing official clients.

---

## 2. Audio Path Trace (Source -> Output)

| Platform & Source | Ingestion Path | Decoding / DSP | Output Sink | Ads / DRM / Restrictions Preserved? |
|---|---|---|---|---|
| **Android Local Audio** | `MediaStore` content path -> `AudioEngine::load_file` | Symphonia -> 10-band biquad EQ (`TenBandEq`) | Oboe / AAudio 48 kHz Stereo (`cpal-output`) | N/A (user-owned files) |
| **Windows / Linux Local Audio** | `WalkDir` (`%USERPROFILE%\Music`) -> `AudioEngine::load_file` | Symphonia -> 10-band biquad EQ (`TenBandEq`) | WASAPI / ALSA / PipeWire (`cpal-output`) | N/A (user-owned files) |
| **All Platforms — Live Radio** | Public HTTPS MP3 stream (`reqwest`) -> chunk buffer | Symphonia MP3 -> 10-band EQ | Oboe / WASAPI (`cpal-output`) | Public non-DRM radio streams |
| **All Platforms — Spotify** | Official Web API v1 metadata (`api.spotify.com/v1`) -> `PUT /v1/me/player/play` or `https://open.spotify.com/track/{id}` | **NONE** (no audio bytes touch Rust/Symphonia/EQ) | User's official Spotify Connect device or Spotify client | **YES** (subscription, ads, DRM & territory enforced by Spotify) |
| **Android — YouTube (`v0.2.0` baseline)** | `YT.Player` in `MainActivity.java` `WebView` | **NONE** (Chromium renders official player) | Android WebView audio | **NO in `v0.2.0` `Song` mode** (`alpha=0.01f / INVISIBLE` hides video!). Fixed in `feat/compliance-security-v021` to require visible `>=220×220 dp` viewport + immediate pause on hide/background. |
| **Windows / Linux — YouTube (`v0.2.0` baseline)** | `YT.Player` at `127.0.0.1:43821/player` inside Edge App window (`420×300`, `controls: 1`) | **NONE** (Edge renders official player) | Edge audio | **YES** (visible `>=200×200`, official controls & ads intact) |

---

## 3. Built Artefact & Embedded-Credential Inspection (`v0.2.0`)

Inspected both published `v0.2.0` artefacts (`ZeroLogMusic-v0.2.0-arm64-v8a.apk` and `ZeroLogMusic-v0.2.0-windows-x86_64.exe`):

- **Hardcoded Client Secrets / API Keys / Personal Tokens:** `0` found. (`COMPILED_SPOTIFY_CLIENT_ID` was unset at compile time; zero `client_secret`, zero Google API keys, zero cookies, zero keystore passwords embedded.)
- **Telemetry / Analytics SDKs:** `0` found (no Firebase, Crashlytics, Sentry, Google Analytics, or ZeroLog beacon endpoints).
- **Bundled Third-Party Assets:**
  - `Figtree-400/500/600/700.ttf` (SIL Open Font License 1.1)
  - `JetBrainsMono-400/500.ttf` (SIL Open Font License 1.1)
  - `ic_launcher.png` (ZeroLog original icon)
- **Android Binary Verification (`v0.2.0`):** `targetSdkVersion=36`, `extractNativeLibs=false`, `zipalign -P 16 4` PASS, `249/249` `dlopen` dynamic symbols resolved (`0` missing).
- **Windows Binary Verification (`v0.2.0`):** `PE32+ executable for MS Windows 6.00 (GUI), x86-64`, `16,187,392` bytes, `SHA-256: 6b992a0e8082e13d42e4c7e4f1884f9fb99eff9b7ccfb60d9e4fae65179eff25`.

---

## 4. Remediation Tracking (Implemented on `feat/compliance-security-v021`)

Every `remediation required` row above is addressed directly in subsequent commits on `feat/compliance-security-v021`:
1. **Commit 2 (Auth & Token Security):** Remove Android WebView Google/Spotify login & cookie capture (`; wv` strip, `SAPISID`, `sp_dc`), remove Desktop `/ytm-connect` cookie paste page, remove `Piped` & isolate `yt-dlp` stream extraction, implement Android Keystore `AES-256-GCM` & Desktop OS Keychain (`keyring` / DPAPI / Secret Service) with zero plaintext fallback, enforce OAuth PKCE state/redirect/replay/error validation, wire official YouTube Data API v3 (`youtube.readonly`).
2. **Commit 3 (Playback Integrity):** Enforce `PlaybackDomain` backend isolation (`Local`, `Spotify`, `YouTube`), require visible `>=220×220 dp` YouTube IFrame viewport with `controls: 1`, immediately pause/stop YouTube player on `onPause()` / `onStop()` / closing Now Playing, replace hidden `Song` mode with explicit official YouTube Music app handoff.
3. **Commit 4 (Branding, Identity & Provider Separation):** Rename UI layouts neutrally (`Library`, `Discovery`, `Classic`), replace imitation emblems with ZeroLog Music geometric icons, enforce strict per-provider active workspace/search/queue separation (`Lokal & Radio` | `Spotify` | `YouTube`), add `429 Retry-After` + jitter backoff and 30-day metadata TTL / disconnect purge.
4. **Commit 5 (Privacy, Disclosures & Permissions):** Add `PRIVACY.md`, `THIRD_PARTY_SERVICES.md`, `docs/compliance/permissions.md`, in-app first-connect & privacy disclosures, updated `README.md`, and proposed `v0.2.1` release notes.
5. **Commit 6 (Verification & Tests):** Full regression test suite covering Section 8 acceptance criteria, platform builds, secret scan, and `docs/compliance/test-report.md`.
