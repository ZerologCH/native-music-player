# ZeroLog Music — System Architecture (`docs/ARCHITECTURE.md`)

**License:** 100% MIT (`LICENSE`) for ZeroLog-authored code  
**Platforms:** Windows 10/11 `x86_64` (Primary Desktop), Linux `x86_64` Wayland/X11 (Secondary Desktop), Android 16 / API 36 `arm64-v8a` (16 KB page-size aligned Mobile)  
**Rust Toolchain:** Stable `2021` edition, `rust-version = "1.81"`, deterministic `Cargo.lock` (`--locked`)  
**Visual Design System:** Concept A — "ZeroLog Swiss Console" + Collapsible Queue Drawer + Opt-In OKLCH-Clamped Tint (`docs/design/COUNCIL.md`)

---

## 1. Architectural Thesis: One Shared Native Rust Engine, Four Auditable Editions

ZeroLog Music rejects browser-shell desktop bloat (Electron / CEF / Chromium renderers) in favor of a single, deterministic, memory-safe Rust engine compiled natively for Desktop and Android 16.

```text
+======================================================================================+
|                           SHARED NATIVE RUST ENGINE (MIT)                            |
|                                                                                      |
|  +--------------+  +--------------+  +--------------+  +--------------+  +--------+  |
|  |   nmp-core   |  |  nmp-audio   |  |   nmp-gpu    |  | nmp-storage  |  |nmp-auth|  |
|  | Domain Types |  | Symphonia    |  | wgpu 24 iGPU |  | Bundled      |  | PKCE   |  |
|  | PlayerActor  |  | SPSC RingBuf |  | RepaintPolicy|  | SQLite FTS5  |  | S256   |  |
|  | PolicyGate   |  | 10-Band EQ   |  | TextureCache |  | Partitioned  |  | Keyring|  |
|  | PlaybackLease|  | CPAL / Oboe  |  | Diagnostics  |  | CoverCache   |  | Zeroize|  |
|  +------+-------+  +------+-------+  +------+-------+  +------+-------+  +---+----+  |
|         |                 |                 |                 |              |       |
|         +-----------------+--------+--------+-----------------+--------------+       |
|                                    |                                                 |
|            +-----------------------+-----------------------+                         |
|            v                       v                       v                         |
|   +------------------+    +------------------+    +------------------+               |
|   |  nmp-providers   |    |   nmp-platform   |    |      nmp-ui      |               |
|   | Static Registry  |    | SMTC / MPRIS     |    | Unified ViewModel|               |
|   | Compile Profiles |    | SingleInstance   |    | Swiss Console UI |               |
|   | Policy Enforced  |    | Safe HTTPS Open  |    | Virtualized 100k |               |
|   +--------+---------+    +--------+---------+    +--------+---------+               |
+============|=======================|=======================|=========================+
             |                       |                       |
    +--------+-----------------------+-----------------------+--------+
    |                                                                 |
    v                                                                 v
+----------------------------------------+   +----------------------------------------+
|       apps/desktop (Win / Linux)       |   |      apps/mobile (Android 16 API 36)   |
| - eframe + wgpu (DX12 / Vulkan / GL)   |   | - NativeActivity + Vulkan + Oboe/AAudio|
| - CPAL (WASAPI / PipeWire / ALSA)      |   | - 16 KB ELF alignment (-z max-page)    |
| - OsKeyringTokenStore (CredMan/Secret) |   | - Android Keystore AES-256-GCM         |
| - Loopback 127.0.0.1 OAuth + Bench CLI |   | - Chrome Custom Tabs + Visible YT Host |
+----------------------------------------+   +----------------------------------------+
```

### Non-Negotiable Architectural Invariants
1. **Zero Embedded Browser Runtime for Core UI:** Main UI is 100% native Rust (`egui` 0.31 / `eframe` / `wgpu` 24). Zero Electron, zero Node.js, zero Python sidecars, zero hidden WebViews.
2. **Zero Telemetry & Offline-First Core:** `startup_network_calls == 0`, `telemetry_enabled == false`. Local files, SQLite FTS5 indexing, playlists, and 10-band EQ work completely offline.
3. **Static Provider Compilation (No Dynamic Plugins):** All provider adapters are statically compiled via `nmp-providers::ProviderRegistry` and governed by explicit Cargo feature profiles and runtime `PolicyGate` / `PlaybackDomain` checks.
4. **Hardware & Power Discipline:** Integrated GPU (`IntegratedGpu`) preferred over discrete GPUs; true `0 Hz` render-on-demand when idle/minimized; CPU-only real-time audio pipeline with lock-free SPSC buffering.

