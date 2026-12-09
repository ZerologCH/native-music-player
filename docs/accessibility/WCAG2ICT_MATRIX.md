# ZeroLog Music — WCAG 2.2 Level AA Conformance Matrix via W3C WCAG2ICT (`docs/accessibility/WCAG2ICT_MATRIX.md`)

**Date:** 2026-12-09  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GiB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gate:** **Gate A6** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md)) · Coupled Master / Transfer Gates: **G2** ([`docs/RELEASE_GATES.md`](../RELEASE_GATES.md)), **T3** ([`docs/transfer/RELEASE_GATES.md`](../transfer/RELEASE_GATES.md))  
**Normative Standards:**
- W3C Web Content Accessibility Guidelines (WCAG) 2.2: <https://www.w3.org/TR/WCAG22/>
- W3C Guidance on Applying WCAG 2.2 to Non-Web Information and Communications Technologies (WCAG2ICT): <https://www.w3.org/TR/wcag2ict-22/>

> ### Honesty & Current Verification Status Banner (Gate A6)
> - **Overall Gate A6 Status:** **`IN_PROGRESS`** *(Desktop `MAX_FONT_SCALE = 2.00` (`200%`), Concept A Dark/Light/High-Contrast palettes verified by automated WCAG AA/AAA unit tests, SC 1.4.11 `>= 3.0:1` standard borders, SC 1.4.6 `>= 7.0:1` Dark/Light HC tokens, SC 2.1.4 single-character shortcut disable toggle + focus-safe `Space` & `Ctrl+Up/Down` volume, `crates/ui` Concept A convergence, `AccessKit`, and Android `48 dp` touch targets are implemented; virtualized 100k AccessKit `positionInSet`/`sizeOfSet` + live-region wiring and OS reduced-motion auto-detection remain open; all manual Assistive Technology sessions on Windows Narrator/NVDA, macOS VoiceOver, Linux Orca, and Android TalkBack remain **`PENDING MANUAL HARDWARE TEST`** — NEVER `PASS` on a headless CI server!)*
> - **Implemented Controls Verified Against Source & Automated Unit Tests (2026-12-09):**
>   - **200% Text Scaling (`SC 1.4.4` — Code Implemented; Visual Reflow Pending Manual Test):** `apps/desktop/src/theme.rs` enforces **`MAX_FONT_SCALE = 2.00` (`200%`)**, matching `crates/ui/src/theme.rs` and `crates/music-sdk/src/accessibility.rs`; Settings exposes presets `85% / 100% / 125% / 150% / 175% / 200%`, unit-tested at `2.00x`. Physical `1024x600 @ 200%` and `1920x1080 @ 200%` non-clipping visual verification remains **`PENDING MANUAL HARDWARE TEST`** ([`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md)).
>   - **Standard-Theme Control Border Contrast (`SC 1.4.11` — CLOSED IN CODE):** `apps/desktop/src/theme.rs` strengthened `DARK_BORDER = #6E788C` (`4.00:1` on `surface_1 #15181F`, `3.67:1` on `surface_2 #1C2029`) and `LIGHT_BORDER = #768092` (`3.98:1` on `surface_1 #FFFFFF`, `3.42:1` on `surface_2 #EBEEF3`), mathematically verified `>= 3.0:1` by `theme::tests::standard_dark_and_light_interactive_borders_meet_wcag_sc_1_4_11_3_0`.
>   - **Dark & Light High-Contrast AAA Tokens (`SC 1.4.6` — CLOSED IN CODE):** Dark HC (`border #9EB0CF` `8.61:1`/`7.61:1`, `accent_discovery #84ACFF` `8.39:1`/`7.42:1`) and Light HC (`danger #8C0D0D` `8.21:1` on `#FDE8E8`, `warning #6B3900` `8.61:1` on `#FEF3D8`, `accent_library`/`success #054E40` `9.68:1`/`7.80:1`, `accent_discovery #153D9E` `9.58:1`/`7.72:1`, `accent_classic #633400` `10.39:1`/`8.37:1`) all meet **`>= 7.0:1` AAA** across text, status, accent, and border tokens on both `surface_1` and `surface_2`, verified by `theme::tests::high_contrast_dark_and_light_tokens_meet_wcag_aaa_7_0`.
>   - **Concept A Swiss Console Accent Convergence (`crates/ui/src/theme.rs` — CLOSED IN CODE):** Legacy `#1ED760`/`#FF3B30`/`#FF9C40` tokens replaced with Concept A Swiss Console (`#36D6B7`, `#6E9BFF`, `#E8A849` dark; `#0B6B59`, `#1D4BBA`, `#8A4F00` light), verified by `nmp_ui::theme::tests::concept_a_swiss_console_accents_match_desktop_and_pass_wcag_aa`.
>   - **Single-Character Shortcut Disable Toggle & Focus-Safe Keyboard Handling (`SC 2.1.4` / `SC 2.1.1` — CLOSED IN CODE):** `DesktopPrefs::single_char_shortcuts_enabled` (default `true`, persisted in JSON) is exposed in Settings -> `"Barrierefreiheit, Bewegung & Tastatur"` (`"Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q)"`); turning it OFF immediately disables `/`, `M`, `S`, `R`, `Q`. Global `Space` never fires when `ctx.memory(|m| m.focused().is_some())`, plain `Left`/`Right` seek respects widget focus, and global volume moved from plain `ArrowUp`/`ArrowDown` to `Ctrl+ArrowUp`/`Ctrl+ArrowDown` — all verified by `app::tests::wcag_sc_2_1_4_single_char_toggle_and_focus_safe_space_and_ctrl_volume`.
> - **Remaining Audited Code Gaps Blocking Gate A6 `PASS` (Verified Against Source on 2026-12-09):**
>   1. **Virtualized 100k List AccessKit Semantics & Live Regions (`SC 4.1.2`, `SC 4.1.3`):** `ScrollArea::show_rows` virtualizes visible rows efficiently, but explicit AccessKit `positionInSet`/`sizeOfSet`, keyboard row-arrow navigation, and live-region status announcements (track changes, search count, errors) require automated AccessKit tree assertions + manual screen-reader verification.
>   2. **OS Reduced-Motion Auto-Detection (`SC 2.3.3`):** Manual `reduced_motion` toggle is implemented and persisted; automatic initialization from OS reduced-motion APIs (Windows/Linux/macOS) remains pending.
>   3. **Physical Hardware & Assistive Technology Sessions:** All 5 screen-reader/platform sessions (Narrator, NVDA, VoiceOver, Orca, TalkBack) and `1024x600 @ 200%` visual reflow checks remain **`PENDING MANUAL HARDWARE TEST`**.

---

## 1. Platform Accessibility Architecture (AccessKit -> UIA / VoiceOver / AT-SPI2)

ZeroLog Music enables `eframe` with the `accesskit` feature (`Cargo.toml:45`) so custom `egui::Painter` widgets (`apps/desktop/src/widgets.rs`) and standard `egui` controls publish a native OS accessibility tree directly without an embedded browser DOM:

```text
  ZeroLog Music Desktop UI (egui 0.31 + apps/desktop/src/widgets.rs)
    │  Every custom & standard control emits egui::WidgetInfo + AccessKit Node metadata
    │  (role, accessible label, value, checked/selected state, bounds, actions)
    v
  eframe AccessKit Adapter (accesskit_winit)
    ├── Windows 10/11  ──>  UI Automation (UIA)      ──>  Microsoft Narrator, NVDA, JAWS
    ├── macOS          ──>  NSAccessibility          ──>  Apple VoiceOver
    └── Linux          ──>  AT-SPI2 over D-Bus       ──>  GNOME Orca (Wayland & X11)
```

### 1.1 Virtualized 100,000-Track List Accessibility Semantics Contract

Materializing 100,000 offscreen AccessKit nodes simultaneously would violate the 1 GiB RAM budget (Gate `A4`: `<= 60 MiB` loaded). ZeroLog Music therefore defines a strict **Virtualized Accessible List Contract** over `egui::ScrollArea::vertical().show_rows(...)`:

1. **Container Node:** Exposes `Role::List` (or `Role::Table` with `Role::ColumnHeader` for Title, Artist, Album, Duration) with an accessible name (e.g., `"Track list, 100,000 tracks"` or `"Search results, 1,240 tracks"`) and total item count (`size_of_set` / `row_count`).
2. **Visible Row Nodes Only (`O(visible_rows)`):** Only rows inside `row_range` (plus focused/active row if scrolled off-viewport) are emitted into the AccessKit tree per frame, each carrying:
   - `Role::ListItem` / `Role::Row`
   - 1-based `position_in_set` (`row_idx + 1`) and `size_of_set` (`total_rows`) so Narrator/NVDA/VoiceOver/Orca announce `"342 of 100,000"` accurately
   - Concise structured accessible name: `"<Title>, <Artist>, <Album>, <MM:SS>[, Playing][, Liked]"`
   - Explicit `selected` / `current` state and `Action::Focus` + `Action::Click` / `Action::ScrollIntoView`.
3. **Keyboard Traversal Contract:** Once focus enters the track list, `ArrowUp` / `ArrowDown` moves active row focus by 1 row (auto-scrolling the virtualized viewport cleanly), `PageUp` / `PageDown` moves by one visible page, `Home` / `End` jumps to first/last row, `Enter` starts playback, and `Tab` / `Shift+Tab` exits cleanly to the next/previous landmark without trapping focus (`SC 2.1.2`).
4. **Live-Region Announcements (`SC 4.1.3`):** Track changes (when user-initiated), search result counts (debounced `>= 400 ms`), disconnect confirmations, error/rate-limit notices, and transfer job milestones publish via a polite AccessKit live region (`Live::Polite`, or `Live::Assertive` for critical errors).

---

## 2. Verified Contrast Audit (`apps/desktop/src/theme.rs` — Exact sRGB Relative Luminance)

Every ratio below was computed directly from the exact RGB hex values in `apps/desktop/src/theme.rs` using the normative WCAG 2.2 relative-luminance formula $L = 0.2126 R + 0.7152 G + 0.0722 B$ and $(L_1 + 0.05) / (L_2 + 0.05)$:

| Palette Mode | Token Pair (Foreground / Background) | Exact Hex Pair | Calculated Ratio | Target (`>= 4.5:1` AA / `>= 7.0:1` HC AAA / `>= 3.0:1` UI) | Audit Result |
| --- | --- | :---: | ---: | :---: | :---: |
| **Dark Standard** | `text_primary / bg` · `surface_1` · `surface_2` | `#F3F5F8` / `#0E1014`, `#15181F`, `#1C2029` | `17.43:1` · `16.26:1` · `14.93:1` | `>= 4.5:1` (AA) | **`PASS`** *(AAA)* |
| **Dark Standard** | `text_secondary / bg` · `surface_1` · `surface_2` | `#B8C0CC` / `#0E1014`, `#15181F`, `#1C2029` | `10.38:1` · `9.68:1` · `8.89:1` | `>= 4.5:1` (AA) | **`PASS`** *(AAA)* |
| **Dark Standard** | `text_muted / bg` · `surface_1` · `surface_2` | `#8E97A8` / `#0E1014`, `#15181F`, `#1C2029` | `6.48:1` · `6.04:1` · `5.55:1` | `>= 4.5:1` (AA) | **`PASS`** *(AA)* |
| **Dark Standard** | `accent_library` / `accent_discovery` / `accent_classic` on `surface_1` | `#36D6B7`, `#6E9BFF`, `#E8A849` / `#15181F` | `9.69:1` · `6.59:1` · `8.57:1` | `>= 4.5:1` (AA) | **`PASS`** |
| **Dark Standard** | `on_accent` (`#0E1014`) on each accent fill | `#0E1014` / `#36D6B7`, `#6E9BFF`, `#E8A849` | `10.39:1` · `7.07:1` · `9.18:1` | `>= 4.5:1` (AA) | **`PASS`** *(AAA)* |
| **Dark Standard** | `focus_ring / bg` · `surface_2` | `#7AD9F5` / `#0E1014`, `#1C2029` | `11.85:1` · `10.15:1` | `>= 3.0:1` (SC 1.4.11 / 2.4.13) | **`PASS`** *(AAA)* |
| **Dark Standard** | `border / surface_1` · `surface_2` | `#6E788C` / `#15181F`, `#1C2029` | `4.00:1` · `3.67:1` | `>= 3.0:1` (SC 1.4.11 interactive controls) | **`PASS`** *(Unit-tested)* |
| **Dark High-Contrast** | `text_primary` / `text_secondary` / `text_muted` on `surface_1` | `#FFFFFF`, `#E2E8F0`, `#C6D0DF` / `#0E1117` | `18.90:1` · `15.33:1` · `12.14:1` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA)* |
| **Dark High-Contrast** | `danger / danger_bg` · `warning / warning_bg` · `focus_ring / surface_2` | `#FF8A8A/#3B1218` · `#FFCF70/#33240C` · `#9EEBFF/#181E29` | `7.20:1` · `10.31:1` · `12.56:1` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA)* |
| **Dark High-Contrast** | `accent_lib` · `accent_disc` · `accent_cls` on `surface_1` / `surface_2` | `#36D6B7`, `#84ACFF`, `#E8A849` / `#0E1117`, `#181E29` | `10.31/9.12` · `8.39/7.42` · `9.11/8.06` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA)* |
| **Dark High-Contrast** | `border` · `divider` on `surface_1` / `surface_2` | `#9EB0CF`, `#98AACA` / `#0E1117`, `#181E29` | `8.61/7.61` · `8.04/7.11` | `>= 7.0:1` (AAA / SC 1.4.11) | **`PASS`** *(AAA)* |
| **Light Standard** | `text_primary / bg` · `surface_1` · `surface_2` | `#12151C` / `#F5F6F8`, `#FFFFFF`, `#EBEEF3` | `16.89:1` · `18.26:1` · `15.70:1` | `>= 4.5:1` (AA) | **`PASS`** *(AAA)* |
| **Light Standard** | `text_secondary` / `text_muted` on `surface_1` · `surface_2` | `#4B5565`, `#5A6475` / `#FFFFFF`, `#EBEEF3` | `7.54:1` · `6.48:1` · `5.98:1` · `5.14:1` | `>= 4.5:1` (AA) | **`PASS`** *(AA+)* |
| **Light Standard** | `accent_*_text / surface_1` & `on_accent / accent_*` | `#0B6B59`, `#1D4BBA`, `#8A4F00` / `#FFFFFF`; `#FFFFFF` on fills | `6.44:1` · `7.59:1` · `6.56:1`; fills `5.12–6.13:1` | `>= 4.5:1` (AA) | **`PASS`** *(AA+)* |
| **Light Standard** | `focus_ring / bg` · `surface_2` | `#006699` / `#F5F6F8`, `#EBEEF3` | `5.78:1` · `5.37:1` | `>= 3.0:1` (SC 1.4.11 / 2.4.13) | **`PASS`** |
| **Light Standard** | `border / surface_1` · `surface_2` | `#768092` / `#FFFFFF`, `#EBEEF3` | `3.98:1` · `3.42:1` | `>= 3.0:1` (SC 1.4.11 interactive controls) | **`PASS`** *(Unit-tested)* |
| **Light High-Contrast** | `text_primary` / `text_secondary` / `text_muted` on `surface_1` · `surface_2` | `#000000`, `#1E2533`, `#333D4F` / `#FFFFFF`, `#E2E7F0` | `21.00:1` · `15.35:1` · `10.93:1` · `8.81:1` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA)* |
| **Light High-Contrast** | `border / surface_1` · `surface_2` · `focus_ring / surface_2` | `#252E3F/#FFFFFF,#E2E7F0` · `#004578/#E2E7F0` | `13.63:1` · `10.98:1` · `7.97:1` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA)* |
| **Light High-Contrast** | `danger / danger_bg` · `warning / warning_bg` | `#8C0D0D/#FDE8E8` · `#6B3900/#FEF3D8` | `8.21:1` · `8.61:1` *(s2: `7.77` / `7.66`)* | `>= 7.0:1` (AAA) | **`PASS`** *(AAA, unit-tested)* |
| **Light High-Contrast** | `accent_lib` · `accent_disc` · `accent_cls` on `surface_1` / `surface_2` | `#054E40`, `#153D9E`, `#633400` / `#FFFFFF`, `#E2E7F0` | `9.68/7.80` · `9.58/7.72` · `10.39/8.37` | `>= 7.0:1` (AAA) | **`PASS`** *(AAA, unit-tested)* |

