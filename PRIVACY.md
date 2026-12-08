# Privacy Notice — ZeroLog Music

**Effective Date:** 2026-12-08  
**Operator / Data Controller:** Gian-Luca Luongo (ZeroLog — natural person, not entered in the commercial register; not a company; not liable for Swiss VAT per Art. 10(2)(a) VAT Act)  
**Postal Address:** Dorfstrasse 77, 5430 Wettingen, Switzerland  
**Contact Email:** `info@zerolog.ch`  
**Verified Live Public Legal URLs:**  
- **Privacy Notice:** <https://zerolog.ch/legal#privacy> (via <https://zerolog.ch/privacy>)  
- **Imprint / Operator Details:** <https://zerolog.ch/legal#impressum> (via <https://zerolog.ch/impressum>)  
- **Project Page:** <https://zerolog.ch/music-player/>  
- **Repository Privacy Notice (`main`):** <https://github.com/ZerologCH/native-music-player/blob/main/PRIVACY.md> *(published on `main` once remediation merges)*

---

## 1. Summary

ZeroLog Music is an independent, open-source (MIT-licensed) native music player for Windows, Linux, and Android 16.

- **Zero ZeroLog telemetry:** ZeroLog Music contains no analytics SDKs, no advertising SDKs, no crash-reporting beacons, and transmits zero usage data to ZeroLog servers.
- **Third-party services govern their own traffic:** Connecting an optional Spotify or Google/YouTube account, opening a public radio stream, or connecting to a self-hosted server sends requests directly from your device to that service or server. Zero ZeroLog telemetry does **not** mean third-party services collect no data; their own privacy policies and terms apply.
- **No media persistence for streaming providers:** ZeroLog Music never downloads, extracts, caches, or persists audio or video streams from Spotify or YouTube.

---

## 2. Data Accessed, Purpose, Storage & Retention

### 2.1 Local Audio Library & App Preferences
| Data | Purpose | Exact Storage Location | Retention & Deletion |
|---|---|---|---|
| Local audio file paths, embedded tags (title, artist, album, duration), SQLite FTS5 library index & local cover cache | Local offline playback, 100k search, playlists, and 10-band EQ | **Linux:** `$XDG_DATA_HOME/zerolog-native-music-player` (default `~/.local/share/zerolog-native-music-player`)<br>**Windows:** `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer`<br>**Android 16:** App-private internal storage (`Context.getFilesDir()`, `android:allowBackup="false"`) | Kept locally on your device until you remove folders, reset preferences, clear cache, or uninstall the app. Newly created Unix SQLite files use `0600` permissions. |
| UI layout (`Library` / `Discovery` / `Classic`), active workspace, volume, EQ settings, welcome dismissal | Preserve user preferences across restarts | `desktop_prefs.json` / `mobile_prefs.json` inside the data directories above (**strictly non-secret UI settings only — zero OAuth tokens or cookies are written here**; legacy `v0.2.0` `ytm_session.json` is deleted automatically on startup) | Kept locally until reset or uninstall |

### 2.2 Optional Spotify Connection (Spotify Web API v1 & Spotify Connect)
- **Authentication method:** OAuth 2.0 Authorization Code Flow with PKCE (`S256`) launched strictly in the system browser (`http://127.0.0.1:<port>/callback` on Desktop; `localhost` rejected) or Android Chrome Custom Tabs (`zerologmusic://callback` on Android). Zero embedded WebViews, zero password collection, zero `sp_dc` cookie capture, zero embedded `client_secret`.
- **Exact scopes requested (4 minimal scopes):**
  - `playlist-read-private`
  - `user-library-read`
  - `user-read-playback-state`
  - `user-modify-playback-state`
  *(ZeroLog Music does **not** request `user-read-private` or `playlist-read-collaborative`.)*
- **Data accessed & purpose:** Your Spotify playlists, playlist tracks, saved tracks ("Liked Songs"), search results, and Spotify Connect playback state — used strictly to display your isolated Spotify workspace and issue remote playback commands (`PUT /v1/me/player/play`) to your authorized Spotify Connect device or hand off to `https://open.spotify.com/`.
- **Credential storage (OS-native backends, zero plaintext disk fallback):**
  - **Windows:** Windows Credential Manager via `nmp-auth::OsKeyringTokenStore` (`keyring` 3.6, service `ch.zerolog.native-music-player`, key `spotify:<account>`).
  - **Linux:** Freedesktop Secret Service (`libsecret`) / KWallet via `nmp-auth::OsKeyringTokenStore` (`service = ch.zerolog.native-music-player`). If no OS keyring daemon is running on a minimal/headless Linux host, the token stays **RAM-only for the active session** and is **never** written to plaintext disk files.
  - **Android 16:** Encrypted with **Android Keystore (`AES-256-GCM`, master key alias `zerolog_music_token_aes256`, hardware-backed TEE/StrongBox where available)** and stored as an encrypted ciphertext JSON blob (`{v, iv, ct}`) in app-private file `sec_spotify_oauth_token.enc` (`android:allowBackup="false"`). Plaintext fallback is refused if Keystore encryption fails.
