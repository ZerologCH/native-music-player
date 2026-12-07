# ZeroLog Native Music Player — Design Specification (`DESIGN.md`)

**Native UI Stack:** Rust + `egui` 0.31.1 / `eframe` + `wgpu` 24.0 (`crates/ui`)  
**Web Showcase Alignment:** ZeroLog Public Good Design System (`https://converter.zerolog.ch/`, `web/src/styles/tokens.css`)  
**Accessibility Target:** WCAG 2.2 AA (Light & Dark modes)  
**Localization:** English (`en`) and Swiss German (`de-CH`, using `ss` and standard umlauts `ä/ö/ü`)

---

## 1. Visual Identity & Design Principles

1. **Independent Identity, Zero Brand Cloning:** The three switchable layouts (`Library`, `Discovery`, `Classic`) take structural workflow inspiration from Spotify, YouTube Music, and VLC, respectively, while maintaining a restrained, independent visual identity. Pixel-accurate clones and third-party logos as application branding are prohibited.
2. **Mandatory Provider Attribution:** Where a provider's policy requires explicit attribution or backlinks (`PolicyGate::requires_attribution`), cover artwork, metadata labels, and verified `https://` backlinks remain clearly visible and unaltered.
3. **Zero Emojis & Zero Marketing Fluff:** Neither the native desktop UI, the web showcase, nor documentation uses emojis, promotional banners, hero gradients, glow effects, or decorative badges.
4. **Radical Honesty in Controls:** Playback buttons, queue actions, and DSP controls reflect real verified `CapabilitySet` and `PolicyGate` flags. No button may imply full native playback when a provider is `RemoteControl`, `Preview`, `ExternalLink`, or `Blocked`.
5. **Minimal Motion by Default:** Transitions are crisp and restrained; continuous idle animations are disabled to preserve the `0 FPS` idle GPU budget and respect OS reduced-motion preferences.

---

## 2. Shared `AppViewModel` Architecture (Zero Logic Duplication)

All three layouts render from a single unified `AppViewModel` defined in `crates/ui` (`nmp-ui`). Layout modules are pure rendering projections with zero duplicated business logic, zero direct audio/network/SQLite calls, and zero raw tokens or stream URLs.

```text
                    +-------------------------------+
                    |         AppViewModel          |
                    |  - layout_mode: LayoutMode    |
                    |  - theme: ThemePreference     |
                    |  - density: UiDensity         |
                    |  - font_scale: f32            |
                    |  - active_provider/account    |
                    |  - search_query / sort / sel  |
                    |  - virtualized track slice    |
                    |  - queue + playback snapshot  |
                    |  - provider badges & gates    |
                    |  - gpu_diagnostics            |
                    +---------------+---------------+
                                    |
                   render_app(ctx, &mut vm) -> Vec<UiAction>
                                    |
          +-------------------------+-------------------------+
          v                         v                         v
+-------------------+     +-------------------+     +-------------------+
|  LayoutMode::     |     |  LayoutMode::     |     |  LayoutMode::     |
|     Library       |     |    Discovery      |     |     Classic       |
| (Spotify-inspired)|     |(YouTube-inspired) |     |  (VLC-inspired)   |
+-------------------+     +-------------------+     +-------------------+
```

### Non-Negotiable Layout-Switch Invariants

Switching `LayoutMode` via `Settings > Appearance > Layout` or keyboard shortcut (`Ctrl+1`, `Ctrl+2`, `Ctrl+3`, `Ctrl+L`) MUST preserve:
- Active playback state and audio output (zero pause, zero stutter, zero timeline position jump).
- Complete `Queue` order, active track index, shuffle state, and repeat mode.
- Connected accounts and active `ProviderId` / `AccountId` (layout preference and active provider are independent persisted settings).
- Active search query string, selected row(s), and scroll anchor (where structurally applicable).
- Idle render-on-demand cadence (no extra continuous render loop started on switch).

---

## 3. Specification of the Three Native Layouts

### 3.1 `Library` Layout (Default, Spotify-Inspired)

Optimized for personal collection browsing, playlist management, and fast keyboard/mouse navigation.

