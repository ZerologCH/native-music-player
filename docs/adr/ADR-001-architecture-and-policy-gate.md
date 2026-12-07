# ADR-001: Native Architecture, Stack, GPU/Audio Design, and Multi-Service Policy Gate

## 1. Date, Scope & Decision Status

- **ADR ID:** `ADR-001`
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Primary Target Platform:** Windows 11 x64 first; Linux (X11/Wayland) second
- **Status:** `ACCEPTED` (Architectural Baseline — governs Provider Feasibility Gates `ADR-002` through `ADR-012`)
- **Specification Precedence:** V3 Multi-Provider Extension (`2026-12-07`) extends V2 and takes precedence on any conflict; all non-conflicting V2 requirements remain binding.

### Decision Summary

ZeroLog Native Music Player is engineered as a fast, standalone, native Rust desktop music player built with `egui`/`eframe` and `wgpu` (preferring the integrated GPU), CPU-based audio decoding (`Symphonia` + `CPAL`), and a strict **Policy Gate** that separates verified native playback from commercial streaming providers whose contractual, technical, or API limitations prevent legal native streaming or multi-service bundling.

No third-party music service is considered integrated until genuine, authorized playback is verified live in the target test region (`CH`) under documented contractual rights. Unapproved or technically blocked services remain explicitly marked `BLOCKED` in code, architecture records, UI, and release artifacts.

---

## 2. Mandatory Technology Stack and Non-Goals

| Layer | Mandatory Choice | Workspace Crate / Notes |
| --- | --- | --- |
| Language & Build | Rust stable (`rust-version = "1.81"`), Cargo Workspace, committed `Cargo.lock`, MIT license | Workspace root `Cargo.toml` |
| Desktop UI | `egui` + `eframe` + `egui-wgpu` + `winit` | `apps/desktop`, `crates/ui` |
| GPU & Rendering | `wgpu`, preferring `IntegratedGpu` (DX12 / Vulkan depending on OS and driver) | `crates/gpu` |
| Audio Core | `symphonia` (FLAC, MP3, AAC/MP4, Ogg/Vorbis, WAV/PCM; Opus when decoder available) + `cpal` (WASAPI on Windows) | `crates/audio` |
| Optional Authorized Video | Narrow `libmpv` Rust FFI boundary only if explicitly required for authorized media; hardware decode (D3D11VA / VA-API) only when configured | Deferred / strictly gated; never for main UI |
| Networking | `reqwest` (`rustls-tls`, strict TLS verification), `tokio`, `serde`, `serde_json`, `url` | `crates/providers`, `crates/audio`, `crates/auth` |
| Local Persistence | SQLite via `rusqlite` (bundled), transactional migrations, bounded cover-art cache | `crates/storage` |
| Secret Storage | OS credential store (`keyring`: Windows Credential Manager / Linux Secret Service) | `crates/auth` |
| OS Integration | Windows SMTC (`windows` crate), media keys, tray (opt-in), single-instance lock, sleep/resume; Linux MPRIS second | `crates/platform` |

### Explicit Non-Goals and Prohibitions

1. **No Electron, no Node runtime, no Python sidecar, no general WebView main GUI.** The main user interface remains 100% native Rust (`egui`/`eframe`/`wgpu`).
2. **No mandatory cloud backend and no telemetry.** Local playback, library indexing, playlists, and settings operate fully offline without external servers or analytics.
3. **No dynamic uncontrolled plugin DLL loading.** All provider adapters are statically registered workspace modules behind `ProviderRegistry`.
4. **No `libVLC` dependency requirement.** VLC serves strictly as a UX design reference for the `Classic` layout.
5. **No DRM, ad, token, age, region, or access-control bypasses.** Unofficial reverse-engineered clients, cookie scrapers, password harvesters, and stream rippers are prohibited.
6. **No third-party developer applications or accounts registered on behalf of the client** without explicit written authorization from the client.

---

## 3. Workspace and Crate Architecture

The Cargo workspace enforces strict separation of concerns as defined in `docs/INTERNAL_CONTRACT.md`:

