# Test Plan — ZeroLog Native Music Player

## 1. Verification Philosophy

Every core playback capability, security invariant, provider policy boundary, and companion website guarantee must be verified by automated, deterministic tests or documented manual hardware/live gates.

- **No Synthetic Claims for Live Capabilities:** Mock and offline integration tests validate architecture, error handling, and policy boundaries, but never substitute for live authorized playback verification.
- **Honest Capability Reporting:** Unapproved or technically unavailable provider capabilities remain marked `Blocked`, `RequiresApproval`, or `ExternalOnly` until live verification succeeds.
- **Permanent Regression Coverage:** Every defect discovered during development, security review, manual Windows 11 testing, or live E2E execution becomes a permanent automated regression test.

---

## 2. Test Pyramid

| Layer | Scope | Tooling / Crate | Execution Gate |
|---|---|---|---|
| **L1: Unit Tests** | Queue, PlayerActor state machine, PKCE & token expiry, pagination, cache limits, SQLite migrations, GPU adapter scoring, SPSC ringbuffer, 10-band EQ & DSP bypass, M3U/PLS & URL/path validation, Symphonia malformed-file safety | `cargo test --workspace --lib` | Every PR & CI run |
| **L2: Integration & Stress Tests** | Mock HTTP fault injection (`401`/`403`/`429`/`5xx`/timeouts/malformed JSON/slow stream/rapid skip), 100 provider switches with network errors, Disconnect purge, Layout x Provider x Status matrix | `crates/test-support` + `cargo test --workspace` | Every PR & CI run |
| **L3: Provider Policy & Supply-Chain CI Gate** | Policy III.5/III.7/III.11 enforcement, build-profile isolation (`multi-service` vs `spotify-standalone`), `cargo fmt`, `cargo clippy -D warnings`, `cargo deny check`, `cargo audit`, `--locked` release build | GitHub Actions / local CI | Every PR & release tag |
| **L4: Manual Windows 11 Hardware Matrix** | Intel/AMD iGPU, hybrid GPU, BT/USB hotplug, Sleep/Resume, SMTC & media keys, 100/150/200% DPI, Credential Manager, native performance budgets | Physical Windows 11 x64 test hosts | Before every release |
| **L5: Live Provider E2E & Soak** | Real authorized account checks (never in CI), 30-min live playback, 8-hour soak for approved primary providers | Local operator harness with authorized test account | Before marking any provider live |
| **L6: Web Companion Playwright Matrix** | Smoke (< 2 min) and Deep E2E across Light/Dark x `1440`/`1920`/`768`/`390`/`320` viewports, CSP/headers, zero-egress proof, Swiss German spelling, accessibility | Playwright (`tests/e2e/smoke/`, `tests/e2e/deep/`) | Every web PR & deployment |

---

## 3. Unit Test Specification (`cargo test --workspace`)

All unit tests run deterministically with zero external network access and zero real credentials.

