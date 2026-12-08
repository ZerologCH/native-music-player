# ZeroLog Music — Platform Integration, Packaging & Compatibility Matrix (`docs/sdk/COMPATIBILITY_MATRIX.md`)

**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Addendum:** 1 GB RAM, 1,000 FPS Renderer, WCAG2ICT Accessibility & Native Desktop SDK Addendum  
**Acceptance Gates:** **Gate A6, Gate A8, Gate A9, Gate A11** ([`docs/ACCEPTANCE_GATES_A1_A11.md`](../ACCEPTANCE_GATES_A1_A11.md))  
**Related Documents:** [`SDK_GUIDE.md`](SDK_GUIDE.md) · [`SUPPORT_MATRIX.md`](../../SUPPORT_MATRIX.md) · [`docs/BUILD_WINDOWS.md`](../BUILD_WINDOWS.md) · [`docs/accessibility/WCAG2ICT_MATRIX.md`](../accessibility/WCAG2ICT_MATRIX.md) · [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md)

> ### Honesty & Status Legend (Zero Fake Passes)
> | Badge | Exact Meaning |
> | :---: | --- |
> | **`IMPLEMENTED (CI)`** | Implemented in Rust workspace and compiled/tested in Linux/Windows CI. |
> | **`CONTRACT STUB`** | Trait boundary and in-memory contract adapter implemented and unit-tested (`crates/platform`), native OS projection/D-Bus/ObjC binding pending Gate A6. |
> | **`PLANNED / IN_PROGRESS`** | Specified in the Addendum; native implementation, packaging pipeline, or signing workflow not yet completed. |
> | **`NOT TESTED (HW)`** | Requires physical target OS / ARM64 / Apple Silicon hardware, Apple Developer / Authenticode signing certificate, or manual QA not available on headless x86_64 Linux CI. |
> | **`BLOCKED (POLICY)`** | Gated on external written provider authorization (`G4` / `A10`) or **strictly prohibited** by provider Terms of Service. |

---

## 1. Operating System, CPU Architecture & Hardware Support Matrix

| Target OS & Arch | Rust Target Triple | Tier | Windowing & Accessibility | `wgpu` 24 GPU Backends (iGPU-First) | Audio (`cpal` / Native) | Keyring (`keyring` 3.6 / Native) | Current Verification Status (2026-12-08) |
| --- | --- | :---: | --- | --- | --- | --- | :---: |
| **Windows 10 / 11 `x86_64`** | `x86_64-pc-windows-msvc` | **Primary Desktop** | Win32 (`eframe`/`winit`) + AccessKit -> **UI Automation (UIA)** | **DX12** (primary), Vulkan (secondary), WARP CPU fallback | **WASAPI** (shared mode, USB/BT hotplug) | **Windows Credential Manager** (`windows-native`) | Build in CI (`IMPLEMENTED`); physical hardware/AT/1000 FPS **`NOT TESTED (HW)`** |
| **Windows 11 `ARM64`** | `aarch64-pc-windows-msvc` | **Addendum ARM64** | Win32 native ARM64 + AccessKit -> **UIA** | **DX12** (Qualcomm Adreno / ARM64 iGPU), WARP fallback | **WASAPI** native ARM64 | **Windows Credential Manager** | **`NOT TESTED (HW)`** *(Requires ARM64 CI cross-check & physical Windows ARM64 device)* |
| **Linux `x86_64` (Wayland & X11)** | `x86_64-unknown-linux-gnu` | **Secondary Desktop + 1 GB RAM Floor** | **Wayland** (native fractional DPI) & **X11** + AccessKit -> **AT-SPI2** | **Vulkan** (Mesa ANV/RADV primary), OpenGL (secondary), `llvmpipe` CPU fallback | **PipeWire** / **PulseAudio** / **ALSA** | **Freedesktop Secret Service** (`gnome-keyring` / KWallet via `sync-secret-service`) | Headless CI tests **`IMPLEMENTED`**; Wayland/X11 desktop, 1 GiB VM, Orca & iGPU **`NOT TESTED (HW)`** |
| **Linux `ARM64` (Wayland & X11)** | `aarch64-unknown-linux-gnu` | **Addendum ARM64 + 1 GB SBC** | **Wayland** & **X11** + AccessKit -> **AT-SPI2** | **Vulkan** (Mesa V3DV / Panfrost / Freedreno), OpenGL ES, `llvmpipe` fallback | **PipeWire** / **ALSA** | **Freedesktop Secret Service** | **`NOT TESTED (HW)`** *(Requires ARM64 Linux CI/cross build & physical ARM64 SBC/laptop)* |
| **macOS `ARM64` (Apple Silicon)** | `aarch64-apple-darwin` | **Addendum Desktop** | Cocoa / AppKit (`eframe`/`winit`) + AccessKit -> **NSAccessibility (VoiceOver)** | **Metal** (Apple M-series unified-memory iGPU) | **CoreAudio** (device hotplug) | **macOS Keychain** (`apple-native`) | **`NOT TESTED (HW)`** *(Requires Apple Silicon hardware, Xcode SDK & Apple Developer account)* |
| **macOS `x86_64` (Intel)** | `x86_64-apple-darwin` | **Compatibility** | Cocoa / AppKit + AccessKit -> **NSAccessibility** | **Metal** (Intel iGPU preferred over dGPU) | **CoreAudio** | **macOS Keychain** | **`NOT TESTED (HW)`** *(Secondary to Apple Silicon; Universal2 optional)* |
| **Android 16 (API 36) `arm64-v8a`** | `aarch64-linux-android` | **Mobile (`apps/mobile`)** | `NativeActivity` + `egui` (16 KB ELF aligned `-z max-page-size=16384`) | **Vulkan** / GLES | **Oboe / AAudio** (`48 kHz` stereo, `AudioFocusRequest`) | **Android Keystore `AES-256-GCM`** (`sec_<key>.enc`) | Hardening in progress (`G1`); physical Android 16 QA **`NOT TESTED (HW)`** |

