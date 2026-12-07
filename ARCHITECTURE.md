# ZeroLog Native Music Player — Architecture (`ARCHITECTURE.md`)

**License:** 100% MIT (`LICENSE`, `license.workspace = true`)  
**Workspace Version:** `0.1.0` | **Rust Edition:** `2021` | **MSRV:** `1.81`  
**Primary Target:** Windows 11 x64 | **Secondary Target:** Linux x64 (Wayland / X11)

---

## 1. Architectural Principles & Hard Constraints

ZeroLog Native Music Player (`native-music-player`) is a standalone, native desktop music player written in Rust. Its architecture enforces the following non-negotiable constraints:

1. **Native Desktop Core Only:** The primary application GUI uses `egui` / `eframe` on `wgpu` (`winit`). Electron, Node.js runtimes, Python sidecars, and general-purpose WebView UIs are strictly prohibited.
2. **Hardware Discipline:** The renderer prefers an integrated GPU (`IntegratedGpu`) over discrete GPUs, uses render-on-demand (zero continuous idle render loop), and executes all audio decoding and DSP strictly on the CPU.
3. **Local-First & Zero Cloud Mandate:** Local audio playback and user-authorized self-hosted servers work without any ZeroLog backend. Zero telemetry is collected or transmitted.
4. **Honest Provider Boundaries:** Commercial streaming providers without public native streaming APIs or written approval are never faked, scraped, or bypassed. Feature flags do not substitute for contractual provider approval.
5. **Static Adapter Registration:** All 14 provider modules are statically compiled and registered in `ProviderRegistry`. Dynamic DLL/shared-object plugin loading is not supported.
6. **100% MIT Licensing:** All workspace crates and documentation are MIT licensed, with transitive dependencies constrained to permissive licenses via `deny.toml`.

---

## 2. Workspace Crate Graph

The Cargo workspace (`resolver = "2"`) is partitioned into one desktop binary (`apps/desktop`) and nine library crates (`crates/*`) with strict acyclic dependency boundaries.

```text
                             +------------------+
                             |   apps/desktop   |
                             | (composition,    |
                             |  Tokio, eframe)  |
                             +--------+---------+
                                      |
      +-----------+-----------+-------+-------+-----------+-----------+
      |           |           |               |           |           |
      v           v           v               v           v           v
+----------+ +---------+ +---------+    +-----------+ +--------+ +----------+
|  nmp-ui  | | nmp-gpu | |nmp-audio|    |nmp-provide| |nmp-auth| |nmp-platf |
| (3 views,| | (wgpu,  | |(Symphon.,|   | rs (14    | |(PKCE,  | |(SMTC,    |
|  ViewMod)| |  LRU)   | | SPSC,EQ)|    |  adapters)| |keyring)| | MPRIS)   |
+----+-----+ +----+----+ +----+----+    +-----+-----+ +---+----+ +----+-----+
     |            |           |               |           |           |
     |            |           |        +------+------+    |           |
     |            |           |        |             |    |           |
     |            |           |        v             |    |           |
     |            |           |  +-----------+       |    |           |
     |            |           |  |nmp-storage|       |    |           |
     |            |           |  | (SQLite)  |       |    |           |
     |            |           |  +-----+-----+       |    |           |
     |            |           |        |             |    |           |
     +------------+-----------+--------+-------------+----+-----------+
                                       |
                                       v
                             +-------------------+
                             |     nmp-core      |
                             | (domain, Policy,  |
                             |  PlayerActor, Q)  |
                             +-------------------+
                                       ^
                                       |
                             +-------------------+
                             | nmp-test-support  |
                             | (dev-dep: fakes,  |
                             |  10k fixtures)    |
                             +-------------------+
```

### Crate Responsibilities & Boundary Contracts