---

## 3. Criterion-by-Criterion WCAG 2.2 Level A & AA Matrix (via W3C WCAG2ICT)

Every WCAG 2.2 Level A and Level AA criterion is mapped below with its official WCAG2ICT desktop software applicability (`https://www.w3.org/TR/wcag2ict-22/`):

| SC | Criterion (Level) | WCAG2ICT Desktop Software Guidance | ZeroLog Music Implementation & Verification Requirement | Current Status (2026-12-09) |
| :---: | --- | --- | --- | :---: |
| **1.1.1** | Non-text Content (A) | Applies directly to desktop UI icons, artwork, and visual indicators | Custom painter icons (`widgets.rs::Icon`) and album covers emit accessible labels via `WidgetInfo`; decorative covers marked decorative or paired with adjacent track text. | **`IN_PROGRESS`** *(Pending full AccessKit audit + Manual AT)* |
| **1.2.1–1.2.5** | Time-based Media (A/AA) | Applies to prerecorded/live synchronized media authored by the software | ZeroLog Music is a media player playing user-owned/third-party audio; software UI itself contains no prerecorded instructional audio/video. Visible official YouTube IFrame preserves YouTube's native caption (`CC`) controls unmodified (`controls:1`). | **`NOT APPLICABLE (UI)`** *(Preserves YouTube native captions)* |
| **1.3.1** | Info and Relationships (A) | Applies directly (programmatic structure via OS accessibility API) | Logical landmarks (Sidebar, Search, Main Track Table, Queue Drawer, Transport Bar, Modals), virtualized table row/set semantics via AccessKit. | **`IN_PROGRESS`** *(Pending virtualized table semantics + Manual AT)* |
| **1.3.2** | Meaningful Sequence (A) | Applies directly to reading/navigation order in software | Visual layout order matches programmatic AccessKit tree order across `Library`, `Discovery`, and `Classic` layouts. | **`NOT TESTED`** *(Pending Manual AT)* |
| **1.3.3** | Sensory Characteristics (A) | Applies directly | All actions use explicit text labels/icons (`Play`, `Pause`, `Settings`, `Disconnect`, `Transfer`), never shape/color/position alone. | **`CODE IMPLEMENTED`** *(Pending Manual AT)* |
| **1.3.4** | Orientation (AA) | Applies to desktop windows & resizable aspect ratios | Window adapts cleanly across landscape (`1920x1080`, `1024x600`) and narrow/portrait resize (`min_inner_size = [840, 560]`, responsive drawer collapse). | **`NOT TESTED`** *(Requires desktop visual check)* |
| **1.3.5** | Identify Input Purpose (AA) | Applies to software forms collecting user info (e.g., self-hosted URL/username) | Standard text inputs carry clear labels and accessible hints; OAuth login delegates to the user's system browser (preserving OS autofill & password managers). | **`CODE IMPLEMENTED`** *(Pending Manual AT)* |
| **1.4.1** | Use of Color (A) | Applies directly | Active track, playing status, error/warning states, and `PlaybackDomain` badges pair color with text labels, icons, or borders — never color alone. | **`CODE IMPLEMENTED`** *(Pending visual audit)* |
| **1.4.2** | Audio Control (A) | Applies directly | **`autoplay_on_restart == false`** permanently enforced (`nmp-storage`); zero unprompted autoplay on launch or provider switch; immediate `Space`/Mute/Pause controls. | **`PASS (CODE)`** *(Automated test + Manual check)* |
| **1.4.3** | Contrast (Minimum) (AA) | Applies directly (`>= 4.5:1` normal text, `>= 3.0:1` large text) | Verified mathematically in **Section 2** and automated unit tests: all Standard Dark & Light text tokens in `apps/desktop/src/theme.rs` exceed `5.14:1` (`>= 4.5:1`), all Dark/Light HC tokens exceed `7.0:1` AAA, and `crates/ui/src/theme.rs` accents are converged to Concept A Swiss Console (`>= 4.5:1`). | **`PASS (CODE & MATH)`** *(Pending manual visual check)* |
| **1.4.4** | Resize Text (AA) | Applies directly (**`200%` text scaling** without loss of content or functionality) | **CODE IMPLEMENTED (`200%`):** `apps/desktop/src/theme.rs:49` sets `MAX_FONT_SCALE = 2.00` (`200%`) with presets `85%/100%/125%/150%/175%/200%` (`ui_desktop.rs:4098`) and unit test (`app.rs:3980`). Visual non-clipping reflow check at `1024x600 @ 200%` and `1920x1080 @ 200%` remains pending on physical hardware (`OWNER_TEST_GUIDE.md`). | **`CODE IMPLEMENTED`** *(Visual check `PENDING MANUAL HARDWARE TEST`)* |
| **1.4.5** | Images of Text (AA) | Applies directly | 100% vector TTF typography (`Figtree` + `JetBrains Mono`); zero rasterized UI text images. | **`PASS (CODE)`** |
| **1.4.10** | Reflow (AA) | WCAG2ICT notes desktop software evaluates minimum supported viewport (`1024x600` per Addendum + `200%` scale) without 2D horizontal scrolling for primary content | `apps/desktop/src/main.rs:653` sets `with_min_inner_size([840.0, 560.0])`; Queue Drawer collapses cleanly; must verify full non-clipping reflow at **`1024x600 @ 100%` and `200%` scale**. | **`NOT TESTED`** *(Requires desktop visual verification)* |
| **1.4.11** | Non-text Contrast (AA) | Applies directly (`>= 3.0:1` for interactive UI component boundaries & focus/state indicators) | **CODE IMPLEMENTED & UNIT-TESTED:** Standard `DARK_BORDER` (`#6E788C`: `4.00:1`/`3.67:1`), Standard `LIGHT_BORDER` (`#768092`: `3.98:1`/`3.42:1`), focus rings (`10.15–15.23:1` dark, `5.37–9.89:1` light), and Dark/Light HC borders (`7.61–13.63:1`) all meet/exceed `>= 3.0:1` (`>= 7.0:1` in HC). | **`PASS (CODE & MATH)`** *(Pending manual visual audit)* |
| **1.4.12** | Text Spacing (AA) | WCAG2ICT: Applies where software permits overriding text spacing/scaling | Single-pass `LayoutJob` ellipsis truncation must preserve readable line-height and avoid clipped vertical text when `font_scale` reaches `2.0x`. | **`NOT TESTED`** *(Verify at `200%` scale)* |
| **1.4.13** | Content on Hover or Focus (AA) | Applies directly (tooltips dismissible via `Esc`, hoverable, persistent) | `tooltip_delay = 0.35 s` (`theme.rs:339`); verify `Esc` dismisses active tooltips and no tooltip obscures focused control. | **`NOT TESTED`** *(Requires desktop interactive check)* |
| **2.1.1** | Keyboard (A) | Applies directly (100% functionality operable via keyboard without timing) | Every nav tab, workspace switch, layout switch, search bar, track row, transport button, seek slider, volume slider, 10-band EQ slider, modal, and transfer wizard step must be fully keyboard-operable (`Tab`/`Shift+Tab`/`Enter`/`Space`/Arrows). | **`IN_PROGRESS`** *(Pending full keyboard walkthrough + custom slider check)* |
| **2.1.2** | No Keyboard Trap (A) | Applies directly | Modals (Settings, EQ, Privacy, Profile, Transfer) trap focus cleanly while open and ALWAYS release via `Esc` (`app.rs:3119-3138`), restoring focus to the triggering control. | **`IN_PROGRESS`** *(Verify focus return on `Esc`)* |
| **2.1.4** | Character Key Shortcuts (A) | Applies directly (single-character shortcuts must be turn-off-able, remappable, or active only on focus) | **CODE IMPLEMENTED & UNIT-TESTED:** Persisted `single_char_shortcuts_enabled` toggle in Settings (`"Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q)"`) immediately disables `/`, `M`, `S`, `R`, `Q`; `Space` never fires when a widget has keyboard focus (`ctx.memory(|m| m.focused().is_some())`); global volume moved to `Ctrl+ArrowUp`/`Ctrl+ArrowDown`. | **`PASS (CODE)`** *(Pending manual AT walkthrough)* |
| **2.2.1 / 2.2.2** | Timing Adjustable / Pause, Stop, Hide (A) | Applies directly | Zero auto-expiring UI sessions; no auto-scrolling carousels or decorative tickers; `reduced_motion` disables cover fade-in animations (`app.rs:1312`). | **`CODE IMPLEMENTED`** *(Verify OS reduced-motion auto-detect)* |
| **2.3.1** | Three Flashes or Below Threshold (A) | Applies directly | Zero flashing animations or strobe visualizers; Concept A Swiss Console uses static surfaces and `0 Hz` idle rendering. | **`PASS (CODE)`** |
| **2.3.3** *(AAA, Addendum Required)* | Animation from Interactions / Reduced Motion | Addendum mandatory requirement | `app.reduced_motion` toggle implemented (`app.rs:1518`, `ui_desktop.rs:3839`); must also auto-initialize from OS setting (`SPI_GETCLIENTAREAANIMATION` on Windows, `org.freedesktop.portal.Settings` `enable-animations` on Linux, `NSWorkspace.accessibilityDisplayShouldReduceMotion` on macOS). | **`IN_PROGRESS`** *(Manual toggle exists; OS auto-detect pending)* |
| **2.4.1** | Bypass Blocks (A) | WCAG2ICT: Applies to sets of software programs / multi-region views (landmark navigation) | Global landmark shortcuts (`Ctrl+F` Search, `Ctrl+,` Settings, `Ctrl/Alt+1/2/3` Layouts, `Q` Queue Drawer) + AccessKit landmarks allow direct region jumping without tabbing through 100k tracks. | **`IN_PROGRESS`** *(Pending AccessKit landmark verification)* |
| **2.4.2** | Page Titled (A) | WCAG2ICT: Window title identifies software & active view | `ViewportBuilder::with_title("ZeroLog Native Music Player")` (`main.rs:651`); recommended enhancement to reflect active edition/view context cleanly. | **`PASS (CODE)`** |
| **2.4.3** | Focus Order (A) | Applies directly (meaningful, predictable Tab order) | Logical left-to-right, top-to-bottom order: `Sidebar -> Workspace/Header -> Search Input -> Primary Track List -> Collapsible Queue Drawer (if open) -> Bottom Transport Bar`. Modal focus stays inside open dialog. | **`NOT TESTED`** *(Pending Manual Keyboard & AT Audit)* |
| **2.4.4** | Link Purpose (In Context) (A) | Applies directly | External handoff buttons carry explicit labels (`"Open in Spotify"`, `"Open in YouTube Music"`, `"Open Bandcamp"`) — never ambiguous `"Click here"`. | **`PASS (CODE)`** |
| **2.4.5** | Multiple Ways (AA) | WCAG2ICT: Applies to sets of software programs (not single standalone player); N/A per WCAG2ICT | Nevertheless ZeroLog provides Sidebar Navigation, Search (`Ctrl+F`), Playlists, and `Library`/`Discovery`/`Classic` views. | **`NOT APPLICABLE (WCAG2ICT)`** *(Exceeded in practice)* |
| **2.4.6** | Headings and Labels (AA) | Applies directly | Clear section headings, tabular column labels, explicit button tooltips, and unambiguous domain/status badges. | **`CODE IMPLEMENTED`** *(Pending Manual AT)* |
| **2.4.7** | Focus Visible (AA) | Applies directly | `paint_focus_ring` (`widgets.rs:61-68`) draws an outside `2.0 dp` high-contrast stroke (`DARK_FOCUS_RING` `#7AD9F5` / `LIGHT_FOCUS_RING` `#006699`) and `v.selection.stroke = Stroke::new(2.0, p.focus_ring)` (`theme.rs:359`). Must verify EVERY custom widget invokes `paint_focus_ring` on `response.has_focus()`. | **`IN_PROGRESS`** *(Audit every custom painter widget in `widgets.rs` & `ui_desktop.rs`)* |
| **2.4.11** | Focus Not Obscured (Minimum) (AA) | Applies directly (focused item not completely hidden by sticky bars/drawers) | Track list `ScrollArea` and fixed bottom transport bar must never overlap a focused row when scrolling via keyboard; modals dim backdrop cleanly. | **`NOT TESTED`** *(Verify at `1024x600` & `200%` scale)* |
| **2.5.1–2.5.4** | Pointer Gestures, Cancellation, Label in Name, Motion Actuation (A) | Applies directly (single-pointer operation, click-on-up cancellation, visible text matches accessible name, no shake-to-undo) | Standard click/up activation; accessible names derived directly from visible labels; zero motion/gyroscope actuation on desktop. | **`IN_PROGRESS`** *(Verify custom widgets activate on release & match accessible names)* |
| **2.5.7** | Dragging Movements (AA) | Applies directly (every drag control has a single-pointer / keyboard alternative) | Seek bar, volume slider, 10-band EQ sliders, and font-scale slider MUST support direct click-to-position AND keyboard `Left/Right`/`Up/Down` increments — never drag-only. | **`IN_PROGRESS`** *(Verify click + keyboard step on all custom sliders)* |
| **2.5.8** | Target Size (Minimum) (AA) | Applies directly (`>= 24x24` logical px minimum target size or spacing exception) | Audit all icon buttons (play/pause, prev/next, shuffle, repeat, heart, close, EQ, queue toggle, sidebar items) to confirm `>= 24x24` dp minimum hit target (target `>= 32x32` dp for primary transport). | **`NOT TESTED`** *(Audit hit rects in `ui_desktop.rs` & `widgets.rs`)* |
| **3.1.1 / 3.1.2** | Language of Page / Parts (A/AA) | WCAG2ICT: Programmatic language of software UI exposed to OS | OS locale / `en` UI language; verify AccessKit root node exposes language tag where supported. | **`IN_PROGRESS`** |
| **3.2.1 / 3.2.2** | On Focus / On Input (A) | Applies directly (focusing or changing a control does not unexpectedly change context) | Focusing search, sliders, or theme/layout buttons never auto-submits, never auto-plays, and never spawns external browser windows without explicit activation. | **`PASS (CODE)`** *(Pending Manual AT)* |
| **3.2.3 / 3.2.4** | Consistent Navigation / Identification (AA) | WCAG2ICT: Consistent across software views | Transport bar, workspace selector, search shortcut (`Ctrl+F`), and settings (`Ctrl+,`) remain consistent across `Library`, `Discovery`, and `Classic` layouts. | **`PASS (CODE)`** |
| **3.2.6** | Consistent Help (A) | WCAG2ICT: Applies if help mechanism is repeated across views | Settings -> Privacy / Legal / Shortcut Reference accessible consistently from the same top-level header/settings location. | **`IN_PROGRESS`** *(Add in-app Shortcut & Accessibility Help view)* |
| **3.3.1–3.3.4** | Error Identification, Labels, Error Suggestion, Error Prevention (A/AA) | Applies directly | Clear text error messages for invalid URLs, missing files, OAuth cancellation, HTTP 401/429, and CSV/Takeout validation; destructive actions (`Disconnect`, `Replace Playlist` in transfer) require explicit confirmation dialog. | **`CODE IMPLEMENTED`** *(Pending Manual AT announcement check)* |
| **3.3.7 / 3.3.8** | Redundant Entry / Accessible Authentication (A/AA) | Applies directly | OAuth login uses the user's system browser (allowing password managers, passkeys, and copy-paste; zero cognitive puzzles or embedded CAPTCHA traps). | **`PASS (DESIGN)`** |
| **4.1.2** | Name, Role, Value (A) | Applies directly via OS Accessibility APIs (AccessKit -> UIA / NSAccessibility / AT-SPI2) | All standard `egui` widgets and custom `widgets.rs` controls must expose accurate Name, Role, Value (`Slider` value text, `Checkbox`/`Toggle` checked state, `Button` label, virtualized `ListItem` `pos_in_set`/`size_of_set`). | **`IN_PROGRESS`** *(Requires AccessKit tree unit tests + Manual AT)* |
| **4.1.3** | Status Messages (AA) | Applies directly (status updates announced without moving keyboard focus) | Toast notifications, track change indicator, search result count, playback errors, and transfer progress must emit AccessKit live-region updates (`Live::Polite` / `Live::Assertive`). | **`IN_PROGRESS`** *(Live-region wiring + Manual AT required)* |