- **Metadata & artwork cache limits:**
  - Playlist, track, and search metadata is held in volatile in-memory session state (`SPOTIFY_METADATA_MAX_TTL_SECS = 24 hours`; not persisted across restarts in active connectors).
  - Decoded GPU artwork textures are bounded to an in-memory LRU cache of **`<= 96` textures** (`MAX_GPU_TEXTURES = 96`, download cap `<= 4 MiB`, downscaled to `<= 320x320 px`). SQLite cover-cache policy (`CoverCachePolicy`) caps disk storage at **`<= 64 MiB` total / `<= 2 MiB` per item** with a hard **24-hour TTL ceiling** for commercial streaming providers.
  - Zero Spotify audio streams are downloaded, cached, or passed through local EQ/DSP.
- **Disconnect & HTTP `401` auto-wipe / re-auth:**
  - Clicking **Disconnect** immediately deletes stored Spotify tokens from the OS keyring / `sec_spotify_oauth_token.enc`, clears in-memory Spotify playlists, tracks, search results, active Spotify queue/playback state, provider-scoped artwork entries, and any `(spotify, account)` SQLite rows (`purge_provider_account`).
  - Current desktop/mobile PKCE sessions do not persist long-lived refresh tokens; if an API request returns **HTTP `401 Unauthorized`** (expired or revoked token), ZeroLog Music automatically wipes stored Spotify credentials and in-memory Spotify session data, transitions the account to `Expired`, and prompts explicit user re-authentication.
  - You may also revoke access at any time at <https://www.spotify.com/account/apps/>.
