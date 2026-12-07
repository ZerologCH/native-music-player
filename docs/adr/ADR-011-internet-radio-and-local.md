# ADR-011: Local Music Library and Internet Radio Providers

## 1. Date & Gate Status

- **ADR ID:** `ADR-011`
- **Providers:**
  - Local Library (`ProviderId::Local`, module `crates/providers/local`)
  - Internet Radio (`ProviderId::Radio`, module `crates/providers/radio`)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `READY (NativeAuthorized)`
- **Contract Mapping:**
  - `PolicyStatus`: `PolicyStatus::ApprovedNative` (both `Local` and `Radio`)
  - `PlaybackBackend`: `PlaybackBackend::NativeAuthorized` (both `Local` and `Radio`)
  - `PlaybackSource`:
    - `Local`: `PlaybackSource::NativeFile { path }`
    - `Radio`: `PlaybackSource::AuthorizedHttpStream { url, content_type, is_live: true }`

### Decision Summary

1. **Local (`ProviderId::Local`)** is the full native, offline-first reference implementation of ZeroLog Native Music Player. It plays user-owned local audio files (FLAC, MP3, AAC, Ogg/Vorbis, WAV via Symphonia + CPAL on CPU; Opus gated on an MIT-compatible verified decoder), supports M3U/M3U8 playlists, 10-band biquad EQ, ReplayGain, and gapless playback, and remains 100% operational without internet access or remote provider availability.
2. **Internet Radio (`ProviderId::Radio`)** provides native playback of user-authorized public/licensed HTTP(S) audio streams and M3U/M3U8/PLS station playlists with strict TLS certificate verification, SSRF and private-IP blocking (including redirect hops), and rigorous URL/input security validation.

---

## 2. Official Sources

Local file playback and Internet Radio rely on open formats, OS audio APIs, and pure-Rust crates rather than a proprietary streaming vendor API. Authoritative references from the specification:

- CPAL (Cross-Platform Audio Library): https://github.com/RustAudio/cpal
- egui (Immediate-Mode Native Rust UI): https://github.com/emilk/egui
- egui-wgpu (wgpu Backend for egui): https://docs.rs/egui-wgpu/latest/egui_wgpu/
- Internal Architecture and Policy Contract:
  - `docs/INTERNAL_CONTRACT.md` (`nmp-core::playlist_io`, `nmp-audio`, `nmp-storage`, `ProviderId::Local`, `ProviderId::Radio`)
- Audio & Format Standards:
  - Symphonia pure-Rust demuxer/decoder (FLAC, MP3, AAC, Ogg/Vorbis, WAV; license verified in `deny.toml` and SBOM).
  - Extended M3U / M3U8 (UTF-8 playlist format) and PLS (INI-style radio stream playlist format).
  - HTTP/1.1 & HTTP/2 progressive/ICY audio streaming over `reqwest` with `rustls` (strict TLS).

---

## 3. Authentication (Auth)

- **Local (`ProviderId::Local`):**
  - No authentication required. Uses `AccountId::local_default()`.
  - Zero credentials stored in `TokenStore`; operates entirely on user-selected local filesystem directories with standard OS file permissions (no administrator privileges required).
- **Internet Radio (`ProviderId::Radio`):**
  - Standard public/authorized radio streams require no login.
  - Credentials embedded in stream URLs (`https://user:pass@host/...`) are explicitly **rejected** by `nmp-core::playlist_io::validate_remote_audio_url` to prevent accidental credential leakage in playlists, logs, or UI state.
  - If a user-authorized radio stream ever requires token/header authentication in a future extension, secrets must live exclusively in `OsKeyringTokenStore` wrapped in `SecretString` and never inside M3U/PLS files or logs.

---

## 4. Metadata

- **Local (`ProviderId::Local`):**
  - Extracted offline from local audio file container/tag metadata (Vorbis Comments, ID3v2, MP4/iTunes atoms, RIFF/INFO) via `nmp-audio` / tag readers: `title`, `artist`, `album`, `album_artist`, `track_number`, `disc_number`, `duration_ms`, `year`, `genre`, `codec`, `sample_rate_hz`, `bitrate_kbps`, `replay_gain_db`, and embedded or directory cover artwork (`ArtworkRef::LocalPath`).
  - Indexed in SQLite (`nmp-storage`) under `(ProviderId::Local, AccountId::local_default())` with transactional migrations (`schema_migrations`) and pagination (`PageRequest` / `Page<T>`).
  - M3U and M3U8 playlist import via `playlist_io::parse_m3u`, with `playlist_io::validate_local_playlist_path` strictly blocking directory traversal (`..` escaping user-selected roots), null bytes, and untrusted remote/URI injection inside local playlists.
  - Local search target: `< 100 ms` p95 across 10,000 tracks.