| Domain | Crate / Module | Mandatory Test Cases |
|---|---|---|
| **Queue** | `nmp-core::queue` (`Queue`) | Single-provider enforcement via `PolicyGate`; rejection of cross-provider mixing when `!can_combine_queue`; deterministic seeded shuffle & unshuffle; reorder index bounds; `play_next`, `push`, `clear`; `next()` / `prev()` behavior across `RepeatMode::Off`, `RepeatMode::One`, and `RepeatMode::All`. |
| **State Machine** | `nmp-core::actor` (`PlayerActor`) | Legal transitions across `Idle`, `Loading`, `Playing`, `Paused`, `Buffering`, `Ended`, `Error`; monotonic `GenerationId` rejecting stale async events after rapid skip; exclusive `PlaybackLease` creation, handoff, and cancellation on `SwitchProvider`; `ReconcileRemoteState` dropping stale generations; layout switching (`Library` / `Discovery` / `Classic`) preserving active track, position, queue, and search query. |
| **PKCE & OAuth** | `nmp-auth` | `PkceChallenge` `S256` challenge derivation matching RFC 7636 test vectors; verifier entropy/length bounds (43-128 chars); `validate_loopback_redirect` allowing `http://127.0.0.1:<port>/...` and rejecting non-loopback hosts, non-HTTP schemes, and embedded credentials; `verify_oauth_callback` rejecting missing/mismatched `state` or missing `code`; `SecretString` emitting `[REDACTED]` in `Debug` and `Display`. |
| **Token Expiry** | `nmp-auth` | `OAuthTokenSet` expiry calculation at exact boundary (`expires_at_epoch_s`), refresh-ahead skew window, expired token transition (`Connected` -> `NeedsRefresh`), and missing refresh token fallback to `Disconnected`. |
| **Pagination** | `nmp-providers` | `PageRequest { cursor, limit }` and `Page<T>` traversal across multi-page datasets; termination when `next_cursor == None`; empty page and single-item boundary; maximum page-limit clamping; cursor stability across provider adapters. |
| **Cache Limits** | `nmp-gpu::TextureCache`, `nmp-storage::CoverCachePolicy` | Strict byte-cap LRU eviction ordering (least-recently-used evicted first); hard rejection of single cover artwork exceeding the 2-4 MiB cap; per-provider TTL expiry eviction; zero unbounded memory or disk growth under churn. |
| **Migrations & Partitioned Storage** | `nmp-storage` (`Storage`) | Forward application of transactional `schema_migrations` on fresh in-memory and file-backed SQLite DBs; atomic rollback on injected migration failure; idempotent re-open; strict `(provider_id, account_id)` isolation across `tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, and `playback_session`; invariant check that `PlaybackSession.autoplay_on_restart` is always `false`. |
| **GPU Adapter Scoring & Render-on-Demand** | `nmp-gpu` (`select_best_adapter`, `RepaintPolicy`) | `GpuPreference::Auto` and `GpuPreference::Integrated` selecting `DeviceKind::IntegratedGpu` regardless of adapter enumeration order (never hardcoding index 0); `GpuPreference::HighPerformance` selecting `DiscreteGpu`; `GpuPreference::SoftwareFallback` selecting `Cpu`/`VirtualGpu`; graceful fallback when preferred adapter kind is absent; `RepaintPolicy` stopping continuous redraws in idle and minimized states. |
| **Audio Ringbuffer** | `nmp-audio::SpscRingBuffer` | Lock-free producer/consumer push/pop across wrap-around boundaries; full-buffer backpressure and empty-buffer underrun handling; exact sample fidelity under concurrent threads; zero heap allocation or mutex lock on consumer read path. |
| **10-Band EQ & DSP** | `nmp-audio` (`TenBandEq`, `ReplayGainConfig`, `AudioEngine`) | Center frequencies (`31`, `62`, `125`, `250`, `500`, `1000`, `2000`, `4000`, `8000`, `16000` Hz); 0 dB flat passthrough bit-level/epsilon equivalence; extreme boost/cut stability (zero `NaN`/`Inf` output); multi-channel interleaved processing; ReplayGain preamp + track gain calculation; mandatory DSP bypass in `AudioEngine` whenever `!MultiServicePolicy::can_apply_dsp`. |
| **Playlist, URL & Shell Security** | `nmp-core::playlist_io`, `nmp-platform` | Valid `.m3u`/`.m3u8`/`.pls` parsing; rejection of `../`, `..\\`, UNC `\\host\share`, absolute escapes, and NUL bytes in `validate_local_playlist_path`; rejection of `file://`, `ftp://`, `user:pass@host`, `localhost`, `127.0.0.0/8`, `::1`, `::ffff:127.0.0.1`, `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `fc00::/7` in `validate_remote_audio_url`; `open_external_https_url` rejecting non-HTTPS schemes and control/shell injection characters. |
| **Audio Decoding** | `nmp-audio::AudioDecoder` | Successful decode of synthetic valid fixtures for FLAC, MP3, AAC, Ogg/Vorbis, and WAV via `CaptureAudioOutput`; clean `Err` return without panic or hang on truncated, zero-byte, and header-corrupted fixtures for each codec. |

---

## 4. Integration & Stress Test Specification

All integration tests execute against deterministic local mock servers and fake providers in `crates/test-support`.

### 4.1 Mock HTTP Fault Injection Matrix