| Crate / Path | Package Name | Responsibilities | Strict Prohibitions |
|---|---|---|---|
| `apps/desktop` | `nmp-desktop` | Binary entry point, CLI parsing (`clap`), `SingleInstanceGuard`, Tokio multi-threaded runtime, `eframe`/`wgpu` window creation, event loop bridging `UiAction` -> `PlayerActor` -> `AudioEngine` / `ProviderRegistry` / `Storage` / `MediaSessionBridge`, graceful shutdown. | No duplicated UI layout logic; no direct SQL queries; no provider-specific playback hacks. |
| `crates/core` | `nmp-core` | Pure domain model (`ProviderId`, `AccountId`, `TrackRef`, `ArtworkRef`, `Track`, `Album`, `Artist`, `Playlist`, `LayoutMode`, `ThemePreference`, `UiDensity`, `PlaybackBackend`, `PlaybackSource`, `AccountStatus`, `CapabilitySet`, `PolicyGate`, `PolicyStatus`, `MultiServicePolicy`), `Queue`, `PlayerActor`, `PlaybackLease`, `GenerationId`, `PlayerCommand`/`PlayerEvent`, `playlist_io` (M3U/PLS parsing, SSRF/path-traversal validation), `CoreError`. | Zero I/O, zero network, zero async runtime, zero GPU/UI dependencies. |
| `crates/gpu` | `nmp-gpu` | Safe `wgpu` 24.0 adapter enumeration (`enumerate_wgpu_adapters`), deterministic iGPU-preferred selection (`select_best_adapter`), bounded byte-cap LRU RGBA `TextureCache`, `RepaintPolicy` (render-on-demand state), `GpuDiagnostics`. | No audio processing; no implicit discrete GPU wake-ups. |
| `crates/audio` | `nmp-audio` | `AudioFormat`, lock-free bounded `SpscRingBuffer`, `TenBandEq` (10-band biquad EQ), `ReplayGainConfig`, Symphonia 0.5.4 `AudioDecoder` (FLAC, MP3, AAC/ISOMP4, Ogg/Vorbis, WAV/PCM with `opt-simd`), `AudioOutputBackend` trait (`NullAudioOutput`, `CaptureAudioOutput`, feature-gated `CpalAudioOutput`), `AudioEngine`, `AuthorizedHttpAudioStream` (`reqwest` + `rustls`). | No locks, heap allocations, file I/O, network calls, or logging inside audio output callbacks; no DSP on policy-prohibited backends. |
| `crates/storage` | `nmp-storage` | Embedded SQLite via `rusqlite` 0.32 (`bundled`), transactional `schema_migrations`, `(provider_id, account_id)`-partitioned tables, `AppSettings`, `PlaybackSession`, `purge_provider_account`, `CoverCachePolicy` (TTL + LRU byte cap). | Never stores OAuth tokens or secrets; never persists audio streams for cache-prohibited providers. |
| `crates/auth` | `nmp-auth` | `SecretString` (redacts to `[REDACTED]`), `PkceChallenge` (`S256` + `state`), `OAuthConfig` (`127.0.0.1` loopback), `OAuthTokenSet`, `TokenStore` trait (`MemoryTokenStore`, feature-gated `OsKeyringTokenStore` via `keyring` 3.6), `validate_loopback_redirect`, `verify_oauth_callback`. | Never embeds client secrets or private signing keys; never captures third-party passwords or browser cookies. |
| `crates/platform` | `nmp-platform` | `MediaMetadata`, `MediaPlaybackStatus`, `MediaKeyEvent`, `PlatformEvent` (`MediaKey`, `SystemSuspend`, `SystemResume`, `AudioDeviceChanged`), `MediaSessionBridge` trait (`NoopMediaSession`, Windows SMTC, Linux MPRIS), `SingleInstanceGuard`, `open_external_https_url`. | Zero shell command construction from track titles or URLs; strict `https://` scheme enforcement for external handoff. |
| `crates/providers` | `nmp-providers` | `MusicProvider` async trait, `PageRequest`/`Page<T>`, `SearchResult`, `ProviderError`, `ProviderRegistry`, 14 static modules (`local`, `radio`, `subsonic`, `jellyfin`, `plex`, `bandcamp`, `youtube`, `spotify`, `apple`, `tidal`, `soundcloud`, `deezer`, `qobuz`, `amazon`), compile-time feature policy enforcement. | No dynamic DLL plugins; no unverified/invented endpoints; no DRM, ad, region, or entitlement bypass; no cross-provider track merging by song title. |
| `crates/ui` | `nmp-ui` | Single unified `AppViewModel`, `UiAction`, `render_app(&egui::Context, &mut AppViewModel) -> Vec<UiAction>`, all 3 layouts (`Library`, `Discovery`, `Classic`), themes, virtualized 10,000-track list, honest provider badges, diagnostics panel. | Zero raw stream URLs or OAuth tokens in UI state or logs; zero direct network, audio, or SQLite access; zero business-logic duplication across layouts. |
| `crates/test-support` | `nmp-test-support` | Deterministic fake `MusicProvider` implementations, synthetic PCM fixtures, HTTP fault simulators (401/403/429/5xx, slow streams, corrupt payloads), 10,000-track benchmark fixtures. | Dev/test-only crate; never linked into production release behavior. |

