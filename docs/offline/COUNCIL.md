# ZeroLog Music — Native Downloads Experience Council Review (`docs/offline/COUNCIL.md`)

**Document Status:** Active Multi-Discipline Council Design & Acceptance Record  
**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021` (Offline Playback & Conditional Downloads Addendum)  
**Design System Baseline:** Council Concept A — *"ZeroLog Swiss Console"* ([`docs/design/COUNCIL.md`](../design/COUNCIL.md), `apps/desktop/src/theme.rs`, `apps/mobile/src/theme.rs`)  
**Accessibility Standard:** WCAG 2.2 Level AA via W3C WCAG2ICT ([`docs/accessibility/WCAG2ICT_MATRIX.md`](../accessibility/WCAG2ICT_MATRIX.md)) + Android `48 dp` Touch Guidelines  
**Related Documents:** [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`PROVIDER_CAPABILITIES.md`](PROVIDER_CAPABILITIES.md) · [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md) · [`USER_GUIDE.md`](USER_GUIDE.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md)

> ### Governance Disclaimer
> This Council record establishes the mandatory UX, layout, accessibility, security, and provider-compliance specification for **Wave 5C Native Downloads UI** implementation. **An internal Council pass is NOT legal certification, external accessibility accreditation, or third-party provider approval** (Spotify `O5-S` and YouTube Music `O5-Y` remain strictly **`PROVIDER APPROVAL REQUIRED`**).

---

## 1. Multi-Discipline Council Roster & Review Mandate

Four orthogonal governance disciplines reviewed the Native Downloads architecture and UI design against Concept A (*ZeroLog Swiss Console*), the `1 GiB` RAM / `0 Hz` idle / `1,000 FPS` performance baseline, WCAG 2.2 AA, and strict provider-compliance rules:

1. **Architecture & Systems Performance:** Lazy initialization (`Option<Box<OfflineUiState>> = None` at boot), zero idle polling threads, coalesced event-driven progress updates (`<= 10 Hz` active ceiling -> `0 Hz` idle), virtualized `ScrollArea::show_rows` at 100k manifest scale, and clean decoupling from `transfer-*`.
2. **Product UX & Swiss Console Design:** Authentic Concept A visual hierarchy (`Figtree` + tabular `JetBrains Mono`, `1 dp` structural borders, Alpine Mint-Teal `#36D6B7` / Alpine Cobalt `#6E9BFF` / Warm Copper-Gold `#E8A849`), zero provider trade dress (zero `#1ED760`, `#FF0033`, `#FF8800`, zero implied official partnership), seamless desktop-to-mobile cohesion, and zero fake downloaded tracks.
3. **Accessibility (WCAG 2.2 AA / WCAG2ICT & Mobile Touch):** Verified coverage of desktop standard (`1280×800` / `1920×1080`), compact **`1024×600`**, **`200%` text scaling** (`MAX_FONT_SCALE = 2.00`), **High-Contrast Dark & Light** (`>= 7.0:1` text, `>= 3.0:1` interactive borders), **Mobile `48 dp` touch targets**, keyboard navigation, focus restoration, coalesced screen-reader announcements, and non-color-only state indicators.
4. **Security, Privacy & Provider Compliance:** Truthful non-actionable blocked provider copy, explicit `Synthetic Demo — Simulated Licence` labeling in demo builds, compliant **Offline Mode** switch semantics, destructive confirmation for vault wipe/removal, preservation of one-click OAuth PKCE sign-in, and zero audio export affordances.

---

## 2. Three Native Downloads UI Concepts Evaluated

### Option 1 — Modal Downloads Manager Overlay
A centered `Order::Foreground` modal dialog (`max_width = 860 dp`) launched from Settings or a header icon, displaying tabbed lists (`Available`, `Active`, `Storage`, `Settings`).
- **Strengths:** Minimal changes to primary sidebar navigation; easy to dismiss via `Esc`.
- **Weaknesses:** Reusing `show_foreground_modal`'s outer `ScrollArea` breaks `ScrollArea::show_rows` 100k virtualization; full-viewport scrim overdraw hurts low-end GPU fill cost during active progress updates; cramped horizontal space clips tabular byte/progress columns at `1024×600` and **`200%` text scaling**; blocks browsing/playing while checking active downloads.