---

## 4. Configurable Keyboard Shortcut Inventory & OS / AT Conflict Audit

### 4.1 Current Implemented Shortcuts (`apps/desktop/src/app.rs:4410-4490`)

| Shortcut | Action | Scope | OS / Window Manager / Screen Reader Conflict Audit | Remediation Required for Gate A6 (`SC 2.1.4`) |
| --- | --- | --- | --- | --- |
| `Esc` | Close active modal / drawer / clear search | Global | Safe — standard dialog dismissal on Windows/macOS/Linux and AT | Keep; ensure focus restores to opener widget |
| `Ctrl+F` / `Cmd+F` | Focus Search tab & search input | Global | Safe — universal Find convention | Keep |
| `Ctrl+,` / `Cmd+,` | Toggle Settings modal | Global | Safe — universal Settings convention (macOS/VS Code/desktop) | Keep |
| `Ctrl+Shift+T` / `Cmd+Shift+T` | Open Transfer Workbench (lazy init) | Global | Safe — explicit two-modifier chord | Keep |
| `Ctrl+1/2/3` / `Cmd+1/2/3` / `Alt+1/2/3` | Switch Layout (`Library` / `Discovery` / `Classic`) | Global | **Note:** `Alt+1/2/3` can conflict with some Linux tiling WMs (i3/Sway workspace switch) or screen-reader review commands | Make remappable; keep `Ctrl/Cmd+1/2/3` primary and allow disabling `Alt+1/2/3` |
| `Space` | Toggle Play / Pause | When `!wants_kb && focused().is_none()` | **FIXED:** Ignored whenever any interactive widget (`ctx.memory(|m| m.focused().is_some())`) holds keyboard focus so buttons/checkboxes activate normally | Implemented & unit-tested |
| `/` | Jump to Search | When `!wants_kb && single_char_shortcuts_enabled` | **FIXED (SC 2.1.4):** Immediately disabled when `"Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q)"` is OFF in Settings | Implemented & unit-tested |
| `Left` / `Right` | Seek `-5 s` / `+5 s` | When `!wants_kb && focused().is_none()` | **FIXED:** Ignored when any widget/slider holds keyboard focus so sliders keep native `Left`/`Right` control | Implemented & unit-tested |
| `Ctrl+Left` / `Ctrl+Right` | Previous / Next track | When `!wants_kb` | Safe when no text input is focused | Keep (configurable) |
| `Ctrl+Up` / `Ctrl+Down` | Volume `+5%` / `-5%` | When `!wants_kb` | **FIXED:** Moved off plain `ArrowUp`/`ArrowDown` onto `Ctrl+ArrowUp`/`Ctrl+ArrowDown` so list/slider navigation never collides | Implemented & unit-tested |
| `M` / `S` / `R` / `Q` | Mute / Shuffle / Repeat / Queue Drawer | When `!wants_kb && single_char_shortcuts_enabled` | **FIXED (SC 2.1.4):** Immediately disabled when `"Einzelzeichen-Kürzel aktivieren (/, M, S, R, Q)"` is OFF in Settings (`DesktopPrefs` persisted) | Implemented & unit-tested |