---

## 3. Concurrency Model: `PlayerActor`, `PlaybackLease`, and `GenerationId`

All playback state transitions are serialized through a single deterministic state machine (`nmp_core::PlayerActor`). Neither UI widgets nor provider adapters mutate playback state directly.

```text
[nmp-ui] --(Vec<UiAction>)--> [apps/desktop dispatcher]
                                        |
                                        v
                              (PlayerCommand + PolicyGate)
                                        |
                                        v
                              [nmp_core::PlayerActor]
                                - state: PlayerState
                                - queue: Queue
                                - lease: Option<PlaybackLease>
                                - generation: GenerationId(u64)
                                        |
                                        v
                              (Vec<PlayerEvent>)
                                        |
               +------------------------+------------------------+
               v                        v                        v
     [nmp-audio / SDK /         [nmp-platform            [AppViewModel
      Remote Controller]      MediaSessionBridge]         projection]
```

### State Machine (`PlayerState`)

`PlayerActor` transitions strictly across seven explicit states:
`Idle` | `Loading` | `Playing` | `Paused` | `Buffering` | `Ended` | `Error(String)`.

### Exclusive `PlaybackLease`

```rust
pub struct PlaybackLease {
    pub provider: ProviderId,
    pub account: AccountId,
    pub generation: GenerationId,
    pub backend: PlaybackBackend,
}
```

- **Single Active Backend Invariant:** At most one `PlaybackLease` may exist at any moment. Switching providers (`PlayerCommand::SwitchProvider`) or starting a track from another provider revokes the active lease, issues cancellation to the previous backend controller, stops active audio output, and only then allocates a new lease. This guarantees zero audio overlap across provider switches (also required by Spotify Developer Policy III.7).
- **No Unexpected Autoplay:** `SwitchProvider` never starts playback automatically. Restoring `PlaybackSession` on startup populates queue and position with `autoplay_on_restart: false`.

### `GenerationId` Cancellation & Race Elimination

- `GenerationId(pub u64)` increments monotonically on every track load (`PlayTrack`, `Next`, `Previous`), explicit stop (`Stop`), or provider switch (`SwitchProvider`).
- Every asynchronous task spawned by the desktop coordinator (calling `MusicProvider::resolve_playback`, opening an `AuthorizedHttpAudioStream`, preloading a file, or polling a remote device) captures the `GenerationId` active at dispatch time.
- When an async operation completes or a `ReconcileRemoteState { generation, state, position_ms }` command arrives, `PlayerActor` compares `generation` against its current `GenerationId`. Stale completions from superseded rapid skips or aborted network calls are discarded without emitting events or touching the audio engine.
- This guarantees deterministic convergence under stress tests such as 100 consecutive provider switches with injected network timeouts.

### Remote-State Reconciliation vs. Optimistic Reporting

For `PlaybackBackend::RemoteControl` (e.g., Spotify Connect):
- Sending a remote play/pause/seek command transitions the actor into a pending/reconciling flow bounded by an explicit timeout.
- Playback state and timeline position are updated exclusively from confirmed device responses via `PlayerCommand::ReconcileRemoteState`.
- The player never reports optimistic playback success when no target device is active or when an upstream request returns `401`/`403`/`404`/`429`/`5xx`.