### Option 2 — Dedicated Swiss Console `Downloads` Workspace + Compact Active Status Pill *(SELECTED)*
A first-class **`Downloads`** destination mounted directly in `CentralPanel` (reachable via left navigation rail on desktop, bottom navigation tab on mobile, and configurable keyboard shortcut), structured as a responsive Swiss Console workspace with a collapsible section rail on wide desktop (`>= 1180 dp`) and a single-row wrapping segmented tab strip on compact desktop (`1024×600`), `200%` zoom, and mobile:
- **Zero Scrim Overdraw & Direct 100k Virtualization:** Mounts directly in `CentralPanel` using `ScrollArea::vertical().show_rows(...)` over paged manifest rows (`<= 512` resident rows in RAM).
- **Compact Background Pill (`<= 1` active job indicator):** When downloads are actively running and the user navigates back to `Library`/`Discovery`/`Classic`, a single tabular-mono pill (`Downloading 2 · 64%`) appears in the top utility strip; clicking it jumps straight to `Downloads -> Downloading`. When no downloads are running, the pill disappears (`0 dp`, `0` repaints, `0 Hz` idle).
- **Dedicated `Offline Mode` Switch:** Accessible in the `Downloads` header bar and top utility menu with explicit inline explanation of what stays playable.

### Option 3 — Persistent Right-Hand Downloads Drawer
An always-available `316 dp` right-hand `SidePanel::right` drawer alongside the Library/Track table.
- **Strengths:** Constant glanceability while browsing.
- **Weaknesses:** Collides with the existing `316 dp` `Queue | Transfer` right drawer (`632 dp` consumed on `1024×600` leaves `< 400 dp` for main content); cannot fit Storage Management, Settings, and 8 download sections comfortably at `200%` scale; risks continuously repainting the entire main window at `10 Hz` while listening.

### 2.1 Weighted Evaluation Matrix

| Evaluation Criterion | Weight | Option 1: Modal Overlay | Option 2: Swiss Console Workspace + Status Pill | Option 3: Persistent Right Drawer |
| --- | ---: | ---: | ---: | ---: |
| **UX Clarity & 8-Section Ergonomics** | 20% | `7.6` (`1.52`) | **`9.5`** (`1.90`) | `7.4` (`1.48`) |
| **Accessibility (`1024×600`, `200%`, HC, Mobile `48 dp`)** | 25% | `7.8` (`1.95`) | **`9.6`** (`2.40`) | `7.2` (`1.80`) |
| **Performance (`0 Hz` Idle, 100k Virt., Low-RAM)** | 25% | `8.2` (`2.05`) | **`9.6`** (`2.40`) | `7.9` (`1.98`) |
| **Security, Privacy & Provider-Gating Honesty** | 20% | `8.8` (`1.76`) | **`9.5`** (`1.90`) | `8.0` (`1.60`) |
| **Brand Neutrality & Swiss Console Cohesion** | 10% | `8.8` (`0.88`) | **`9.5`** (`0.95`) | `8.4` (`0.84`) |
| **Weighted Total** | **100%** | **`8.16 / 10`** | **`9.55 / 10` (SELECTED)** | **`7.70 / 10`** |