---

## 2. Native Desktop OS Integration Matrix

| Integration Surface | Windows 10 / 11 (`x86_64` & `ARM64`) | Linux (`x86_64` & `ARM64` — Wayland & X11) | macOS (`ARM64` Apple Silicon & `x86_64`) | Code Location & Current Honest Status |
| --- | --- | --- | --- | --- |
| **OS Media Session & Hardware Media Keys** | **SMTC** (`Windows.Media.SystemMediaTransportControls` via `ISystemMediaTransportControlsInterop::GetForWindow` + `AppUserModelID = ch.zerolog.NativeMusicPlayer`) + hardware media keys (`PlayPause`, `Next`, `Prev`, `Stop`, `Seek`) | **MPRIS 2 D-Bus** (`/org/mpris/MediaPlayer2`, well-known name `org.mpris.MediaPlayer2.zerolog_music_player`) implementing `MediaPlayer2` + `MediaPlayer2.Player` + `PropertiesChanged` | **Now Playing** (`MPNowPlayingInfoCenter` metadata/elapsed time + `MPRemoteCommandCenter` transport/seek callbacks) | Trait & state machine **`IMPLEMENTED`** (`crates/platform/src/media_session.rs`); Windows **`SmtcBridgeStub`** & Linux **`MprisBridgeStub`** (`CONTRACT STUB`); macOS uses `NoopMediaSession` (`PLANNED`); live OS bindings **`NOT TESTED (HW)`** |
| **Taskbar / Dock / Shell Controls** | **Windows Taskbar Thumbnail Toolbar** (`ITaskbarList3`: Prev / Play-Pause / Next buttons + optional taskbar progress state) | Desktop entry (`.desktop`), `xdg-desktop-portal` file picker & URI opener, Wayland app-id (`ch.zerolog.NativeMusicPlayer`) | macOS Dock menu (`Play/Pause`, `Next`, `Previous`) & standard `Cmd+Q` / `Cmd+H` / `Cmd+,` menu bar | **`PLANNED / IN_PROGRESS`** *(Tracked in Gate A6; requires native OS testing)* |
| **System Tray & Mini-Player** | **Strictly Opt-In** (`TrayConfig::default()` has `enabled = false, minimize_to_tray = false`). Applies **ONLY to `PlaybackDomain::Local`** — **NEVER YouTube!** | **Strictly Opt-In** (StatusNotifierItem / Ayatana AppIndicator where desktop supports it). Applies **ONLY to `PlaybackDomain::Local`** — **NEVER YouTube!** | **Strictly Opt-In** (NSStatusItem menu-bar control). Applies **ONLY to `PlaybackDomain::Local`** — **NEVER YouTube!** | Config & menu contract **`IMPLEMENTED`** (`crates/platform/src/tray.rs`); native tray host **`PLANNED / NOT TESTED (HW)`** |
| **Single-Instance & Sleep/Resume** | Lockfile guard (`SingleInstanceGuard`); pauses playback cleanly on Modern Standby/S3 (`SystemSuspend`), never unprompted auto-resume (`SystemResume`) | Lockfile in `$XDG_RUNTIME_DIR` / temp; `logind` `PrepareForSleep` pause hook | Single-instance Cocoa activation + `NSWorkspace.willSleepNotification` pause hook | `SingleInstanceGuard` & `PlatformEvent` **`IMPLEMENTED`** (`crates/platform/src/{single_instance,media_session}.rs`); OS sleep hooks **`NOT TESTED (HW)`** |
| **Safe External Browser Handoff** | Strictly validated `https://` URLs via OS shell API (zero cmd/shell string interpolation, zero `file://` execution) | Strictly validated `https://` URLs via `xdg-open` / portal | Strictly validated `https://` URLs via `NSWorkspace` / `open` | **`IMPLEMENTED`** (`crates/platform/src/external_open.rs`) |
| **Screen Readers (AccessKit)** | UIA -> Microsoft Narrator & NVDA | AT-SPI2 -> GNOME Orca (Wayland & X11) | NSAccessibility -> Apple VoiceOver | `eframe` `accesskit` enabled (`Cargo.toml:45`); virtualized 100k tree & manual AT **`PENDING MANUAL HARDWARE TEST`** ([`WCAG2ICT_MATRIX.md`](../accessibility/WCAG2ICT_MATRIX.md)) |