### Queue & Track Identity Isolation

- Every track is uniquely identified by `TrackRef { provider: ProviderId, account_scope: AccountId, opaque_id: String }`. Provider-specific identities are never merged heuristically by title, artist, or duration.
- `Queue` validates insertions against `MultiServicePolicy::can_combine_queue(a, b)`. If any involved provider's `PolicyGate` sets `allows_multi_service_queue == false`, cross-provider queue combinations are rejected deterministically.

---

## 4. Real-Time Audio Pipeline & Lock-Free SPSC Ringbuffer

Audio decoding, DSP, and hardware output live in `crates/audio` (`nmp-audio`) and execute entirely on CPU threads. GPU audio decoding is never used.

```text
NativeFile / AuthorizedHttpAudioStream (TLS via rustls, SSRF-validated)
    |
    v
[Decode Worker Thread]
  - Symphonia 0.5.4 AudioDecoder (FLAC, MP3, AAC/ISOMP4, Ogg/Vorbis, WAV/PCM)
  - Gapless next-track pre-open (same-format handoff or seamless reconfig)
  - Policy-gated DSP:
      if MultiServicePolicy::can_apply_dsp(gate, backend) {
          TenBandEq (10-band biquad) -> ReplayGainConfig (preamp + track gain)
      } else {
          BYPASS (bit-untouched / not routed into native DSP)
      }
    |
    v  (producer writes interleaved f32 frames)
+-------------------------------------------------------------------+
|  SpscRingBuffer (fixed-capacity lock-free atomic ringbuffer)      |
|  - head: AtomicUsize (Acquire/Release)                            |
|  - tail: AtomicUsize (Acquire/Release)                            |
|  - zero mutexes, zero heap allocations after construction         |
+-------------------------------------------------------------------+
    |
    v  (consumer reads interleaved f32 frames)
[Real-Time Audio Callback Thread]
  - CpalAudioOutput (Windows WASAPI / Linux PipeWire-PulseAudio-ALSA)
  - Scalar volume/mute attenuation (atomic f32 / AtomicBool)
  - Zero-fill on underrun; underrun counter exported to diagnostics
```

### Real-Time Audio Callback Invariants

Inside the OS audio output callback (`CpalAudioOutput`), the following operations are strictly forbidden:
- Acquiring any mutex, `RwLock`, or condition variable.
- Performing heap allocations or deallocations (`Vec::push` growth, `String`, `Box`).
- Performing file system I/O, network I/O, or blocking syscalls.
- Writing formatted logs (`tracing` macros or stderr writes).

### DSP Policy Enforcement

`MultiServicePolicy::can_apply_dsp(gate, backend)` returns `true` **only** when `backend == PlaybackBackend::NativeAuthorized` **and** `gate.allows_dsp_pipeline == true`.
- Allowed: `Local`, `Radio`, user-authorized self-hosted servers (`Subsonic`, `Jellyfin`, `Plex`).
- Bypassed / Disabled: `OfficialSdk`, `RemoteControl`, `Preview`, `ExternalLink`, and any commercial provider whose terms prohibit audio modification or mixing (e.g., Spotify).

### HTTP Stream Hardening (`AuthorizedHttpAudioStream`)

Remote audio streams (Internet Radio, OpenSubsonic/Navidrome, Jellyfin, Plex) use `reqwest` with `rustls-tls` (strict certificate verification; TLS validation is never disabled):
- Pre-flight URL validation via `nmp_core::playlist_io::validate_remote_audio_url` rejects non-`http(s)` schemes (including `file://`), embedded userinfo credentials (`user:pass@host`), and loopback/private/link-local IP literals for untrusted remote radio/metadata URLs (user-configured self-hosted LAN servers are explicitly scoped to their user-authorized server origin).
- Bounded read buffer, connect/read timeouts, redirect count caps, and retry backoff with jitter respecting `Retry-After` headers without infinite retry loops.

### Testability & Device Resilience