### 2.2 Recorded Council Dissent & Adopted Resolutions
1. **Accessibility Dissent (Standard Border Contrast & Light HC AAA):** Noted that [`docs/accessibility/WCAG2ICT_MATRIX.md`](../accessibility/WCAG2ICT_MATRIX.md) already flagged `DARK_BORDER` (`1.45:1`) and `LIGHT_BORDER` (`1.60:1`) as below WCAG 2.2 SC 1.4.11 (`>= 3.0:1`) and Light HC status inks slightly below `7.0:1`. *Resolution:* All interactive controls inside the new `Downloads` screen (inputs, toggle switches, budget sliders, action buttons, section tabs) MUST render interactive boundaries at `>= 3.0:1` contrast in standard Dark/Light modes and `>= 7.0:1` text/status contrast in High-Contrast Dark/Light modes from Day 1.
2. **Performance Dissent (Progress Update Chatter & Idle Wakeups):** Warned that per-chunk progress channels (`64 KiB` chunks on fast NVMe) could emit thousands of events/second and peg the UI/screen-reader thread. *Resolution:* `OfflineCoordinator` coalesces progress updates in an atomic snapshot slot read by the UI at **at most `10 Hz` (`100 ms`)** ONLY while `Downloading` count `> 0` and window is visible; when `Downloading == 0`, paused, or minimized, `RepaintPolicy` returns immediately to `RepaintDecision::Wait` (`0 Hz`). AccessKit live-region announcements are further throttled strictly to state transitions and `25%` milestones.
3. **Compliance Dissent (Fake Preview Tracks & Blocked Provider Clarity):** Rejected any placeholder "sample Spotify download" or disabled-looking button that implies the feature will unlock by clicking "Upgrade to Premium" inside ZeroLog. *Resolution:* Blocked commercial providers display a strictly non-actionable Swiss Console status notice with verbatim copy (`Provider approval required — offline downloads are not available for this service in this edition.`) and zero fake tracks. Synthetic fixtures appear **only** in internal/demo builds and carry an unmistakable `Synthetic Demo — Simulated Licence` badge on every row and header.

---

## 3. Swiss Console `Downloads` Screen Specification

### 3.1 Spatial Layout Across All Required Viewports

#### A. Desktop Standard (`1280×800` / `1920×1080` @ `100%`–`125%`)
```text
+-----------------------------------------------------------------------------------------------+
| TOP BAR: [Home] [Library] [Downloads*] [Import/Export]   [Search...]   [Offline Mode: OFF]    |
+------------------------+----------------------------------------------------------------------+
| DOWNLOADS RAIL (224dp) | HEADER: Downloads   [Origin Badge: Local Files / Synthetic Demo]     |
| 1dp structural border  | [Offline Mode Toggle: OFF] "Plays local & verified offline tracks;  |
|                        |  avoids optional network calls; does not bypass licence checks."     |
| SECTIONS               +----------------------------------------------------------------------+
|  [v] Available (142)   | ACTIVE SECTION VIEW (Direct CentralPanel — Zero Modal Scrim)         |
|  [ ] Queued (3)        |                                                                      |
|  [>] Downloading (1)   | [Filter: All | Local | Offline]   [Search downloads...]   [Sort v]   |
|  [ ] Paused (0)        | +------------------------------------------------------------------+ |
|  [ ] Failed (1)        | | VIRTUALIZED LIST (ScrollArea::show_rows — 100k ready, <1ms CPU)  | |
|  [ ] Expired (2)       | | [Badge] Title — Artist            | State / Size     | Actions   | |
|  --------------------- | | [LOCAL] Nocturne in E-flat        | Local File       | [Play]    | |
|  [=] Storage (1.4/4GB) | | [OFFLN] Demo Synth 48kHz FLAC     | Verified · 24MB  | [Play][X] | |
|  [*] Settings          | | [SYNTH] Test Fixture (Sim. Lic.)  | Playable · 12MB  | [Play][X] | |
|                        | +------------------------------------------------------------------+ |
| STORAGE SNAPSHOT       |                                                                      |
|  [=====-------] 35%    | BLOCKED PROVIDER BANNER (shown in Music S / Music Y / Multi-Gated):  |
|  1.40 / 4.00 GiB       |  [i] Spotify / YouTube Music:                                        |
|  Free on disk: 42 GiB  |      "Provider approval required — offline downloads are not         |
|                        |       available for this service in this edition."                   |
+------------------------+----------------------------------------------------------------------+
| LIVE PLAYBACK BAR (100% Unblocked, Tabular JetBrains Mono Timecode, 0 Audio Underruns)        |
+-----------------------------------------------------------------------------------------------+
```

