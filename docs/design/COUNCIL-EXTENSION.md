# ZeroLog Music — Extreme Performance (1 GB RAM & 1,000 FPS), Accessibility & Native Desktop SDK Council Addendum

**Document Status:** Active Multi-Perspective Council Governance Record (Owner Directive Addendum)  
**Initiative:** ZeroLog Music — Extreme Performance (`1 GB RAM` & `>= 1,000 FPS` Renderer Throughput), WCAG 2.2 AA / WCAG2ICT Native Accessibility, Library Management Suite & Provider-Neutral MIT `music-sdk`  
**Repository:** `native-music-player` · **Branch:** `feat/compliance-security-v021`  
**Date:** 2026-12-08  
**Upstream Council Baselines:**
- [`docs/design/COUNCIL.md`](COUNCIL.md) — Concept A *"ZeroLog Swiss Console"*, WCAG AA/AAA Dark/Light/High-Contrast, Collapsible Queue Drawer, Opt-In OKLCH-Clamped Artwork Tint
- [`docs/transfer/COUNCIL.md`](../transfer/COUNCIL.md) — Native Import & Export Workbench (`UX-01`..`PERF-04` mandatory invariants) & dual single-provider app separation (`ZeroLog Music S` / `ZeroLog Music Y`)
- [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md) (`G0`–`G8`) & [`docs/transfer/RELEASE_GATES.md`](../transfer/RELEASE_GATES.md) (`T0`–`T7`)

> ### Non-Negotiable Owner Directive Targets (Must Not Be Lowered, Blurred, or Fabricated)
> 1. **1 GB Total System RAM Survival (Supported Lightweight Linux OS):** Native desktop budgets: **`<= 30 MiB` idle**, **`<= 60 MiB` loaded/interactive**, **`<= 100 MiB` active playback**, **`<= 0.1%` idle CPU**, and **`0 Hz` idle repaints**.
> 2. **`>= 1,000 FPS` Sustained Native Renderer Throughput (Declared Suitable iGPU):** **`<= 1.0 ms` mean completed frame interval** and **`<= 1.5 ms` p95** at **`1920x1080`** in a representative **100,000-track scene** sustained for **`>= 60 s`** across **`>= 5` independent runs** — explicitly distinguished in UI, benchmarks, and docs from physical display refresh cadence (`60–240 Hz` VSync) and from `1 GB` low-spec hardware.
> 3. **Comparative Performance & Power Mission:** **`>= 20x` minimum / `50x` target** comparative speedup on defined, equivalent, permitted primary workloads (strictly gated by **Gate G5** written permissions) + **`50%` minimum / `80%` stretch** power reduction on equivalent workloads.
> 4. **WCAG 2.2 AA / WCAG2ICT Native Accessibility:** Full usability at **`1024x600`** and **`200%` scaling**, native OS assistive technology (**Windows UIA**, **macOS VoiceOver**, **Linux AT-SPI**), Dark/Light/High-Contrast modes, visible focus indicators, and **configurable keyboard shortcuts** (including WCAG 2.2 SC 2.1.4 compliance).
> 5. **Provider-Neutral MIT `music-sdk`, Dual Strictly Separate Playback Apps & Pro Tooling:** Open MIT **`music-sdk`**, two strictly separate playback applications (**`ZeroLog Music S`** and **`ZeroLog Music Y`**, alongside local **`ZeroLog Music Core`**), **`Settings > Performance`** (`Automatic` default, `Balanced`, `Eco`, `Extreme Performance`), optional **local diagnostic HUD** (disabled by default, zero telemetry), and **Library Management Suite** (duplicate detection, playlist diff, bulk ops, local undo/restore, playlist health checks).

---

## 1. Council Governance, Perspectives & Codebase Baseline Audit

### 1.1 Governance Rules (Inherited & Extended)
1. **No Self-Approval & Read-Only Review Discipline:** Every Council review inspects actual repository files, line numbers, Cargo manifests, schemas, and hardware capabilities directly without modifying code during review.
2. **Anti-Contradiction Continuity:** This addendum extends — and never weakens or overrides — Master Release Gates **`G0`–`G8`**, Transfer Gates **`T0`–`T7`**, Concept A Swiss Console neutrality, or the `UX-01`..`PERF-04` Transfer Workbench invariants.
3. **Strict Honesty & Anti-Conflation Rule:**
   - **Renderer Throughput (`>= 1,000 FPS` on a declared suitable iGPU)** is **never** conflated with **Physical Display Refresh Cadence (`60–240 Hz`)** or promised simultaneously on a **`1 GB RAM` legacy netbook/SBC**.
   - **Headless CI Verification** is **never** presented as physical iGPU rasterization proof, true `1 GiB` whole-OS survival proof, physical wattmeter proof, or real Narrator/VoiceOver/Orca verification.
   - **External Provider Gates (`G4` / `G5` / `T5`)** remain **`BLOCKED`** until written permissions are logged in [`policy/approval-registry.json`](../../policy/approval-registry.json).

### 1.2 Six Orthogonal Council Review Perspectives

| # | Council Perspective | Mandate & Non-Negotiable Audit Lens |
| :---: | --- | --- |
| **1** | **UX & Information Architecture** | Concept A *"ZeroLog Swiss Console"* calm & legibility; `Settings > Performance` (`Automatic` default); non-intrusive opt-in diagnostic HUD; integrated Library Management Suite discoverability; seamless `1024x600` to 4K ergonomics. |
| **2** | **Accessibility / WCAG 2.2 AA & WCAG2ICT** | Strict `1024x600` @ `200%` DPI/text scaling (`512x300 dp` effective viewport) without overlap or horizontal scroll traps (WCAG 1.4.4 / 1.4.10); Windows UIA, macOS VoiceOver, Linux AT-SPI semantics; `2 dp` focus visibility (2.4.7 / 2.4.11); configurable shortcuts neutralizing WCAG 2.1.4 single-key conflicts; reduced motion. |
| **3** | **Native Graphics & `1,000 FPS` Renderer Throughput** | Real GPU-completed frame intervals (`<= 1.0 ms` mean, `<= 1.5 ms` p95) at `1920x1080` over a 100k-track scene (`>= 60 s`, `>= 5` runs) on a declared suitable iGPU; eliminating per-frame CPU glyph shaping, heap allocations, and staging stalls; strict separation from VSync display pacing and `0 Hz` idle. |
| **4** | **Low-Memory / `1 GB` Systems & Power Engineering** | Whole-OS survival on a `1 GiB` RAM lightweight Linux system; native RSS caps (`<= 30 MiB` idle, `<= 60 MiB` loaded/interactive, `<= 100 MiB` playback), `<= 0.1%` idle CPU, all-thread `/proc/<pid>/task/*/status` wakeup accounting, streaming PCM decode, paged SQLite, and `50%` / `80%` stretch power reduction. |
| **5** | **Security, Privacy & Provider Compliance** | Zero telemetry (`telemetry_enabled == false`, `startup_network_calls == 0`), strict `Music S` vs. `Music Y` single-streaming compile-time isolation, Spotify §III.5/§III.7/§III.9/§III.11/§III.13/§III.14 & Feb 2026 `/items` compliance, `<= 24h` transient metadata TTL across undo/dedupe caches, `0o600` local journals, and Gate G4/G5 honesty. |
| **6** | **SDK Architecture & Long-Term Maintenance** | True provider-neutral MIT **`music-sdk`** crate boundary with acyclic dependencies, strict semver contracts, zero commercial provider leakage, `cargo deny` / CycloneDX 1.5 SBOM hygiene, contributor ergonomics, and cross-platform maintainability across Windows, Linux, and macOS. |

### 1.3 Verified Pre-Implementation Codebase Gaps (`feat/compliance-security-v021`)