```text
+------------------------------------------------------------------------------+
| [Sidebar 220px]     | [Main Workspace]                        | [Queue 260px]|
|                     |  ( Search tracks, artists, albums... )  |  Up Next     |
|  Provider: [Local v]|                                         |  1. Track A  |
|  Status: Native     |  Quick Access                           |  2. Track B  |
|  -----------------  |  +----------+ +----------+ +----------+ |  3. Track C  |
|  Home               |  | Liked    | | Recent   | | Playlist | |              |
|  Search             |  +----------+ +----------+ +----------+ |  [Clear]     |
|  Liked Songs        |                                         |              |
|  Library            |  #  Title        Artist    Album   Time |              |
|  Playlists          |  1  Track One    Artist A  LP 1    4:11 |              |
|  Local              |  2  Track Two    Artist B  LP 2    3:50 |              |
|  -----------------  |  3  Track Three  Artist C  LP 3    3:24 |              |
|  Accounts           |  (virtualized 10,000+ rows)             |              |
|  Settings           |                                         |              |
+------------------------------------------------------------------------------+
| [Cover] Title - Artist [Native Audio] | Shuf Prev [Play] Next Rep | Vol EQ Q |
|                                       | 01:42 =====--------- 04:11           |
+------------------------------------------------------------------------------+
```

- **Left Sidebar (Resizable, `sidebar_width` persisted):** Provider selector with live `AccountStatus` indicator, primary sections (`Home`, `Search`, `Liked Songs`, `Library`, `Playlists`, `Local`), divider, and system links (`Accounts`, `Settings`, `Diagnostics`).
- **Center Workspace:** Rounded search bar, compact quick-access collection cards (`Liked Songs`, `Recently Played`, pinned playlists), and the virtualized sortable track table.
- **Right Panel (Collapsible, `show_queue` persisted):** Active `Queue` with drag/keyboard reordering, `Play Next`, `Remove`, `Clear Queue`, and explicit single-provider policy notice when multi-service mixing is prohibited.
- **Bottom Fixed Transport Bar:** Cover thumbnail + track title/artist + `PlaybackBackend` badge (left); Shuffle, Previous, Play/Pause, Next, Repeat + seek scrubber with tabular timestamps (center); Queue toggle, 10-Band EQ shortcut (disabled with reason if DSP disallowed), Volume/Mute slider, and active output device tooltip (right).

### 3.2 `Discovery` Layout (YouTube-Inspired)

Optimized for visual catalog exploration, album/playlist shelves, and search-first navigation.

```text
+------------------------------------------------------------------------------+
| [Rail 160px] | [Top Search Bar: Search songs, artists, albums...         ]   |
|              +-----------------------------------------------+---------------+
| Provider [v] |  Listen Again / Albums / Playlists            | [Up Next]     |
|              |  +--------+ +--------+ +--------+ +--------+  |  01 Track A   |
| Home         |  | [Art]  | | [Art]  | | [Art]  | | [Art]  |  |  02 Track B   |
| Explore      |  | Album1 | | Album2 | | Album3 | | Album4 |  |  03 Track C   |
| Library      |  +--------+ +--------+ +--------+ +--------+  |               |
| Playlists    |                                               |  [Policy:     |
| ------------ |  Tracks (Virtualized List)                    |   Single-Svc] |
| Accounts     |  #  [Art] Title / Artist             Time     |               |
| Settings     |  1  [img] Track One - Artist A       4:11     |               |
|              |  2  [img] Track Two - Artist B       3:50     |               |
+------------------------------------------------------------------------------+
| [Cover] Title - Artist [Backend Badge] | Prev [Play] Next | 1:42 ===-- 4:11  |
+------------------------------------------------------------------------------+
```

- **Left Compact Navigation Rail:** Narrow collapsible rail with `Home`, `Explore`, `Library`, `Playlists`, provider switcher, `Accounts`, and `Settings`.
- **Top Search Header:** Prominent search bar across the workspace top; local/cached providers filter instantaneously, whereas remote API providers submit on `Enter` or debounced trigger to respect upstream rate limits.
- **Center Workspace:** Responsive album/playlist card grid above a virtualized track list.
- **Reserved Visible Player Surface:** If an approved visible official player (e.g., an explicitly approved YouTube official embed in a future phase) is active, the `Discovery` workspace reserves a clearly visible, unobstructed media region in accordance with provider visibility policies. No hidden or clipped playback frames are permitted.
- **Right Up-Next Drawer & Bottom Transport Bar:** Bound to the exact same `AppViewModel` queue and transport state as `Library`.

### 3.3 `Classic` Layout (VLC-Inspired)

Optimized for maximum tabular density, keyboard efficiency, and low visual overhead.