- **Provider policies:** [Spotify Privacy Policy](https://www.spotify.com/legal/privacy-policy/) · [Spotify Terms of Use](https://www.spotify.com/legal/end-user-agreement/).

### 2.3 Optional Google / YouTube Connection (YouTube Data API v3 & Visible Official IFrame Player)
- **Authentication method:** Google OAuth 2.0 Authorization Code Flow with PKCE (`S256`) launched strictly in the system browser (`http://127.0.0.1:<port>/callback`) or Android Chrome Custom Tabs (`zerologmusic://callback`). Zero embedded WebView Google sign-in, zero `; wv` User-Agent tampering, zero `SAPISID` cookie capture.
- **Exact scope requested (1 read-only scope):** `https://www.googleapis.com/auth/youtube.readonly`.
- **Data accessed & purpose:** Read-only access to your YouTube playlists (`playlists?mine=true`), playlist items (`playlistItems`), liked videos (`videos?myRating=like`), and explicit music search results (`search?type=video&videoCategoryId=10`) via the official YouTube Data API v3 — used solely to browse your isolated YouTube workspace and initiate visible playback in the official YouTube IFrame Player (`controls=1`, pauses immediately on hide/background) or hand off to official YouTube Music (`https://music.youtube.com/`).
- **Credential storage (OS-native backends, zero plaintext disk fallback):**
  - **Windows / Linux:** `nmp-auth::OsKeyringTokenStore` (Windows Credential Manager / Linux Secret Service or KWallet; RAM-only session fallback with zero plaintext disk write if no keyring daemon is available).
  - **Android 16:** Android Keystore (`AES-256-GCM`, alias `zerolog_music_token_aes256`) written as encrypted ciphertext in app-private file `sec_youtube_oauth_token.enc` (`android:allowBackup="false"`).
- **Metadata retention, cache limits & `401` / Disconnect wipe:**
  - **Playlist & track metadata:** Held in volatile in-memory session state (strictly bounded below YouTube's **30-calendar-day** rule, `YOUTUBE_METADATA_MAX_TTL_SECS`, and not persisted across restarts in active connectors).
  - **Artwork thumbnails:** Bounded in-memory GPU LRU cache of **`<= 96` textures** (`<= 4 MiB` fetch cap, `<= 320x320 px`); SQLite `CoverCachePolicy` enforces `<= 64 MiB` total / `<= 2 MiB` per item and a **24-hour TTL ceiling** for commercial streaming providers.
  - **Disconnect & `401` auto-wipe / re-auth:** Clicking **Disconnect** immediately deletes stored YouTube tokens (`OsKeyringTokenStore` / `sec_youtube_oauth_token.enc`), stops embedded playback, clears in-memory YouTube playlists, tracks, search results, active YouTube queue, provider-scoped artwork entries, SQLite rows (`purge_provider_account`), and Android WebView cookies (`clearProviderCookiesInstance`). If an API call returns **HTTP `401 Unauthorized`** (expired or revoked token), ZeroLog Music automatically wipes stored credentials and in-memory YouTube session data, marks the account `Expired`, and prompts explicit user re-authentication.
  - **Audio/video streams:** Played exclusively via the visible official YouTube IFrame Player (`controls=1`) or official YouTube Music handoff; never extracted, separated, downloaded, cached, or processed by local EQ/DSP.
- **Google API Services User Data Policy (Limited Use Disclosure):**
  > ZeroLog Music's use and transfer to any other app of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.
  - ZeroLog Music uses Google/YouTube API data strictly to provide user-facing music browsing and official player initiation inside the app.
  - ZeroLog Music does **not** sell Google user data, does **not** transfer it to third parties, does **not** use it for advertising, and does **not** use it to train generalized AI/ML models.
- **Revoke anytime:** <https://myaccount.google.com/permissions>.
- **Provider policies:** [Google Privacy Policy](https://policies.google.com/privacy) · [YouTube Terms of Service](https://www.youtube.com/t/terms).

### 2.4 Curated Public Radio Streams & Optional Self-Hosted Servers
- Playing a public HTTPS internet radio station (SRG SSR Radio Swiss Pop/Jazz/Classic, FluxFM, SomaFM) or connecting to your own self-hosted OpenSubsonic/Navidrome, Jellyfin, or Plex server sends direct HTTPS requests from your device to that broadcaster or server, exposing your IP address and HTTP user-agent to that host. Self-hosted credentials are stored exclusively in the OS keyring per `(ProviderId, AccountId)`.

### 2.5 Encrypted Local Offline Vault & Platform Limitations
- **Scope (`crates/music-offline`):** ZeroLog Music's streaming AES-256-GCM encrypted vault (`ZLOF` v1) is used **exclusively** for owner-authorized local/synthetic fixtures unless and until a commercial streaming provider grants explicit written authorization and an approved SDK/DRM specification (`docs/offline/SECURITY_AND_DRM.md`). No Spotify or YouTube Music audio bytes are downloaded, extracted, copied, or stored in ZeroLog's vault without written provider authorization.
- **Key isolation & zero-export boundary:** Vault keys are stored exclusively in the OS keyring / Android Keystore (separated from provider OAuth tokens; mock keystores rejected in production; zero central key escrow). Vault directories are excluded from `transfer-*` metadata exports, diagnostic bundles, and cloud backup (`android:allowBackup="false"`).
- **Account deletion & disconnect:** Logging out, disconnecting, or clearing an offline account wipes that account's vault objects, manifest entries, and vault keys while preserving unrelated user-owned local audio files on disk.
- **Honest platform limitations:** Local encryption protects vault data at rest against casual inspection and cross-account access, but **cannot** protect against malware running with the same OS user/root privileges on a compromised device and **cannot** guarantee forensic erasure on flash/SSD media with wear leveling.

---

## 3. Data Separation Between Providers

- Spotify, YouTube, and Local/Radio datasets reside in separate workspaces (`ActiveWorkspace`) and partitioned `(provider_id, account_id)` SQLite scopes; they are never merged into combined catalogs, playlists, or playback queues.
- Data retrieved from Spotify is never transmitted to Google/YouTube, and data retrieved from Google/YouTube is never transmitted to Spotify.
- Credentials for each provider are stored under distinct provider-scoped keys (`ch.zerolog.native-music-player` / `sec_<key>.enc`) and never shared across providers.

---

## 4. Rights Holders, Privacy, Compliance & Security Contact

- **Operator:** Gian-Luca Luongo (ZeroLog — natural person, not entered in the commercial register; not a company; not liable for Swiss VAT per Art. 10(2)(a) VAT Act)
- **Address:** Dorfstrasse 77, 5430 Wettingen, Switzerland
- **Email:** `info@zerolog.ch`
- **Live Public Legal URLs:** <https://zerolog.ch/music-player/privacy/> · <https://zerolog.ch/legal#privacy> (<https://zerolog.ch/privacy>) · <https://zerolog.ch/legal#impressum> (<https://zerolog.ch/impressum>) · <https://zerolog.ch/music-player/>
- **Repository:** <https://github.com/ZerologCH/native-music-player> · <https://github.com/ZerologCH/native-music-player/blob/main/PRIVACY.md>
- **Related Documents:** [`LEGAL.md`](LEGAL.md) · [`TERMS.md`](TERMS.md) · [`SECURITY.md`](SECURITY.md) · [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md)