Direct inspection of `feat/compliance-security-v021` identified **eight concrete engineering defects** that MUST be resolved to satisfy the Owner Directive:

1. **Full-Track PCM Heap Pre-Decode Violates `<= 100 MiB` Playback Budget (`crates/audio/src/engine.rs:41-47, 103-104`):** `LoadedTrack` stores the entire decoded track in `samples: Vec<f32>`, and `AudioEngine` retains both `current_track` and `preloaded_next`. A single 5-minute 48 kHz stereo track consumes **`115.2 MiB`** of uncompressed `f32` PCM (`~230 MiB` with `preloaded_next`; `> 460 MiB` for a 20-minute classical track), instantly blowing the `<= 100 MiB` playback ceiling and triggering the Linux OOM killer on a `1 GB` system.
2. **Resident 100k In-Memory Catalog + Inverted Index Exceeds `<= 60 MiB` Loaded Budget (`apps/desktop/src/app.rs:249-304`):** `apps/desktop` holds full `Vec<Track>` structs in RAM alongside `TrackSearchIndex` (`haystacks: Vec<u8>`, `offsets: Vec<u32>`, `vocab: HashMap<String, Vec<u32>>`), consuming `~60–85 MiB` at `100,000` tracks even though `crates/storage/src/migrations.rs:124-157` already provides an external-content SQLite FTS5 trigram index (`tracks_fts`).
3. **Hardcoded Artwork & SQLite Memory Ceilings Ignore Low-RAM Hosts (`apps/desktop/src/artwork.rs:23-28`, `crates/gpu/src/texture_cache.rs:12-18`, `crates/storage/src/migrations.rs:165-171`):** `ArtworkPipeline` hardcodes `MAX_CACHE_BYTES = 32 MiB`, `MAX_GPU_TEXTURES = 96`, `MAX_DECODE_ALLOC_BYTES = 64 MiB`, and `MAX_CONCURRENT_FETCHES = 6` — far too large for unified-memory `1 GB` hosts. Simultaneously, `configure_connection()` sets `PRAGMA temp_store = MEMORY` with no `PRAGMA cache_size` cap and no `PRAGMA mmap_size = 0` low-RAM guard.
4. **Window Minimum Size & Fixed Panel Widths Collapse at `1024x600 @ 200%` (`apps/desktop/src/main.rs:653`, `apps/desktop/src/theme.rs:48-49, 323-324`, `apps/desktop/src/ui_desktop.rs:68-70, 773, 1180, 2512, 3722-3723`):**
   - At `1024x600` physical pixels and `200%` OS scaling, the logical viewport is **`512 x 300 dp`**.
   - `main.rs:653` locks `.with_min_inner_size([840.0, 560.0])` (`1680x1120` physical pixels at `200%` — wider and taller than the monitor).
   - `theme.rs:49` caps `MAX_FONT_SCALE = 1.50` (below WCAG `200%`) and applies `ctx.set_zoom_factor()`, which multiplicatively shrinks logical space alongside OS DPI.
   - Fixed sidebars (`lib_desktop_sidebar` = `268 dp`, `desktop_queue_drawer` = `316 dp`) sum to **`584 dp > 512 dp`** (negative central viewport width), while `render_settings_modal` requests `520 x 560 dp`.
5. **Hardcoded Single-Key Shortcuts Violate WCAG 2.2 SC 2.1.4 (`apps/desktop/src/app.rs:3097-3204`):** `Space`, `/`, `M`, `S`, `R`, and `Q` are hardcoded without user remapping, disable switches, or modifier-only mode, failing both WCAG 2.2 SC 2.1.4 (Character Key Shortcuts) and the Owner Directive's configurable-shortcuts requirement.
6. **Unoptimized `egui` Hot Path & Default VSync Surface Lack `1,000 FPS` Proof (`apps/desktop/src/main.rs:600-609`, `apps/desktop/src/ui_desktop.rs`):** `build_wgpu_configuration()` leaves `PresentMode` at `AutoVsync` (`Fifo`), and `ui_desktop.rs` reshapes row text (`Galley`) and allocates formatted `String`s every frame without a GPU-fence-synchronized `1920x1080` 100k `>= 60 s` × `>= 5` runs benchmark mode.
7. **Monolithic App Shell & Unwired SDK / Transfer Crates (`Cargo.toml:1-15`, `apps/desktop/Cargo.toml:20-35`):** `apps/desktop/src/app.rs` (3,716 LOC) and `ui_desktop.rs` (4,306 LOC) couple UI, networking, storage, and edition logic directly; `default = ["edition-multi-gated", "os-keyring"]` rather than separate `Music S` / `Music Y` binaries; `crates/transfer-*` exist on disk but are not yet registered in workspace `Cargo.toml`; no provider-neutral `music-sdk` public facade exists.
8. **Missing Performance Profiles, Local Diagnostic HUD & Library Management Suite:** `AppSettings` (`crates/storage/src/settings.rs:9-25`) stores `gpu_preference: String` only — lacking `PerformanceProfile`, diagnostic HUD opt-in state, configurable `ShortcutMap`, and the Library Management Suite (dedupe, playlist diff, bulk ops, local undo/restore, health checks).

---

## 2. Three Architectural & UX Alternatives

All three alternatives target the exact same non-negotiable Owner Directive goals, preserve Concept A *"ZeroLog Swiss Console"* visual tokens (`apps/desktop/src/theme.rs`), and maintain zero telemetry and strict single-provider playback separation (`ZeroLog Music S` vs. `ZeroLog Music Y`).

### Alternative 1 — Monolithic Tuned `egui` Shell + In-Process Feature Flags
Keep the current `apps/desktop` monolithic structure (`app.rs` + `ui_desktop.rs`), add micro-optimizations to immediate-mode `egui` rendering, expose `Settings > Performance` and Library Management tools inside existing `show_foreground_modal` dialogs, add an `egui::Area` HUD overlay, and expose `music-sdk` as a thin Cargo re-export wrapper over internal `nmp-*` crates while keeping `Music S` and `Music Y` as feature flags on a single `native-music-player` binary.

- **1,000 FPS Renderer Strategy:** Tune `egui` loop allocations and allow `PresentMode::Immediate` in `Extreme Performance`; no retained `Galley` cache or custom `wgpu` buffer ring.
- **1 GB RAM & Power Strategy:** Add config knobs for `TextureCache` and SQLite `PRAGMA cache_size`, plus chunked Symphonia decoding, while still holding a compressed in-memory `Vec<Track>` cache.
- **Responsive `1024x600` / `200%` & Accessibility:** Shrink sidebar widths linearly (`clamp(160..268)`) and rely on `ScrollArea` inside existing `show_foreground_modal` windows.
- **Library Management Suite & HUD:** Modal-driven dialogs (`Duplicate Modal`, `Diff Modal`, `Health Modal`) + floating `egui::Area` HUD window.
- **`music-sdk` & Dual Apps:** Thin facade re-exporting `nmp-*`; single binary built with mutually exclusive Cargo features.

**Council Critique:**
- *Strengths:* Fastest short-term prototyping path; minimal churn to existing `AccessKit` widget calls.
- *Critical Deficiencies:* Uncached per-frame `egui` text shaping and immediate-mode mesh rebuilds across a full `1920x1080` 100k viewport risk missing `<= 1.0 ms` mean / `<= 1.5 ms` p95 on mid-tier iGPUs; shrinking fixed sidebars linearly still breaks `1024x600 @ 200%` (`512x300 dp`) and traps multi-column diff/dedupe tables inside `show_foreground_modal`'s outer `ScrollArea`; a thin re-export wrapper over app-coupled `nmp-*` internals fails as a durable MIT `music-sdk`; modal-only Library Suite fragments bulk workflows.