```text
+------------------------------------------------------------------------------+
| File   Playback   Audio   View   Settings                                    |
+------------------+-----------------------------------------------------------+
| Sources          | [Filter / Search tracks...]                       [Play]  |
|  Local           +-----------------------------------------------------------+
|  Internet Radio  | #   Title             Artist      Album    Codec   Time   |
|  Self-Hosted     | 1   Track One         Artist A    LP 1     FLAC    4:11   |
|  Playlists       | 2   Track Two         Artist B    LP 2     MP3     3:50   |
|  Queue           | 3   Track Three       Artist C    LP 3     AAC     3:24   |
|  Accounts        | 4   Track Four        Artist D    LP 4     VORBIS  6:26   |
+------------------+-----------------------------------------------------------+
| [Cover] Title - Artist   01:22 =======--------- 04:11   | Vol [====-]  Mute  |
|   Shuf  Prev  [Play/Pause]  Stop  Next  Rep             | wgpu: iGPU | 44.1k |
+------------------------------------------------------------------------------+
```

- **Top Menu Bar:** Native-style desktop menus (`File`: Open Files/Folder, Import M3U/M3U8/PLS, Exit; `Playback`: Play/Pause, Stop, Prev/Next, Shuffle, Repeat; `Audio`: Output Device, 10-Band Equalizer, ReplayGain; `View`: Switch Layout, Toggle Queue, Toggle Cover Column, Density; `Settings`: Preferences, Accounts, GPU Diagnostics).
- **No Hero Cards:** Album card shelves are hidden so the sortable, virtualized track table fills the entire main viewport.
- **Technical Metadata Columns:** Optional columns for codec (`FLAC`, `MP3`, `AAC`, `VORBIS`, `WAV`), sample rate, and bitrate alongside `#`, `Title`, `Artist`, `Album`, and `Duration`.
- **Footer Status Strip:** Concise hardware and policy readout (`wgpu` adapter type, `PlaybackBackend` mode, audio sample rate, DSP active/bypassed).

### Future Layout Roadmap

An optional fourth album-centric layout (Apple-inspired) may be added in a future release using the same `AppViewModel` contract without duplicating business logic or cloning third-party branding.

---

## 4. Theme System, Density, Typography & Accessibility

### 4.1 Theme Modes (`ThemePreference`)

All three layouts support `System` (default, follows OS dark/light preference), `Dark`, and `Light`. Color roles in `egui::Visuals` align directly with ZeroLog's design token palette (`web/src/styles/tokens.css`):

| Semantic Role | Dark Mode (`#0D0D10` base) | Light Mode (`#FFFFFF` base) | Usage |
|---|---|---|---|
| Window Background (`--bg`) | `#0D0D10` | `#FFFFFF` | Main viewport, sidebar base |
| Elevated Surface (`--card`) | `#141417` | `#FAFAFA` | Transport bar, cards, drawers, modals |
| Input / Control Surface (`--input`) | `#111114` | `#FFFFFF` | Search box, dropdowns, filter fields |
| Hairline Border (`--border`) | `#303036` | `#E4E4E7` | 1 px panel dividers, table gridlines |
| Hover Fill (`--hover`) | `#202024` | `#F4F4F5` | Table row hover, secondary button hover |
| Primary Text (`--fg`) | `#FAFAFA` | `#09090B` | Track titles, primary labels, active tabs |
| Secondary / Muted Text (`--muted-fg`) | `#A1A1AA` | `#71717A` | Artist/album metadata, timestamps, hints |
| Primary Accent (`--accent`) | `#633BFF` | `#633BFF` | Primary actions, active scrubber fill, focus ring |
| Accent Hover (`--accent-hover`) | `#734FFF` | `#532BE8` | Hovered primary action buttons |
| Accent Text (`--accent-ink`) | `#A491FF` | `#532BE8` | Active navigation links, inline accent text |
| Status OK (`--status-ok`) | `#34D399` | `#065F46` | `NativeAuthorized`, `Connected` |
| Status Warning (`--status-warn`) | `#FBBF24` | `#92400E` | `Preview`, `ExternalLink`, `NeedsRefresh`, `Restricted` |
| Status Error (`--status-error`) | `#F87171` | `#B91C1C` | `Blocked`, playback/network errors |
| Status Info (`--status-info`) | `#A491FF` | `#532BE8` | `OfficialSdk`, `RemoteControl` |

### 4.2 Density (`UiDensity`) & Scalable Typography (`font_scale`)

| Parameter | `Comfortable` (Default) | `Compact` | Notes |
|---|---|---|---|
| Track list row height | `40 px` (at `1.0x`) | `28 px` (at `1.0x`) | Scaled linearly with `font_scale` |
| Section padding | `14 px` | `8 px` | Reduced chrome in `Classic` |
| Minimum interactive button hit target | `36 x 36 px` | `28 x 28 px` | Meets pointer ergonomics |
| Base body font size | `14 px` | `13 px` | User-scalable `0.85x` to `1.50x` |