#### B. Compact Desktop (`1024×600`) & `200%` Text Scaling (`MAX_FONT_SCALE = 2.00`)
- When effective logical viewport width `< 1,080 dp` (which triggers on **`1024×600 @ 100%`** AND on **`1920×1080 @ 200%` = `960×540` logical dp**!), the `224 dp` left Downloads Rail **automatically collapses** into a single-column top wrapping segmented section bar (`Available`, `Queued`, `Downloading`, `Paused`, `Failed`, `Expired`, `Storage`, `Settings`), preventing 2D horizontal scrolling (`WCAG 2.2 SC 1.4.10 Reflow`).
- Track rows adapt from 3 columns into a crisp 2-line stacked Swiss Console card (`Line 1: [Icon+Badge] Title — Artist` / `Line 2: State + Size (mono) + Action buttons`) so zero labels clip or overlap at `200%` scale.
- Storage budget bar and Settings toggles stack vertically with `>= 8 dp` inter-control spacing and full-width touch/click rows.

#### C. Mobile Touch Layout (`Android 16`, `arm64-v8a`, `360–430 dp` Portrait & Landscape)
- Honors all 4 OS display-cutout/system-bar insets (`top`, `bottom`, `left`, `right`) across portrait and landscape rotation.
- **Every interactive control** (section chips, Pause/Resume/Cancel/Retry/Remove buttons, Offline Mode switch, Wi-Fi-only switch, battery toggle, storage-budget stepper, confirmation buttons) enforces **`>= 48×48 dp`** hit targets with `>= 8 dp` visual separation.
- Uses single-column cards grouped cleanly for **Android TalkBack** (each track row exposes a single logical focusable summary plus explicit accessible custom actions or `48 dp` trailing buttons).

### 3.2 Complete 8-Section Functional Specification

| # | Section | Exact Controls & Content | Empty / Blocked State Behavior |
| ---: | --- | --- | --- |
| **1** | **Available Offline** | Virtualized `ScrollArea::show_rows` list of playable local/vault items; filter chips (`All`, `Local Files`, `Authorised Offline`, plus `Synthetic Demo` in demo builds); instant search; per-item `Play` and `Remove from Offline` (never deletes external user Local Files!). | Clear explanation of how local files play offline immediately without an account, and honest provider approval note where commercial routes are gated. |
| **2** | **Queued** | Ordered bounded queue showing item title, origin badge, estimated size (if known), queue position, `Move Up` / `Pause` / `Cancel` buttons, and `Cancel All Queued`. | `"No downloads queued."` |
| **3** | **Downloading** | Active jobs capped by `music-power` concurrency (`1` on `Eco`/`1 GiB`/Battery, `2` on AC `Balanced`), deterministic non-shimmering progress bar, tabular `JetBrains Mono` bytes transferred / total / percentage, `Pause` and `Cancel` actions. | Collapses active utility pill to `0 dp` and sets `RepaintPolicy` to `0 Hz` idle. |
| **4** | **Paused** | Paused items with explicit non-color-only reason badge (`User Paused`, `Battery Restriction`, `Wi-Fi Only`, `Storage Budget Reached`, `Low Memory Pressure`, `Rate Limited — Retry-After HH:MM`), plus `Resume` and `Cancel`. | `"No paused downloads."` |
| **5** | **Failed** | Failed items showing human-readable recoverable error cause (`Disk full`, `Permission denied`, `Corrupted container — integrity check failed`, `Network timed out`, `Entitlement verification failed`), with `Retry` (or `Redownload` if corrupted) and `Remove`. | `"No failed downloads."` |
| **6** | **Expired** | Items whose offline entitlement/licence expired or requires renewal (`RefreshRequired` / `Expired`), clearly stating playback is blocked until renewed online, with `Renew` *(enabled only when online and provider permits)* and `Remove`. | `"No expired offline items."` |
| **7** | **Storage Management** | Tabular `JetBrains Mono` breakdown: **Vault Used**, **User Storage Budget** (configurable slider/stepper, e.g., `256 MiB`, `512 MiB`, `1 GiB`, `2 GiB`, `4 GiB`, `8 GiB`, `16 GiB`, `Unlimited [disk headroom]`), **OS Free Disk Space**, **Per-Origin Breakdown** (Synthetic Demo vs. Authorised Offline — Local User Files shown as `"External Local Library — never modified by vault cleanup"`), `Remove All Expired`, and `Purge Offline Vault` (gated behind destructive confirmation modal). | Displays exact `0 B` vault usage and free disk space without allocating vault files lazily. |
| **8** | **Settings** | • **Download Quality:** Shown **ONLY** when the active provider capability explicitly supports quality selection (hidden/omitted for blocked or fixed-quality providers).<br>• **Wi-Fi Only (Mobile / Metered Networks):** Default **ON** on mobile; pauses cellular downloads automatically.<br>• **Battery & Power Restrictions:** Integrates with `music-power` (`Automatic`, `Balanced`, `Eco`, `Extreme Performance`) + optional `"Pause downloads below 20% battery"` toggle.<br>• **Storage Budget:** Configurable local storage ceiling (zero paywalls or monetized caps).<br>• **Storage Location:** Shown **ONLY** where OS/provider permits custom private path (default app-private vault; removable-storage warning on disconnect).<br>• **Optional Automatic Playlist Refresh:** Default **OFF**; shown **ONLY** where provider capability explicitly permits background/periodic playlist refresh AND explicitly enabled by the user. | Never exposes quality or auto-refresh controls for blocked providers (`ApprovalRequired`). |