| Scenario | Simulated Server Behavior | Required Application Behavior |
|---|---|---|
| **401 Unauthorized** | Returns HTTP `401` on API request | Attempts single token refresh if `refresh_token` exists; replays request once on success; transitions account to `AccountStatus::NeedsRefresh` on failure; never loops infinitely. |
| **403 Forbidden** | Returns HTTP `403` (missing scope, subscription, or region block) | Transitions account/action to `Restricted` or surfaces `ProviderError::Forbidden`; does not retry aggressively; preserves UI responsiveness. |
| **429 Too Many Requests** | Returns HTTP `429` with `Retry-After` (delta-seconds and HTTP-date) | Honors `Retry-After` delay plus bounded jitter; enforces hard maximum retry count; returns `ProviderError::RateLimited { retry_after_secs }` when exhausted. |
| **5xx Server Errors** | Returns HTTP `500`, `502`, `503`, `504` | Applies bounded exponential backoff with jitter; stops after max attempts; surfaces `ProviderError::Upstream(status, msg)` without crashing playback of unrelated local tracks. |
| **Network Timeouts** | Accepts TCP connection and stalls past connect/read timeout | Cancels request cleanly on timeout; emits `ProviderError::Network`; releases worker/socket resources with zero leaked tasks. |
| **Malformed JSON & Oversized Cover** | Returns truncated/invalid JSON or cover payload > 4 MiB | Fails deserialization cleanly without panic; rejects oversized cover before full decode; UI falls back to placeholder artwork. |
| **Slow Stream & Mid-Stream Drop** | Dribbles HTTP audio bytes below playback rate, then resets TCP socket | Transitions cleanly to `PlayerState::Buffering`; respects bounded read buffer; transitions cleanly to `PlayerState::Error` on unrecoverable drop without blocking UI. |
| **Rapid Skip / Request Cancellation** | Fires 25 consecutive `PlayTrack`/`Next` commands while mock latency is 150-400 ms | Monotonic `GenerationId` cancels prior in-flight HTTP and decode tasks; only final requested track acquires `PlaybackLease` and outputs PCM to `CaptureAudioOutput`. |
| **Redirect SSRF Attempt** | Public mock endpoint returns `302` pointing to `http://127.0.0.1/...` or `http://169.254.169.254/...` | Per-hop URL validator rejects redirect target immediately; zero request sent to private/loopback address. |

### 4.2 100 Provider Switches Under Simulated Network Errors

An automated stress test executes **100 consecutive provider and account switches** across `Local`, `Radio`, `Subsonic`, `Jellyfin`, and mock provider adapters while injecting random `401`/`429`/`500` responses, TCP timeouts, and mid-stream drops.

Mandatory pass assertions:
1. **Zero Audio Overlap:** Concurrent active audio streams measured by `CaptureAudioOutput` and `PlayerActor` lease ledger is `<= 1` at every point in time; previous `PlaybackLease` is revoked before the next lease becomes active.
2. **Zero Token Leaks:** Captured mock HTTP headers confirm no provider/account token is ever sent to another provider's endpoint; captured `tracing` log buffer and serialized `AppViewModel` contain zero occurrences of any synthetic `SecretString` token value.
3. **Zero Orphaned Tasks / Processes:** Active async task count and optional subprocess handles return to baseline after the final switch and shutdown.
4. **No Unexpected Autoplay:** Switching providers never automatically initiates playback without an explicit `PlayTrack` command.

### 4.3 Disconnect Purge Verification

