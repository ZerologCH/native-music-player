# ZeroLog Music — Native Import & Export Council Record

**Document Status:** Active Multi-Perspective Council Governance Record (Master Plan Addendum)  
**Initiative:** ZeroLog Music — 100% Local-First Native Import & Export (`ZeroLog Music S` & `ZeroLog Music Y`)  
**Repository:** `native-music-player` · **Branch:** `feat/compliance-security-v021`  
**Date:** 2026-12-08  
**Design System Baseline:** Council Concept A — *"ZeroLog Swiss Console"* (`docs/design/COUNCIL.md`, `apps/desktop/src/theme.rs`)

---

## 1. Council Mandate, Product Separation & Codebase Baseline

### 1.1 Multi-Perspective Review Panel
This Council review evaluates the **Native Import & Export Addendum** across four orthogonal governance lenses, grounded directly in the `feat/compliance-security-v021` codebase:

1. **Product Design, UX & Accessibility Reviewer** — Concept A Swiss Console cohesion, first-class discoverability, zero-setup offline portability, WCAG 2.2 AA/AAA, AccessKit semantics, keyboard ergonomics, DPI/font scaling (`0.85x–1.50x`), and reduced-motion fidelity.
2. **Security & Privacy Architect** — Incremental/scope-staged OAuth 2.0 PKCE consent, secret isolation (`SecretString` / OS Keyring / RAM-only transfer sessions), CSV formula injection defense, user-owned export vs. app-managed temp journal separation, parser hardening, and safe non-destructive defaults.
3. **Provider Compliance & Policy Counsel** — Strict separation of **ZeroLog Music S** and **ZeroLog Music Y**, Spotify Developer Policy **III.9** portability boundaries vs. **III.5 / III.11 / III.13 / III.14**, Spotify February 2026 `/items` & `/me/library` contract, YouTube Data Portability API vs. YouTube Data API v3 quota honesty, Liked Songs integrity, and Gate G4 transparency.
4. **Native Rust Performance & Systems Engineer** — Lazy-initialized `0 ms` startup regression, `O(visible_rows)` 100,000-track virtualization (`ScrollArea::show_rows`), `<= 100 ms` coalesced progress updates preserving `0 Hz` idle `RepaintPolicy`, deterministic `>= 99%` precision matching, idempotent crash recovery, and zero playback interference.

### 1.2 Non-Negotiable Architectural & Product Constraints
- **Two Independently Installable Single-Provider Desktop Applications:**
  - **ZeroLog Music S:** Spotify streaming only + **transfer-only adapters** (YouTube Music transfer-only, local files: JSON, CSV, M3U8, Google Takeout). **ZERO** other streaming backends, **ZERO** merged catalogs, **ZERO** cross-provider playback queues or YouTube IFrame/WebView code.
  - **ZeroLog Music Y:** YouTube Music streaming only + **transfer-only adapters** (Spotify transfer-only, local files: JSON, CSV, M3U8, Google Takeout). **ZERO** other streaming backends, **ZERO** merged catalogs, **ZERO** cross-provider playback queues or Spotify Connect/playback SDK code.
- **100% Local-First Native Rust Portability:** Built natively in Rust inside both desktop applications — **zero** TuneMyMusic/Soundiiz/ZeroLog transfer servers, **zero** ZeroLog track/playlist/daily caps, **zero** ZeroLog telemetry, **zero** account registration for offline file operations.
- **Zero-Fabrication & Gate G4 Honesty:** Offline local file portability (JSON/CSV/M3U8/Google Takeout) is unrestricted today. Live cloud-to-cloud API transfers remain honestly bound by upstream provider rules (Spotify Development Mode 5-user cap / Extended Quota eligibility / written policy clarity, Google OAuth verification, and YouTube Data API v3 daily unit budgets).

### 1.3 Baseline Gaps Audited in `feat/compliance-security-v021` (Pre-Implementation Evidence)
Before implementation begins, the Council records six concrete gaps verified in the current repository:
1. **Legacy Spotify Web API Paths in `apps/desktop/src/connectors.rs`:** Lines `948` (`GET /v1/me/tracks`) and `984` (`GET /v1/playlists/{id}/tracks`), plus `parse_spotify_wrapped_tracks_json` (line `899`, reading `item.get("track")`), predate Spotify's **February 2026** migration to `/v1/playlists/{id}/items` (`items.item`, owner/collaborator-only) and unified `/v1/me/library` URI endpoints. The transfer adapter MUST implement the February 2026 contract directly.
2. **Outer Non-Virtualized `ScrollArea` in `show_foreground_modal`:** `apps/desktop/src/ui_desktop.rs:3498` wraps modal bodies in `ScrollArea::vertical().show(ui, ...)`, which breaks inner `ScrollArea::show_rows` 100k virtualization and creates nested-scroll accessibility traps if large tables are placed inside standard modals.
3. **Edition Profiles Lack Transfer-Only Compile-Time Separation:** `apps/desktop/Cargo.toml:25-35` defines `edition-spotify-proposal` and `edition-youtube-proposal` without dedicated `app-music-s` / `app-music-y` profiles separating `streaming-*` from `transfer-only-*` traits with compile-time `compile_error!` guards against dual-streaming builds.
4. **Token Store Namespace Conflation Risk:** `crates/auth/src/token_store.rs:16` namespaces keys as `<provider>:<account>`. Transfer-only write scopes (or cross-app transfer-only source/target tokens) require an isolated namespace (`transfer:<provider>:<account>`) or ephemeral RAM-only session storage so primary read-only streaming tokens and elevated write tokens never commingle.
5. **No Native Transfer Engine Crate Yet:** Only M3U/PLS parsing and SSRF/path guards exist in `crates/core/src/playlist_io.rs`; canonical lossless JSON, formula-safe CSV, Google Takeout ZIP hardening, deterministic `>= 99%` matching, and idempotent job journaling do not yet exist.
6. **`RepaintPolicy` Active-Transfer Hook Missing:** `crates/gpu/src/repaint.rs:49-63` and `apps/desktop/src/app.rs:3227-3247` schedule `0 Hz` idle (`Wait`) and `250–500 ms` playback ticks, and need a bounded coalesced `<= 100 ms` active-transfer cadence that still collapses to `0 Hz` whenever minimized, paused, or idle.