### 3.3 Contextual Album, Playlist & Track Actions
- Across `Library`, `Discovery`, and `Classic` views, contextual `Download` / `Remove Offline` actions on albums, playlists, and tracks appear **strictly** when `provider.capability()` resolves to an enabled capability (`LocalOnly` vault action or future `PartnerOfflineApproved` / `ProviderManagedOffline`).
- For **`ApprovalRequired`** commercial providers (Spotify in `Music S`, YouTube Music in `Music Y`, and both in `Multi-Gated`), either **hide** the functional download button in track rows or render a strictly **non-actionable** status indicator/banner carrying the exact copy:
  > **`Provider approval required — offline downloads are not available for this service in this edition.`**

---

## 4. Visual & Accessible Content Origin Taxonomy (Non-Color-Only)

Every track row, header badge, and Now Playing chip distinguishes content origin using **three redundant cues** (distinct geometric icon + explicit text label + AccessKit accessible name — **never color alone**, satisfying WCAG 2.2 SC 1.4.1):

| Content Origin | Icon Glyph (Vector Painter) | Visual Badge Text | Swiss Console Accent Token (Dark / Light / HC) | AccessKit Accessible Description | Account Required? |
| --- | --- | --- | --- | --- | :---: |
| **Streaming** | Signal / wave arc | `Streaming` | `text_secondary` border (`>= 3.0:1`) on `surface_2` | `"Streaming — requires internet connection"` | Provider-dependent |
| **Local File** | Folder / drive outline | `Local File` | `accent_library` (`#36D6B7` dark / `#0B6B59` light / AAA HC) | `"Local file on this device — always playable offline"` | **No** *(works without account)* |
| **Synthetic Demo** *(internal/demo builds ONLY)* | Flask / test marker | `Synthetic Demo` *(sub-label: `Simulated Licence`)* | `accent_classic` (`#E8A849` dark / `#8A4F00` light / AAA HC) | `"Synthetic demo fixture with simulated licence — not a live provider download"` | **No** |
| **Authorised Offline** *(future post-`O5` or vaulted local)* | Checkmark-in-shield | `Available Offline` | `success` (`#36D6B7` dark / `#0E7C68` light / AAA HC) | `"Available offline — verified licence"` *(or `"Offline licence expired — renewal required"`)* | Provider-dependent |
| **Blocked Commercial Offline** | Lock / info circle | `Approval Required` | `warning` + `warning_bg` (`>= 4.5:1` AA / `>= 7.0:1` HC) | `"Provider approval required — offline downloads are not available for this service in this edition."` | N/A |