---

### Alternative 2 — Hybrid Retained-Layer Swiss Console Engine + True MIT `music-sdk` + Adaptive Resource Governor (**SELECTED**)
Refactor the workspace around a clean, acyclic, provider-neutral MIT **`music-sdk`** crate layer consumed by strictly separate single-provider desktop binaries (**`zerolog-music-core`**, **`zerolog-music-s`**, **`zerolog-music-y`**). Retain `egui` 0.31 + **`AccessKit`** (`UIA` / `VoiceOver` / `AT-SPI`) as the authoritative semantic UI & accessibility shell, paired with four targeted high-leverage subsystems:

1. **Zero-Alloc Retained-Galley & Ring-Buffered `wgpu` Fast-Path Renderer (`music-sdk-render` / `nmp-gpu`):**
   - Caches shaped `Arc<egui::Galley>` entries per visible row/column in a bounded LRU (`<= 512` entries, invalidated only on text/font-scale/theme change) and uses stack/reusable scratch buffers (`fmt::Write`) so hot-path 100k scrolling performs **zero per-frame heap allocations** and **zero per-frame glyph shaping**.
   - Uses persistent ring-buffered `wgpu` vertex/index staging slices and static chrome paint-list caching (re-tessellating only dirty sub-regions such as the scrolled track list or seek cursor), plus a clean renderer trait escape hatch allowing a direct instanced `wgpu` quad/glyph pass for the virtualized track viewport if physical iGPU profiling indicates `egui-wgpu` CPU overhead exceeds `0.85 ms` p95.
   - Enforces a **strict architectural split** between:
     - **Interactive Display Pacing (`Automatic` / `Balanced` / `Eco`):** VSync / `AutoVsync` (`Fifo`/`Mailbox`) + `RepaintPolicy` (`0 Hz` idle, `2 Hz` playing seekbar, display-refresh interaction).
     - **Renderer Throughput Verification & `Extreme Performance`:** Optional unlocked low-latency presentation (`PresentMode::Immediate` where supported, still dropping to `0 Hz` when static/idle!) AND a dedicated `--bench-render-1000fps` GPU-fence/timestamp-synchronized harness rendering the exact production `1920x1080` 100k-track scene for `>= 60 s` × `>= 5` runs.
2. **Hardware-Aware Adaptive Resource Governor (`Settings > Performance`):**
   - Four explicit profiles with **`Automatic` as default**:
     - **`Automatic` (Default):** Probes physical RAM (`/proc/meminfo` / `GlobalMemoryStatusEx` / `sysctl hw.memsize`), power source (AC vs. battery), logical CPU cores, and `wgpu::DeviceType`. Auto-engages **`Eco`** on `<= 2 GiB` RAM systems (guaranteeing out-of-the-box `1 GB` Linux survival without manual tuning!) or low-battery laptops, and **`Balanced`** on mainstream `>= 4 GiB` desktops/laptops. Never auto-engages `Extreme Performance` unasked.
     - **`Eco` (`1 GB` Target Mode):** Streaming chunked Symphonia decode (`<= 2 MiB` PCM working set — replacing full-track `LoadedTrack::samples: Vec<f32>`), SQLite FTS5 windowed row paging (evicting 100k `Vec<Track>` & `TrackSearchIndex` from RAM), `TextureCache <= 6 MiB` (`<= 24` textures, `256 px` max dim, `16 MiB` decode cap, `2` max concurrent fetches), SQLite `PRAGMA cache_size = -2048` (`2 MiB`), `PRAGMA temp_store = FILE`, `PRAGMA mmap_size = 0`, `tokio` `worker_threads(1)`, OKLCH tint & fade animations off, and aggressive `sqlite3_db_release_memory` + artwork trim on minimize.
     - **`Balanced`:** Streaming chunked Symphonia decode, bounded LRU row-page cache, `TextureCache <= 20 MiB` (`64` textures, `320 px`), SQLite `PRAGMA cache_size = -4096` (`4 MiB`), `tokio` `worker_threads(2)`, VSync + `0 Hz` idle, opt-in OKLCH tint.
     - **`Extreme Performance`:** Low-latency unlocked/mailbox presentation during active interaction (still `0 Hz` when idle!), pre-warmed `Arc<Galley>` & `wgpu` staging rings, `TextureCache <= 32 MiB` (`96` textures), SQLite `PRAGMA cache_size = -8192`, optional local diagnostic HUD one-click toggle.
3. **3-Tier Responsive Swiss Console + WCAG 2.2 AA / WCAG2ICT Architecture:**
   - Decouples **OS DPI scale** from **In-App Text Scale (`0.85x–2.00x`, raising `MAX_FONT_SCALE` from `1.50` to `2.00`)** and lowers `with_min_inner_size` to `[480.0, 280.0]` logical dp (`960x560` physical px at `200%`, comfortably inside `1024x600`).
   - Three deterministic layout breakpoints:
     - **Compact (`width < 640 dp` OR `height < 380 dp` — covers `1024x600 @ 200% = 512x300 dp`):** Left sidebar collapses into a keyboard-accessible slide-over drawer (`Ctrl+B` / header button); right Queue/Transfer drawer becomes a full-pane toggle sheet; top bar compacts to `36 dp`, transport bar compacts to `52 dp` (guaranteeing `>= 212 dp` unobstructed track list height); Settings & modals switch to full-viewport scrollable panes with zero horizontal scroll traps (WCAG 1.4.10 Reflow).
     - **Medium (`640–1023 dp`):** Collapsible `188 dp` rail + mutually-exclusive `280 dp` right drawer.
     - **Wide (`>= 1024 dp`):** Full Swiss Console desktop proportions (`248 dp` rail + fluid stage + mutually-exclusive `316 dp` right drawer).
   - Full **`ShortcutMap`** persisted in `AppSettings` (`Settings > Accessibility & Shortcuts`) with per-action rebinding, conflict detection, Reset-to-Defaults, and an explicit **WCAG 2.2 SC 2.1.4** switch (`Disable / Require Modifier for Single-Character Shortcuts`).
4. **Zero-Overhead Opt-In Local Diagnostic HUD & Lazy Library Management Suite:**
   - **Local Diagnostic HUD:** Disabled by default (`0 B` allocated, `0` extra repaints, `0` network calls). When enabled in `Settings > Performance` (or customizable shortcut, default `Ctrl+Shift+D`), renders as a compact Swiss Console corner pill (`1` batched paint call, tabular `JetBrains Mono`) showing cleanly separated **`Render Throughput`** (`mean / p95 ms`, `est. FPS`) vs. **`Display Cadence`** (`Hz` / `0 Hz Idle`), plus `RSS MiB`, `CPU %`, `Profile`, `GPU Adapter`, and `Texture MiB`, with a local scrub-safe JSON snapshot export.
   - **Library Management Suite:** Lazy-allocated (`Option<Box<LibrarySuiteState>> = None` at boot = `0 ms` startup, `0 B` idle RAM) first-class `CentralPanel` view (parallel to the Transfer Workbench in `docs/transfer/COUNCIL.md`) using direct `ScrollArea::show_rows` 100k virtualization across five integrated tabs:
     1. *Duplicate Detection* (deterministic ISRC + normalized title/artist + duration/path/BLAKE3 file-hash grouping; zero ML/AI per Spotify §III.14).
     2. *Playlist Diff* (deterministic set + order diff across local playlists or exported snapshots; side-by-side on Wide, unified inline diff on Compact `512x300 dp`).
     3. *Bulk Operations* (keyboard multi-select `Space` / `Shift+Arrow` / `Ctrl+A` for batch add, move, dedupe, remove, and local tag/playlist ops with safe non-destructive confirmation).
     4. *Local Undo / Restore* (transactional SQLite `library_undo_log` with `0o600` perms, bounded ring depth, and strict provider-TTL enforcement: Spotify-originated metadata capped at `<= 24h` and purged completely on Disconnect / `401`).
     5. *Playlist Health Checks* (missing local files, unreadable/corrupt audio headers, duration/metadata anomalies, and honest commercial read-restricted / unavailable track flags under Spotify Feb 2026 `/items` and YouTube deleted/private video responses).