---

## 2. Four Cleanly Auditable Product Editions

Commercial streaming terms (notably Spotify Developer Policy **III.5** and **III.11** and YouTube API Services Developer Policies) cannot be satisfied by UI cosmetics alone. ZeroLog Music therefore structures its build and governance boundary into **four auditable editions** sharing the same core crates:

| Edition | Build / Distribution Profile | Compiled Providers | Policy & Audit Posture |
| --- | --- | --- | --- |
| **1. ZeroLog Music Core** | Standalone local-first distribution (`core` profile / no commercial client IDs) | `Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp` (`ExternalLink`) | **Unrestricted MIT Release.** Zero third-party commercial streaming API dependencies, zero OAuth consent gates, full native 10-band EQ & offline playback. |
| **2. ZeroLog Music Multi-Provider `[Gated]`** | Default Cargo workspace (`multi-service`, `os-keyring`) | Core providers + policy-gated/blocked commercial adapters (`ActiveWorkspace` strictly isolated) | **Fail-Closed by Default.** Cross-provider search, queue, and DSP mixing are blocked in code. Commercial providers surface honest status and official browser handoff unless verified/approved credentials and written partner permissions exist. |
| **3. YouTube Music Integration Proposal** | Dedicated single-provider partner evaluation profile (YouTube Music only) | Official Google OAuth 2.0 PKCE (`youtube.readonly`), YouTube Data API v3, visible official YouTube IFrame Player (`controls=1`) or future partner-approved playback | **Partner Review / Proposal Edition.** Designed to demonstrate to Google/YouTube Music how a lightweight native Rust shell preserves authentication, ads, subscriptions, RMF visibility, and telemetry boundaries while cutting idle RAM/CPU dramatically. |
| **4. Spotify Integration Proposal** | `--no-default-features --features spotify-standalone` | `SpotifyProvider` exclusively (`ProviderRegistry::is_spotify_standalone_build() == true`) | **Partner Review / Proposal Edition.** Competing streaming providers are excluded at compile time to satisfy Policy III.5; `multi-service` + `spotify-standalone` triggers a `compile_error!` unless an explicitly documented written approval unlocks `spotify-approved-combined`. |

---

## 3. Real-Time Audio Pipeline (`crates/audio`)

Audio decoding, DSP, and hardware output execute strictly on dedicated CPU threads — never on the UI thread and never on the GPU.

```text
Local File (FLAC/MP3/AAC/OGG/WAV)  OR  Authorized HTTPS Stream (rustls-tls + SSRF guard)
               |
               v
    [Decode Worker Thread]
      - Symphonia 0.5.4 (opt-simd, pure Rust, memory-safe)
      - Gapless next-track pre-open & seamless format reconfiguration
      - Policy-Gated DSP Stage:
          if PlaybackDomain::allows_local_dsp() && MultiServicePolicy::can_apply_dsp(gate, backend) {
              TenBandEq (10 biquad filters: 31 Hz .. 16 kHz)
              -> ReplayGainConfig (preamp + track gain)
          } else {
              HARD BYPASS (commercial streaming audio never enters native DSP)
          }
               |  producer push (interleaved f32 frames)
               v
    +------------------------------------------------------------------+
    |  SpscRingBuffer (bounded lock-free atomic ring buffer)           |
    |  - Acquire/Release atomic head/tail indices                      |
    |  - Zero Mutex / RwLock / heap allocations after creation         |
    +------------------------------------------------------------------+
               |  consumer pop (interleaved f32 frames)
               v
    [OS Real-Time Audio Callback Thread]
      - Windows: CPAL / WASAPI (shared mode, USB/BT hotplug)
      - Linux:   CPAL / PipeWire / PulseAudio / ALSA
      - Android: Oboe / AAudio 48 kHz Stereo (16 KB aligned native lib)
      - Atomic volume/mute scalar; zero-fill on underrun (no panic/log)
```