---

## 2. Three Distinct Native Import & Export UI Concepts

All three concepts inherit Concept A **"ZeroLog Swiss Console"** visual tokens (`apps/desktop/src/theme.rs`: `#0E1014`/`#15181F` dark surfaces, `#F5F6F8`/`#FFFFFF` light surfaces, High-Contrast AAA mode, `1 dp` borders, Alpine Mint-Teal `#36D6B7` / Alpine Cobalt `#6E9BFF` / Warm Copper-Gold `#E8A849`, `Figtree` + tabular `JetBrains Mono`, `2 dp` focus rings, zero copied third-party brand assets).

### Option 1 — Guided 7-Step Stepper Sheet
A centered, full-height stepped overlay sheet guiding the user strictly linearly through seven fixed screens:
1. `Direction & Mode` (Backup / Export / Import / Migrate)
2. `Source & Auth` (File picker or Transfer-Only OAuth)
3. `Playlist & Item Selection`
4. `Target & Safety Defaults` (Private playlist, Create/Append/Replace)
5. `Match Preview & Ambiguity Review`
6. `Pre-Flight Consent` (Incremental scopes, CSV risk, quota math)
7. `Live Execution & Final Report`

| Dimension | Council Evaluation |
| --- | --- |
| **Native Usability & Discoverability** | High clarity for nervous first-time cloud migrators. However, forcing **7 discrete steps** for common 2-click offline operations (e.g., exporting a local playlist to JSON/CSV/M3U8 or importing a Takeout ZIP) causes severe wizard fatigue. Blocking the viewport behind a scrim prevents users from checking library playlists or queuing music while a rate-limited cloud transfer runs. |
| **Accessibility** | Predictable single-column Tab order and unambiguous AccessKit announcements (`"Step 5 of 7: Match Review"`). However, confining a wide multi-column 100k match-diff table (Source Title/Artist/Duration vs. Matched Target/ISRC/Confidence/Action) inside a centered sheet (`<= 860 dp`) causes severe text truncation and WCAG 1.4.10 Reflow degradation at `font_scale = 1.30x–1.50x` (`theme.rs:49`). |
| **Security & Privacy** | Strong forced-gate compliance: users cannot skip Step 6 scope-diff consent, CSV formula warnings, or destructive replace confirmation. Weak post-transfer journal visibility once Step 7 closes (temp journals become out-of-sight). |
| **Provider Compliance** | Clearly gates Spotify III.9 user-owned playlist consent, YouTube quota acknowledgment, and explicit Liked Songs opt-in. Narrow sheet width limits transparent per-playlist eligibility badges (e.g., distinguishing owned vs. read-restricted editorial playlists under Spotify Feb 2026 `/items`) and multi-day YouTube quota pause/resume inspection. |
| **Performance Cost** | Lazy-allocated (`0 ms` startup). However, reusing `show_foreground_modal` (`ui_desktop.rs:3498`) introduces an outer `ScrollArea` that breaks inner `show_rows` 100k virtualization unless rebuilt as a bespoke sheet, and full-window alpha scrim overdraw (`alpha 175`) adds unnecessary GPU fill work on every `<= 100 ms` progress tick. |

---

