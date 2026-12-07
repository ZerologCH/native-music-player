# ADR-012: Self-Hosted Music Servers (OpenSubsonic/Navidrome, Jellyfin, Optional Plex)

## 1. Date & Gate Status

- **ADR ID:** `ADR-012`
- **Providers:**
  - OpenSubsonic / Navidrome (`ProviderId::Subsonic`, module `crates/providers/subsonic`)
  - Jellyfin (`ProviderId::Jellyfin`, module `crates/providers/jellyfin`)
  - Plex (Optional) (`ProviderId::Plex`, module `crates/providers/plex`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `READY (UserAuthorizedServer)`
- **Contract Mapping:**
  - `PolicyStatus`: `PolicyStatus::UserAuthorizedServer` (all three self-hosted providers)
  - `PlaybackBackend`: `PlaybackBackend::NativeAuthorized`
  - `PlaybackSource`: `PlaybackSource::AuthorizedHttpStream { url, content_type, is_live: false }`

### Decision Summary

Self-hosted music servers allow users to stream their own legally owned audio libraries from servers they operate and authorize directly. OpenSubsonic (targeting Navidrome and compatible servers) and Jellyfin are first-class `UserAuthorizedServer` providers with open, documented protocols. Plex is supported strictly as an **optional** user-authorized server adapter using the user's own Plex Media Server token.

All self-hosted adapters enforce **strict TLS certificate verification**, **per-server account and storage isolation**, **OS keyring secret storage**, and **native CPU audio decoding** (`nmp-audio`: Symphonia + CPAL) with zero bundled third-party servers and zero mandatory cloud relays.

---

## 2. Official Sources

- OpenSubsonic API Specification (Navidrome and compatible servers, Spec Section 06):
  - https://opensubsonic.netlify.app/
- Jellyfin Official Documentation (Spec Section 06):
  - https://jellyfin.org/docs/
- Optional Plex Note:
  - Spec Section 06 does not list a standalone public formal OpenAPI streaming specification for Plex. Plex integration is strictly optional, connects only to a user-authorized Plex Media Server using the user's own token, and must verify live server protocol behavior and streaming rights before enabling in release builds.
- Internal Architecture and Policy Contract:
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::Subsonic`, `ProviderId::Jellyfin`, `ProviderId::Plex`, `PolicyStatus::UserAuthorizedServer`, `nmp-auth`, `nmp-storage`)

---

## 3. Authentication (Auth)

Every configured server instance receives a unique, isolated `AccountId` scoped to `(server_base_url_or_id, username)` and stored strictly in `OsKeyringTokenStore` (`nmp-auth`), wrapped in `SecretString`, never exported, and never written to logs or UI state.

### 3.1 Transport Security (All Self-Hosted Providers)
- **TLS Enforced:** Connections require `https://` with full TLS certificate verification via `reqwest`/`rustls` using the OS trust store (allowing users to trust their own private/LAN CA cleanly through the OS without ever disabling certificate verification).
- **Never disable TLS certificate validation** (no `danger_accept_invalid_certs`).
- Reject embedded credentials in user-entered server URLs (`https://user:pass@host`).

### 3.2 OpenSubsonic / Navidrome (`ProviderId::Subsonic`)
- **Preferred:** OpenSubsonic API Key authentication (`apiKey` extension, when advertised by the server's `getOpenSubsonicExtensions` / server capabilities) so raw user passwords do not need to be retained.
- **Standard OpenSubsonic Token + Salt:** When API keys are unavailable on a compatible server, use per-request random salt `s` and salted token `t = md5(password + s)` with `u=<username>`, `v=1.16.1`, `c=ZeroLogNativeMusicPlayer`, `f=json`.
- **Prohibited:** Legacy plaintext/hex-encoded `p=` password transmission is strictly forbidden.
- **Redaction:** All query parameters containing `t`, `s`, or `apiKey` MUST be redacted from logs, error strings, and diagnostic views.

### 3.3 Jellyfin (`ProviderId::Jellyfin`)
- **Mechanism:** Official Jellyfin `Authorization: MediaBrowser` header (`Client`, `Device`, `DeviceId`, `Version`, `Token`).
- **Login Flow:**
  - Either accept a user-issued Jellyfin API key, or perform a one-time `/Users/AuthenticateByName` exchange over TLS and immediately zeroize/discard the user's password from memory, persisting only the returned `AccessToken` and `UserId` in `OsKeyringTokenStore`.
  - Never persist the raw Jellyfin password on disk or in the keyring.
- **Header-Only Token Transport:** Pass `Token` via the `Authorization: MediaBrowser` HTTP header (avoiding query-string token leakage in server/proxy logs whenever the endpoint supports headers).

### 3.4 Optional Plex (`ProviderId::Plex`)
- **Mechanism:** User-authorized `X-Plex-Token` sent via HTTP header alongside `X-Plex-Client-Identifier`, `X-Plex-Product`, and `X-Plex-Version`.
- **Login Flow:** User supplies an authorized server token (or completes official PIN-based token authorization against their own account/server) without ZeroLog Native Music Player ever capturing or storing raw Plex passwords.
- **Isolation:** Treated as strictly optional; if not configured or if server verification fails, Plex remains disconnected without affecting `Local`, `Subsonic`, or `Jellyfin`.

### 3.5 Disconnect & Expiry
- HTTP `401` / `403` transitions the server account to `AccountStatus::NeedsRefresh` or `AccountStatus::Restricted`.
- `Disconnect` revokes/deletes the server's secrets from `OsKeyringTokenStore` and executes `nmp-storage::purge_provider_account(provider, &account_id)` to remove all cached metadata, playlists, and cover art for that server.

---

## 4. Metadata

- **OpenSubsonic / Navidrome:**
  - Endpoints: `ping`, `getOpenSubsonicExtensions`, `search3`, `getArtists`, `getArtist`, `getAlbumList2`, `getAlbum`, `getPlaylists`, `getPlaylist`, `getStarred2`, `getCoverArt`, plus user-initiated mutations (`star`/`unstar`, `createPlaylist`/`updatePlaylist`) only when requested by the user.
  - Paginated via `songOffset`/`songCount`, `albumOffset`/`albumCount`, `artistOffset`/`artistCount`.
- **Jellyfin:**
  - Endpoints: `/System/Info/Public`, `/Users/{userId}/Items` (filtered by `Audio`, `MusicAlbum`, `MusicArtist`, `Playlist`), `/Search/Hints`, `/Playlists/{id}/Items`, `/Items/{id}/Images/Primary`, and user-initiated favorites/playlist mutations (`/Users/{userId}/FavoriteItems/{itemId}`) where server permissions allow.
  - Paginated via `StartIndex` and `Limit`.
- **Optional Plex:**
  - Endpoints: `/library/sections` (music sections), `/library/sections/{key}/all`, `/playlists`, `/playlists/{id}/items`, `/search`, and server artwork endpoints.
  - Paginated via `X-Plex-Container-Start` and `X-Plex-Container-Size`.
- **Shared Metadata Security Rules:**
  - Store opaque server IDs in `TrackRef { provider, account_scope, opaque_id }` — never merge tracks across different servers or providers solely by title/artist.
  - Enforce strict JSON parsing, response byte limits, image decode size caps, and origin checks so server metadata cannot redirect artwork fetches to arbitrary third-party or unauthorized internal hosts (SSRF defense).
  - Never perform automatic background synchronization or server mutations without explicit user action.

---

## 5. Playback Backend

- **Backend:** `PlaybackBackend::NativeAuthorized` via `PlaybackSource::AuthorizedHttpStream { url, content_type, is_live: false }`.
- **Audio Pipeline:** Decoded natively on CPU using `nmp-audio` (`AuthorizedHttpAudioStream` + Symphonia + CPAL WASAPI/Linux output) with lock-free bounded `SpscRingBuffer`.
- **Streaming Paths:**
  - **OpenSubsonic:** `/rest/stream` (direct stream for FLAC/MP3/AAC/Ogg/Vorbis/WAV, or user-selected `maxBitRate`/`format` transcoding when supported by the server).
  - **Jellyfin:** Direct audio stream (`/Audio/{itemId}/stream` with `static=true`) preferred for native codecs, or Jellyfin Universal Audio API (`/Audio/{itemId}/universal`) when user selects bitrate/transcoding.
  - **Optional Plex:** Direct play of the user's audio file endpoint or user-selected server audio transcode endpoint when authorized by the server.
- **Capabilities:**
  - Seek (`capability.seek = true`) via HTTP Range requests or documented stream offset parameters when transcoding.
  - Gapless next-track preloading (`AudioEngine`) within bounded prefetch limits.
  - Quality selection (`capability.quality_selection = true`) when server supports direct vs. transcoded bitrates.
  - Target time-to-audio: `< 2 s` on a stable reference connection.

---

## 6. Background Mode

- `capability.background_playback = true`.
- Full OS media integration via `nmp-platform`: Windows SMTC, media keys, optional opt-in minimize-to-tray, and Linux MPRIS (post-Windows milestone).
- Sleep/resume and network loss handling: cleanly cancel stalled HTTP reads via `GenerationId`, prevent orphaned Tokio tasks, preserve playback position in `PlaybackSession` (`autoplay_on_restart = false`), and surface actionable reconnect states when the user's server becomes unreachable.
- Zero continuous background polling when idle; optional server adapters initialize network clients lazily upon use.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Assessment:**
  - Self-hosted servers are operated directly by the user and carry no commercial vendor geo-restrictions.
  - Verified in Switzerland (`CH`) across both local TLS-enabled deployments (e.g., reverse-proxied Navidrome/Jellyfin with valid certificates) and remote HTTPS deployments over Swiss residential/mobile networks.
  - Respects server-configured library access permissions per authenticated user account.

---

## 8. Subscription

- **OpenSubsonic / Navidrome:** Free and open-source; no subscription required.
- **Jellyfin:** Free and open-source; no subscription required.
- **Optional Plex:** Basic audio streaming from a user's own Plex Media Server does not require a paid streaming catalog subscription; however, certain optional Plex server features may depend on Plex Pass. The adapter must inspect server capabilities dynamically and never assume Plex Pass features are unlocked.

---

## 9. Quotas & Rate Limits

- No commercial API quota applies to user-operated servers, but the client enforces strict resource and politeness limits to protect low-power self-hosted hardware (e.g., NAS/Raspberry Pi):
  - Bounded concurrent metadata/artwork requests (configurable/capped worker pool).
  - Strict connection and read timeouts.
  - Deterministic handling of HTTP `401`, `403`, `429`, and `5xx`: honor `Retry-After`, apply bounded exponential backoff with jitter, and never loop infinitely.
  - Immediate request cancellation on rapid track skipping or provider switching (`GenerationId`).
  - Zero continuous background polling when idle.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache (`allows_audio_cache = false` by default):**
  - Playback uses a bounded volatile in-memory PCM/stream ringbuffer (`SpscRingBuffer`).
  - Persistent offline audio downloading/caching from self-hosted servers is disabled in the baseline release (`capability.offline_cache = false`) to keep storage bounds predictable and avoid unmanaged disk growth; if added later, it must be strictly opt-in with user-defined byte quotas and per-account purge on Disconnect.
- **Metadata & Cover Art Cache:**
  - Strictly partitioned per `(provider_id, account_id)` in SQLite (`nmp-storage`) and bounded by `CoverCachePolicy` (TTL + max total bytes + LRU eviction) and `nmp-gpu::TextureCache`.
  - Cleared via Settings > Clear Cache or completely deleted on `Disconnect` (`purge_provider_account`).
- **DSP Pipeline (`allows_dsp_pipeline = true`):**
  - `MultiServicePolicy::can_apply_dsp` returns `true` for `Subsonic`, `Jellyfin`, and `Plex` because streams are `NativeAuthorized` from the user's own authorized server.
  - Full native CPU DSP applies: `TenBandEq`, `ReplayGainConfig`, volume/mute, and gapless playback.
- **Branding & Attribution (`requires_attribution = false`):**
  - Clearly label each configured server by protocol and user-assigned server name/hostname in the Accounts view and sidebar (e.g., `Navidrome (OpenSubsonic)`, `Jellyfin`, `Plex (Optional)`).
  - Do not use Navidrome, Jellyfin, or Plex logos as ZeroLog Native Music Player application branding.
  - Compatible with all three independent native layouts (`Library`, `Discovery`, `Classic`).

---

## 11. Multi-Service Admissibility

- **Policy Gate Configuration:**

| Field | `ProviderId::Subsonic` | `ProviderId::Jellyfin` | `ProviderId::Plex` (Optional) | Rationale |
| --- | --- | --- | --- | --- |
| `status` | `PolicyStatus::UserAuthorizedServer` | `PolicyStatus::UserAuthorizedServer` | `PolicyStatus::UserAuthorizedServer` | User-operated, user-authorized servers |
| `allows_multi_service_search` | `true` | `true` | `true` | Permitted only when all participating gates allow it |
| `allows_multi_service_queue` | `true` | `true` | `true` | Permitted only with other permissive local/self-hosted gates |
| `allows_audio_cache` | `false` | `false` | `false` | Volatile streaming ringbuffer only in baseline |
| `allows_dsp_pipeline` | `true` | `true` | `true` | Native CPU DSP permitted on user-owned media |
| `requires_attribution` | `false` | `false` | `false` | Clear server/protocol label shown in UI |
| `requires_written_approval` | `false` | `false` | `false` | User authorizes their own server directly |
| `adr_ref` | `"ADR-012"` | `"ADR-012"` | `"ADR-012"` | Links policy checks to this ADR |

- **Isolation Rules:**
  - **Per-Server Isolation:** Multiple self-hosted accounts (e.g., two Navidrome servers, or Navidrome + Jellyfin) maintain completely isolated `AccountId`s, OS keyring entries, and SQLite partitions `(provider_id, account_id)`.
  - **Commercial Service Boundary:** `MultiServicePolicy::can_combine_queue` and `MultiServicePolicy::can_combine_search` strictly prevent mixing self-hosted tracks with any commercial provider whose `PolicyGate` disallows multi-service combination (e.g., Spotify, Qobuz, Amazon Music).
  - **Playback Lease:** Only one active `PlaybackLease` with a monotonic `GenerationId` may hold the audio engine at any time; switching servers or providers cancels the prior stream immediately with zero audio overlap and no silent fallback to another provider.

---

## 12. Release Gate

Gate Status is **`READY (UserAuthorizedServer)`**. Before marking any individual self-hosted adapter (`Subsonic`, `Jellyfin`, or optional `Plex`) as available in a release build, the following live and automated criteria must pass:

1. **Protocol & Auth Verification (Live Servers over TLS in `CH`):**
   - **OpenSubsonic / Navidrome:** Live verification of token+salt (and API-key extension if available) over HTTPS, confirming zero plaintext password transmission, search (`search3`), library/album/artist pagination, playlists, cover art, and direct/transcoded playback.
   - **Jellyfin:** Live verification of `MediaBrowser` token auth over HTTPS (password discarded after token issuance), paginated library/search/playlists, cover art, and direct/universal audio playback.
   - **Optional Plex:** If enabled in a release profile, live verification of user-authorized `X-Plex-Token` auth over HTTPS against a real user-owned Plex Media Server; if unverified, keep Plex marked disabled/unverified in the capability table rather than claiming live support.
2. **Security & Isolation Verification:**
   - Automated tests confirming invalid/self-signed untrusted TLS certificates are rejected (never bypassed).
   - Automated tests confirming log redaction of OpenSubsonic `t`/`s`/`apiKey`, Jellyfin `MediaBrowser Token`, and Plex `X-Plex-Token`.
   - Automated tests confirming `Disconnect` removes all keyring tokens and purges all SQLite rows and cached covers for the specific `(provider_id, account_id)` without touching other configured servers.
   - Cross-origin / SSRF checks preventing malicious server metadata from redirecting artwork fetches to unauthorized hosts or `file://`.
3. **Fault Tolerance & Playback Quality:**
   - Mock and live tests for HTTP `401`, `403`, `429` (`Retry-After`), `5xx`, slow streams, mid-track network drop/recovery, seek, sample-rate changes, 10-band EQ, ReplayGain, and gapless playback.
   - 100 provider/server switches with simulated network faults: zero audio overlap, zero token leaks, and zero orphaned tasks.
   - Live playback verified (`< 2 s` target time-to-audio on reference connection) across all three native layouts (`Library`, `Discovery`, `Classic`).
4. **CI Policy Regression:**
   - Automated tests verify `PolicyStatus::UserAuthorizedServer`, `PlaybackBackend::NativeAuthorized`, `MultiServicePolicy` commercial isolation, and `can_apply_dsp == true` for all enabled self-hosted providers.