---

### Alternative 3 — Bespoke Custom Raw-`wgpu` Retained Scene Engine (Replacing `egui` Entirely) + Detached Overlay HUD & External CLI Library Tools
Discard `egui`/`eframe` altogether and build a custom retained-mode 2D GPU UI engine directly on `wgpu` 24 + `winit` + `cosmic-text`/`glyphon`, hand-wire `accesskit` platform adapters (`UIA`, `NSAccessibility`, `AT-SPI`), render the diagnostic HUD in a separate transparent overlay window, and ship the Library Management Suite as a decoupled CLI companion tool invoked from the desktop app.

- **1,000 FPS & 1 GB RAM Strategy:** Pure retained GPU scene graph with static vertex buffers and minimal runtime heap (`~12–18 MiB` theoretical idle floor, `2,000–4,000+ FPS` theoretical peak on suitable iGPUs).
- **Accessibility & UX Strategy:** Custom layout, IME, text editing, focus traversal, scrolling, and `AccessKit` tree builder maintained entirely in-house; CLI subprocess for dedupe/diff/health checks.

**Council Critique:**
- *Strengths:* Maximum theoretical bare-metal renderer throughput ceiling and lowest theoretical idle RAM floor.
- *Critical Deficiencies:* Severe WCAG 2.2 AA / WCAG2ICT accessibility regression risk (re-implementing reliable `UIA` / `VoiceOver` / `AT-SPI` table virtualization, text-cursor/IME handling, focus traps, and `200%` reflow from scratch requires 9–18 person-months and creates chronic AT bugs); transparent floating HUD overlay windows break Wayland's security model (no client-side global window positioning) and prevent compositor idle sleep; offloading Library Management Suite to an external CLI destroys desktop UX cohesion and keyboard/screen-reader discoverability; high bus-factor custom UI framework undermines MIT `music-sdk` adoption.

---

### 2.1 Weighted Evaluation Matrix (All 7 Criteria)

| # | Evaluation Criterion | Weight | Alt 1: Monolithic Tuned `egui` | Alt 2: Hybrid Retained-Layer Swiss Console + MIT `music-sdk` (**SELECTED**) | Alt 3: Bespoke Raw-`wgpu` Engine + External CLI |
| :---: | --- | ---: | ---: | ---: | ---: |
| **1** | **1 GB RAM System Survival & Native Memory/CPU Budget** | `20%` | `6.8` (`1.36`) | `9.4` (`1.88`) | `9.6` (`1.92`) |
| **2** | **`>= 1,000 FPS` Sustained Renderer Throughput & 20x/50x + Power Discipline** | `15%` | `6.2` (`0.93`) | `9.2` (`1.38`) | `9.8` (`1.47`) |
| **3** | **WCAG 2.2 AA / WCAG2ICT Accessibility (`1024x600`, `200%`, AT, Shortcuts)** | `20%` | `7.8` (`1.56`) | `9.5` (`1.90`) | `5.4` (`1.08`) |
| **4** | **UX Craft, Swiss Console Cohesion, Library Suite & Diagnostic HUD** | `15%` | `7.4` (`1.11`) | `9.4` (`1.41`) | `7.2` (`1.08`) |
| **5** | **Provider-Neutral MIT `music-sdk` Quality & Maintainability** | `10%` | `5.0` (`0.50`) | `9.6` (`0.96`) | `6.6` (`0.66`) |
| **6** | **Security, Privacy, Zero-Telemetry & Dual-App (`S`/`Y`) Compliance** | `10%` | `7.5` (`0.75`) | `9.7` (`0.97`) | `9.0` (`0.90`) |
| **7** | **Delivery Feasibility & Cross-Platform Determinism (Linux/Win/macOS)** | `10%` | `8.8` (`0.88`) | `9.2` (`0.92`) | `5.2` (`0.52`) |
| — | **Weighted Total** | **`100%`** | **`7.09 / 10`** | **`9.42 / 10` (SELECTED)** | **`7.63 / 10`** |

---

## 3. Selected Direction, Explicit Dissent & Unresolved Hardware/Provider Blockers

### 3.1 Selected Architecture & Target Topology (`Alternative 2` + One Bounded Borrowing)

The Council unanimously selects **Alternative 2 ("Hybrid Retained-Layer Swiss Console Engine + Provider-Neutral MIT `music-sdk` + Adaptive Resource Governor")**, incorporating **one bounded engineering safeguard borrowed from Alternative 3**:
- **Bounded Fast-Path Escape Hatch:** `music-sdk-ui-kit` exposes a renderer-agnostic `VirtualTrackViewport` contract so that if physical iGPU profiling on `1920x1080` (`100k` tracks, `>= 60 s` × `>= 5` runs) shows `egui-wgpu` CPU tessellation + staging upload exceeds `0.85 ms` p95 even after `Arc<Galley>` caching and zero-alloc formatting, the track-list viewport background/row layer can swap to a direct instanced `wgpu` custom paint callback while **preserving `egui` + `AccessKit` as the sole semantic accessibility & focus tree**.

~~~text
+============================================================================================+
|                  PROVIDER-NEUTRAL MIT `music-sdk` WORKSPACE LAYER                          |
|     ZERO Spotify / YouTube / commercial streaming code · ZERO telemetry · Strict SemVer    |
+============================================================================================+
|  music-sdk (public MIT facade crate)                                                       |
|   ├── music-sdk-core     (TrackRef, Playlist, PlayerActor, PlaybackLease, PolicyGate,      |
|   │                       ShortcutMap [WCAG 2.1.4], LibraryDomain traits)                  |
|   ├── music-sdk-audio    (Streaming chunked Symphonia decode <=2 MiB PCM, SpscRingBuffer,  |
|   │                       Policy-gated 10-band EQ, ReplayGain, CPAL/Oboe output)           |
|   ├── music-sdk-storage  (Partitioned SQLite WAL + FTS5 trigram, windowed 100k pager,      |
|   │                       adaptive PRAGMAs, CoverCachePolicy, 0o600 undo/journal store)    |
|   ├── music-sdk-perf     (PerformanceProfile [Auto/Balanced/Eco/Extreme], HardwareProbe,   |
|   │                       RepaintPolicy [0 Hz idle], AdaptiveBudgetController,             |
|   │                       DiagnosticSnapshot [local-only, off by default], bench harness)  |
|   ├── music-sdk-library  (Deterministic DuplicateDetector [0 ML], PlaylistDiff,            |
|   │                       BulkOpPlanner, TransactionalUndoLog [TTL-enforced], HealthCheck) |
|   ├── music-sdk-transfer (transfer-core + transfer-formats + transfer-provider-api:        |
|   │                       LibraryExport v1.0, OWASP CSV, M3U8, hardened Takeout ZIP)       |
|   └── music-sdk-ui-kit   (Swiss Console WCAG AA/AAA tokens, 0.85x-2.00x text scale,        |
|                           Compact/Medium/Wide breakpoints, Arc<Galley> LRU, AccessKit)     |
+============================================================================================+
               |                              |                              |
               v                              v                              v