### Option 2 — Split-Pane Swiss Console Transfer Workbench
A dedicated, first-class **`Import & Export`** view mounted directly inside `CentralPanel` (accessible from the Library header, Discovery left rail, Classic top bar, Settings modal, and `Ctrl+Shift+T`) styled as a precision Swiss mastering console:
- **Left Pane (`248 dp`, `1 dp` border):** Quick Offline Actions (zero-account Export/Import JSON, CSV, M3U8, Google Takeout), Source -> Target pipeline card (explicitly labeling the app's single native streaming provider vs. `Transfer-Only Adapter`), pipeline stage navigator, and resumable/recent App-Managed Job Journals with TTL & 1-click Purge.
- **Main Stage (fluid width):** Full-width virtualized `ScrollArea::show_rows` workspace switching cleanly between Playlist Selector (with ownership/eligibility badges), 100k Match Review & Triage Table (filterable by `Exact ISRC`, `High >= 99%`, `Needs Review`, `Unmatched`), Pre-Flight Scope/Quota/Safety Ledger, and Live Execution Console.
- **Pinned Bottom Action Bar (`56 dp` above the live playback bar):** Live deterministic summary counters (`tabular JetBrains Mono`), primary contextual CTA, and safety badges (`Target: Private · Non-Destructive`). Playback bar remains 100% live and unobstructed throughout.

| Dimension | Council Evaluation |
| --- | --- |
| **Native Usability & Discoverability** | Strongest discoverability and daily ergonomics. First-class destination directly alongside Library/Settings. Offline local file export/import works immediately on frame 1 with **zero account prompts**. Full-width layout makes triaging 100k libraries effortless. Pure form weakness: without hard-gated stage locking and a background status pill, novices could feel exposed to too many controls at once, and navigating back to `Library` hides live progress. |
| **Accessibility** | Best-in-class WCAG 2.2 AA/AAA ergonomics. Full `CentralPanel` width survives `font_scale = 1.50x` and `1280x800` without horizontal scroll traps; direct `ScrollArea::show_rows` virtualization with zero nested modal `ScrollArea`; deterministic region focus cycling (`F6` / `Tab` / `Arrow` row navigation); crisp `2 dp` `paint_focus_ring`; AccessKit landmark/table-row `WidgetInfo`; zero decorative motion when `reduced_motion` is active. |
| **Security & Privacy** | Exceptional spatial clarity separating **User-Owned Export Files** (explicit OS Save dialog, permanent) from **App-Managed Temp Recovery Journals** (visible in left pane with TTL countdown, `0o600` status, and 1-click Purge). Dedicated full-width Pre-Flight Scope Diff and CSV Formula-Safe neutralization panels avoid cramped click-through fatigue. Pure form weakness: requires explicit stage gating + separate foreground modal for destructive `Replace Existing`. |
| **Provider Compliance** | Best structural alignment with **ZeroLog Music S** vs. **ZeroLog Music Y** product separation. Visually and technically isolates `Transfer-Only Adapter` metadata inside the Transfer view (never leaking into streaming playlists, search, or queues). Ample horizontal budget for Spotify Feb 2026 `/items` owner/collaborator eligibility flags, YouTube Data API v3 unit cost calculator vs. Data Portability API / Takeout guidance, and explicit unchecked Liked Songs playlist-copy opt-in. |
| **Performance Cost** | Lowest runtime overhead. State stored in `Option<Box<TransferWorkbenchState>>` (`None` at boot = **`0 ms` startup regression**, `0 B` heap). Replaces `CentralPanel` directly with **zero scrim overdraw**. Direct `ScrollArea::show_rows` over `Arc<[TransferItem]>` holds `< 1 ms` CPU frame time at 100k tracks. Coalesced `<= 100 ms` progress ticks drop immediately to `0 Hz` (`RepaintDecision::Wait`) on pause/completion/idle. |

---

### Option 3 — Modal Wizard + Persistent Background Job Drawer
A compact centered `show_foreground_modal` setup wizard (3–4 condensed pages) that immediately hands off execution into a persistent `316 dp` right-hand `SidePanel::right` Job Drawer (parallel to `render_queue_drawer` at `ui_desktop.rs:2510`), displaying active/queued/completed transfer jobs while the user browses and listens.

| Dimension | Council Evaluation |
| --- | --- |
| **Native Usability & Discoverability** | Excellent non-blocking listening experience during slow cloud transfers via the live Job Drawer. However, burying configuration in a modal wizard reduces first-class discoverability, cramps multi-playlist & match review into a tight dialog, and collides with the `316 dp` Queue Drawer (`632 dp` consumed by two side drawers on a `1280 dp` laptop). |
| **Accessibility** | Weakest accessibility profile. Dual concurrent overlays/drawers complicate keyboard focus trapping and `Esc` precedence; `show_foreground_modal`'s outer `ScrollArea` conflicts with 100k `show_rows` virtualization; dense match-review rows break at `1.30x–1.50x` `font_scale`; unthrottled background drawer updates risk spamming AccessKit screen-reader live regions while listening. |
| **Security & Privacy** | Persistent background job history in a permanently visible drawer creates data-retention risk if remote provider playlist/track summaries linger past Spotify's transient caching ceiling (`24h`) or survive Disconnect without aggressive auto-pruning. Condensed wizard steps encourage rapid click-through past OAuth scope diffs and CSV formula warnings. |
| **Provider Compliance** | Highest optics risk near **Spotify Policy §III.5**: a persistent side drawer rendering the competing provider's playlist names/tracks alongside the active streaming app's workspace visually blurs the single-provider boundary unless strictly stripped down to opaque job progress counters. Insufficient space in the modal for honest YouTube Data API v3 quota breakdown and Spotify Feb 2026 `/items` eligibility explanations. |
| **Performance Cost** | Moderate regression risk. Keeping a live Job Drawer mounted alongside active Library/Discovery/Classic playback forces full-window `egui` layout & repaint at up to `10 Hz` (`100 ms` progress updates) instead of `RepaintPolicy`'s `2–4 Hz` playback cadence, increasing active CPU/GPU wakeups and battery draw during long transfers. |

---

## 3. Weighted Evaluation Matrix

| Evaluation Criterion | Weight | Option 1: Guided 7-Step Stepper Sheet | Option 2: Split-Pane Swiss Console Workbench | Option 3: Modal Wizard + Persistent Job Drawer | Synthesized Design (Option 2 + Bounded Borrowings) |
| --- | ---: | ---: | ---: | ---: | ---: |
| **Native Usability & Discoverability** | 20% | `7.8` (`1.560`) | `9.3` (`1.860`) | `8.0` (`1.600`) | `9.5` (`1.900`) |
| **Accessibility (WCAG 2.2 AA/AAA, AccessKit, 100k Virt.)** | 15% | `8.4` (`1.260`) | `9.4` (`1.410`) | `7.5` (`1.125`) | `9.5` (`1.425`) |
| **Security & Privacy** | 20% | `9.2` (`1.840`) | `9.0` (`1.800`) | `8.3` (`1.660`) | `9.6` (`1.920`) |
| **Provider Compliance & Product Separation (`S` vs `Y`)** | 25% | `8.7` (`2.175`) | `9.5` (`2.375`) | `8.1` (`2.025`) | `9.5` (`2.375`) |
| **Performance Cost & Render-on-Demand Budget** | 20% | `8.5` (`1.700`) | `9.5` (`1.900`) | `8.2` (`1.640`) | `9.5` (`1.900`) |
| **Weighted Total** | **100%** | **`8.54 / 10`** | **`9.35 / 10`** | **`8.05 / 10`** | **`9.52 / 10` (SELECTED)** |

---

## 4. Selected / Synthesized Design Architecture

The Council unanimously selects **Option 2 ("Split-Pane Swiss Console Transfer Workbench")** enhanced with **exactly two bounded borrowings** — following the same disciplined synthesis protocol established in `docs/design/COUNCIL.md`:

1. **Adaptive Gated Safety Rail (borrowed from Option 1):**
   - **Offline File Lane (3 compact stages, zero account setup):** `1. Source / Format` -> `2. Preview & Options` -> `3. Save / Apply & Report`. Exporting a local playlist to lossless JSON, formula-safe CSV, or M3U8 takes `<= 2` clicks without touching any OAuth UI.
   - **Cloud Transfer Lane (5 hard-gated stages):** `1. Source & Transfer-Only Auth` -> `2. Select Eligible Playlists` -> `3. Target & Non-Destructive Defaults` -> `4. Virtualized Match Review & Pre-Flight Scope/Quota Consent` -> `5. Live Execution & Verification Report`. Stage 5 (`Execute`) is **structurally locked** until Stage 4 consent, Liked Songs opt-in (if applicable), and any destructive `Replace Existing` confirmation modal (`Order::Foreground`) are explicitly satisfied.
2. **Compact Background Job Pill & Unified Mutually-Exclusive Right Drawer (borrowed from Option 3):**
   - When a transfer is actively running and the user navigates back to `Home`, `Library`, `Discovery`, or `Classic` to listen, a compact tabular-mono pill appears in the top utility strip (e.g., `Transfer 42% · 128/304`, shortcut `Ctrl+Shift+J`).
   - Clicking it toggles the **existing `316 dp` `SidePanel::right` drawer slot** (`ui_desktop.rs:2510`) in a **mutually-exclusive `Queue | Transfer` mode** — preventing dual-drawer viewport collapse on `1280x800`.
   - The drawer renders **only opaque job status** (progress bar, `completed / total / unmatched`, quota countdown, Pause / Resume / Cancel, and `"Open Full Workbench"`) — **never** competing-provider catalog browsing or playback controls. When no job is active, the pill and drawer mode are completely absent (`0 dp`, `0` repaints, `0 Hz` idle).

### 4.1 Spatial Wireframe (`CentralPanel`, Concept A Swiss Console)

```text
+-----------------------------------------------------------------------------------------------+
| TOP BAR: [Home] [Library] [Import & Export*]   [ Search... ]   [Transfer 42%] [Q] [Set] [Z]  |
+----------------------+------------------------------------------------------------------------+
| TRANSFER RAIL (248dp)| MAIN WORKBENCH STAGE (Fluid Width, Zero Scrim Overdraw)                |
| 1dp border           |                                                                        |
|                      | Header: Import & Export  [ZeroLog Music S: Spotify Streaming Only]     |
| QUICK OFFLINE FILES  |         Transfer-Only Adapter Boundary: Local Files | YouTube (T/O)    |
|  [Export Backup]     | ---------------------------------------------------------------------- |
|  [Import File/ZIP]   | [Exact ISRC: 942] [High >=99%: 48] [Needs Review: 14] [Unmatched: 6]   |
|  (0 account setup)   | +--------------------------------------------------------------------+ |
|                      | | VIRTUALIZED 100k TABLE (egui::ScrollArea::show_rows, <1ms/frame)   | |
| PIPELINE STAGES      | | #    | Source Track             | Match / Confidence | Action      | |
|  (x) 1. Source       | | 0001 | Track A — Artist         | ISRC Exact (100%)  | [Include]   | |
|  (x) 2. Select       | | 0002 | = (Equals) — Ed Sheeran  | High (99.4%) [CSV!]| [Include]   | |
|  (x) 3. Target/Safe  | | 0003 | Song X (Live) — Artist   | Review (91.2%)     | [Pick 3 v]  | |
|  (>) 4. Review/Gate  | | ...  | (O(visible_rows) over Arc<[TransferItem]>)                  | |
|  ( ) 5. Execute      | +--------------------------------------------------------------------+ |
|                      | Pre-Flight Safety & Quota Card (1dp border, p.surface_2):              |
| APP TEMP JOURNALS    |  • Target Mode: Create Private Playlist (Non-Destructive Default)      |
|  Job #a4f1 (Paused)  |  • OAuth Write Scope Diff: +playlist-modify-private (Just-in-Time)     |
|   TTL 21h · [Resume] |  • Provider Quota Est: 1,004 items · ~50,250 YT units (Auto-Resume)   |
|  [Purge All Temp]    |  • Liked Songs: [ ] Explicit Opt-In -> Copy to Private Playlist        |
+----------------------+------------------------------------------------------------------------+
| PINNED WORKBENCH BAR: 990 Auto-Matched (99.6% prec.) · 14 Pending Review  [Cancel] [Start ->] |
+===============================================================================================+
| LIVE PLAYBACK BAR (100% Unblocked, Local/Primary Provider Audio Untouched, 0 Underruns)       |
+===============================================================================================+
```

### 4.2 Compile-Time Product Separation (`ZeroLog Music S` vs. `ZeroLog Music Y`)

| Architectural Layer | ZeroLog Music S (`app-music-s`) | ZeroLog Music Y (`app-music-y`) | Compile-Time / Runtime Enforcement |
| --- | --- | --- | --- |
| **Streaming & Playback Engine** | `SpotifyProvider` ONLY (official Web API / Connect; zero YouTube playback/IFrame/WebView) | `YouTubeProvider` ONLY (official Data API v3 + visible official IFrame; zero Spotify Connect/SDK) | `compile_error!` if `streaming-spotify` and `streaming-youtube` are enabled together |
| **Transfer-Only Adapters** | `LocalFileTransfer` (JSON/CSV/M3U8/Takeout) + `YouTubeTransferOnlyAdapter` | `LocalFileTransfer` (JSON/CSV/M3U8/Takeout) + `SpotifyTransferOnlyAdapter` | Distinct `TransferAdapter` trait — **cannot** construct `TrackRef` playback leases, `PlaybackSource`, or `Queue` items |
| **Credential Isolation** | Streaming token: `spotify:<acct>`; Transfer-only tokens: `transfer:spotify-write:<acct>` / `transfer:youtube:<acct>` (or RAM-only) | Streaming token: `youtube:<acct>`; Transfer-only tokens: `transfer:youtube-write:<acct>` / `transfer:spotify:<acct>` (or RAM-only) | Separate `OsKeyringTokenStore` namespaces + optional one-shot RAM-only `SecretString` wiped on job completion |
| **Storage Partitioning** | User exports -> OS-chosen path; temp job journals -> `transfer_jobs` (`0o600`, TTL `<= 24h` for Spotify metadata) | User exports -> OS-chosen path; temp job journals -> `transfer_jobs` (`0o600`, TTL `<= 24h` for Spotify metadata / `<= 7d` max) | Zero insertion into `tracks` / `playlists` streaming tables from a transfer-only adapter |

---

## 5. Explicit Rejected Designs & Recorded Council Dissent

### 5.1 Rejected Design Concepts
- **Rejected — Option 1 (Standalone 7-Step Stepper Sheet):** Rejected as the primary architecture because seven mandatory pages penalize everyday offline JSON/CSV/M3U8 exports, `show_foreground_modal`'s outer `ScrollArea` conflicts with 100k `show_rows` virtualization, and a centered sheet fails WCAG 1.4.10 Reflow for multi-column match review at `1.30x–1.50x` `font_scale`.
- **Rejected — Option 3 (Standalone Modal Wizard + Persistent Job Drawer):** Rejected because cramped modal configuration degrades security/quota comprehension, a permanently open second right-hand drawer collides with `render_queue_drawer`, rendering remote playlists in a persistent sidebar creates unacceptable Spotify §III.5 visual-integration risk, and `10 Hz` persistent drawer repaints violate idle/playback power discipline.

### 5.2 Recorded Council Dissent & Hard Counter-Constraints
1. **Compliance Counsel Dissent (Spotify §III.5 / §III.9 Boundary & Quota Reality):**
   - *Objection:* Spotify Developer Policy **III.9** explicitly permits transferring *"personal data, or the metadata of the user's playlists to another service,"* **but** III.9 does NOT automatically grant blanket exemption from **III.5** (integrating a streaming product with another service), **III.11** (core client replacement), or **Extended Quota Mode** (5-user Development Mode cap / 250k MAU business threshold). Similarly, Google Data Portability API is an export-only, region/enrollment-gated API (EU/EEA DMA mandate), NOT a playlist-write API, while YouTube Data API v3 caps default projects at `10,000` units/day (`50` units per `playlistItems.insert` = max ~200 tracks/day; `search.list` = `100` calls/day bucket).
   - *Resolution Adopted:* Both apps ship unrestricted **offline file portability** (JSON, CSV, M3U8, Google Takeout) immediately without external gates, while live cloud-to-cloud transfer adapters remain explicitly **Gate G4 compliant** (bring-your-own/verified OAuth config honesty, zero embedded `client_secret`, zero client-ID rotation, explicit pre-flight daily quota math, and automatic checkpoint/resume across provider quota windows).
2. **Security Architect Dissent (CSV Formula Injection vs. Lossless Round-Trip):**
   - *Objection:* Real music catalogs contain legitimate titles/albums starting with `=`, `+`, `-`, or `@` (e.g., Ed Sheeran's `=`, `+`, `-`). Naively outputting raw CSV exposes users to Excel/LibreOffice Calc formula execution (DDE/CSV Injection), while silently mutating strings with a leading `'` corrupts round-trip re-imports if CSV is treated as the primary backup format.
   - *Resolution Adopted:* **Canonical ZeroLog JSON (`.zerolog-playlist.json`)** is the default lossless backup & round-trip format. **CSV export** defaults to **Formula-Safe Neutralization ON** (prefixing leading `=`, `+`, `-`, `@`, `\t`, `\r` — even after leading whitespace — with `'`), paired with a prominent warning banner; disabling neutralization ("Raw RFC 4180 CSV") requires an explicit opt-in checkbox with a clear spreadsheet-execution warning.
3. **Security & Compliance Joint Dissent (Liked Songs Substitution & Silent Overwrite):**
   - *Objection:* Silently converting a user's `Liked Songs` into a regular playlist (or vice versa) misrepresents library semantics and violates user intent; silently overwriting an existing target playlist causes irreversible data loss.
   - *Resolution Adopted:* Native Liked Songs writes use official library endpoints (`PUT /v1/me/library?uris=...` on Spotify with `user-library-modify`) where supported and authorized; where native Liked Songs writes are unavailable/unsupported or declined (notably YouTube `LL` / mixed-video `myRating=like`), the UI **never fakes Liked Songs as an ordinary playlist** without an explicit, **unchecked-by-default** user opt-in clearly labeled `"Create a separate private playlist copy (not native Liked Songs)"`.
4. **Performance Engineer Dissent (Progress Repaints & Background CPU Contention):**
   - *Objection:* Emitting per-item `ctx.request_repaint()` during a 100,000-track local JSON/CSV export or matching pass will peg the UI/GPU thread at 144+ FPS and starve `nmp-desktop-audio` on constrained 2-core machines.
   - *Resolution Adopted:* Transfer progress is pushed via lock-free atomic/ring-coalesced snapshots polled/woken at **at most `10 Hz` (`100 ms` coalesced cadence)** only when the window is visible and a job is actively progressing; transfer matching threads are strictly capped (`min(2, cores.saturating_sub(1)).max(1)`) at below-normal priority; `RepaintPolicy` immediately returns to `0 Hz` (`Wait`) when paused, minimized, or idle.
5. **Matching Precision Dissent (Zero ML / Strict Precision Over Recall):**
   - *Objection:* Using fuzzy matching thresholds tuned for high recall (`~95%`) injects wrong covers, karaoke tracks, or live versions into user playlists; training or running ML models over Spotify content violates **Spotify Policy §III.14**.
   - *Resolution Adopted:* 100% deterministic matching pipeline (ISRC + normalized metadata + version/qualifier parity + duration delta). Any uncertain match (`< 99%` precision tier) is routed to `Needs Review` and **excluded from auto-apply** unless explicitly confirmed by the user.

---

## 6. Mandatory Acceptance Checklist (Implementation Gate)

Every invariant below is **mandatory**. Failure of any `P0` invariant blocks merge and release sign-off.

### 6.1 Native Usability & Discoverability (`UX`)
- [ ] **UX-01 (First-Class Entry Points):** `Import & Export` is reachable in `<= 1` click from Library header, Discovery left rail, Classic top bar, Settings modal (`ui_desktop.rs:3710`), and global shortcut `Ctrl+Shift+T` across all three layouts (`Library`, `Discovery`, `Classic`).
- [ ] **UX-02 (Zero-Setup Offline File Ops):** Exporting or importing JSON, CSV, M3U8, or Google Takeout ZIP completes 100% offline with zero OAuth prompts, zero network calls (`network_calls == 0`), and `<= 2` clicks for single-playlist backup.
- [ ] **UX-03 (Zero ZeroLog Caps):** Zero artificial track limits, zero playlist count limits, zero daily transfer limits, zero paywalls, and zero external SaaS/ZeroLog transfer servers anywhere in code or UX.
- [ ] **UX-04 (Mutually-Exclusive Right Drawer):** Navigating away from the Workbench while a job runs shows a compact top-bar progress pill (`Ctrl+Shift+J`) sharing the `316 dp` right drawer slot exclusively with Queue (`Queue | Transfer`), never spawning two simultaneous right drawers.

### 6.2 Accessibility (`A11Y`)
- [ ] **A11Y-01 (Keyboard Completeness):** 100% of Transfer Workbench controls (stage tabs, file pickers, playlist checkboxes, 100k match-review rows, candidate dropdowns, safety confirmations, pause/resume/cancel) are operable via keyboard only (`Tab`/`Shift+Tab`, `F6` pane cycle, `Arrow` keys, `Space`/`Enter`, `Esc`).
- [ ] **A11Y-02 (AccessKit Semantics):** Every custom widget emits accurate `egui::WidgetInfo` labels, selected/checked states, and non-spamming status updates (progress announcements throttled to meaningful milestones, e.g., every 10% or state transition).
- [ ] **A11Y-03 (WCAG 2.2 AA/AAA Contrast & Focus):** Uses `LookPalette` tokens exclusively across Dark, Light, and High-Contrast modes (`>= 4.5:1` body text, `>= 3:1` UI controls, `>= 7:1` High-Contrast) with visible `2 dp` `paint_focus_ring` on every focusable control.
- [ ] **A11Y-04 (Scalable Text & Reflow):** Zero overlapping controls or unreadable truncation across `font_scale = 0.85x .. 1.50x` (`theme.rs:48-49`) at `1280x800` minimum desktop viewport.
- [ ] **A11Y-05 (Reduced Motion):** When `app.reduced_motion == true` (`ui_desktop.rs:3839`), all progress bars, stage transitions, and drawer switches render deterministically without shimmer, pulse, or slide animations.

### 6.3 Security & Privacy (`SEC`)
- [ ] **SEC-01 (Incremental / Scope-Staged OAuth Consent):** Base playback login NEVER requests playlist/library write scopes (`playlist-modify-*`, `user-library-modify`, `youtube` write). Write scopes are requested just-in-time via system browser PKCE (`S256`, literal `127.0.0.1:<port>/callback`, constant-time `state` check before `?error=`, single-use replay rejection) behind an explicit pre-consent scope-diff card.
- [ ] **SEC-02 (Isolated & Optional Ephemeral Transfer Credentials):** Transfer-only tokens live in distinct keyring namespaces (`transfer:<provider>:<account>`) wrapped in `SecretString` with zeroize-on-drop, or in RAM-only session memory (default option for one-time migrations) that wipes immediately upon job completion or window close. Zero tokens in SQLite, JSON journals, or logs.
- [ ] **SEC-03 (CSV Formula Injection Defense):** CSV export defaults to Formula-Safe neutralization (escaping leading `=`, `+`, `-`, `@`, `\t`, `\r` even after leading whitespace) with a visible explanation banner; opting into Raw CSV requires an explicit user toggle with spreadsheet-execution warning. Canonical JSON is recommended for lossless round-trip backup.
- [ ] **SEC-04 (User-Owned Export vs. App-Managed Temp Journal Separation):**
  - User-owned exports write atomically (`<dest>.zerolog.tmp` -> `sync_all` -> `rename`) exclusively to user-selected paths and are **never** deleted by Disconnect or cache purges.
  - App-managed temp transfer journals reside solely in app-private storage (`0o600` Unix perms / Windows `%LOCALAPPDATA%`), store zero tokens, enforce strict metadata TTL (`<= 24h` for Spotify-originated transient match caches, `<= 7d` max), expose a 1-click **"Purge Transfer Journals"** action, and auto-purge completely on provider `Disconnect` or HTTP `401`.
- [ ] **SEC-05 (Safe Non-Destructive Defaults & Separate Replace Confirmation):** New playlists default to **Private** (`public: false` / `privacyStatus: "private"`). Target collision defaults to **Create New** or **Append Deduplicated** — NEVER silent overwrite. Selecting **Replace Existing Playlist** requires a separate `Order::Foreground` confirmation modal showing exact track-removal count plus a 1-click **"Export Safety Backup (JSON) First"** button before unlocking execution.
- [ ] **SEC-06 (Untrusted Import Hardening):** M3U8/JSON/CSV/Takeout ZIP parsers enforce streaming bounds, reject NUL bytes, path traversal (`..`), UNC paths, zip-slip symlinks, zip bombs (compression ratio & uncompressed size caps), and SSRF targets (`crates/core/src/playlist_io.rs`).

### 6.4 Provider Compliance & Product Separation (`CMP`)
- [ ] **CMP-01 (Compile-Time Single-Streaming Isolation):** `ZeroLog Music S` (`app-music-s`) and `ZeroLog Music Y` (`app-music-y`) fail to compile (`compile_error!`) if both streaming backends are enabled. `TransferAdapter` types cannot instantiate `PlaybackLease`, `PlaybackSource`, or `AudioEngine` streams.
- [ ] **CMP-02 (Spotify Policy III.9 / III.5 / III.11 / III.13 / III.14):** Spotify transfers are strictly user-initiated personal/playlist metadata portability (III.9), restricted to user-owned/collaborative playlists, with zero audio analysis/benchmarking (III.13) and zero ML/AI training or model ingestion on Spotify data (III.14).
- [ ] **CMP-03 (Spotify February 2026 Endpoint Contract):** Spotify transfer read/write uses `GET/POST/PUT/DELETE /v1/playlists/{id}/items` (`items.item`), `PUT/DELETE /v1/me/library` (`?uris=...`), and `GET /v1/me/library/contains` — handling omitted `items` on non-owned/editorial playlists gracefully with clear `"Read-Restricted (Non-Owned Playlist)"` UI status rather than silent empty exports.
- [ ] **CMP-04 (YouTube Data Portability API vs. Data API v3 Quota Honesty):** UI clearly distinguishes offline **Google Takeout ZIP** (zero quota), **Data Portability API** (bulk outbound export only, region/enrollment-gated), and **YouTube Data API v3** (`10,000` default units/day; `50` units/write; `100` `search.list` calls/day). Pre-flight displays exact estimated unit cost and supports checkpointed pause/resume across midnight Pacific resets.
- [ ] **CMP-05 (Liked Songs Integrity):** Never silently fakes Liked Songs as an ordinary playlist. Converting Liked Songs into a playlist copy requires an explicit, unchecked-by-default opt-in clearly stating that it creates a regular private playlist rather than mutating native Likes.

### 6.5 Deterministic Matching `>= 99%` Precision (`MATCH`)
- [ ] **MATCH-01 (Tiered Deterministic Pipeline — Zero ML):**
  - **Tier 0 (`Exact`):** Canonical provider ID or ISO 3901 ISRC match with duration sanity check (`|Δdur| <= 15 s`).
  - **Tier 1 (`High Confidence`):** NFKC + diacritic-normalized exact Title + Primary Artist + version/qualifier parity (studio vs. `Live`, `Remix`, `Acoustic`, `Karaoke`, `Instrumental`, `Cover`, `Sped Up`, `Slowed` MUST NOT cross-match) + duration delta (`<= 4 s`, or `<= 6 s` for verified `- Topic` / Official Artist Channel).
  - **Tier 2 (`Needs Review`):** Ambiguous candidates NEVER auto-commit; surfaced with top-3 selectable candidates (default: skip unless user accepts).
  - **Tier 3 (`Unmatched`):** Preserved losslessly in an exportable post-transfer Unmatched Report (JSON/CSV).
- [ ] **MATCH-02 (CI Golden Corpus Gate):** Automated test suite of `>= 1,000` labeled real-world pairs (including Unicode/CJK, symbol titles `+`/`=`/`-`, featured artists, remasters, live/remix/karaoke traps, YouTube `- Topic` vs. music videos) verifies **`auto_match_precision >= 0.990`** (`false_positive_rate <= 0.010`).

### 6.6 Idempotent Recovery (`REC`)
- [ ] **REC-01 (Crash & Quota-Reset Resumability):** Every job writes transactional pre/post-batch checkpoints with deterministic per-item idempotency keys (`job_id + playlist_idx + item_idx + target_id`).
- [ ] **REC-02 (Zero-Duplicate Guarantee):** Resuming after `SIGKILL`, network drop, HTTP `429 Retry-After`, or YouTube `quotaExceeded` reconciles target playlist snapshot (`snapshot_id` / `playlistItems.list`) before writing and produces **`0` duplicate entries** in automated fault-injection tests.

### 6.7 Native Rust Performance (`PERF`)
- [ ] **PERF-01 (`0 ms` Startup Regression):** `TransferWorkbenchState` is lazily allocated (`Option<Box<...>> = None` at boot). Cold & warm startup benchmarks (`benchmarks/schema-v2.json`) show statistically zero regression (`<= 0 ms` delta within 95% CI) and `0` extra startup threads/network calls.
- [ ] **PERF-02 (100k Virtualized Review `< 1 ms` CPU Frame):** All preview, match-review, and log tables render via `egui::ScrollArea::vertical().show_rows` over `Arc<[TransferItem]>` + cached filter index `Vec<usize>` (zero per-frame track cloning, `< 1 ms` UI layout/tessellation at `100,000` tracks).
- [ ] **PERF-03 (`<= 100 ms` Progress Updates & `0 Hz` Idle):** Active transfer progress updates within `<= 100 ms` via coalesced snapshots (`<= 10 Hz` ceiling) without ever spinning at 60/144 FPS; pausing, completing, minimizing, or idling immediately returns `RepaintPolicy` to `RepaintDecision::Wait` (`0 Hz`, `idle_repaint_count == 0`).
- [ ] **PERF-04 (Non-Blocking Playback Isolation):** Transfer parsing, matching, and HTTP I/O execute on bounded background threads (`<= min(2, cores-1)` CPU workers) completely decoupled from UI and `nmp-desktop-audio` / `SpscRingBuffer`. Verified `0` audio underruns during concurrent 100k local export/import and simulated cloud transfer.

---

## 7. Council Scores Out of 10 & Governance Verdict

### 7.1 Synthesized Design & Addendum Architecture Verdict

| Council Perspective | Architecture Score | Verdict | Key Condition / Caveat |
| --- | ---: | :---: | --- |
| **Product Design, UX & Accessibility** | **`9.5 / 10`** | **APPROVED** | Enforce `show_rows` directly in `CentralPanel` (never nested inside `show_foreground_modal`'s outer `ScrollArea`) and verify `1.50x` font-scale layout at `1280x800`. |
| **Security & Privacy** | **`9.6 / 10`** | **APPROVED** | Enforce isolated `transfer:*` token namespaces / RAM-only default, formula-safe CSV default, `0o600` temp journals with `<= 24h` Spotify TTL, and 2-step Replace confirmation modal. |
| **Provider Compliance & Product Separation** | **`9.2 / 10`** | **APPROVED (WITH G4 GATE)** | Offline file portability (`JSON`/`CSV`/`M3U8`/`Takeout`) is unblocked; live Spotify <-> YouTube API transfers remain explicitly bound by **Gate G4** (Spotify Extended Quota / III.5 clarity & Google OAuth verification / Data API v3 quota honesty). |
| **Native Rust Performance & Reliability** | **`9.5 / 10`** | **APPROVED** | Enforce lazy `Option<Box<TransferWorkbenchState>>`, `<= 100 ms` coalesced repaints returning to `0 Hz` idle, `>= 99%` golden precision CI gate, and `SIGKILL` idempotency tests. |
| **Composite Addendum Architecture Score** | **`9.45 / 10`** | **APPROVED FOR IMPLEMENTATION** | **All 24 Mandatory Acceptance Checklist invariants (`UX-01`..`PERF-04`) are hard release gates.** |

### 7.2 Current Codebase (`feat/compliance-security-v021`) Transfer Readiness Score
- **Current Repository Transfer Implementation Readiness:** **`2.5 / 10` (`NOT YET IMPLEMENTED — READY TO BUILD`)**
  - *Credit (`2.5`):* Existing Concept A design system (`theme.rs`), `ScrollArea::show_rows` virtualization patterns (`ui_desktop.rs`), OS Keyring + `SecretString` + strict PKCE callback validation (`nmp-auth`, `connectors.rs`), M3U/PLS + SSRF/path guards (`playlist_io.rs`), and `0 Hz` `RepaintPolicy` (`nmp-gpu`).
  - *Remaining Work (`7.5`):* Create `crates/transfer` (canonical JSON, formula-safe CSV, M3U8, hardened Takeout ZIP, deterministic `>= 99%` matcher + 1,000-pair golden corpus, idempotent journal engine); split compile-time `app-music-s` / `app-music-y` profiles with `TransferAdapter` isolation; migrate Spotify endpoints to Feb 2026 `/items` & `/me/library`; add `transfer:*` token namespacing & coalesced `RepaintPolicy` hook; build the lazy-initialized Split-Pane Swiss Console Transfer Workbench + unified `Queue | Transfer` drawer mode.