- `AudioOutputBackend` abstracts hardware output so unit and integration tests run deterministically with `NullAudioOutput` and `CaptureAudioOutput` (capturing exact rendered PCM frames for EQ, ReplayGain, seek, and gapless verification in headless CI).
- Sample-rate and channel-layout changes between consecutive tracks rebuild the output stream cleanly.
- OS device hotplug events (`PlatformEvent::AudioDeviceChanged`, e.g., Bluetooth or USB DAC connect/disconnect) trigger controlled stream re-initialization without panicking or leaking worker threads.

### Optional Video Extension Boundary (Future Phase)

Video playback is not part of the default audio-first v0.1 build. If authorized video playback is later enabled, `libmpv` is isolated behind a narrow, audited Rust FFI boundary with `unsafe` blocks documented and justified, using hardware decode (`D3D11VA` on Windows, `VA-API` on Linux) exclusively for authorized media. No `libVLC` dependency is required.

---

## 5. GPU Adapter Selection (`wgpu`) & Render-on-Demand Loop

Graphics rendering is managed by `crates/gpu` (`nmp-gpu`) on top of `egui-wgpu` 0.31.1 and `wgpu` 24.0.

### Deterministic iGPU-Preferred Adapter Selection

Relying solely on OS power-preference hints (`PowerPreference::LowPower`) or blindly picking adapter index `0` is insufficient on hybrid Windows laptops, where drivers may still expose or wake a discrete GPU. Instead, `nmp-gpu` enumerates all adapters via `enumerate_wgpu_adapters()` and ranks them deterministically in `select_best_adapter(adapters, preference)`:

| `GpuPreference` | Selection Priority Order |
|---|---|
| `Auto` (default) / `Integrated` | 1. `IntegratedGpu` (DX12 on Windows, Vulkan on Linux) -> 2. `IntegratedGpu` (other supported backend) -> 3. `DiscreteGpu` -> 4. `VirtualGpu` -> 5. `Cpu` (software fallback, e.g., WARP / llvmpipe). |
| `HighPerformance` | 1. `DiscreteGpu` (preferred OS backend) -> 2. `IntegratedGpu` -> 3. `VirtualGpu` -> 4. `Cpu`. |
| `SoftwareFallback` | 1. `Cpu` -> 2. `VirtualGpu` -> 3. any remaining adapter. |

- **Crash-Loop Prevention:** If surface/device creation fails on the top-ranked adapter (e.g., broken driver or GPU reset), the initialization path falls back sequentially down the ranked list to software rendering and records the fallback in `GpuDiagnostics`.
- **Diagnostics Visibility:** `GpuDiagnostics` exposes the active adapter name, vendor/device IDs, `DeviceKind`, `GraphicsBackend`, driver string, all enumerated adapters, active `GpuPreference`, texture cache occupancy, and render-on-demand status inside `Settings > Diagnostics`.
- **Resilience:** Window lifecycle handlers explicitly handle GPU surface loss (`wgpu::SurfaceError::Lost` / `Outdated`), OS sleep/resume (`SystemSuspend` / `SystemResume`), monitor switches, and DPI scaling changes (`100%`, `150%`, `200%`).

### Render-on-Demand (`RepaintPolicy`)

The UI never runs an unconditional 60 Hz or 144 Hz frame loop:

| Application State | Target Frame Rate | Behavior |
|---|---|---|
| Minimized or fully occluded | `0 FPS` | No frames submitted; audio continues uninterrupted on CPU threads. |
| Visible, idle (paused or stopped, no input) | `0 FPS` | Repaints only upon OS event (mouse, keyboard, focus, resize, theme change). |
| Visible, active playback, no user interaction | `1–4 Hz` sparse tick | Scheduled repaint (`request_repaint_after`) solely to advance the seek bar and `MM:SS` timestamp. |
| Active user interaction (scroll, drag, typing, hover transition) | Up to `60 FPS` | Immediate repaints while interacting; returns to idle/sparse cadence immediately upon settle. |

Optional GPU audio visualizers are **disabled by default** and never force continuous rendering when turned off.

### Bounded Artwork Texture Cache (`TextureCache`)