+------------------------------+ +------------------------------+ +------------------------------+
|  apps/zerolog-music-core     | |  apps/zerolog-music-s        | |  apps/zerolog-music-y        |
|  App ID: ch.zerolog.music    | |  App ID: ch.zerolog.music.s  | |  App ID: ch.zerolog.music.y  |
|  - Local, Radio, Self-Hosted | |  - Spotify streaming ONLY    | |  - YouTube streaming ONLY    |
|  - Offline Transfer + Suite  | |  - ZERO YouTube playback     | |  - ZERO Spotify playback     |
|  - ZERO commercial adapters  | |  - Transfer-only adapters    | |  - Transfer-only adapters    |
|  - Unrestricted MIT release  | |  - Gated behind G4 / T5      | |  - Gated behind G4 / T5      |
+------------------------------+ +------------------------------+ +------------------------------+
~~~

#### Adaptive Profile Budget Matrix (`Settings > Performance`)

| Subsystem / Resource Cap | `Eco` (`1 GB` RAM Target; Auto on `<= 2 GiB` Host) | `Balanced` (Auto on `>= 4 GiB` Host) | `Extreme Performance` (Explicit User Opt-In) |
| --- | --- | --- | --- |
| **Native Idle RSS Ceiling** | `<= 30 MiB` (hard target) | `<= 40 MiB` | `<= 55 MiB` |
| **Loaded / Interactive RSS (100k)** | `<= 60 MiB` (SQLite windowed pager; zero full `Vec<Track>`) | `<= 95 MiB` (bounded LRU row cache) | `<= 140 MiB` (pre-warmed index + `Galley` cache) |
| **Active Playback RSS Ceiling** | `<= 100 MiB` (chunked decode `<= 2 MiB` PCM + ringbuf) | `<= 120 MiB` (chunked decode) | `<= 160 MiB` (chunked decode) |
| **Idle CPU & Idle GPU Cadence** | `<= 0.1%` CPU · **`0 Hz`** (`RepaintDecision::Wait`) | `<= 0.1%` CPU · **`0 Hz`** | `<= 0.1%` CPU · **`0 Hz`** *(active-only unlock)* |
| **Interactive Presentation Mode** | `AutoVsync` (`Fifo`), reduced motion ON | `AutoVsync` (`Fifo` / `Mailbox`) | `Immediate` / `Mailbox` (where supported) |
| **RGBA8 Artwork `TextureCache`** | `<= 6 MiB` · `<= 24` tex · `256 px` max · `16 MiB` decode cap | `<= 20 MiB` · `<= 64` tex · `320 px` max | `<= 32 MiB` · `<= 96` tex · `512 px` max |
| **SQLite Memory Pragmas** | `cache_size = -2048` (`2 MiB`), `temp_store = FILE`, `mmap_size = 0` | `cache_size = -4096` (`4 MiB`), `temp_store = DEFAULT` | `cache_size = -8192` (`8 MiB`), `temp_store = MEMORY` |
| **Async `tokio` Worker Threads** | `1` (lazy-spawned only on network use) | `2` (lazy-spawned) | `min(4, cores)` (lazy-spawned) |
| **OKLCH Tint & Fade-In Motion** | Disabled (`0` extra fade frames) | Opt-in (`reduced_motion` honored) | Opt-in (`reduced_motion` honored) |
| **Local Diagnostic HUD** | Disabled by default (opt-in `<= 1 Hz` text readout) | Disabled by default (opt-in `<= 2 Hz`) | Disabled by default (1-click opt-in) |

### 3.2 Explicit Council Dissent & Rejected Tradeoffs

1. **Native Graphics Reviewer Dissent (`1,000 FPS` Measurement Integrity vs. `egui` Overhead):**
   - *Objection:* Measuring headless CPU `egui::Context::run()` time (`benchmarks.rs`) and calling it `1,000 FPS` is dishonest — real renderer throughput MUST include GPU command encoding, staging buffer upload, `wgpu` render pass execution, and confirmed GPU frame completion (`device.poll` / fence / timestamp query) at `1920x1080` with a representative 100k-track scene. Furthermore, running `Extreme Performance` unlocked continuously while idle would destroy battery life and cause GPU coil whine.
   - *Resolution Adopted:* (a) `>= 1,000 FPS` (`<= 1.0 ms` mean, `<= 1.5 ms` p95 over `>= 60 s` × `>= 5` runs) is ONLY marked `PASS` after verified GPU-completed timing on a declared suitable physical iGPU; (b) `Extreme Performance` STILL honors `RepaintPolicy` `0 Hz` idle whenever static or minimized — only active rendering or the explicit `--bench-render-1000fps` harness drives unthrottled throughput; (c) the `VirtualTrackViewport` fast-path escape hatch is mandated if profiling exposes `egui-wgpu` CPU tessellation spikes `> 0.85 ms` p95.
2. **Low-Memory / `1 GB` Systems Reviewer Dissent (`LoadedTrack` PCM & Whole-OS Reality):**
   - *Objection:* Keeping `LoadedTrack::samples: Vec<f32>` (`crates/audio/src/engine.rs:44`) or an in-memory 100k `Vec<Track>` + `TrackSearchIndex` (`apps/desktop/src/app.rs:249`) makes `1 GB` RAM compliance mathematically impossible. Moreover, Linux `cgroup v2` RSS caps on a 47 GiB server do NOT measure shared iGPU memory, X11/Wayland compositor overhead, audio daemon memory, or kernel reclaim thrashing on a real `1 GiB` machine.
   - *Resolution Adopted:* Full-track PCM loading is **rejected** and replaced with streaming chunked Symphonia decode (`<= 2 MiB` working set across current + gapless next-file open handle); `Eco` mode uses windowed SQLite FTS5 paging instead of resident 100k `Vec<Track>`; **Gate A1** requires BOTH CI cgroup memory tests AND a real `1 GiB` RAM lightweight Linux OS VM sign-off.
3. **Accessibility / WCAG2ICT Reviewer Dissent (No Accessibility Regressions for Speed):**
   - *Objection:* Any optimization that disables `AccessKit` tree updates during scrolling, retains fixed `268 dp`/`316 dp` sidebars at `1024x600 @ 200%`, keeps `MAX_FONT_SCALE = 1.50`, or retains non-remappable single-key shortcuts (`M`, `S`, `R`, `Q`, `/`) fails WCAG 2.2 AA / WCAG2ICT outright.
   - *Resolution Adopted:* `AccessKit` tree synchronization remains active in all profiles (delta-updated only when visible range or focus changes so it adds `< 0.05 ms` to steady-state scroll frames); `1024x600 @ 200%` (`512x300 dp`) triggers the dedicated **Compact** breakpoint with `min_inner_size([480.0, 280.0])` and `font_scale` up to `2.00x`; full **`ShortcutMap`** with WCAG 2.1.4 single-key guard is P0 mandatory.
4. **UX Reviewer Dissent (Zero Visual Noise & No External CLI Fragmentation):**
   - *Objection:* Turning the diagnostic HUD on by default or exposing raw GPU driver metrics in the primary toolbar degrades Concept A Swiss Console calm; pushing Library Management tools out to a CLI or cramped modals breaks daily workflows.
   - *Resolution Adopted:* Diagnostic HUD defaults strictly to `OFF`; `Settings > Performance` defaults strictly to `Automatic`; Library Management Suite mounts lazily inside `CentralPanel` with the exact same Swiss Console visual grammar as the Transfer Workbench.
5. **Security & Compliance Reviewer Dissent (Undo/Health Cache TTL & ML Prohibition):**
   - *Objection:* Storing Spotify playlist snapshots indefinitely inside a Local Undo/Restore journal or running ML/acoustic-embedding deduplication over Spotify tracks would violate **Spotify Developer Terms §IV/§V** (transient cache limits) and **Spotify Developer Policy §III.14** (ML/AI prohibition). Exporting raw track titles or OAuth state in diagnostic HUD snapshots would leak user data.
   - *Resolution Adopted:* Duplicate detection and health checks are 100% deterministic (zero ML); `library_undo_log` enforces `(provider_id, account_id)` partitioning, `0o600` file permissions, zero OAuth secrets, `<= 24h` automatic expiry for Spotify-originated snapshots, and immediate purge on Disconnect / HTTP `401`; diagnostic HUD snapshots contain numeric hardware/frame/memory metrics only (zero track metadata, paths, or account identifiers).
