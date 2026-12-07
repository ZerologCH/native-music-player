# Changelog

All notable changes to ZeroLog Native Music Player (`public-good/native-music-player/`) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). All project code and documentation are released under the MIT License (`LICENSE`).

## [0.1.0] - 2026-12-07

### Added

- **Native Rust Workspace (`0.1.0`, MIT License, Rust 1.81+):**
  - `nmp-core` (`crates/core`): Unified domain model across 14 `ProviderId` entries (`Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp`, `YouTubeMusic`, `Spotify`, `AppleMusic`, `Tidal`, `SoundCloud`, `Deezer`, `Qobuz`, `AmazonMusic`), `AccountId`, `TrackRef`, `Track`, `Album`, `Artist`, `Playlist`, `ArtworkRef`, `LayoutMode` (`Library`, `Discovery`, `Classic`), `ThemePreference`, `UiDensity`, `PlaybackBackend`, `PlaybackSource`, `AccountStatus`, `CapabilitySet`, `PolicyGate`, `PolicyStatus`, and `MultiServicePolicy` (`can_combine_queue`, `can_combine_search`, `can_apply_dsp`).
  - `nmp-core` Playback & Playlist Engine: `Queue` with single-provider policy enforcement and deterministic shuffle, `PlayerActor` state machine with `GenerationId` and `PlaybackLease`, and `playlist_io` supporting M3U/PLS parsing (`parse_m3u`, `parse_pls`), strict remote stream validation (`validate_remote_audio_url` blocking non-HTTP(S), loopback/private IPs, URL credentials, and `file://`), and traversal-safe local playlist path validation (`validate_local_playlist_path`).
  - `nmp-gpu` (`crates/gpu`): `wgpu` 24 adapter enumeration and iGPU-preferred selection (`GpuPreference`, `select_best_adapter`), bounded byte-cap LRU `TextureCache` for decoded RGBA cover art, render-on-demand `RepaintPolicy` (active, idle, minimized), and `GpuDiagnostics`.
  - `nmp-audio` (`crates/audio`): Lock-free bounded atomic `SpscRingBuffer`, 10-band biquad equalizer (`TenBandEq` at 31 Hz to 16 kHz with automatic policy-gated DSP bypass when `!policy.can_apply_dsp`), `ReplayGainConfig`, Symphonia-based `AudioDecoder` (FLAC, MP3, AAC, Ogg/Vorbis, WAV), `AudioOutputBackend` (`NullAudioOutput`, `CaptureAudioOutput`, optional `cpal-output` `CpalAudioOutput`), `AudioEngine` (seek, volume/mute, gapless next-track preload), and TLS-verified `AuthorizedHttpAudioStream` (`reqwest` with `rustls-tls`).
  - `nmp-storage` (`crates/storage`): Bundled SQLite (`rusqlite`) persistence with transactional `schema_migrations`, strict `(provider_id, account_id)` partitioning (`tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, `app_settings`, `playback_session` with `autoplay_on_restart = false`), complete `purge_provider_account` removal on account disconnect, and LRU/TTL `CoverCachePolicy`.
  - `nmp-auth` (`crates/auth`): Redacted `SecretString` (`[REDACTED]` in `Debug`/`Display`), OAuth 2.0 PKCE `S256` (`PkceChallenge`) with `state` verification and strict `127.0.0.1` loopback redirect validation (`validate_loopback_redirect`, `verify_oauth_callback`), and `TokenStore` trait (`MemoryTokenStore` and optional `os-keyring` `OsKeyringTokenStore`).
  - `nmp-platform` (`crates/platform`): `MediaSessionBridge` (SMTC/MPRIS contract adapters and `NoopMediaSession`), `SingleInstanceGuard`, and `open_external_https_url` enforcing `https://` with zero shell execution.
  - `nmp-providers` (`crates/providers`): Async `MusicProvider` trait and `ProviderRegistry` with compile-time policy separation (`spotify-standalone` vs `multi-service`), native local library and authorized HTTP radio support, self-hosted server adapters (`Subsonic`, `Jellyfin`, `Plex`), and explicit policy-gated adapters for external/commercial providers.
  - `nmp-ui` (`crates/ui`) & `apps/desktop`: Native `egui`/`eframe` 0.31 desktop UI consuming a unified `AppViewModel` across `Library`, `Discovery`, and `Classic` layouts without mutating queue, playback position, or search query on layout switching.
  - `nmp-test-support` (`crates/test-support`): Shared workspace test fixtures and harnesses.
  - License & Supply-Chain Governance: MIT `LICENSE`, `rustfmt.toml`, and `deny.toml` (`cargo-deny`) enforcing permissive licenses, crates.io-only sources, and zero wildcard dependencies.
- **Public Good Static Web Site (`web/`):**
  - Design-system parity with `converter.zerolog.ch` via `web/src/styles/tokens.css` (Light/Dark tokens), zero-flash theme boot script (`web/public/theme-init.js`), self-hosted `Inter` `.woff2` fonts, and official ZeroLog Crystal-ZL brand icons.
  - Browser-local audio playback support via `URL.createObjectURL` (`media-src 'self' blob:`) with zero file uploads and zero third-party requests.
- **Operations, Monitoring & Deployment (`deploy/`, `MONITOR.md`, `MONITOR_LOG.md`):**
  - `deploy/Caddyfile`: Zero-log static origin (`log { output discard }`), `/healthz`, `/api/v1/status` rewrite to `/status.json`, strict CSP (`media-src 'self' blob:`), full security headers, immutable `/assets/*` caching, and revalidate caching for HTML/status/SEO files.
  - `deploy/_headers`: Matching Cloudflare Pages security and cache headers.
  - `deploy/wrangler.toml`: Cloudflare Pages static deployment configuration (`name = "zerolog-music-player"`, `pages_build_output_dir = "../web/dist"`).
  - `deploy/deploy.sh`: Atomic release deployment script supporting `cloudflare-pages` and `ssh-origin` with fail-closed symlink checks and forbidden storage abort guards (`wdc-ssd|teamspace-vmstore|mdl-vms`).
  - `MONITOR.md` & `MONITOR_LOG.md`: Standardized ZeroLog Public Good monitoring contract, alert thresholds, zero-telemetry checks, honest `BLOCKED` provider regression rules, and initial release scaffolding log dated `2026-12-07`.

### Blocked & Gated Upstream Providers (Transparent Scope)

ZeroLog Native Music Player strictly refuses unofficial web scraping, credential harvesting, and DRM circumvention. In `0.1.0`, upstream provider capabilities are enforced transparently via `PolicyGate` and `PolicyStatus`:

- **Approved Native (`ApprovedNative`):**
  - `Local`: Full native playback (FLAC, MP3, AAC, Ogg/Vorbis, WAV), M3U/PLS playlists, ReplayGain, and 10-band EQ.
  - `Radio`: Direct user-authorized HTTP(S) audio streams validated against SSRF and local/private network rules.
- **User-Authorized Self-Hosted Servers (`UserAuthorizedServer`):**
  - `Subsonic`, `Jellyfin`, `Plex`: Supported against user-operated servers with explicit user authorization and partitioned local storage.
- **External-Only (`ExternalOnly`):**
  - `Bandcamp`: No unauthorized audio stream extraction; tracks and releases resolve to `PlaybackSource::ExternalOnly` and open cleanly in the browser via `open_external_https_url`.
- **Approval-Gated Commercial Services (`RequiresApproval`):**
  - `Spotify`: Subject to written developer/partner approval, official SDK rules, and compile-time isolation (`spotify-standalone` vs `multi-service` in `ProviderRegistry`); multi-service queue/search mixing and DSP modification are prohibited by `PolicyGate`.
  - `AppleMusic`, `Tidal`, `SoundCloud`, `Deezer`, `Qobuz`: Gated behind upstream developer/partner approval, official SDK requirements, and per-provider `PolicyGate` rules (including DSP bypass and non-caching restrictions where required).
- **Blocked Upstream Providers (`Blocked`):**
  - `YouTubeMusic`, `AmazonMusic`: Explicitly blocked (`PolicyStatus::Blocked`, `AccountStatus::Blocked`, `PlaybackSource::Blocked { reason, adr_ref }`) due to absence of an authorized open playback API and upstream terms prohibiting unauthorized stream extraction.