### 4.2 Configurable Shortcut Conflict Checker Specification (Gate A6)

The Settings -> Keyboard & Accessibility panel MUST provide:
1. **Master Toggle:** `"Enable single-character media shortcuts (/, M, S, R, Q)"` (turning it OFF satisfies WCAG 2.2 SC 2.1.4 immediately for voice-control and AT users).
2. **Remapping + Real-Time Conflict Detection:** Rejects or warns whenever a proposed binding collides with: (a) another ZeroLog action, (b) reserved system/AT chords (`Alt+F4`, `Ctrl+Q` on macOS/Linux, `Win+*`, `Cmd+Tab`, `F6`, `Tab`/`Shift+Tab`, `Space`/`Enter` on focused controls, `Insert+*` NVDA/Orca modifier, `CapsLock+*` Narrator/Orca modifier, `Ctrl+Option+*` VoiceOver modifier).
3. **Reset to Defaults** button with accessible confirmation status message.

---

## 5. Manual Assistive Technology (AT) Verification Script (`PENDING MANUAL HARDWARE TEST`)

Automated AccessKit tree checks catch regressions in CI, **but CANNOT replace live human assistive-technology testing**. Gate A6 requires executing all 12 tasks below on **every target screen reader** (plus Android TalkBack & `48 dp` target verification per [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md)) and recording exact pass/fail observations, screen-reader versions, and OS builds:

### 5.1 Target Screen Reader Test Matrix

| Platform | Assistive Technology | OS Accessibility Bridge | Required Environment | Current Verification Status (2026-12-09) |
| --- | --- | --- | --- | :---: |
| **Windows 11 x64** | **Microsoft Narrator** (built-in) | UI Automation (UIA) | Physical Windows 11 desktop/laptop | **`PENDING MANUAL HARDWARE TEST`** |
| **Windows 11 x64** | **NVDA** (latest stable release) | UI Automation (UIA) | Physical Windows 11 desktop/laptop | **`PENDING MANUAL HARDWARE TEST`** |
| **macOS ARM64** | **Apple VoiceOver** (built-in) | NSAccessibility | Physical Apple Silicon Mac | **`PENDING MANUAL HARDWARE TEST`** |
| **Linux x64 (Wayland & X11)** | **GNOME Orca** (latest distro stable + `at-spi2-core`) | AT-SPI2 over D-Bus | Physical Linux desktop (Wayland + X11 session) | **`PENDING MANUAL HARDWARE TEST`** |
| **Android 16 (`arm64-v8a`)** | **Android TalkBack** | Android AccessibilityNodeInfo | Physical Android smartphone (`OWNER_TEST_GUIDE.md` §7.2) | **`PENDING MANUAL HARDWARE TEST`** |