---

## 5. Offline Mode Switch Semantics

The **Offline Mode** toggle in the `Downloads` header and app utility menu obeys four strict behavioral rules:

1. **Clear Playability Disclosure:** Displays persistent helper text: *"Offline Mode keeps playback local to your Local Files and verified non-expired offline items, and pauses optional network requests. It does not bypass required provider licence checks or simulate an internet connection."*
2. **Network Quiescence:** Suppresses optional catalog fetches, artwork downloads, search queries, and automatic playlist refreshes while enabled (`network_calls == 0` in Offline Mode).
3. **Zero Licence Bypass:** Every playback attempt on a licensed offline item STILL calls `authorize_playback()` against the current clock and entitlement state; `Expired` and `Revoked` items remain hard-blocked in Offline Mode.
4. **Zero Connectivity Spoofing:** Never spoofs OS network state to third-party SDKs or alters system connectivity indicators.

---

## 6. Keyboard Navigation, Focus Restoration, Screen Readers & Safety Dialogs

1. **Full Keyboard Operability (`SC 2.1.1`, `2.1.2`, `2.4.3`, `2.4.7`):**
   - `Tab` / `Shift+Tab` traverses landmarks predictably (`Top Bar -> Downloads Section Rail/Strip -> Filter/Toolbar -> Virtualized Item List -> Action Controls -> Bottom Transport Bar`).
   - `F6` cycles major panes cleanly; `ArrowUp`/`ArrowDown` navigates virtualized download rows (`Home`/`End`/`PageUp`/`PageDown` supported) without hijacking single-character shortcuts (`SC 2.1.4`).
   - Every focusable button, switch, slider, chip, and row renders a `2.0 dp` `paint_focus_ring` (`DARK_FOCUS_RING #7AD9F5` / `LIGHT_FOCUS_RING #006699` / HC `>= 7.0:1`) and never gets obscured beneath the fixed transport bar (`SC 2.4.11`).
2. **Deterministic Focus Restoration:**
   - Opening a destructive confirmation modal (`Purge Offline Vault`, `Remove All Expired`, `Remove Offline Playlist`) moves focus to the safe non-destructive **`Cancel`** button by default; dismissing via `Esc` or confirming restores focus cleanly to the triggering control.
   - Removing the currently focused row in `Available Offline`, `Failed`, or `Expired` restores focus predictably to the **next row -> previous row -> section heading** (never dropping focus to the window root).
3. **Coalesced Screen-Reader Announcements (`SC 4.1.3` — Zero Chatter):**
   - Uses AccessKit `Live::Polite` for meaningful milestones ONLY: job queued (`"Queued 1 item for offline download"`), `25%` / `50%` / `75%` progress milestones (at most once per 5 seconds), completion (`"Download verified and available offline"`), pause reason, or Offline Mode toggle.
   - Uses AccessKit `Live::Assertive` ONLY for actionable errors (`"Download failed: storage budget full"` or `"Corrupted offline container rejected"`).
   - Never emits per-chunk or per-frame screen-reader updates.
4. **Destructive Confirmation & Recoverable Errors:**
   - Destructive actions (`Purge Offline Vault`, `Remove All Expired`, `Cancel All Queued`) open a dedicated confirmation modal displaying the exact item count and bytes to be reclaimed, explicitly reassuring the user: *"Your personal Local Files outside the offline vault will NOT be deleted."*
   - Every error banner provides a concrete next step (`Increase Storage Budget`, `Free Disk Space`, `Retry Download`, `Remove Item`).
5. **Preserved One-Click Sign-In & Reduced Motion:**
   - Existing one-click OAuth 2.0 PKCE sign-in flows remain untouched in interaction intent, honoring all provider subscription/consent screens.
   - When `app.reduced_motion == true`, progress bars and state transitions render statically with zero shimmer, pulse, or slide motion (`SC 2.3.3`).

---

## 7. Wave 5C UI Implementation Checklist (Mandatory Gate `O1` Criteria)