### Real-Time Audio Callback Invariants
Inside the audio callback thread, the following are **strictly forbidden**:
- Mutex, `RwLock`, or condvar acquisition.
- Heap allocation or reallocation (`Vec`, `String`, `Box`).
- Filesystem I/O, network I/O, or blocking syscalls.
- Formatted logging (`tracing`, `println!`, `eprintln!`).

### Playback Domain Isolation (`PlaybackDomain`)
- `PlaybackDomain::Local`: User-owned files, public HTTPS radio, and user-operated self-hosted servers -> native Symphonia decode, 10-band EQ, ReplayGain, and background playback allowed.
- `PlaybackDomain::Spotify`: Official Spotify Connect remote control or official app handoff -> zero raw audio bytes enter Rust; local EQ/DSP and audio caching hard-blocked.
- `PlaybackDomain::YouTube`: Visible official YouTube IFrame Player (`controls=1`, `>= 220x220 dp` mobile / `>= 480x320` desktop, pauses immediately on hide/background) or official YouTube Music handoff -> zero audio extraction, zero local EQ/DSP, zero background audio playback.

---

## 4. GPU Render-on-Demand Pipeline (`crates/gpu` + `apps/desktop` + `apps/mobile`)

ZeroLog Music pairs `egui`/`eframe` 0.31 with `wgpu` 24 to eliminate idle battery and GPU waste:

1. **Deterministic iGPU-First Selection (`nmp-gpu::select_best_adapter`):** Explicitly enumerates all `wgpu` adapters and ranks `IntegratedGpu` (DX12 on Windows, Vulkan on Linux/Android) ahead of `DiscreteGpu`, with automatic crash-free fallback to `VirtualGpu` or `Cpu` (`WARP` / `llvmpipe`). Users can inspect active adapter diagnostics and override preference (`Auto`, `Integrated`, `HighPerformance`, `SoftwareFallback`).
2. **True Render-on-Demand (`RepaintPolicy`):**
   - **Minimized / Occluded:** `0 FPS` (zero frames submitted; CPU audio continues uninterrupted).
   - **Visible & Idle (Paused/Stopped, no input, no active fade-in):** `0 FPS` — wakes exclusively on OS input, async event arrival, or resize/theme change. *(Round 2 finding `R2-PERF-01` removes the legacy 500 ms idle repaint timer.)*
   - **Active Playback (No Interaction):** Sparse `1–4 Hz` repaint cadence strictly to update the seek bar and tabular `MM:SS` readout.
   - **Active Interaction (Scroll, Typing, Drag, Artwork Fade-In):** Full display refresh rate (`60–144 Hz`) returning immediately to idle/sparse cadence on settle.
3. **Bounded Artwork Pipeline (`artwork.rs` & `nmp-gpu::TextureCache`):**
   - Async off-thread HTTPS fetch (`<= 4 MiB` download cap) and pure-Rust `image` decode downscaled to `<= 320 px`.
   - At most `2` GPU texture uploads per frame (`MAX_UPLOADS_PER_FRAME = 2`) to protect the `6.94 ms` 144 Hz frame budget.
   - Strict LRU eviction (`MAX_GPU_TEXTURES = 96` in app shell; byte-capped LRU in `nmp-gpu::TextureCache`).
   - Optional OKLCH-clamped artwork tint computed once per loaded cover (`< 0.2 ms` downsampled grid) with contrast-safe lightness/chroma clamping.

---

## 5. 100,000-Track SQLite FTS5 & Virtualized UI Architecture (`crates/storage` + `crates/ui`)

Scaling from 10,000 to **100,000+ tracks** without stutter or high memory consumption relies on four coordinated mechanisms:

1. **Partitioned SQLite Schema (`nmp-storage`):**
   - Embedded SQLite (`rusqlite` `0.32` `bundled`) configured with `PRAGMA journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout = 5000`, and `0o600` Unix permissions on newly created database files.
   - Every provider-owned table (`accounts`, `tracks`, `playlists`, `playlist_tracks`, `cover_cache`) is partitioned by `(provider_id, account_id)`.
   - Zero OAuth tokens or secrets are stored in SQLite; `playback_session.autoplay_on_restart` is permanently `false`.
2. **FTS5 Full-Text Index (100k Scale Target):**
   - External-content SQLite FTS5 virtual table indexing `title`, `artist`, and `album` scoped by `(provider_id, account_id)` replaces `LIKE '%q%'` full-index scans, keeping 100k-track query latency in the low-millisecond range.