6. **SDK Maintenance Reviewer Dissent (Preventing Leaky App Internals):**
   - *Objection:* Re-exporting `apps/desktop` view structs or provider-specific enums (`SpotifyConnectState`, `YouTubeIFrameBridge`) from `music-sdk` would poison provider neutrality and break MIT downstream reuse.
   - *Resolution Adopted:* CI enforces `cargo tree` dependency-direction rules: `music-sdk` crates MUST have zero dependency on commercial provider adapters or `apps/*`, expose clean trait boundaries, and pass `cargo deny` MIT/Apache-2.0/BSD/ISC license audits.

### 3.3 Unresolved Hardware, Assistive Technology & Provider Blockers (Honest CI vs. Real-World Boundary)

The current build/CI environment (headless cloud x86_64 Linux VM — e.g., Debian 13 cloud runner with 12 vCPUs, 47 GiB RAM, virtual QEMU VGA `1234:1111`, and **no `/dev/dri` hardware GPU**) **cannot** verify physical GPU, low-RAM OS, wattmeter, native screen-reader, or external contractual requirements. The Council mandates an explicit, zero-fabrication verification split:

| Verification Domain | Verifiable on Headless x86_64 Linux CI (`PASS`-Eligible in CI) | Requires Physical Target / External Approval (**MUST REMAIN `BLOCKED` / `PENDING HARDWARE` Until Executed**) |
| --- | --- | --- |
| **1 GB RAM System Survival (`A1`)** | Streaming chunked Symphonia decode RSS tests; SQLite windowed 100k pager tests; `TextureCache` byte-cap assertions; `cgroup v2` (`memory.max`) + `taskset` process RSS (`<= 30/60/100 MiB`) & all-thread `/proc/<pid>/task/*/status` wakeup checks; `idle_repaint_count == 0`. | **Real `1 GiB` RAM Lightweight Linux OS VM / Hardware Validation** (declared OS, e.g., Alpine Linux or minimal Debian + Openbox/Sway + PipeWire/ALSA, measuring whole-system stability, compositor + shared GPU RAM, swap/zram behavior, and `<= 0.1%` idle CPU under real display composition). |
| **`>= 1,000 FPS` Renderer Throughput (`A2`)** | Headless CPU layout/galley-cache/tessellation microbenchmarks (`< 0.5 ms` CPU frame target); zero-allocation hot-path counters; `PresentMode` configuration & benchmark harness schema tests (`>= 60 s`, `>= 5` runs logic). | **Physical Suitable iGPU `wgpu` Execution** (e.g., Intel Iris Xe/Arc iGPU, AMD Radeon 780M/890M, Apple M-series on Vulkan/DX12/Metal) capturing real GPU-fence-synchronized completed frame intervals (`<= 1.0 ms` mean, `<= 1.5 ms` p95) at `1920x1080` across `>= 60 s` × `>= 5` runs with a 100k-track scene. |
| **20x/50x Speedup & 50%/80% Power (`A3` / `G5`)** | ZeroLog-only `v2.0.0` statistical benchmark runs (`30–100` trials, 10k-bootstrap 95% CI, `SyntheticProvider` parity) and Gate G5 harness-lock tests confirming zero default competitor launching. | **1. Physical Hardware Power Measurement** (Intel RAPL / AMD energy / ACPI `BatteryStatus` / `powermetrics` / external USB-C/AC wattmeter on unplugged laptop & desktop).<br>**2. Written Spotify (§III 3.13) & Google/YouTube Benchmarking Permission (`G5`)** before running or publishing any head-to-head Spotify Desktop / YouTube Music Web ratio. |
| **WCAG 2.2 AA / WCAG2ICT AT (`A4`)** | Headless `egui` geometry assertions at `1024x600 @ 200%` (`512x300 dp`) proving zero clipping/overlap/negative panel widths; contrast-ratio mathematical unit tests (`>= 4.5:1` / `>= 7:1`); `AccessKit` tree structural role/label/state tests; `ShortcutMap` conflict & WCAG 2.1.4 unit tests. | **Real OS Assistive Technology Verification** on physical/desktop OS sessions: **Windows 11 (Narrator + NVDA via UIA + Forced Colors High Contrast)**, **macOS (VoiceOver via NSAccessibility)**, and **Linux Desktop (Orca via AT-SPI2 on Wayland/X11)** at `1024x600` & `200%` scaling. |
| **Commercial Streaming & Direct Transfer (`A9` / `A10` / `G4` / `T5`)** | Compile-time `compile_error!` isolation proofs for `zerolog-music-s` vs. `zerolog-music-y`, binary string/symbol scans confirming zero cross-provider playback leakage, offline JSON/CSV/M3U8/Takeout & deterministic `>= 99%` matcher CI suites, `0o600` & 24h TTL / Disconnect purge tests. | **External Provider Approvals (`G4` / `T5`):** Written Spotify permission (§III.5 coexistence, §III.11 independent value, Extended Quota Mode beyond 5-user Dev Mode / 250k MAU threshold) and Google OAuth consent verification + YouTube API Services Audit / quota extension + Data Portability verification. |

---

## 4. Mandatory Acceptance Checklist (Gates `A1`–`A11`) & Council Scores

Every gate below extends Master Gates `G0`–`G8` and Transfer Gates `T0`–`T7`. No `BLOCKED` or hardware-unverified gate may be marked `PASS` based solely on headless CI proxies.

### 4.1 Addendum Acceptance Gate Matrix (`A1`–`A11`)