- **DPI Scaling:** Composes `AppSettings::font_scale` cleanly with OS display scaling (`100%`, `150%`, `200%`). All layouts are verified at `100%`, `150%`, and `200%` DPI without clipped labels or overlapping transport controls.
- **Tabular Figures:** Track indices (`#`), durations (`04:11`), seek readouts (`01:42 / 04:11`), sample rates (`44.1 kHz`), and bitrates (`320 kbps`) use monospaced/tabular alignment to prevent horizontal jitter during playback.

### 4.3 Keyboard Navigation & WCAG 2.2 AA Compliance

- **Contrast Ratios (WCAG 2.2 AA):**
  - Primary text: `#09090B` on `#FFFFFF` (`19.9:1`), `#FAFAFA` on `#0D0D10` (`18.7:1`) — exceeds `4.5:1`.
  - Secondary muted text: `#71717A` on `#FFFFFF` (`4.8:1`), `#A1A1AA` on `#141417` (`7.4:1`) — exceeds `4.5:1`.
  - Accent text: `#532BE8` on `#FFFFFF` (`7.4:1`), `#A491FF` on `#0D0D10` (`7.6:1`) — exceeds `4.5:1`.
  - Status badges pair icon/glyph + explicit text label + bordered surface tint; color is never the sole indicator of state.
- **Focus Visibility:** Every keyboard-focusable control renders an unobstructed focus ring (`2–3 px` accent outline).
- **Screen Readers:** `eframe` is compiled with the `accesskit` feature enabled for Windows UI Automation and Linux AT-SPI accessibility trees.
- **Standard Keyboard Shortcuts:**

| Shortcut | Action |
|---|---|
| `Space` | Toggle Play / Pause (when text input is not focused) |
| `Enter` | Play selected track / activate focused control |
| `Arrow Up` / `Arrow Down` | Move track list or menu selection |
| `Arrow Left` / `Arrow Right` | Seek `-5 s` / `+5 s` (when `CapabilitySet::seek == true`) |
| `Ctrl+Arrow Up` / `Ctrl+Arrow Down` | Increase / decrease volume by 5% |
| `M` | Toggle mute |
| `Ctrl+F` | Focus search input |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Switch to `Library` / `Discovery` / `Classic` layout |
| `Ctrl+L` | Cycle `LayoutMode` |
| `Ctrl+Shift+Q` | Toggle right Queue panel |
| `Escape` | Clear search focus / close active modal |

---

## 5. Virtualized 10,000-Track List Architecture

Large local and self-hosted libraries (10,000+ tracks) must scroll smoothly without exhausting RAM or triggering unnecessary GPU work:

1. **Row Virtualization:** Uses `egui::ScrollArea::vertical().show_rows(ui, row_height, visible_count, |ui, row_range| ...)` so only rows intersecting the viewport (`~25–45` rows) are laid out and tessellated per frame (`O(visible_rows)`).
2. **Pre-Indexed Filtering & Sorting:** Search filtering and column sorting operate on a cached index vector (`Vec<usize>`) recomputed only when the search query, sort column, or backing library changes — never per rendered frame. Target: `< 100 ms` p95 search latency on 10,000 local tracks.
3. **Asynchronous Artwork Loading:** Visible rows request cover textures lazily from `nmp-gpu::TextureCache`. Decoding happens on bounded background workers; uncached rows show a deterministic neutral frame placeholder without blocking scroll physics.
4. **Selection & Scroll Persistence:** Active row selection and vertical scroll offset are stored in `AppViewModel` and carried over seamlessly across `LayoutMode` switches.

---

## 6. Honest Provider Status & Account UI

### 6.1 Playback Backend Badges (`PlaybackBackend`)

Every track source, active provider header, and transport bar displays an explicit, unambiguous backend badge:

| `PlaybackBackend` | UI Badge Label | Visual Tone | User-Facing Meaning & Control Rules |
|---|---|---|---|
| `NativeAuthorized` | `Native Audio` | OK (Green) | Direct native Rust decode/playback (Symphonia + CPAL). Full transport controls and policy-permitted DSP/EQ enabled. |
| `OfficialSdk` | `Official SDK` | Info (Violet) | Authorized playback via isolated official provider SDK host (only after written approval). Native DSP/EQ disabled with explanation. |
| `RemoteControl` | `Remote Control` | Info (Violet) | Controls an external official client/device (e.g., Spotify Connect). Never labeled as native audio; displays active device name or prompts to open the official client. |
| `Preview` | `Preview Only` | Warn (Amber) | Time-limited preview stream (e.g., 30 s) with explicit duration badge. Never represented as full-track playback. |
| `ExternalLink` | `External Link` | Warn (Amber) | Catalog/metadata view only; action button explicitly reads `Open in Browser` (`https://` handoff via `open_external_https_url`). |
| `Unavailable` / `Blocked` | `Blocked / Roadmap` | Error (Red) | Provider or playback path unavailable due to missing public API, closed registration, or pending written approval. Play controls disabled; displays blocking reason and ADR reference. |