- Album cover decoding (`JPEG`/`PNG`/`WebP`) runs asynchronously on bounded worker tasks off the UI thread.
- Decoded RGBA textures are uploaded in batches and stored in `TextureCache` with a strict byte-capacity ceiling and LRU eviction policy.
- Image downloads and local embedded cover reads enforce maximum byte and pixel dimension limits to prevent decompression bombs.

---

## 6. Storage Architecture: Per-`(ProviderId, AccountId)` SQLite Partitioning

`crates/storage` (`nmp-storage`) wraps SQLite via `rusqlite` 0.32 (`bundled`) with WAL journal mode, foreign-key enforcement, and transactional migrations recorded in `schema_migrations`.

### Partitioned Schema Layout

Every provider-owned table includes `(provider_id TEXT NOT NULL, account_id TEXT NOT NULL)` as leading key columns so data from different providers or multiple accounts on the same provider never intersects:

| Table | Primary / Partition Key | Contents & Policy Rules |
|---|---|---|
| `schema_migrations` | `version INTEGER PRIMARY KEY` | Applied migration versions and timestamps (atomic transactions). |
| `accounts` | `(provider_id, account_id)` | Display name, `AccountStatus`, granted scope summary, last sync timestamp. **Zero OAuth tokens or secrets.** |
| `tracks` | `(provider_id, account_id, opaque_id)` | Normalized `Track` metadata, artwork ref, duration, technical audio metadata, attribution string, `cached_at_epoch_s`. |
| `playlists` | `(provider_id, account_id, opaque_id)` | Playlist metadata, owner, `editable` flag, track count, sync metadata. |
| `playlist_tracks` | `(provider_id, account_id, playlist_opaque_id, position)` | Ordered track references scoped strictly to the same `(provider_id, account_id)`. |
| `cover_cache` | `(provider_id, account_id, cache_key)` | Cached thumbnail path/bytes, `byte_size`, `last_accessed_epoch_s`, `expires_at_epoch_s` governed by `CoverCachePolicy`. |
| `playback_session` | `id INTEGER PRIMARY KEY CHECK (id = 1)` | Last active `(provider_id, account_id)`, serialized queue `TrackRef` list, `current_index`, `position_ms`, and `autoplay_on_restart` (always `false`). |
| `app_settings` | `id INTEGER PRIMARY KEY CHECK (id = 1)` | Global non-provider UI/hardware settings (`AppSettings`: `layout_mode`, `theme`, `density`, `font_scale`, `sidebar_width`, `show_queue`, `gpu_preference`, `volume`, `muted`, `eq_enabled`, `eq_gains_db`, `replay_gain_enabled`, `minimize_to_tray`). |

### Disconnect Purge & Cache Hygiene

- **Complete Account Purge (`purge_provider_account`):** Disconnecting an account executes a single SQLite transaction deleting all rows matching `(provider_id, account_id)` from `playlist_tracks`, `playlists`, `tracks`, `cover_cache`, and `accounts` (and clearing `playback_session` if active on that account), removes associated disk cover files, and invokes `TokenStore::clear_provider`.
- **Policy-Aware Cache TTL (`CoverCachePolicy`):** Enforces per-provider TTL limits and a global byte cap with LRU eviction. Audio bytes are never cached for providers where `PolicyGate::allows_audio_cache == false`.
- **OS File Permissions:** Application data and cache directories are created under user-private OS locations (`%LOCALAPPDATA%` on Windows, `$XDG_DATA_HOME` / `$XDG_CACHE_HOME` on Linux) with owner-restricted permissions.

---

## 7. Authentication & Security Architecture (`nmp-auth`, `nmp-platform`)