- **Internet Radio (`ProviderId::Radio`):**
  - Station metadata imported from user-added stream URLs or M3U/M3U8/PLS playlists (`parse_m3u`, `parse_pls`): station name, genre/description, stream content type, bitrate (when reported), and optional validated HTTPS station artwork (`ArtworkRef::RemoteHttps`, strictly size-bounded and SSRF-checked).
  - Optional ICY (`Icy-MetaData`) stream title updates sanitized as plain UTF-8 text with length limits; never interpreted as HTML, paths, or shell commands.
  - All radio entries use opaque `TrackRef { provider: ProviderId::Radio, account_scope, opaque_id }` stored in the `Radio` SQLite partition.

---

## 5. Playback Backend

Both providers use `PlaybackBackend::NativeAuthorized` executing entirely on the **CPU audio pipeline** (`nmp-audio`), while the GUI renders on the preferred **iGPU** (`nmp-gpu` / `wgpu`) with render-on-demand.

- **Local (`ProviderId::Local`):**
  - Source: `PlaybackSource::NativeFile { path }`.
  - Decoding: `AudioDecoder` (Symphonia) supporting FLAC, MP3, AAC, Ogg/Vorbis, and WAV. (Note: Opus support is only enabled when a verified MIT-compatible decoder is bundled and tested; do not claim unsupported codecs.)
  - Output: `CpalAudioOutput` (WASAPI on Windows 11 x64; ALSA/PipeWire/PulseAudio on Linux), plus `NullAudioOutput` / `CaptureAudioOutput` for deterministic headless CI tests.
  - Real-time Audio Callback Safety: Lock-free bounded atomic `SpscRingBuffer` of `f32` PCM samples; **zero mutex locks, zero heap allocations, zero disk I/O, and zero network I/O inside the audio callback**.
  - Features:
    - Output device enumeration, selection, and hotplug recovery (USB/Bluetooth/docking).
    - Sample-rate and channel-count switching without crashes or static bursts.
    - Accurate seeking (`capability.seek = true`).
    - Gapless next-track preloading in `AudioEngine`.
    - 10-band biquad EQ (`TenBandEq`: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz).
    - ReplayGain (`ReplayGainConfig`: preamp + track gain).
    - Volume, mute, shuffle, repeat (`Off` / `One` / `All`), queue reorder, Play Next, Clear Queue.
    - Target time-to-audio: `< 250 ms` on reference Windows 11 SSD hardware.
  - Session restore: Persists queue and position in `PlaybackSession` with `autoplay_on_restart = false` always enforced.