1. Seed `Storage` (`tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, `playback_session`) and `TokenStore` for two distinct accounts: `(ProviderA, Account1)` and `(ProviderA, Account2)` plus `(Local, local_default)`.
2. Activate playback on `(ProviderA, Account1)` so a live `PlaybackLease` exists.
3. Execute Disconnect on `(ProviderA, Account1)`.
4. Assert:
   - Zero rows remain for `(ProviderA, Account1)` across all SQLite tables.
   - `TokenStore::load(ProviderA, Account1)` returns `None`.
   - Active `PlaybackLease` for `(ProviderA, Account1)` is terminated (`None`).
   - All rows and tokens for `(ProviderA, Account2)` and `(Local, local_default)` remain intact and unmodified.

### 4.4 Layout x Provider x Status Matrix

Automated view-model and integration checks execute across:
- **Layouts (3):** `LayoutMode::Library`, `LayoutMode::Discovery`, `LayoutMode::Classic`.
- **Providers:** Every enabled provider in the active build profile (`Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp`, plus `Blocked`/`RequiresApproval`/`ExternalOnly` status representations).
- **States:** Online, Offline, `Disconnected`, `Connected`, `NeedsRefresh`, `Restricted`, `Blocked`.

Assertions: switching `LayoutMode` during active playback causes zero pause, zero position jump, zero queue mutation, zero search-query loss, and zero re-authentication; disabled/blocked provider controls never expose fake native playback triggers.

---

## 5. Provider Policy Regression CI Gate

CI executes a dedicated **Provider Policy Regression** suite alongside standard Rust quality and security checks. Any failure blocks merge and release.

### 5.1 Policy Invariants Enforced in CI

1. **Spotify Developer Policy III.5 (No Multi-Service Mixing):**
   - `MultiServicePolicy::can_combine_queue` and `can_combine_search` return `false` for any pair containing `ProviderId::Spotify` or any provider with `allows_multi_service_queue == false` / `allows_multi_service_search == false`.
   - Default `multi-service` build profile excludes live Spotify multi-service integration until a written approval ADR is recorded; `spotify-standalone` builds cleanly as an isolated profile.
2. **Spotify Developer Policy III.7 (No Audio Mixing or Unauthorized DSP):**
   - `MultiServicePolicy::can_apply_dsp(gate, backend)` returns `false` whenever `!gate.allows_dsp_pipeline` or `backend` is `OfficialSdk`, `RemoteControl`, `ExternalLink`, or `Unavailable`.
   - `AudioEngine` bypasses `TenBandEq` and `ReplayGainConfig` whenever `can_apply_dsp` is `false`.
3. **Spotify Developer Policy III.11 & Attribution:**
   - Providers with `requires_attribution == true` expose attribution metadata and valid HTTPS links; no provider claims `PlaybackBackend::NativeAuthorized` unless explicitly approved in its `PolicyGate` and ADR.
4. **No Restricted Audio Caching:**
   - Providers with `allows_audio_cache == false` never persist audio payloads to disk.
5. **No Autoplay on Restart:**
   - `PlaybackSession.autoplay_on_restart` is strictly `false`.

### 5.2 Standard CI Gate Commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace --no-default-features --features spotify-standalone
cargo build --release --locked
cargo deny check
cargo audit
```

Platform-dependent features (`cpal-output`, `os-keyring`, Windows SMTC, Linux MPRIS) are verified in dedicated OS matrix jobs (`windows-latest`, `ubuntu-latest`).

---

## 6. Manual Windows 11 Verification Checklist

Execute on a documented Windows 11 x64 reference machine (CPU, GPU(s), driver version, RAM, SSD recorded in the release benchmark report) using the `--release --locked` build.

### 6.1 GPU & Display Matrix

- [ ] **Intel iGPU:** `GpuPreference::Auto` and `Integrated` select Intel iGPU; Diagnostics displays exact adapter name, vendor/device ID, and backend (DX12/Vulkan); idle GPU usage approaches 0% with render-on-demand active.
- [ ] **AMD iGPU:** Same verification on an AMD Radeon integrated GPU system.
- [ ] **Hybrid GPU Laptop (iGPU + discrete NVIDIA/AMD dGPU):**
  - `Auto` and `Integrated` select iGPU and do not wake the dGPU (verified via Task Manager / Windows Performance Recorder).
  - Switching explicitly to `HighPerformance` selects dGPU cleanly; switching to `SoftwareFallback` renders without crash loop.
  - GPU driver reset / monitor unplug / display switch recovers cleanly without crashing audio playback.
- [ ] **DPI Scaling:** Verify `100%`, `150%`, and `200%` Windows display scaling and dragging the window across mixed-DPI monitors across all 3 layouts (`Library`, `Discovery`, `Classic`) and Dark/Light/System themes (crisp typography, zero clipped controls, smooth virtualized scrolling of 10,000 tracks).

### 6.2 Audio Hardware & OS Integration

- [ ] **Bluetooth Audio Hotplug:** Connect and disconnect BT headphones mid-track; verify playback pauses cleanly or reroutes to default device without crash, freeze, or stuck WASAPI handle.
- [ ] **USB DAC / Headset Hotplug & Sample-Rate Switch:** Plug/unplug USB audio device; play consecutive tracks with mixed sample rates (`44.1 kHz`, `48 kHz`, `96 kHz`) and formats (`FLAC`, `MP3`, `AAC`, `Ogg/Vorbis`, `WAV`) without pitch shift, clipping, or dropout.
- [ ] **Sleep / Resume:** Enter Windows Modern Standby / S3 Sleep during active playback and during paused state; resume and verify clean recovery of audio output, UI rendering, and network reconnection.
- [ ] **SMTC & Media Keys:** Verify Windows System Media Transport Controls overlay shows accurate title, artist, album, cover art, and play/pause state; verify hardware keyboard and headset Play/Pause, Next, Previous, and Stop keys operate reliably.
- [ ] **Desktop Lifecycle:** Single-instance lock prevents duplicate windows; optional minimize-to-tray is opt-in only; closing and restarting restores queue and track position with **zero autoplay**.
- [ ] **Network Loss & Credential Manager Disconnect:** Disconnect Wi-Fi/Ethernet mid-stream to verify offline status and uninterrupted local playback; click Disconnect on a connected account and confirm credential removal in Windows Credential Manager and local SQLite wipe.
- [ ] **Standard-User Execution:** Portable ZIP and installer install and run cleanly under a non-Administrator Windows user account; uninstaller removes binaries cleanly and offers optional user-data deletion.

### 6.3 Performance Budget Measurement Checklist (Targets, Not Guarantees Without Measurement)

Measure on documented reference hardware with release build (`5` cold starts, `10` warm starts; report median and p95, including all child processes; report optional SDK host separately and combined):

| Metric | Target |
|---|---|
| Warm start to interactive UI | `< 500 ms` median |
| Cold start to interactive UI | `< 1 s` median |
| Native core RAM (UI + Audio) | `< 100 MB` working set steady state |
| CPU usage (idle / active audio) | `< 1%` idle / `< 3%` audio average |
| GPU usage (idle) | Near `0%`, no continuous render loop |
| Local search (10,000 tracks) | `< 100 ms` p95 |
| Local native track start | `< 250 ms` to audio |
| Authorized network track start | `< 2 s` to audio on stable reference link |
| Continuous soak | `8 h` zero crash, zero unbounded RAM growth, zero audio dropouts |

---

## 7. Live Provider E2E & Soak Rules

Live provider testing is governed by strict security and compliance rules:

1. **Zero Credentials in CI:** Production credentials, OAuth refresh tokens, and real test account passwords must **never** be committed to Git, embedded in fixtures, or injected into CI/CD workflows.
2. **Authorized Local Test Accounts Only:** Live E2E runs manually on a local developer/QA machine using an explicitly authorized test account (Switzerland test region documented in the provider's ADR) while respecting all upstream API quotas and rate limits.
3. **No Fake Completion:** Any capability blocked by provider terms, closed registrations, or missing playback APIs is recorded as `BLOCKED` in the capability matrix. Passing mock tests never counts as live provider verification.
4. **Per-Provider Live Verification Checklist (for unblocked capabilities):**
   - OAuth PKCE system-browser login and loopback callback completion.
   - Logout / Disconnect with verified OS keyring and SQLite purge.
   - Search, cursor pagination, library listing, and allowed playlist/like mutations.
   - Play, Pause, Seek, Next, Previous, and confirmed remote-state reconciliation (for `RemoteControl` backends like Spotify Connect, verify missing-device handling and external device switch).
   - Token expiration/refresh, subscription entitlement error (`403`), region restriction, `401`/`429`/`5xx`, network disconnect/recovery, and SDK host crash recovery (if applicable).
5. **Mandatory 30-Minute Live Playback & 8-Hour Soak for Approved Primary Providers:**
   - **30-Minute Live Playback Gate:** Every approved primary provider must complete at least 30 minutes of continuous real authorized playback covering track transitions, seeks, pause/resume, layout switches, and at least one token refresh cycle where applicable.
   - **8-Hour Continuous Soak Gate:** Every approved primary provider (and the local native core) must complete an 8-hour continuous playback soak recording periodic RSS/working-set RAM, CPU%, GPU%, handle count, and audio underrun counter. Pass criteria: zero crashes, zero unbounded memory growth, zero audio dropouts, and zero leaked processes/handles.

---

## 8. Web Companion Playwright Smoke & Deep Matrix (`tests/e2e/`)

The Public Good companion website (`web/`, deployed at `https://zerolog.ch/music-player/`) is verified with Playwright against both local preview (`http://127.0.0.1:4173`) and live deployment (`BASE_URL`).

### 8.1 Mandatory Theme x Viewport Matrix (10 Combinations)

| Viewport Class | Dimensions (`W x H`) | Themes Tested |
|---|---|---|
| Desktop Wide | `1920 x 1080` | Light, Dark |
| Desktop Standard | `1440 x 900` | Light, Dark |
| Tablet | `768 x 1024` | Light, Dark |
| Mobile Standard | `390 x 844` | Light, Dark |
| Mobile Narrow | `320 x 568` | Light, Dark |

### 8.2 Smoke Suite (`tests/e2e/smoke/`, Target Runtime < 2 Minutes)

- `/healthz` returns HTTP `200` (`ok`).
- `/status.json` returns HTTP `200` with valid JSON metadata (`status === "ok"`, zero-telemetry flag, current version).
- Root route `/` loads cleanly at `1440 x 900` with zero `console.error`, zero `pageerror`, and zero failed same-origin requests.
- Light / Dark theme toggle persists across `page.reload()` without flash of unstyled/wrong theme (`theme-init.js`).
- DE / EN language switcher updates content accurately; German text uses Swiss spelling (zero `\u00df`) and zero emojis appear in rendered text.
- Interactive layout switcher (`Library` / `Discovery` / `Classic`) and provider selector update the static preview without errors.

### 8.3 Deep Suite (`tests/e2e/deep/`)

- **Full 10-Cell Matrix Overflow & Visual Parity:** Across all **2 Themes (Light, Dark) x 5 Viewports (`1440x900`, `1920x1080`, `768x1024`, `390x844`, `320x568`)**, verify:
  - Zero horizontal overflow (`document.documentElement.scrollWidth <= window.innerWidth`).
  - Zero `console.error`, zero `pageerror`, zero broken images (`naturalWidth > 0`).
  - Exact ZeroLog CSS design token parity (`--bg`, `--card`, `--border`, `--fg`, `--accent`) in both Light and Dark modes.
- **Zero-Telemetry / Zero-Egress Network Audit:** Attach `page.on('request')` across navigation, theme/language toggles, and preview interactions; assert zero requests to external third-party origins and zero `POST`/`PUT`/`PATCH` mutations.
- **Security Headers & XSS Hardening:** Verify `Content-Security-Policy` (`default-src 'none'`, `script-src 'self'`, `connect-src 'self'`, `object-src 'none'`, `frame-ancestors 'none'`, `base-uri 'none'`, `form-action 'none'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, and `Permissions-Policy`; verify crafted query parameters cannot inject HTML/script elements into the DOM.
- **SEO, Static Assets & Links:** Audit all pages, `/robots.txt`, `/sitemap.xml`, `/manifest.webmanifest`, `/404.html`, canonical URLs, `hreflang` tags, and internal links (zero 404s).
- **Accessibility:** Single `<h1>` per page, semantic landmarks (`<header>`, `<main>`, `<footer>`), valid `lang` attribute, visible keyboard focus indicators, `aria-label` on icon-only controls, and full keyboard navigation of toggles and tabs.

---

## 9. Release Gate Criteria

A release is approved only when all conditions below are satisfied:

1. **L1-L3 Green:** `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace`, isolated `spotify-standalone` profile check, `cargo build --release --locked`, `cargo deny check`, `cargo audit`, and all Provider Policy Regression tests pass with zero failures.
2. **L4 Complete:** Manual Windows 11 hardware checklist signed off with real measured startup, RAM, CPU, and GPU metrics documented in the benchmark report.
3. **L5 Honest & Verified:** Local native core passes 8-hour soak; every provider advertised as live has passed its per-provider live checklist, 30-minute playback gate, and 8-hour soak gate; blocked providers (including YouTube Music native streaming and Spotify multi-service until written approval) remain explicitly marked `BLOCKED`.
4. **L6 Green:** Web Playwright smoke and deep suites pass across all 10 Light/Dark x viewport combinations on both local preview and live `https://zerolog.ch/music-player/`.
5. **Release Artifacts Complete:** Windows portable ZIP, Windows installer, source tarball, CycloneDX/SPDX SBOM (`sbom/`), SHA-256 checksums, updated provider capability matrix, and zero open critical or high security defects.