3. **O(visible_rows) Virtualized UI Rendering:**
   - Track lists render through `egui::ScrollArea::vertical().show_rows(ui, row_height, total_rows, |ui, range| ...)` so only the `~20–45` rows visible in the viewport are laid out and tessellated per frame — constant CPU/GPU mesh work whether the library holds 1,000 or 100,000 tracks.
   - Filtered/sorted result indices are cached and recomputed only when the query, sort key, or library generation changes — never per frame.
4. **Policy-Aware Cover Cache (`CoverCachePolicy`):**
   - SQLite `cover_cache` enforces `max_total_bytes = 64 MiB`, `max_item_bytes = 2 MiB`, `default_ttl_secs = 7 days` (local/self-hosted), and a hard **24-hour TTL cap** (`STREAMING_PROVIDER_MAX_TTL_SECS = 86400`) for commercial streaming providers, with atomic LRU eviction and complete `purge_provider_account()` deletion on Disconnect.

---

## 6. Provider Contract, State Machine & Concurrency Isolation (`crates/core` + `crates/providers`)

### 6.1 `PlayerActor`, Exclusive `PlaybackLease` & `GenerationId`
- All playback mutations flow through a single deterministic state machine (`nmp-core::PlayerActor`): `Idle | Loading | Playing | Paused | Buffering | Ended | Error(String)`.
- At most one `PlaybackLease { provider, account, generation, backend }` exists globally. Switching providers or starting a track from another domain revokes the previous lease, stops active audio/IFrame playback, increments the monotonic `GenerationId(u64)`, and discards any stale async completion from superseded requests.
- `RemoteControl` backends (Spotify Connect) reconcile state from confirmed upstream responses (`ReconcileRemoteState`) rather than reporting optimistic playback success.

### 6.2 `MusicProvider` Contract & `PolicyGate`
Every provider registered in `ProviderRegistry` exposes:
- `capabilities() -> CapabilitySet` (search, library, playlists, likes, seek, background playback, DSP allowed, `PlaybackBackend`).
- `policy_gate() -> PolicyGate` (`PolicyStatus`, `allows_multi_service_search`, `allows_multi_service_queue`, `allows_audio_cache`, `allows_dsp_pipeline`, `requires_attribution`, `requires_written_approval`, `adr_ref`).
- `account_status() -> AccountStatus` (`Disconnected`, `Connected`, `NeedsRefresh`, `Restricted`, `Blocked`).
- `disconnect()` — atomically revokes active playback lease, deletes OS-keyring / Android Keystore credentials, purges `(provider_id, account_id)` SQLite rows and in-memory state, and clears provider-scoped artwork/WebView cookies.

### 6.3 Strict Workspace Separation (`ActiveWorkspace`)
Desktop and Android shells isolate `ActiveWorkspace::LocalAndRadio`, `ActiveWorkspace::Spotify`, and `ActiveWorkspace::YouTube` into distinct playlists, tracks, search buffers, and queues. Track identities (`TrackRef { provider, account_scope, opaque_id }`) are never merged heuristically across providers.

---

## 7. Android 16 (API 36) Native Host Architecture (`apps/mobile`)

- **Native Core:** Rust `cdylib` (`native_music_player_android`) hosted by `ch.zerolog.musicplayer.MainActivity` (`NativeActivity`), built for `arm64-v8a` with 16 KB ELF page alignment (`-Wl,-z,max-page-size=16384`, `extractNativeLibs="false"`).
- **Audio:** Symphonia + 10-band EQ -> Oboe / AAudio 48 kHz stereo with `AudioFocusRequest` (`USAGE_MEDIA`, `CONTENT_TYPE_MUSIC`).
- **Auth & Secrets:** Chrome Custom Tabs / system browser OAuth 2.0 PKCE (`zerologmusic://callback`); tokens encrypted via Android Keystore (`AES-256-GCM`, alias `zerolog_music_token_aes256`) stored in app-private `sec_<key>.enc` files (`android:allowBackup="false"`).
- **Visible YouTube IFrame Host:** Lazily allocated only upon explicit YouTube playback; enforces `>= 220x220 dp` visible viewport with `controls=1` and pauses immediately in `onPause()`, `onStop()`, or when the viewport is hidden or shrunk below minimum size.