### 5.2 Mandatory 12-Task Manual AT & Keyboard Test Script (Run per Screen Reader)

Unplug or ignore the mouse for Tasks 1–12. Verify every single announcement and focus visual:

1. **T1 — Launch & Window Landmark Announcement:** Launch `native-music-player` (`edition-core`). Confirm screen reader announces window title `"ZeroLog Native Music Player"` and initial focused landmark with zero unprompted audio autoplay.
2. **T2 — Logical Tab Order & Visible 2 dp Focus Ring:** Press `Tab` and `Shift+Tab` through the entire shell (Sidebar -> Workspace -> Search -> Track List -> Queue Drawer -> Transport Bar). Confirm logical order, zero skipped controls, zero invisible focus states, and crisp `>= 3:1` 2 dp focus ring on every focused widget.
3. **T3 — Layout Switching (`Ctrl+1/2/3`):** Switch between `Library`, `Discovery`, and `Classic` while audio is playing. Confirm playback never interrupts, layout change is announced, and focus does not vanish into nowhere.
4. **T4 — Search & Live Result Count (`Ctrl+F`):** Press `Ctrl+F`, type `"alpine"`, wait `500 ms`. Confirm search input label/value is spoken, live region announces filtered track count without stealing focus from the text box, and `Esc` clears search cleanly.
5. **T5 — Virtualized 100,000-Track List Navigation:** Tab into the 100k track list. Press `ArrowDown` (10x), `PageDown`, `End`, `Home`, `ArrowUp`. Confirm screen reader announces exact Track Title, Artist, Album, Duration, and `position_in_set` of `100,000`; press `Enter` to start playback; confirm `Tab` exits list cleanly (zero keyboard trap).
6. **T6 — Transport, Seek & Volume Keyboard Control (Zero Drag Required):** Tab to Play/Pause, Previous, Next, Seek Slider, Mute, Volume Slider, Shuffle, Repeat. Confirm `Space`/`Enter` activates buttons (never hijacked) and `Left`/`Right` adjusts sliders with exact spoken values (`"45 seconds of 3 minutes 30 seconds"`, `"Volume 75 percent"`).
7. **T7 — 10-Band EQ Modal Focus Trap & Restore:** Open 10-Band EQ dialog via keyboard. Confirm focus moves into dialog, `Tab` stays inside modal, all 10 frequency bands (`31 Hz`..`16 kHz`) announce band name and dB value cleanly, and `Esc` closes modal and returns focus to the EQ button.
8. **T8 — High-Contrast Mode (`>= 7:1` Target) & Light/Dark Switching:** Toggle Dark, Light, Dark High-Contrast, and Light High-Contrast via Settings using keyboard only. Confirm zero unreadable text, clear borders, and intact focus rings.
9. **T9 — `200%` Text Scaling at `1024x600` Viewport:** Resize window to `1024x600` and set Text Scale to `200%`. Repeat Tasks T2–T7. Confirm zero clipped labels, zero overlapping buttons, zero obscured focus rings (`SC 2.4.11`), and zero required horizontal scrolling of primary track content.
10. **T10 — Reduced Motion:** Enable Reduced Motion in OS settings AND in ZeroLog Settings. Confirm artwork fade-ins and transitions are instant (`0` motion) and `0 Hz` idle repaints hold.
11. **T11 — Single-Character Shortcut Disable & Conflict Check (`SC 2.1.4`):** Disable single-character shortcuts in Settings; verify pressing `M`, `S`, `R`, `Q`, `/` outside text inputs triggers nothing; test assigning a conflicting chord and verify the conflict warning is announced.
12. **T12 — Transfer Wizard & Destructive Confirmation Dialogs:** Open Offline Transfer (`LibraryExport` JSON/CSV export) and Disconnect confirmation dialog via keyboard; verify step labels, progress updates, and destructive confirmation prompts are fully spoken and cancelable via `Esc`.