| Gate | Name | Linked Master / Transfer Gates | Mandatory Acceptance Invariants (P0 Exit Criteria) | Verification Environment Required | Current Status (`feat/compliance-security-v021`) |
| :---: | --- | :---: | --- | --- | :---: |
| **A1** | **`1 GB` Total System RAM & Native Budgets (`Eco`)** | `G3`, `T4` | - [ ] Streaming chunked Symphonia decode replaces full-track `LoadedTrack::samples: Vec<f32>` (`<= 2 MiB` decoded PCM working set).<br>- [ ] Windowed SQLite FTS5 paging evicts resident 100k `Vec<Track>` + `TrackSearchIndex` in `Eco` mode.<br>- [ ] Native RSS verified: **`<= 30 MiB` idle**, **`<= 60 MiB` loaded/interactive** (up to 100k), **`<= 100 MiB` active playback**, **`<= 0.1%` idle CPU**, **`0 Hz` idle repaints**.<br>- [ ] Whole-OS stability verified on a declared supported `1 GiB` RAM lightweight Linux OS without OOM kill or swap thrashing. | CI `cgroup v2` proxy + **Real `1 GiB` Linux OS VM / Hardware** | **`NOT IMPLEMENTED`** |
| **A2** | **`>= 1,000 FPS` Sustained Native Renderer Throughput** | `G3` | - [ ] Zero-alloc hot path + `Arc<Galley>` LRU row cache + ring-buffered `wgpu` uploads (plus `VirtualTrackViewport` fast-path escape hatch if needed).<br>- [ ] Dedicated `--bench-render-1000fps` harness executes the production renderer at **`1920x1080`** over a representative **100k-track scene** for **`>= 60 s`** across **`>= 5` runs** with real GPU completion sync.<br>- [ ] Achieves **`>= 1,000 FPS`** sustained (**`<= 1.0 ms` mean**, **`<= 1.5 ms` p95** completed frame interval) on a declared suitable physical iGPU.<br>- [ ] UI/docs explicitly distinguish Renderer Throughput from Physical Display Refresh Cadence (`60–240 Hz`) and `1 GB` low-spec hardware. | CI CPU/alloc harness + **Physical Suitable iGPU (Vulkan/DX12/Metal)** | **`NOT IMPLEMENTED`** *(Physical iGPU Required)* |
| **A3** | **`>= 20x` / `50x` Speedup & `50%` / `80%` Power Reduction** | `G3`, `G5`, `T4` | - [ ] Fresh `v2.0.0` statistical runs (`30–100` trials, 10k-bootstrap 95% CI, all-thread `/proc/<pid>/task/*/status` wakeups) pass `benchmarks/schema-v2.json`.<br>- [ ] Physical power proxy (RAPL / ACPI battery / `powermetrics` / wattmeter) verifies **`50%` minimum / `80%` stretch** power reduction on equivalent workloads.<br>- [ ] Default harnesses remain Gate G5 locked (`ZeroLog-only + SyntheticProvider`); comparative `>= 20x` min / `50x` target cells vs. Spotify/YTM stay `BLOCKED / NOT VERIFIED` until written permissions are recorded in `policy/approval-registry.json`. | CI (`v2.0.0` ZeroLog-only) + **Physical Wattmeter/RAPL** + **Written G5 Permission** | **`IN_PROGRESS`** *(Competitor & Power: **`BLOCKED`**)* |
| **A4** | **WCAG 2.2 AA / WCAG2ICT Native Accessibility** | `G2`, `T3` | - [ ] `with_min_inner_size <= [480.0, 280.0]`; `MAX_FONT_SCALE` raised to **`2.00`** decoupled from OS DPI double-scaling; Compact/Medium/Wide breakpoints pass **`1024x600` @ `200%`** (`512x300 dp`) with zero overlap, clipping, or horizontal scroll traps (WCAG 1.4.4 / 1.4.10).<br>- [ ] Dark / Light / High-Contrast AAA palettes (`>= 4.5:1` / `>= 7:1`) and `2 dp` visible focus rings verified on every interactive control.<br>- [ ] Full **`ShortcutMap`** in Settings allows remapping/disabling every shortcut and enforces **WCAG 2.2 SC 2.1.4** (no unmodifiable single-character shortcut traps).<br>- [ ] `AccessKit` verified in real **Windows UIA (Narrator/NVDA)**, **macOS VoiceOver**, and **Linux AT-SPI (Orca)** sessions. | CI geometry/contrast/AccessKit tests + **Real Win/macOS/Linux Screen-Reader Sessions** | **`NOT IMPLEMENTED`** *(Real AT Runs Required)* |
| **A5** | **`Settings > Performance` Adaptive Profile Engine** | `G2`, `G3` | - [ ] Implements `Automatic` (default), `Balanced`, `Eco`, and `Extreme Performance` in `music-sdk-perf` and `Settings > Performance`.<br>- [ ] `Automatic` probes RAM/battery/GPU and auto-selects `Eco` on `<= 2 GiB` RAM systems without user intervention.<br>- [ ] Live profile switching reconfigures `TextureCache`, SQLite pragmas, `RepaintPolicy`, and worker caps cleanly with `0` audio underruns and `0 Hz` idle preserved across all four profiles. | CI unit/integration + `1 GiB` VM auto-detect check | **`NOT IMPLEMENTED`** |
| **A6** | **Optional Local Diagnostic HUD (Zero Telemetry)** | `G1`, `G2`, `G3` | - [ ] Strictly **disabled by default** (`diagnostic_hud_enabled = false`; `0 B` heap, `0` extra repaints when off).<br>- [ ] Zero telemetry and zero network calls (`network_calls == 0`).<br>- [ ] Compact 1-draw-call Swiss Console overlay clearly separates **Renderer Throughput (`ms` / `est. FPS`)** from **Display Cadence (`Hz`)**, plus live `RSS MiB`, `CPU %`, `Profile`, `GPU Adapter`, and `Texture MiB`.<br>- [ ] Local JSON export strips all track titles, file paths, and account IDs. | CI unit/privacy/repaint tests + Desktop visual check | **`NOT IMPLEMENTED`** |
| **A7** | **Native Library Management Suite** | `G1`, `G2`, `G3`, `T1`, `T3` | - [ ] Lazy-allocated (`Option<Box<LibrarySuiteState>> = None` at boot -> `0 ms` startup regression, `0 B` idle RAM); renders via direct `ScrollArea::show_rows` at 100k tracks.<br>- [ ] **Duplicate Detection:** 100% deterministic (ISRC + normalized metadata + duration/path/BLAKE3 hash; zero ML per Spotify §III.14).<br>- [ ] **Playlist Diff:** Deterministic set + order diff (side-by-side Wide / unified Compact).<br>- [ ] **Bulk Operations:** Full keyboard multi-select (`Space`/`Shift+Arrow`/`Ctrl+A`) with non-destructive confirmation.<br>- [ ] **Local Undo / Restore:** Transactional SQLite `library_undo_log` (`0o600`, zero secrets, `<= 24h` TTL cap on Spotify-originated entries, instant wipe on Disconnect / `401`).<br>- [ ] **Playlist Health Checks:** Missing local files, unreadable headers, duration anomalies, and honest Spotify Feb 2026 read-restricted / YouTube unavailable indicators. | CI 100k scale, fault-injection, TTL purge & A11Y tests | **`NOT IMPLEMENTED`** |
| **A8** | **Provider-Neutral MIT `music-sdk`** | `G0`, `G6` | - [ ] Clean acyclic MIT workspace (`music-sdk` + sub-crates) with zero commercial streaming provider code, zero embedded client IDs/secrets, and zero telemetry.<br>- [ ] `crates/transfer-*` wired into workspace `Cargo.toml` under `music-sdk-transfer`.<br>- [ ] Public traits documented with doc-tests, semver boundaries, `cargo deny` MIT/BSD/Apache-2.0/ISC compliance, and CycloneDX 1.5 SBOM coverage. | CI `cargo test`, `cargo doc`, `cargo tree`, `cargo deny`, SBOM | **`NOT IMPLEMENTED`** |
| **A9** | **Strictly Separate `Music S` & `Music Y` + `Core` Apps** | `G0`, `G4`, `T0`, `T4` | - [ ] Separate installable desktop binaries/app IDs: `zerolog-music-core` (`ch.zerolog.music.core`), **`ZeroLog Music S`** (`ch.zerolog.music.s`), and **`ZeroLog Music Y`** (`ch.zerolog.music.y`) with isolated data directories and OS keyring namespaces.<br>- [ ] `compile_error!` guards prevent compiling dual commercial streaming backends; binary symbol/string checks prove zero YouTube playback code in `Music S` and zero Spotify playback code in `Music Y`.<br>- [ ] Integrates `docs/transfer/COUNCIL.md` (`UX-01`..`PERF-04`, `T0`–`T7`) transfer-only adapters cleanly with zero shared playback engine or merged queue. | CI compile-matrix, binary string/symbol audit & Transfer tests | **`IN_PROGRESS`** *(Monolithic `apps/desktop` split pending)* |
| **A10** | **Security, Privacy & External Compliance Integrity** | `G1`, `G4`, `G5`, `T1`, `T5` | - [ ] Zero telemetry (`telemetry_enabled == false`, `startup_network_calls == 0`), PKCE `S256`, OS Keyring / Keystore `AES-256-GCM`, `0o600` DB/journal/undo perms, zero secrets in logs/journals/HUD snapshots.<br>- [ ] Zero `yt-dlp`, Piped, InnerTube, cookie scraping, or undocumented audio extraction anywhere in workspace.<br>- [ ] All external provider permissions (`G4` / `T5`) and competitor benchmarks (`G5`) remain honestly fail-closed and `BLOCKED` until written authorization is recorded in `policy/approval-registry.json`. | CI security/secret-leak/compliance checks + External Maintainer Gate `G4`/`G5` | **`IN_PROGRESS`** *(External `G4`/`G5`/`T5`: **`BLOCKED`**)* |
| **A11** | **Multi-Environment CI, Hardware Evidence & Council Sign-Off** | `G6`, `G8`, `T7` | - [ ] Full CI green: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --locked`, `cargo deny`, `cargo audit`, SBOM.<br>- [ ] Verified hardware evidence packets attached for **A1** (`1 GiB` Linux VM), **A2** (physical suitable iGPU `>= 1,000 FPS` × 5 runs), **A3** (physical power measurements), and **A4** (Narrator/NVDA, VoiceOver, Orca checklists).<br>- [ ] Independent post-implementation Council re-review scores `>= 8.5 / 10` across all 6 perspectives with zero P0/P1 defects prior to Owner Gate `G8`. | CI + Physical Hardware Lab + Independent Council Re-Review | **`BLOCKED`** *(Pending `A1`–`A10` & Hardware Lab)* |

---

### 4.2 Council Scores Out of 10 per Perspective

#### Table A — Selected Addendum Architecture Blueprint (`Alternative 2`) Verdict

| Council Perspective | Architecture Blueprint Score | Verdict | Mandatory Implementation Condition |
| --- | ---: | :---: | --- |
| **1. UX & Information Architecture** | **`9.4 / 10`** | **APPROVED** | Keep `Automatic` default in `Settings > Performance`, HUD `OFF` by default, and Library Suite inline in `CentralPanel` (never cramped in nested-scroll modals). |
| **2. Accessibility / WCAG 2.2 AA & WCAG2ICT** | **`9.5 / 10`** | **APPROVED (AT-GATED)** | Ship `Compact` (`512x300 dp`) breakpoint, `2.00x` text scale, `ShortcutMap` (WCAG 2.1.4), and complete real UIA/VoiceOver/AT-SPI verification (`A4`). |
| **3. Native Graphics & `1,000 FPS` Renderer** | **`9.2 / 10`** | **APPROVED (iGPU-GATED)** | Implement `Arc<Galley>` LRU + zero-alloc fast path + `VirtualTrackViewport` escape hatch; verify `<= 1.0 ms` mean / `<= 1.5 ms` p95 on a real suitable iGPU (`A2`). |
| **4. Low-Memory / `1 GB` Systems & Power** | **`9.4 / 10`** | **APPROVED (VM/POWER-GATED)** | Replace `LoadedTrack::samples: Vec<f32>` with streaming chunked decode, add SQLite 100k paging & `Eco` pragmas, and verify on a real `1 GiB` Linux OS VM + power meter (`A1`, `A3`). |
| **5. Security, Privacy & Provider Compliance** | **`9.6 / 10`** | **APPROVED (G4/G5-GATED)** | Enforce `<= 24h` Spotify TTL & Disconnect wipe on `library_undo_log`, zero ML in dedupe, scrubbed HUD snapshots, and hard `G4`/`G5`/`T5` external blocks (`A9`, `A10`). |
| **6. SDK Architecture & Long-Term Maintenance** | **`9.5 / 10`** | **APPROVED** | Enforce acyclic MIT `music-sdk` dependency graph via CI `cargo tree` + `cargo deny` and split `apps/desktop` cleanly into `Core`, `Music S`, and `Music Y` (`A8`, `A9`). |
| **Composite Blueprint Score** | **`9.43 / 10`** | **APPROVED FOR EXECUTION** | **All 11 Addendum Gates (`A1`–`A11`) are mandatory release blockers; zero target lowering or metric fabrication permitted.** |

#### Table B — Current `feat/compliance-security-v021` Codebase Addendum Readiness Audit

| Council Perspective | Current Codebase Score | Status | Concrete Evidence from `feat/compliance-security-v021` |
| --- | ---: | :---: | --- |
| **1. UX & Information Architecture** | **`5.5 / 10`** | **CHANGES REQUIRED** | Concept A Swiss Console dark/light/HC & Queue Drawer exist (`theme.rs`, `ui_desktop.rs`), but `Settings > Performance`, Diagnostic HUD, Compact breakpoints, and Library Suite are absent. |
| **2. Accessibility / WCAG 2.2 AA & WCAG2ICT** | **`4.5 / 10`** | **CHANGES REQUIRED** | `AccessKit` `WidgetInfo` and `2 dp` focus rings exist (`widgets.rs`), but `MAX_FONT_SCALE = 1.50` (`theme.rs:49`), `min_inner_size([840, 560])` (`main.rs:653`), `584 dp` fixed panels (`ui_desktop.rs:773,2512`), and unremappable single-key shortcuts (`app.rs:3161-3202`) fail `1024x600 @ 200%` and WCAG 2.1.4; zero real AT runs executed. |
| **3. Native Graphics & `1,000 FPS` Renderer** | **`4.0 / 10`** | **CHANGES REQUIRED** | iGPU-preferred `wgpu` 24 selection (`adapter.rs`) & `0 Hz` `RepaintPolicy` (`repaint.rs`) exist, but no `Arc<Galley>` cache, per-frame string allocations remain, `PresentMode` defaults to `AutoVsync` (`main.rs:600`), and no `1920x1080` GPU-fence `1,000 FPS` harness or physical iGPU run exists. |
| **4. Low-Memory / `1 GB` Systems & Power** | **`3.5 / 10`** | **CHANGES REQUIRED** | `0 Hz` idle & blocking `rx.recv()` audio thread (`app.rs:3378`) are strong foundations, but `LoadedTrack::samples: Vec<f32>` (`engine.rs:44`) loads `115–230+ MiB` PCM, `Vec<Track>` + `TrackSearchIndex` pins 100k tracks in RAM (`app.rs:249`), `32 MiB` texture LRU / `64 MiB` decode caps are hardcoded (`artwork.rs:23-27`), and `PRAGMA temp_store = MEMORY` lacks `cache_size`/`mmap_size` caps (`migrations.rs:169`). |
| **5. Security, Privacy & Provider Compliance** | **`6.5 / 10`** | **PARTIAL / GATED** | Zero telemetry, PKCE `S256`, OS Keyring, `compile_error!` edition guards (`main.rs:20-74`), and G5 harness locks exist, but `edition-multi-gated` remains `apps/desktop` default (`apps/desktop/Cargo.toml:20`), `transfer-*` crates are unwired, undo/dedupe TTL controls do not exist yet, and external `G4`/`G5`/`T5` remain `BLOCKED`. |
| **6. SDK Architecture & Long-Term Maintenance** | **`4.0 / 10`** | **CHANGES REQUIRED** | Modular internal `nmp-*` and `transfer-*` crates exist, but no provider-neutral MIT `music-sdk` facade exists, `crates/transfer-*` are missing from root `Cargo.toml:3-15`, and `apps/desktop` remains a monolithic `8,000+` LOC app shell. |
| **Composite Codebase Readiness Score** | **`4.67 / 10`** | **READY TO BUILD** | **Architecture approved (`9.43 / 10`); implementation workstreams should proceed strictly in dependency order: `A8/A9` (`music-sdk` + dual-app split) -> `A1/A5` (chunked decode + SQLite pager + adaptive governor) -> `A4` (`1024x600 @ 200%` + `ShortcutMap`) -> `A2/A6` (`Galley` cache + `1,000 FPS` harness + opt-in HUD) -> `A7` (Library Suite) -> `A11` (Hardware Lab + Council Re-Review).** |