- **OAuth 2.0 + PKCE (`S256`):** Public desktop clients use the system browser with PKCE (`PkceChallenge`) and random CSRF `state`. Loopback callbacks are strictly validated to `http://127.0.0.1:<ephemeral_port>/...` via `validate_loopback_redirect` and verified via `verify_oauth_callback`.
- **OS Keyring Storage:** `OAuthTokenSet` (`access_token`, optional `refresh_token`, expiry, scopes) is persisted via `OsKeyringTokenStore` (Windows Credential Manager / Linux Secret Service). No tokens are written to SQLite, settings JSON, or log files.
- **No Embedded Developer Secrets:** OAuth client secrets and private signing keys (such as Apple Media Services ES256 private keys) are never compiled into desktop binaries. If a provider requires a confidential backend token-signer, that conflict with the no-cloud constraint is escalated in the provider's ADR rather than introducing an undisclosed cloud service.
- **Secret Redaction:** `SecretString` implements `Debug` and `Display` as `[REDACTED]`. Logging pipelines redact `Authorization` headers, cookies, signed stream URLs, and personal search history by default.
- **Safe External Handoff:** `nmp_platform::open_external_https_url` parses and validates the URL strictly as `https://` before handing it to the OS launcher API, with zero shell interpolation.
- **Playlist Input Validation:** `validate_local_playlist_path` canonicalizes and blocks directory traversal (`..`) when importing `.m3u`, `.m3u8`, or `.pls` files.

---

## 8. Compile-Time Cargo Feature Separation (`spotify-standalone` vs. `multi-service`)

Commercial provider policies impose legal boundaries that cannot be satisfied by UI toggles alone (see [ADR-001](docs/adr/ADR-001-architecture-and-policy-gate.md) and [ADR-003](docs/adr/ADR-003-spotify.md)). Specifically, Spotify Developer Policy III.5 prohibits combining Spotify content/streams with competing streaming services, and III.11 prohibits replicating or replacing core Spotify experiences without prior written approval.

To enforce separation at build and distribution time, `crates/providers/Cargo.toml` and `ProviderRegistry` define explicit Cargo feature profiles:

| Build Profile / Cargo Feature | Registration Behavior (`ProviderRegistry`) | Purpose |
|---|---|---|
| `multi-service` (default) | Registers all 14 static provider adapters with Spotify locked in its policy-gated non-mixing posture (`PolicyStatus::RequiresApproval`, multi-service search/queue/DSP disabled). | Standard MIT desktop distribution. Zero multi-service mixing or unauthorized Spotify playback. |
| `--no-default-features --features spotify-standalone` | Compiles and registers **only** `SpotifyProvider` (`ProviderRegistry::is_spotify_standalone_build() == true`); all competing commercial providers are omitted. | Separate standalone evaluation build profile to uphold Spotify Developer Policy III.5/III.11 isolation without multi-service aggregation. |
| `spotify-approved-combined` | Explicit opt-in gate (`ProviderRegistry::is_spotify_approved_combined_build()`), **disabled by default** and never enabled without documented written approval from Spotify. | Future release unlock gate only after written contractual clearance. |

### Defense-in-Depth Enforcement

1. **Compile-Time Profile Isolation:** Standalone Spotify builds omit competing providers via `cfg!(all(feature = "spotify-standalone", not(feature = "multi-service")))`, while default `multi-service` builds keep Spotify strictly gated and non-combinable.
2. **Runtime Policy Gate (`PolicyGate` & `MultiServicePolicy`):** Even within a permitted build, `ProviderRegistry`, `Queue`, `AudioEngine`, and `nmp-ui` enforce:
   - `MultiServicePolicy::can_combine_queue(a, b)`
   - `MultiServicePolicy::can_combine_search(gates)`
   - `MultiServicePolicy::can_apply_dsp(gate, backend)`
3. **CI Policy Regression Suite:** Automated tests verify that blocked or approval-gated providers cannot be combined into multi-service queues/searches, cannot bypass DSP restrictions, and never advertise `NativeAuthorized` playback.

---

## 9. Optional Isolated SDK-Host Boundary

Some commercial providers (e.g., Apple Music via MusicKit JS on Windows, TIDAL SDK Player, Spotify Web Playback SDK, or a visible YouTube official embedded player) provide no public native PCM audio API and mandate an official browser-hosted SDK or visible player.

