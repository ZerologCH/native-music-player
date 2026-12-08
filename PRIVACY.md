# Privacy Notice — ZeroLog Music

**Effective / Draft Date:** 2026-12-08  
**Maintainer / Contact:** ZeroLog (`info@zerolog.ch`) — *Maintainer note: verify legal operator name, postal address, and published URL (`https://zerolog.ch/music-player/privacy`) before submitting OAuth consent screens or store listings.*

---

## 1. Summary

ZeroLog Music is an independent, open-source (MIT-licensed) native music player for Windows, Linux, and Android.

- **Zero ZeroLog telemetry:** ZeroLog Music contains no analytics SDKs, no advertising SDKs, no crash-reporting beacons, and sends no usage data to ZeroLog servers.
- **Third-party services collect their own data:** Connecting an optional Spotify or Google/YouTube account or opening a public radio stream causes your device to communicate directly with those third parties. Zero ZeroLog telemetry does **not** mean those third-party services collect no data; their own privacy policies and terms govern all requests sent to them.
- **No media persistence for streaming providers:** ZeroLog Music never downloads, caches, or persists audio or video streams from Spotify or YouTube.

---

## 2. Data Accessed, Purpose, Storage & Retention

### 2.1 Local Audio Library & App Preferences
| Data | Purpose | Storage Location | Retention & Deletion |
|---|---|---|---|
| Local audio file paths & embedded tags (title, artist, album, duration) | Local playback, search, playlists, and 10-band EQ | Local device storage (`~/.config/zerolog-music/` on Linux, `%APPDATA%\zerolog-music\` on Windows, app-private storage on Android) | Kept on your device until you remove folders, reset preferences, or uninstall the app |
| UI layout (`Library` / `Discovery` / `Classic`), volume, EQ bands, active workspace | Preserve user preferences across restarts | Local `desktop_prefs.json` / `mobile_prefs.json` (strictly non-secret settings only; **no OAuth tokens or cookies are written here**) | Kept on your device until reset or uninstall |

### 2.2 Optional Spotify Connection (Spotify Web API v1 & Spotify Connect)
- **Authentication method:** OAuth 2.0 Authorization Code Flow with PKCE (`S256`) launched in the system browser / Android Custom Tabs (`zerologmusic://callback` on Android, `http://127.0.0.1:<port>/callback` on Desktop).
- **Scopes requested:** `user-read-private`, `playlist-read-private`, `playlist-read-collaborative`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`.
- **Data accessed & purpose:** Your Spotify display name, playlists, saved tracks ("Liked Songs"), search results, and active Spotify Connect device state — used solely to display your Spotify workspace and send remote playback commands to your authorised Spotify Connect device or hand off to the official Spotify app.
- **Credential storage:** OAuth access/refresh tokens are stored exclusively in OS-backed secure storage:
  - **Android:** Android Keystore (`AES-256-GCM`, hardware-backed where available, encrypted ciphertext in `zerolog_secure_vault`).
  - **Windows:** Windows Credential Manager (`os-keyring`).
  - **Linux:** Secret Service / libsecret (`os-keyring`).
  - Plaintext fallback is disabled.
- **Metadata caching & retention:** Playlist, track, and artwork metadata is held in volatile in-memory caches during the active session and cleared immediately when you disconnect Spotify or close the app. No Spotify audio streams are downloaded or stored.
- **Disconnect & revoke:** Click **Disconnect** inside ZeroLog Music (Privacy / Account settings) to wipe all stored Spotify tokens and in-memory Spotify data immediately. You can also revoke access at any time at <https://www.spotify.com/account/apps/>.
- **Provider policies:** [Spotify Privacy Policy](https://www.spotify.com/legal/privacy-policy/) · [Spotify Terms of Use](https://www.spotify.com/legal/end-user-agreement/).

### 2.3 Optional Google / YouTube Connection (YouTube Data API v3 & Official IFrame Player)
- **Authentication method:** Google OAuth 2.0 Authorization Code Flow with PKCE (`S256`) in the system browser / Android Custom Tabs. ZeroLog Music does **not** use embedded WebViews for Google login and does **not** capture browser cookies (`SAPISID` or otherwise).
- **Scope requested:** `https://www.googleapis.com/auth/youtube.readonly`.
- **Data accessed & purpose:** Read-only access to your YouTube playlists, playlist items, liked videos, and YouTube search results via the official YouTube Data API v3 — used solely to browse your YouTube workspace and initiate visible playback in the official YouTube IFrame Player (`youtube.com/embed`) or hand off to the official YouTube / YouTube Music app.
- **Credential storage:** Stored exclusively in Android Keystore (`AES-256-GCM`) or OS Keyring (Windows Credential Manager / Linux Secret Service). No plaintext token files or cookie jars.
- **Metadata retention & refresh (YouTube API Services rules):**
  - **Playlist & track metadata (`youtube.readonly`):** Kept in volatile memory during the active session; never persisted beyond **30 calendar days** (in current builds, not persisted across restarts at all — freshly fetched on demand).
  - **Artwork thumbnails:** Bounded in-memory LRU texture cache (`<= 128` entries), cleared on disconnect or app exit; never persisted beyond 30 days.
  - **Revocation / disconnect:** Disconnecting Google/YouTube in ZeroLog Music immediately deletes stored OAuth tokens from OS secure storage and clears all YouTube metadata from memory. If a token refresh fails due to revocation (`invalid_grant`), stored credentials and cached YouTube data are deleted automatically.
  - **Audio/video streams:** Played exclusively via the visible official YouTube IFrame Player (`controls=1`) or official YouTube/YouTube Music app handoff; never downloaded, separated, or cached locally.
- **Google API Services User Data Policy (Limited Use Disclosure):**
  > ZeroLog Music's use and transfer to any other app of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.
  - ZeroLog Music uses Google/YouTube API data strictly to provide user-facing music library browsing and official player initiation inside the app.
  - ZeroLog Music does **not** sell Google user data, does **not** transfer it to third parties, does **not** use it for advertising, and does **not** use it to train generalized AI/ML models.
- **Disconnect & revoke:** Click **Disconnect** inside ZeroLog Music to delete local tokens and session data immediately, and revoke Google account access at <https://myaccount.google.com/permissions>.
- **Provider policies:** [Google Privacy Policy](https://policies.google.com/privacy) · [YouTube Terms of Service](https://www.youtube.com/t/terms).

### 2.4 Curated Public Radio Streams & Optional Self-Hosted Servers
- Playing a public internet radio stream (e.g., Radio Swiss Pop/Jazz/Classic, FluxFM, SomaFM) or connecting to your own self-hosted Subsonic/Navidrome, Jellyfin, or Plex server sends direct HTTPS requests from your device to that station or server, exposing your IP address and HTTP user-agent to that host.

---

## 3. Data Separation Between Providers

ZeroLog Music maintains strict workspace isolation:
- Spotify, YouTube, and Local/Radio datasets are stored and rendered in separate workspaces (`ActiveWorkspace`) and are never merged into combined catalogs, playlists, or playback queues.
- Data retrieved from Spotify is never transmitted to Google/YouTube, and data retrieved from Google/YouTube is never transmitted to Spotify.
- Credentials for each provider are stored under distinct provider-scoped keys in OS secure storage and are never shared across providers.

---

## 4. Rights Holders, Compliance & Security Contact

For privacy requests, rights-holder inquiries, provider compliance notices, or security vulnerability reports, contact:

- **Email:** `info@zerolog.ch`
- **Repository Security / Issues:** <https://github.com/ZerologCH/native-music-player>