### 6.2 Accounts Management View (`AccountStatus`)

The `Accounts` view manages multiple authorized accounts across providers with strict visual and data separation:
- **Status Badges:** `Disconnected`, `Connected` (with `display_name`), `Needs Refresh` (with expiry reason), `Restricted` (e.g., subscription/region/quota limit), `Blocked` (with reason + ADR reference).
- **Per-Provider Controls:** `Connect` (OAuth PKCE in system browser or self-hosted server URL + token), `Reconnect / Refresh`, `Disconnect`, `Clear Cache`.
- **Transparency Disclosures:** Each provider card lists granted OAuth scopes/permissions, subscription requirements, DSP/cache policy limits, and privacy notice (confirming no passwords are stored and Disconnect purges tokens + provider-partitioned SQLite/cache data).
- **Provider Switching Safety:** Switching providers never triggers automatic playback and never silently falls back to another provider if a track is unavailable.

---

## 7. ZeroLog Public Good Web Showcase Alignment (`converter.zerolog.ch`)

The companion static web showcase (`web/`) presents the project overview, architecture, interactive layout preview (clearly labeled as preview/mock data with zero fake streaming), honest provider support matrix, and release downloads. It follows the exact visual and security architecture of `https://converter.zerolog.ch/`:

### 7.1 Exact Token Parity (`web/src/styles/tokens.css`)

- **Color Tokens:** Identical Light (`:root`, `[data-theme='light']`) and Dark (`.dark`, `[data-theme='dark']`) variables (`--bg`, `--card`, `--input`, `--border`, `--fg`, `--muted-fg`, `--accent: #633BFF`, `--accent-hover`, `--accent-ink`, `--hover`, `--status-ok/warn/error/info`, `--shadow-sm/md`, `--focus-ring`).
- **Self-Hosted Inter Typography:** `Inter` weights `400`, `500`, `600`, `700` (Latin + Latin-Ext `.woff2` served locally from `/assets/`). Zero Google Fonts or external CDN requests; strict Content Security Policy (`default-src 'none'`).
- **Monospace Stack:** `ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, 'Liberation Mono', 'Courier New', monospace` for crate graphs, Cargo commands, and diagnostics examples.

### 7.2 Zero-Flash Light/Dark Theme Initialization (`web/public/theme-init.js`)

A synchronous `<script src="/theme-init.js"></script>` executes in `<head>` before first paint:
1. Reads `window.localStorage.getItem('zl-theme')` (`'light'` or `'dark'`).
2. Falls back to `window.matchMedia('(prefers-color-scheme: dark)').matches` when unset.
3. Synchronously applies both `document.documentElement.classList.toggle('dark', isDark)` and `data-theme="dark|light"` to eliminate any white/dark flash on load.

### 7.3 Showcase Layout, Assets & Localization

- **Header:** `80 px` height with `1 px` bottom `--border`. Left: official ZeroLog mark (`zerolog-klein.webp` / `zerolog.webp`) + vertical separator + `Native Music Player`. Center: section links (`Overview`, `Layouts`, `Support Matrix`, `Architecture`, `Downloads`). Right: Theme toggle (`zl-theme`) and Language toggle (`EN` / `DE`, persisted in `localStorage['zl-lang']`).
- **Hero Section:** Centered `H1` (`36–40 px` bold) + single concise muted subtitle (`18 px`). No hero card, no gradients, no glow effects, no marketing badges.
- **Primary Content Containers:** Clean bordered cards (`max-width: 1280px`, `rounded-2xl`, `1 px` `--border`), responsive stacking down to `390x844` mobile viewports with zero horizontal overflow.
- **Icons & Motion:** Lucide icons only (zero emojis); `@media (prefers-reduced-motion: reduce)` disables CSS transitions.
- **Swiss-German Localization (`de-CH`):** Uses `ss` consistently (never sharp-s / Eszett) and real umlauts (`ä`, `ö`, `ü`; never ASCII `ae/oe/ue` transliterations).