```text
apps/desktop/           # Binary entry point, window lifecycle, dependency composition
crates/core/            # nmp-core: domain types, PolicyGate, MultiServicePolicy, Queue, PlayerActor, playlist I/O
crates/gpu/             # nmp-gpu: wgpu adapter enumeration/selection, TextureCache, RepaintPolicy, diagnostics
crates/audio/           # nmp-audio: Symphonia decode, lock-free SpscRingBuffer, CPAL output, TenBandEq, ReplayGain
crates/providers/       # nmp-providers: MusicProvider trait, ProviderRegistry, static modules for all 14 providers
crates/storage/         # nmp-storage: SQLite connection, transactional migrations, partitioned tables, CoverCachePolicy
crates/auth/            # nmp-auth: SecretString, PKCE S256, OAuthConfig, loopback validation, OsKeyringTokenStore
crates/platform/        # nmp-platform: MediaSessionBridge (SMTC/MPRIS), SingleInstanceGuard, safe external HTTPS open
crates/ui/              # nmp-ui: unified AppViewModel, UiAction, Library / Discovery / Classic layouts
crates/test-support/    # nmp-test-support: deterministic fixtures, fake providers, mock audio/HTTP harnesses
```

### Static Provider Modules (`crates/providers`)

All 14 providers have dedicated static modules registered via `ProviderRegistry`:

- `local`, `radio`
- `subsonic`, `jellyfin`, `plex`
- `bandcamp`
- `youtube`, `spotify`
- `apple`, `tidal`, `soundcloud`, `deezer`, `qobuz`, `amazon`

Optional provider runtime resources and any future approved SDK hosts are lazy-initialized strictly on user demand; blocked or disconnected providers run zero background tasks or network polls.

---

## 4. Domain Model, Playback Lease & Concurrency Invariants

### Core Typed Boundaries (`nmp-core`)