---

## 3. Packaging, Code Signing & Zero-Admin Deployment Matrix

ZeroLog Music guarantees **non-administrator installation** across every desktop OS, **zero bundled adware/updaters/telemetry daemons**, exact **`SHA256SUMS.txt`**, and a deterministic **CycloneDX 1.5 SBOM (`sbom/sbom.cdx.json`)**.

| Platform & Arch | Distribution Artifact Formats | Requires Admin / Root? | Signing & Trust Verification | User Data & Clean Uninstall Policy | Current Status (2026-12-08) |
| --- | --- | :---: | --- | --- | :---: |
| **Windows (`x86_64` & `ARM64`)** | 1. **Signed Portable `.zip`** (`native-music-player.exe`, `LICENSE`, `README.md`, `SUPPORT_MATRIX.md`, `sbom.cdx.json`, `SHA256SUMS.txt`)<br>2. **Signed Per-User `.msi`** (WiX v4/v5 `<Package Scope="perUser" />` -> `%LOCALAPPDATA%\Programs\ZeroLog\NativeMusicPlayer\`)<br>3. **Signed `.msix`** (user-scope AppX/MSIX package identity with clean virtualized registry & uninstall) | **NO** *(Zero UAC elevation on standard non-admin account)* | SHA-256 **Authenticode** (`signtool.exe /fd SHA256 /tr <RFC3161-TSA>`) on `.exe`, `.msi`, and `.msix`; verified via `Get-AuthenticodeSignature` | Stores DB/cache strictly in `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer\`; secrets in Windows Credential Manager; uninstall includes **unchecked-by-default** optional data & credential purge checkbox ([`docs/BUILD_WINDOWS.md`](../BUILD_WINDOWS.md)) | Portable build procedure **`DOCUMENTED`**; WiX MSI, MSIX, ARM64 & Authenticode signing **`BLOCKED / NOT TESTED`** *(Requires signing cert & Windows test hosts)* |
| **Linux (`x86_64` & `ARM64`)** | 1. **Portable `.tar.gz`** archive (`native-music-player`, docs, `sbom.cdx.json`)<br>2. **AppImage** (self-contained, `--appimage-extract-and-run` FUSE-free compatible, `.desktop` + icons + AppStream XML)<br>3. **`.deb`** (Debian 12/13 & Ubuntu 22.04/24.04+; minimal deps: `libasound2t64\|libasound2`, `libdbus-1-3`, `libsecret-1-0`, `libxkbcommon0` — zero Chromium/Electron deps) | **NO** for `.tar.gz` & **AppImage**;<br>Standard package-manager install for `.deb` | Detached GPG/Minisign/Sigstore signature + `SHA256SUMS.txt` + CycloneDX 1.5 SBOM | Stores DB/cache in `$XDG_DATA_HOME/zerolog-native-music-player` (`~/.local/share/zerolog-native-music-player`, `0o600` DB); secrets in Secret Service | `.tar.gz` script **`DOCUMENTED`**; AppImage, `.deb` & ARM64 packages **`PLANNED / NOT TESTED (HW)`** |
| **macOS (`ARM64` Apple Silicon & `x86_64`)** | Signed & Notarized **`.app` inside `.dmg`** (user drag-install to `~/Applications` or `/Applications`) | **NO** *(Zero root required for `~/Applications`)* | **Hardened Runtime** (`codesign --options runtime --timestamp`) with Apple **Developer ID Application** certificate + **Apple Notarization** (`xcrun notarytool submit --wait` + `xcrun stapler staple`) verified by `spctl --assess -vv` | Stores DB/cache in `~/Library/Application Support/ch.zerolog.native-music-player/`; secrets in macOS Keychain; clean drag-to-Trash uninstall + optional in-app data/keychain purge | **`BLOCKED / NOT TESTED (HW)`** *(Requires macOS hardware & Apple Developer Program account)* |

---

## 4. Mandatory YouTube Player Visibility Rule (Non-Negotiable Compliance Boundary)

> ### STRICT COMPLIANCE LOCK — NO HIDDEN TRAY OR MINI-PLAYER BACKGROUND YOUTUBE PLAYBACK
> Per **YouTube API Services Developer Policies §III.E** (`https://developers.google.com/youtube/terms/developer-policies`), **YouTube Required Minimum Functionality (RMF)** (`https://developers.google.com/youtube/terms/required-minimum-functionality`), and [`policy/PROVIDER_COMPLIANCE.md`](../../policy/PROVIDER_COMPLIANCE.md) (`CMP-YT-03`):
>
> **Hidden system-tray YouTube playback, minimized-to-tray background YouTube audio playback, sub-minimum mini-player YouTube widgets, zero-opacity (`alpha=0.01f`) surfaces, obscured/offscreen WebViews, and audio/video stream separation are STRICTLY PROHIBITED across ALL desktop, mobile, and SDK integrations.**

### 4.1 Enforced Technical Invariants (Every Platform & SDK Consumer)

| Requirement | Enforced Behavior in ZeroLog Music | Verified Code Anchor |
| --- | --- | --- |
| **Minimum Visible Player Dimensions** | Official YouTube IFrame Player (`https://www.youtube.com/iframe_api`) MUST remain visible and unobstructed at `>= 480x320` logical px on Desktop (`>= 200x200` hard RMF floor enforced in JS guard) and `>= 220x220 dp` on Android, with official controls intact (`controls: 1`) and ads/attribution unmodified. | `apps/desktop/src/local_bridge.rs:285,307,501-518`<br>`apps/mobile/android/.../MainActivity.java:77,710,924,999` |
| **Immediate Pause on Hide / Minimize / Tray** | Whenever `PlaybackDomain::YouTube` is active and the window is minimized, occluded, hidden (`document.hidden == true`), moved to system tray, resized below `200x200 px`, or backgrounded (`onPause` / `onStop`), playback **MUST pause immediately**. | `local_bridge.rs:510-518` (`enforceVisible` + `visibilitychange`)<br>`MainActivity.java` (`onPause`, `onStop`, `ytSetVideoBoxInstance`) |
| **Opt-In Tray & Mini-Player Exclusively Scoped to Local** | Opt-in System Tray (`TrayConfig::minimize_to_tray`) and any compact Mini-Player mode apply **EXCLUSIVELY** to `PlaybackDomain::Local` (local files, public HTTPS radio, user-operated self-hosted servers). Attempting to minimize to tray while YouTube is playing pauses YouTube cleanly and displays an honest disclosure notice. | `crates/platform/src/tray.rs` + `PlaybackDomain` contract (`docs/ARCHITECTURE.md` §3) |
| **OS Media Session (SMTC / MPRIS / Now Playing) Guard** | Inbound OS media `Play` / `PlayPause` events from lock-screen / taskbar / tray controls **MUST NOT** start or resume a hidden/minimized YouTube IFrame player in the background; they may only bring the visible YouTube window to the foreground or control `PlaybackDomain::Local`. | Gate A6 mandatory invariant (verified before native SMTC/MPRIS/Now Playing activation) |
| **Hard DSP / Audio-Cache Block** | `PlaybackDomain::YouTube` (and `PlaybackDomain::Spotify`) hard-block local 10-band EQ, ReplayGain, audio capture, and offline stream caching (`allows_local_dsp() == false`, `allows_offline_audio_cache() == false`). | `crates/core/src/policy.rs::MultiServicePolicy::can_apply_dsp` |

---

## 5. Product Edition × Platform Readiness Matrix

| Product Edition | Cargo Feature Profile | Windows (`x64` / `ARM64`) | Linux (`x64` / `ARM64` + 1 GB Floor) | macOS (`ARM64` / `x64`) | Android 16 (`arm64-v8a`) | External Provider Permission Required? |
| --- | --- | :---: | :---: | :---: | :---: | :---: |
| **Edition 1: ZeroLog Music Core** *(Local, Radio, Self-Hosted, Bandcamp handoff, Offline Transfer)* | `edition-core` | `x64`: CI `PASS`, HW/Sign `NOT TESTED`<br>`ARM64`: `NOT TESTED (HW)` | `x64`: CI `PASS`, 1 GB VM `NOT TESTED`<br>`ARM64`: `NOT TESTED (HW)` | `NOT TESTED (HW)` | `IN_PROGRESS` (`G1`) | **NO** *(Unrestricted MIT Track 1 — pending engineering/HW gates & Owner `G8`/`A11`)* |
| **Edition 2: Multi-Provider `[Gated]`** | `edition-multi-gated` | Fail-closed (`BLOCKED` for public commercial multi-user) | Fail-closed (`BLOCKED`) | `NOT TESTED (HW)` + `BLOCKED` | Fail-closed (`BLOCKED`) | **YES (`G4` / `A10`)** *(Commercial providers fall back to truthful `https://` Official Handoff)* |
| **Edition 3: ZeroLog Music Y** *(YouTube Music Single-Provider Proposal)* | `edition-youtube-proposal` | Code `PASS` / Public OAuth & Quota **`BLOCKED (G4)`** | Code `PASS` / Public OAuth & Quota **`BLOCKED (G4)`** *(1 GB RAM subject to Section 5 Escalation Rule)* | `NOT TESTED (HW)` + **`BLOCKED (G4)`** | Code `PASS` / Public OAuth **`BLOCKED (G4)`** | **YES (`G4` / `T5` / `A10`)** *(Google OAuth verification, YouTube API Audit, Data Portability verification)* |
| **Edition 4: ZeroLog Music S** *(Spotify Single-Provider Proposal)* | `edition-spotify-proposal` (`spotify-standalone`) | Code `PASS` / Policy & Quota **`BLOCKED (G4)`** | Code `PASS` / Policy & Quota **`BLOCKED (G4)`** *(1 GB RAM subject to Section 5 Escalation Rule)* | `NOT TESTED (HW)` + **`BLOCKED (G4)`** | Code `PASS` / Policy & Quota **`BLOCKED (G4)`** | **YES (`G4` / `T5` / `A10`)** *(Written Spotify §III.5/§III.11/§III 3.13 + Extended Quota / pilot approval)* |
| **MIT Native Desktop SDK (`music-sdk`)** | `local-audio`, `sqlite-fts5`, `eco-1gb-profile`, etc. | **`IN_PROGRESS` (Gate A8)** | **`IN_PROGRESS` (Gate A8)** | **`IN_PROGRESS` (Gate A8)** | N/A (Desktop SDK) | **NO** *(MIT core only; excludes all commercial provider SDKs/APIs/tokens/content)* |