- **Internet Radio (`ProviderId::Radio`):**
  - Source: `PlaybackSource::AuthorizedHttpStream { url, content_type, is_live: true }`.
  - Transport: `AuthorizedHttpAudioStream` using `reqwest` with `rustls`.
    - **Strict TLS verification:** Certificate validation is NEVER disabled.
    - **URL & SSRF security validation (`validate_remote_audio_url`):**
      - Allowlist schemes strictly to `https` (preferred) and authorized `http` streams; reject `file://`, `ftp://`, `data:`, `javascript:`, and all other schemes.
      - Reject URLs containing embedded `username:password@` credentials.
      - Block SSRF targets before connecting **and on every HTTP redirect hop**: loopback (`127.0.0.0/8`, `::1`, `localhost`), RFC 1918 private networks (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local (`169.254.0.0/16`, `fe80::/10`), IPv6 unique local (`fc00::/7`), CGNAT (`100.64.0.0/10`), multicast, and unspecified (`0.0.0.0`, `::`) addresses, including post-DNS-resolution IP checks to mitigate DNS rebinding.
      - Bound redirect depth, connection timeout, read timeout, and playlist/cover response byte limits.
    - **Bounded Streaming Buffer:** Decodes live audio frames into the bounded `SpscRingBuffer` without unbounded RAM growth; handles stalls via `PlayerState::Buffering` and bounded reconnect backoff.
    - Live streams report `capability.seek = false` (seek slider disabled and explained in UI).
    - Target time-to-audio: `< 2 s` over a stable reference connection.
    - Zero stream ripping, zero DRM circumvention, and zero unauthorized geo-bypass.

---

## 6. Background Mode

- **Both Local and Internet Radio:**
  - `capability.background_playback = true`.
  - Full OS integration via `nmp-platform`:
    - Windows 11: System Media Transport Controls (SMTC), hardware media keys (Play/Pause/Next/Prev/Stop), taskbar controls, optional minimize-to-tray (strictly opt-in), single-instance lock (`SingleInstanceGuard`).
    - Linux: MPRIS D-Bus bridge (following Windows-first milestone).
  - System sleep/resume (`PlatformEvent::SystemSuspend` / `SystemResume`) and audio device changes (`PlatformEvent::AudioDeviceChanged`):
    - Local pauses cleanly on suspend or resumes reliably without audio corruption.
    - Internet Radio drops stale sockets on suspend/network loss, avoids zombie tasks, and transitions cleanly to `Buffering` / `Error` with clear user feedback.
  - Minimized/idle GUI stops continuous rendering (`RepaintPolicy` render-on-demand) to keep idle GPU near 0% and native audio CPU `< 3%`.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Local:** 100% region-independent and offline-capable in Switzerland (`CH`) and worldwide.
- **Internet Radio:**
  - Validated in Switzerland (`CH`) using user-configured authorized HTTPS streams (such as publicly licensed Swiss or international broadcasters accessible in `CH`).
  - No unverified third-party station directories or unscreened stream lists are hardcoded into the binary; users add or import M3U/PLS station lists for streams they are authorized to receive in their region.
  - Geo-restricted HTTP `403` / `451` stream responses are surfaced transparently to the user without bypass attempts.

---

## 8. Subscription

- **Local:** No subscription required; works with any audio files owned by the user.
- **Internet Radio:** No subscription required for publicly authorized HTTP(S) radio streams; users are responsible for having access rights to any custom station URLs they add.

---

## 9. Quotas & Rate Limits

- **Local:** No network quotas. Filesystem scanning uses bounded worker concurrency to avoid UI stalls.
- **Internet Radio:**
  - No central vendor quota, but client enforces strict network hygiene:
    - Bounded connection and read timeouts.
    - Bounded playlist/cover-art fetch sizes (reject oversized payloads).
    - Deterministic handling of HTTP `401`, `403`, `429`, and `5xx`, honoring `Retry-After` with bounded exponential backoff and jitter (no infinite reconnect storms).
    - Immediate cancellation of in-flight HTTP stream requests on track/station switch via `GenerationId` and `PlayerActor` lease cancellation.
    - Zero background polling when no radio stream is actively playing.

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache:**
  - Local: Source files are already on local disk (`allows_audio_cache = false` for duplicate copying; only bounded in-memory PCM ringbuffer used during playback).
  - Internet Radio: `allows_audio_cache = false` — strictly volatile in-memory streaming buffer only; **no persistent recording, ripping, or disk caching of radio audio streams**.
- **Metadata & Cover Art Cache:**
  - Bounded RGBA `TextureCache` in `nmp-gpu` and bounded SQLite `cover_cache` in `nmp-storage` governed by `CoverCachePolicy` (byte cap + LRU eviction + TTL).
  - User can clear cover/metadata cache at any time via Settings > Clear Cache.
  - Raw stream URLs with query parameters are redacted in logs.
- **DSP Pipeline (`allows_dsp_pipeline = true`):**
  - `MultiServicePolicy::can_apply_dsp` returns `true` for both `ProviderId::Local` and `ProviderId::Radio` when playing via `PlaybackBackend::NativeAuthorized`.
  - Users can apply `TenBandEq`, `ReplayGainConfig` (where tags exist on Local), volume, and mute natively on CPU.
- **Branding & Attribution:**
  - `requires_attribution = false` for `Local`; `requires_attribution = false` (optional station display name / homepage metadata shown cleanly) for `Radio`.
  - Fully compatible with all three independent native layouts (`Library`, `Discovery`, `Classic`), Dark/Light/System themes, and compact/comfortable density.

---

## 11. Multi-Service Admissibility

- **Policy Gate Configuration:**

| Field | `ProviderId::Local` | `ProviderId::Radio` | Rationale |
| --- | --- | --- | --- |
| `status` | `PolicyStatus::ApprovedNative` | `PolicyStatus::ApprovedNative` | Native reference implementation |
| `allows_multi_service_search` | `true` | `true` | Allowed only when all participating gates permit it |
| `allows_multi_service_queue` | `true` | `true` | Allowed only with other permissive local/self-hosted gates |
| `allows_audio_cache` | `false` | `false` | Local files already on disk; no radio stream ripping |
| `allows_dsp_pipeline` | `true` | `true` | Native CPU DSP (`TenBandEq`, `ReplayGainConfig`) permitted |
| `requires_attribution` | `false` | `false` | No commercial streaming vendor branding mandates |
| `requires_written_approval` | `false` | `false` | No proprietary vendor API contract required |
| `adr_ref` | `"ADR-011"` | `"ADR-011"` | Links policy enforcement to this ADR |

- **Isolation & Safety Rules:**
  - `MultiServicePolicy::can_combine_queue(a, b)` and `MultiServicePolicy::can_combine_search(gates)` require **every** participating provider's `PolicyGate` to allow combination. Consequently, `Local` and `Radio` can never be mixed with restricted or blocked commercial providers (such as Spotify, Qobuz, or Amazon Music).
  - Separate SQLite partitions `(ProviderId::Local, AccountId)` and `(ProviderId::Radio, AccountId)`.
  - Single active `PlaybackLease` with monotonic `GenerationId` in `PlayerActor`: switching between `Local`, `Radio`, or any other provider cancels the prior stream immediately with zero audio overlap.
  - Local playback remains completely isolated from network outages or errors in Radio or remote providers.

---

## 12. Release Gate

Gate Status is **`READY (NativeAuthorized)`**. Both `Local` and `Radio` are core deliverables that must pass all of the following verification criteria prior to release:

1. **Local Audio & Library Verification:**
   - Native playback verified for FLAC, MP3, AAC, Ogg/Vorbis, and WAV via Symphonia + CPAL (Windows 11 WASAPI first, Linux second).
   - Verified seek, gapless transitions, 10-band EQ, ReplayGain, sample-rate/channel changes, and audio device hotplug (USB/Bluetooth).
   - Local M3U/M3U8 import verified, including rejection of path-traversal attacks (`validate_local_playlist_path`).
   - Verified 100% offline operation with network disabled.
2. **Internet Radio Security & Streaming Verification:**
   - Live playback of authorized HTTPS radio streams and M3U/PLS station imports verified in Switzerland (`CH`) (`< 2 s` target time-to-audio on reference connection).
   - Automated security tests proving:
     - Strict TLS certificate validation (self-signed/expired/mismatched certs rejected).
     - SSRF/private-IP blocking on initial URL **and** across HTTP redirects (`127.0.0.1`, `::1`, `localhost`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `fc00::/7`, `file://`, embedded URL credentials).
     - Bounded response/cover sizes, timeouts, `401`/`403`/`429`/`5xx` handling, and clean network-loss recovery.
3. **Performance & Endurance Targets (Measured on Reference Hardware, Not Fabricated):**
   - Benchmark all three layouts (`Library`, `Discovery`, `Classic`) with 10,000 local/mock tracks:
     - Cold start `< 1 s` median, warm start `< 500 ms` median.
     - Native RAM `< 100 MB` working set steady state; idle CPU `< 1%`, audio CPU `< 3%`, idle GPU near `0%`.
     - Local search 10k tracks `< 100 ms` p95; local playback start `< 250 ms`.
   - 8-hour continuous soak test with zero crashes, zero unbounded memory growth, and zero audio dropouts.
   - 100 rapid provider switches (Local <-> Radio <-> other providers) with simulated network faults: zero audio overlap, zero orphaned tasks, zero leaked handles.
4. **Desktop & CI Gates:**
   - Windows 11 manual checks: Intel/AMD iGPU selection, SMTC/media keys, sleep/resume, 100%/150%/200% DPI, restart without unexpected autoplay (`autoplay_on_restart = false`).
   - Clean `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `cargo audit`/`cargo deny`, and SBOM verification.