- **Identities:** `ProviderId` (14 static variants), `AccountId`, and `TrackRef { provider, account_scope, opaque_id }`. Cross-provider track identities MUST NEVER be merged by song title or artist name heuristics.
- **Capabilities & Policy:** Every provider exposes both a runtime `CapabilitySet` (`search`, `library`, `playlists`, `likes`, `playlist_mutations`, `seek`, `background_playback`, `quality_selection`, `offline_cache`, `dsp_allowed`, `playback_backend`) and a binding `PolicyGate` (`status`, `allows_multi_service_search`, `allows_multi_service_queue`, `allows_audio_cache`, `allows_dsp_pipeline`, `requires_attribution`, `requires_written_approval`, `adr_ref`, `notes`).
- **Playback Backend Discrimination:** `PlaybackBackend` strictly distinguishes:
  - `NativeAuthorized` (local files, authorized HTTP streams, user-authorized self-hosted streams decoded natively via Symphonia + CPAL)
  - `OfficialSdk` (official provider SDK playback host, only after explicit client sign-off and policy approval)
  - `RemoteControl` (external device control such as Spotify Connect; never represented as native audio)
  - `Preview` (time-bounded promotional clips; never represented as full-track playback)
  - `ExternalLink` (canonical `https://` handoff to the user's system browser)
  - `Unavailable` (blocked or unapproved provider)
- **Account Lifecycle:** `AccountStatus` distinguishes `Disconnected`, `Connected { display_name }`, `NeedsRefresh { reason }`, `Restricted { reason }`, and `Blocked { reason, adr_ref }`.

### Exclusive Playback Lease and Actor Model

- UI components emit typed `UiAction` / `PlayerCommand` values and never touch raw tokens, signed URLs, or audio handles directly.
- A single central `PlayerActor` owns `Queue`, `PlayerState` (`Idle`, `Loading`, `Playing`, `Paused`, `Buffering`, `Ended`, `Error`), a monotonic `GenerationId`, and an exclusive `Option<PlaybackLease> { provider, account, generation, backend }`.
- **Single Active Player:** Only one provider/backend may hold the active `PlaybackLease` at any time. Switching providers or rapid skipping increments `GenerationId`, cancels in-flight decode/fetch tasks for older generations, and guarantees zero audio overlap.
- **Remote State Reconciliation:** For `RemoteControl` backends, playback state and position are updated via confirmed device state (`ReconcileRemoteState { generation, state, position_ms }`) with explicit timeouts and reconciliation — optimistic playback is never reported as confirmed success.
- **Real-Time Audio Callback Invariants (`nmp-audio`):** The CPAL output callback reads from a lock-free, bounded atomic `SpscRingBuffer` of `f32` PCM samples. Zero mutex locks, zero heap allocations, zero network requests, and zero filesystem I/O are permitted inside the real-time audio callback.

---

## 5. UI Architecture and Three Switchable Layouts

- **Unified ViewModel (`AppViewModel`):** All three native layouts render the same `AppViewModel` contract and emit the same `UiAction` enum; business logic is never duplicated across layouts.
- **Three Native Layouts (`LayoutMode`):**
  1. `Library` (Spotify-inspired design reference: left sidebar with provider/library/playlists, central virtualized list or album cards, optional right queue, bottom fixed transport bar).
  2. `Discovery` (YouTube-Music-inspired design reference: Home, Explore, Library, Search, album/playlist grids, optional right queue, bottom transport bar).
  3. `Classic` (VLC-inspired reduced design reference: compact sortable table view, optional cover art, resizable sidebar, minimal chrome).
  - An optional future album-oriented layout may be added later, maintaining an independent visual identity.
- **No Pixel-Exact Brand Clones:** "Spotify Style" and "YouTube Style" are internal design references only. Public UI layout names (`Library`, `Discovery`, `Classic`) remain brand-neutral, and foreign service trademarks are never used as ZeroLog Native Music Player application branding.
- **Layout/Provider Independence:** `LayoutMode` and active `ProviderId` are independent persistent settings (subject to provider policy constraints). Switching layouts MUST preserve audio playback without interruption, playback position, queue, active search text, and session authentication.
- **Honest Capability Surfaces:** Native playback, SDK playback, remote control, preview, external link, and blocked states are visually distinct. Blocked services appear as Roadmap / Blocked entries referencing their ADR; no control may suggest available full playback where none is authorized. Provider selection never triggers unintended autoplay.
- **Ergonomics & Accessibility:** Dark/Light/System theme (`ThemePreference`), Comfortable/Compact density (`UiDensity`), scalable typography, keyboard navigation, visible focus indicators, DPI scaling (100%/150%/200%), and AccessKit screen-reader integration.

---

## 6. GPU Adapter Selection, Render-on-Demand, and Performance Budgets

### iGPU-First Strategy (`nmp-gpu`)

- Enumerate adapters explicitly using `wgpu::Instance::enumerate_adapters`; never rely blindly on adapter index `0` or `PowerPreference::LowPower` alone.
- `select_best_adapter` prefers `DeviceKind::IntegratedGpu` under `GpuPreference::Auto` and `GpuPreference::Integrated`.
- Expose explicit user overrides: `Auto`, `Integrated`, `HighPerformance`, and `SoftwareFallback`.
- Surface active adapter name, vendor/device ID, `DeviceKind`, `GraphicsBackend`, texture cache usage, and render-on-demand state in Diagnostics (`GpuDiagnostics`).
- Handle missing iGPU, driver errors, GPU loss, display/DPI changes, and sleep/resume via controlled fallback (including software adapter where available) without crash loops. Never wake a discrete GPU unnecessarily.

### Render-on-Demand and Audio/GPU Split

- `RepaintPolicy` drives render-on-demand: zero continuous 60/144 FPS redraw loop when the window is static or minimized; progress updates are throttled conservatively; up to 60 FPS only during active user interaction or minimal animations.
- Cover artwork is decoded off the UI thread, uploaded in bounded batches, and stored in a byte-capped LRU `TextureCache`. Track lists are virtualized to handle 10,000+ entries smoothly.
- **Audio runs on CPU; iGPU renders UI** (and optional authorized hardware video decode only if ever enabled). GPU visualizations are optional and disabled by default.

### Performance Budgets (Target Goals — Not Measured Guarantees)

Measurements must be recorded on a documented Windows 11 x64 reference machine (Intel or AMD iGPU + SSD), Release build, 5 cold starts / 10 warm starts, reporting median and p95 including all child processes. Any optional SDK/WebView host process must be measured separately and in aggregate; network/provider latency must be reported separately from local core latency.

| Metric | Target Budget (Native Core) |
| --- | --- |
| Warm start to interactive UI | `< 500 ms` median |
| Cold start to interactive UI | `< 1 s` median |
| Native UI + Audio working set RAM | `< 100 MB` steady state |
| Idle CPU / Audio playback CPU | `< 1%` / `< 3%` total CPU average |
| Idle GPU utilization | Near `0%` (no continuous render loop) |
| Local search across 10,000 tracks | `< 100 ms` p95 |
| Native local playback start | `< 250 ms` to audio |
| Authorized network source start | `< 2 s` to audio on stable reference network |
| Soak stability | `8 h` continuous playback without crash, unbounded memory growth, or audio dropouts |

---

## 7. Policy Gate Framework and Multi-Service Admissibility

### Mandatory Gate Process

1. Every provider requires a dedicated ADR dated `2026-12-07` with Switzerland (`CH`) as the test region, covering: Date & Gate Status, Official Sources, Authentication, Metadata & Library, Playback Backend, Background Mode & Media Keys, Region (`CH`), Subscription, Quotas/Rate Limits, Cache/DSP/Branding rules, Multi-Service Product Admissibility, and Implementation Boundary & Release Gate.
2. `PolicyStatus` governs what code and UI may expose:
   - `ApprovedNative`: Full native implementation permitted (`Local`, `Internet Radio`).
   - `UserAuthorizedServer`: Native playback permitted against user-owned/authorized servers (`OpenSubsonic/Navidrome`, `Jellyfin`, `Plex`).
   - `ExternalOnly`: Local owned files and/or explicit external browser links only (`Bandcamp`).
   - `RequiresApproval`: Commercial API exists in documented form, but developer registration, SDK host sign-off, or partner review is required before live activation (`Apple Music`, `TIDAL`, `SoundCloud`).
   - `Blocked`: Prohibited by policy, lacking public streaming API, closed registration, or missing mandatory written partner approval (`YouTube Music`, `Spotify` multi-service, `Deezer`, `Qobuz`, `Amazon Music`).

### Multi-Service Isolation Rules (`MultiServicePolicy`)

- **Cross-Provider Search, Queue, Favorites, and Transfer:** Allowed ONLY where **every** participating provider's `PolicyGate` explicitly grants permission (`allows_multi_service_search == true` / `allows_multi_service_queue == true`). By default, commercial streaming providers have both set to `false` and remain strictly segregated in views, storage, and queues.
- **No Silent Provider Switching:** Never silently fall back from one provider to another (e.g., substituting a YouTube or local track when a streaming track is unavailable).
- **DSP & Audio Pipeline Gate (`can_apply_dsp`):** Local 10-band EQ, ReplayGain, gapless, and future crossfade are enabled ONLY when `gate.allows_dsp_pipeline == true` AND `backend == PlaybackBackend::NativeAuthorized`. Official SDK and remote playback audio MUST NEVER be routed through custom DSP unless explicitly permitted in writing.
- **Build-Time Enforcement Over Feature Flags:** Runtime feature flags are NOT a substitute for legal approval. Disallowed multi-service combinations (specifically Spotify under Policy III.5/III.11) MUST be prevented at compile/distribution time via distinct Cargo feature profiles (`multi-service` default with Spotify strictly `Blocked`, vs. isolated `spotify-standalone` profile evaluated separately).
- **Optional Official SDK Host Gate:** An isolated SDK host process (e.g., WebView2 for Apple MusicKit JS, TIDAL Web SDK, or approved official embed) may be introduced ONLY after explicit client decision and verified SDK compatibility. Requirements: isolated origin/process where feasible, strict navigation and IPC allowlists, zero arbitrary web browsing, zero token exfiltration, and separate resource accounting.
- **No-Cloud vs. Confidential Developer Secret Escalation:** Confidential developer signing keys or client secrets (e.g., Apple Media Services Private Key, OAuth confidential `client_secret`) MUST NEVER be embedded in distributed MIT binaries. Where a provider mandates a confidential server-side token signer, that conflicts with the project's no-cloud requirement and MUST be escalated to the client rather than introducing a silent backend dependency.

---

## 8. Security, Privacy, and Data Partitioning

- **Transport & URL Hardening:** Never disable TLS certificate validation (`rustls-tls`). Enforce connect/read timeouts, HTTP response size caps, image size caps, and redirect limits. `validate_remote_audio_url` permits only `http://` and `https://`, rejects `file://`, embedded credentials, and disallowed loopback/private/link-local addresses for remote metadata/streams. `validate_local_playlist_path` blocks path traversal. `open_external_https_url` strictly validates `https://` and never invokes a shell with interpolated strings.
- **Authentication Hardening (`nmp-auth`):** Use OAuth 2.0 Authorization Code with PKCE (`S256`), system browser, verified loopback redirects (`127.0.0.1` / `[::1]` — not `localhost`), CSRF `state` verification, and minimal scopes. Never ask for third-party passwords or scrape browser cookies.
- **Redaction & Storage Isolation:** Wrap all tokens and secrets in `SecretString` (prints `[REDACTED]` in `Debug`/`Display`). Never log cookies, `Authorization` headers, signed stream URLs, or personal search histories by default. Partition all SQLite tables (`tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, `playback_session`) strictly by `(provider_id, account_id)`.
- **Disconnect Purge:** Disconnecting an account MUST delete all stored credentials (`TokenStore::clear_provider`) and all provider/account-scoped cached metadata, artwork, and session data (`Storage::purge_provider_account`).
- **Session Restart Hygiene:** `PlaybackSession.autoplay_on_restart` is strictly `false`; restoring queue and position on startup never triggers unexpected playback.
- **Supply Chain & Packaging:** Enforce `cargo deny` (MIT-compatible dependency licenses, advisory checks), `cargo audit`, SBOM generation, SHA-256 release artifact checksums, code signing where available, no admin privileges required for standard installation/use, clean uninstaller with optional user-data wipe dialog, and no automatic execution of unverified updates.

---

## 9. Verification, CI, and Release Gate

- **Automated CI Gates:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace` (unit, integration, mock HTTP `401`/`403`/`429`/`5xx`/timeouts, `PolicyGate` and `MultiServicePolicy` regression tests)
  - `cargo build --release --locked`
  - Security and license audits (`cargo deny`, `cargo audit`)
  - Never commit or inject production/live user credentials into CI.
- **Live Provider Verification Matrix (Required Before Unblocking Any Provider):**
  - Matrix: all 3 layouts (`Library`, `Discovery`, `Classic`) x every permitted provider configuration x Online / Offline / Auth states.
  - Real test suite per unblocked provider in `CH`: login, token refresh, logout/disconnect purge, search, pagination, library, permitted mutations, permitted playback controls, expired token/subscription, regional check, `401`/`403`/`429`/`5xx`, network loss/recovery, SDK crash recovery (if applicable), and 100 rapid provider switches with simulated network errors verifying zero audio overlap, zero token leaks, and zero orphaned child processes.
  - Minimum 30 minutes verified continuous live playback for every provider marked playable; minimum 8-hour soak test for the approved primary provider.
- **Honest Release Gate:** Release requires zero open critical defects, complete local core functionality, documented benchmarks, SBOM, and an accurate capability table. Primary goals (`YouTube Music` native streaming and `Spotify` multi-service integration) MUST NOT be declared complete while their respective playback rights or written approvals remain `BLOCKED`.