| ID | Discipline | Concrete Acceptance Requirement for Wave 5C |
| :---: | --- | --- |
| **`OFF-UX-01`** | UX / Design | Dedicated `Downloads` screen in Concept A Swiss Console (`apps/desktop` & `apps/mobile`) with all 8 sections (`Available Offline`, `Queued`, `Downloading`, `Paused`, `Failed`, `Expired`, `Storage Management`, `Settings`) and lazy `Option<Box<OfflineUiState>> = None` at boot. |
| **`OFF-UX-02`** | Compliance / UX | Blocked commercial providers display verbatim non-actionable copy (`Provider approval required — offline downloads are not available for this service in this edition.`); zero fake downloaded tracks; zero provider trade dress (`#1ED760`/`#FF0033`/`#FF8800`); quality & auto-refresh settings hidden unless supported. |
| **`OFF-UX-03`** | Compliance / UX | Distinct icon + text + AccessKit origin badges for `Streaming`, `Local File`, `Synthetic Demo` (`Simulated Licence`), and `Available Offline`; Offline Mode toggle accurately explains playability and never bypasses licence checks. |
| **`OFF-A11Y-01`** | Accessibility | Reflows cleanly with zero clipping or 2D scroll at desktop standard, **`1024×600`**, **`200%` text scaling (`MAX_FONT_SCALE = 2.00`)**, **High-Contrast Dark & Light** (`>= 7.0:1` text, `>= 3.0:1` control borders), and **Mobile `48 dp` touch targets** + 4-edge safe-area insets. |
| **`OFF-A11Y-02`** | Accessibility | 100% keyboard operable (`Tab`/`F6`/`Arrows`/`Esc`), `2 dp` focus rings, deterministic focus restoration on modal close and row deletion, coalesced AccessKit live-region announcements (no chatter), and `reduced_motion` compliance. |
| **`OFF-SEC-01`** | Security / UX | Destructive confirmation modal (`Cancel` focused by default) for vault purge/bulk removal explicitly noting Local Files are preserved; recoverable error messages; zero audio export/save-as-MP3 controls; one-click OAuth PKCE unchanged. |
| **`OFF-PERF-01`** | Performance | Direct `ScrollArea::show_rows` 100k virtualization (`< 1 ms` CPU frame), coalesced `<= 10 Hz` progress ticks only during active downloads, collapsing immediately to `0 Hz` idle (`RepaintDecision::Wait`). |

---

## 8. Council Governance Verdict (`2026-12-08`)

| Council Discipline | Design Specification Score | Verdict | Caveat / Verification Gate |
| --- | ---: | :---: | --- |
| **Architecture & Systems Performance** | **`9.5 / 10`** | **APPROVED FOR WAVE 5A/5C** | Enforce lazy init, `<= 64 KiB` streaming chunks, `<= 10 Hz` active -> `0 Hz` idle repainting, and A/B/C startup benchmarking (`O4`). |
| **Product UX & Swiss Console Design** | **`9.5 / 10`** | **APPROVED FOR WAVE 5C** | Preserve strict Concept A neutrality, verbatim blocked-provider copy, and responsive rail collapse at `< 1,080 dp`. |
| **Accessibility (WCAG 2.2 AA / WCAG2ICT)** | **`9.4 / 10`** | **APPROVED (PENDING HW AT)** | Enforce `>= 3.0:1` interactive borders and `>= 7.0:1` Light HC from Day 1; manual Narrator/NVDA/VoiceOver/Orca/TalkBack verification remains **`HARDWARE NOT TESTED`** (`A6`). |
| **Security, Privacy & Provider Compliance** | **`9.6 / 10`** | **APPROVED (GATED ON `O5-S`/`O5-Y`)** | Local/synthetic fixtures only for `O1`–`O4`; commercial offline routes stay strictly **`PROVIDER APPROVAL REQUIRED`**. |
| **Composite Offline Design Score** | **`9.50 / 10`** | **APPROVED FOR IMPLEMENTATION** | *Internal Council approval is not legal certification or external provider authorization.* |