```text
+---------------------------------------------------+
|  Primary Process: apps/desktop (Rust/egui/wgpu)   |
|  - Native UI shell (ALWAYS Rust/wgpu)             |
|  - PlayerActor + exclusive PlaybackLease          |
|  - Typed IPC bridge (allowlisted commands/events) |
+-------------------------+-------------------------+
                          |  Named Pipe / Typed JSON-RPC
                          |  (play, pause, seek, media_id, state)
                          v
+---------------------------------------------------+
|  Optional Child Process: Isolated SDK Host        |
|  (e.g., WebView2 on Windows — OFF by default)     |
|  - Spawned lazily ONLY after explicit approval    |
|  - Single provider origin per process             |
|  - Strict navigation allowlist                    |
|  - Zero token sharing across providers            |
|  - Zero audio capture into nmp-audio DSP          |
|  - Terminated immediately on provider switch      |
+---------------------------------------------------+
```

### Strict Activation & Isolation Rules

1. **Never Main GUI:** The primary desktop shell remains 100% native Rust (`egui`/`eframe`/`wgpu`). An SDK host is never used for library lists, settings, themes, or general browsing.
2. **Explicit Approval Gate:** An SDK host (such as WebView2 on Windows) is only built or activated after (a) explicit written decision by the project owner (`Auftraggeber`), (b) documented provider policy compliance, and (c) verified SDK compatibility in the provider's ADR.
3. **Process & Origin Isolation:** Spawned lazily only when the user selects an approved `PlaybackBackend::OfficialSdk` provider; terminated on provider switch, disconnect, or exit. No background idle SDK host processes.
4. **Navigation & IPC Allowlisting:** Navigation is restricted to documented official SDK/player origins. All external links are routed through `open_external_https_url`. IPC permits only structured playback control commands and confirmed state/position reports.
5. **Visible Player Reservation:** Where provider terms require a visible player surface (such as YouTube's official embedded player rules), `nmp-ui` reserves a visible region in the workspace; audio-only extraction or hidden-iframe tricks are strictly forbidden.
6. **Transparent Benchmarking:** SDK host RAM, startup time, and CPU/GPU usage are always measured both independently and as a combined total — never obscured inside native-core performance numbers.

---

## 10. Performance Budgets (Target Budgets)

The metrics below are **engineering target budgets** for the native Rust core (not measured guarantees). All measurements must be taken on a documented Windows 11 x64 reference machine (Intel or AMD iGPU + SSD), using `--release --locked` builds across 5 cold starts and 10 warm starts (reporting median and p95, including all child processes).

| Metric | Target Budget (Native Core) | Measurement Method |
|---|---|---|
| Warm start to interactive UI | `< 500 ms` median | Internal startup timestamps + WPR/ETW |
| Cold start to interactive UI | `< 1 s` median | 5 cold starts post-cache flush |
| Native UI + Audio working set RAM | `< 100 MB` steady state | Windows Task Manager / WPR working set |
| CPU usage (idle / active native audio) | `< 1%` idle / `< 3%` audio average | ETW / Process Explorer |
| GPU usage (idle) | Near `0%` (no continuous render loop) | GPU engine counters (`RepaintPolicy`) |
| Local search (10,000 tracks) | `< 100 ms` p95 | `nmp-test-support` 10k dataset benchmark |
| Local native playback start latency | `< 250 ms` to first audio frame | Timestamp command -> audio callback frame |
| Authorized network playback start | `< 2 s` on stable reference network | Measured separately from provider API latency |
| Stability soak test | `8 h` continuous playback | Zero crashes, bounded RSS, zero dropouts |

---

## 11. Licensing & Supply-Chain Integrity

- **Project License:** 100% **MIT License** (`LICENSE`) across all workspace crates, scripts, web showcase assets, and documentation.
- **Dependency License Policy (`deny.toml`):** Enforced in CI via `cargo deny check`. Permitted transitive licenses are strictly permissive (`MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `Unicode-DFS-2016`, `MPL-2.0`, `CC0-1.0`, `BSL-1.0`, `Unlicense`). Copyleft GPL/LGPL/AGPL dependencies are rejected in the default workspace.
- **Supply-Chain Controls:** Wildcard version dependencies are denied (`wildcards = "deny"`), only crates.io is allowed (`unknown-registry = "deny"`, `unknown-git = "deny"`), release builds require `--locked`, and releases ship with a generated SBOM (`sbom/`), `cargo audit` pass, and SHA-256 checksums.
