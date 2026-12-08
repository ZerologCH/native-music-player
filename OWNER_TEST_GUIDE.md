# ZeroLog Music — Turnkey Owner Laptop & Smartphone Test Guide (`OWNER_TEST_GUIDE.md`)

**Prepared For:** Gian-Luca Luongo (ZeroLog Owner)  
**Date:** 2026-12-08  
**Branch:** `feat/compliance-security-v021`  
**Purpose:** Simple, safe, 100% local real-device validation of ZeroLog Music on your **laptop** (Windows 10/11, Linux, or macOS) and **Android smartphone (`arm64-v8a`)** to gather honest physical-hardware evidence for Gates **`A3`** (iGPU 1,000 FPS), **`A4`** (memory/1 GiB), **`A6`** (accessibility/AT), **`A7`** (energy/power modes), and **`A9`** (platform).

---

## 1. Safety, Privacy & Zero-Upload Guarantee

Before running anything, here is what these tests will — and will **never** — do:

- **Zero automatic uploads & zero telemetry:** Neither ZeroLog Music nor the validation scripts upload files, phone home, or transmit analytics anywhere. Everything stays in a single timestamped folder on your machine until *you* inspect and choose to share it manually.
- **No weakening OS security:** You do **NOT** need to disable Windows Defender, SmartScreen, macOS Gatekeeper, Linux security modules, or Android Play Protect.
- **Isolated test profile:** Both laptop scripts point `LOCALAPPDATA`/`APPDATA` (Windows) or `XDG_DATA_HOME`/`XDG_CONFIG_HOME`/`XDG_CACHE_HOME` (Linux/macOS) to a temporary folder that is cleaned up automatically on exit or `Ctrl+C`. Your personal ZeroLog library, preferences, and OS keyring are untouched.
- **Zero competitor launching (Gate `G5` / Spotify Policy §III 3.13):** The scripts NEVER launch, inspect, or benchmark Spotify Desktop or YouTube Music Web.
- **Automatic privacy redaction:** The scripts collect only generic technical hardware info (OS build, CPU model/cores, RAM, GPU model/driver, display resolution/refresh, AC/battery status) and automatically strip/redact your **username**, **hostname**, **home directory paths** (`<REDACTED_HOME>`), **IP addresses**, **MAC addresses**, **serial numbers**, **emails**, and **token/credential patterns**.
- **Small disk footprint & safe abort:** Output bundles take **`< 50 MiB`** (typically `2–12 MiB`). Pressing **`Ctrl+C`** at any moment cleanly terminates child processes and removes the isolated temp folder.

---

## 2. Laptop Validation Quick Start (Windows / Linux / macOS)

### 2.1 Choose Your Binary
If you already have a built `native-music-player` / `native-music-player.exe` binary, pass it directly to the script. If building locally from this repository first:

```bash
# Default gated edition (recommended for full UI/diagnostics validation)
cargo build --release --locked -p native-music-player --features cpal-output,os-keyring

# Optional: 100% local/radio Edition 1 (ZeroLog Music Core)
cargo build --release --locked -p native-music-player --no-default-features --features edition-core,cpal-output
```

*(Note on Windows unsigned local builds: if Windows SmartScreen prompts on a locally compiled or unsigned test `.exe`, verify the SHA-256 hash matches your build and choose **More info -> Run anyway** — never disable Defender globally.)*

### 2.2 Run on Windows 10/11 (PowerShell)

Open PowerShell in the repository root:

```powershell
# Preview exact plan and disk estimate without executing anything
.\scripts\owner-test\run-laptop-validation.ps1 -Suite Quick -DryRun

# 1) Fast 30-second smoke + device validation (recommended first run)
.\scripts\owner-test\run-laptop-validation.ps1 -Suite Quick

# 2) Full automated suite (Startup + Memory + Transfer 100k + CPU Scene)
.\scripts\owner-test\run-laptop-validation.ps1 -Suite All

# 3) Run any individual suite on demand
.\scripts\owner-test\run-laptop-validation.ps1 -Suite Startup
.\scripts\owner-test\run-laptop-validation.ps1 -Suite Memory
.\scripts\owner-test\run-laptop-validation.ps1 -Suite Transfer
.\scripts\owner-test\run-laptop-validation.ps1 -Suite CpuScene

# Optional: point explicitly to a pre-built executable
.\scripts\owner-test\run-laptop-validation.ps1 -ZeroLogExe .\dist\native-music-player.exe -Suite All
```

### 2.3 Run on Linux or macOS (Bash)

Open a terminal in the repository root:

```bash
# Preview exact plan and disk estimate without executing anything
./scripts/owner-test/run-laptop-validation.sh --suite Quick --dry-run

# 1) Fast 30-second smoke + device validation (recommended first run)
./scripts/owner-test/run-laptop-validation.sh --suite Quick

# 2) Full automated suite (Startup + Memory + Transfer 100k + CPU Scene)
./scripts/owner-test/run-laptop-validation.sh --suite All

# 3) Run any individual suite on demand
./scripts/owner-test/run-laptop-validation.sh --suite Startup
./scripts/owner-test/run-laptop-validation.sh --suite Memory
./scripts/owner-test/run-laptop-validation.sh --suite Transfer
./scripts/owner-test/run-laptop-validation.sh --suite CpuScene

# Optional: point explicitly to a pre-built binary
./scripts/owner-test/run-laptop-validation.sh --bin ./dist/native-music-player --suite All
```

### 2.4 What Each Selectable Suite Measures

| Suite | Approx. Time | What It Runs | Notes |
| --- | :---: | --- | --- |
| **`Quick`** | ~15–30 s | `--diagnostics`, `--print-capabilities`, `--validate-device --out-dir <DIR>` (when supported; falls back to `--bench-startup-frame` + `--bench-10k`) | Fast end-to-end health, GPU/audio/power detection, zero-telemetry check |
| **`Startup`** | ~20–45 s | Cold probe + 30 warm startup trials (`--bench-full --tracks 10000`) | Captures median, p95, and 95% bootstrap CI |
| **`Memory`** | ~30–60 s | 100k library scale + idle/active RSS + peak HWM + all-thread wakeups (`--bench-full --trials 10 --tracks 100000`) | Checks native idle RAM (`<= 30 MiB` budget) and `0.00%` idle CPU |
| **`Transfer`** | ~10–25 s | `--bench-transfer-100k` | Tests 100k JSON/CSV/M3U8 streaming, 250-item adversarial matcher precision, and CSV/ZIP safety |
| **`CpuScene`** | ~10–20 s | `--bench-1000fps-cpu` | Measures 5,000-frame headless `1920x1080` 100k CPU scene layout/tessellation (**clearly labeled `CpuSceneThroughput` — NOT physical iGPU Gate `A3`!**) |
| **`All`** | ~1.5–3 min | Runs `--validate-device` (if available) + `Quick`, `Startup`, `Memory`, `Transfer`, and `CpuScene` into one bundle | Recommended before returning a complete laptop bundle |

---

## 3. Laptop Interactive & Manual Checks (Section 7.1)

After the automated script completes, open `test-checklist.md` inside your generated `owner-validation-YYYYMMDD-HHMMSS/` folder and launch the GUI once in a clean session (`./target/release/native-music-player --music-dir /path/to/test-music`) to verify these **8 manual areas**:

### 3.1 Quick Smoke
- [ ] App opens cleanly with zero crash, zero unprompted audio autoplay (`autoplay_on_restart == false`), and zero unsolicited network popups.
- [ ] Adding a local test folder scans and plays local audio (FLAC / MP3 / AAC / OGG / WAV) cleanly, and 10-band EQ toggles smoothly.
- [ ] Switch between all three layouts (`Ctrl+1` Library, `Ctrl+2` Discovery, `Ctrl+3` Classic) while music plays — audio never glitches or stops.

### 3.2 Startup Feel
- [ ] Close and relaunch the app 3 times: confirm window appears immediately with crisp text (`Figtree` + `JetBrains Mono`) and no blank white flash.

### 3.3 GPU Throughput & Local Diagnostic HUD
- [ ] Open **Settings** (`Ctrl+,`) -> **Leistung & Energieprofil** -> toggle **Local Diagnostic HUD** ON (confirm it defaulted to OFF).
- [ ] Observe live **FPS / Frame ms / RSS** while idle (should drop to `0 Hz` / static idle when hands are off the mouse/keyboard!) and while rapidly scrolling your track list.
- [ ] Confirm in `device-info.json` / `--diagnostics` that your integrated GPU (`IntegratedGpu`) was preferred over a discrete GPU on hybrid laptops.
- [ ] *(Note: headless `--suite CpuScene` validates CPU tessellation only. True Gate `A3` `>= 1,000 FPS` requires an uncapped windowed `GpuCompletedPresent >= 60 s` run on a physical reference iGPU such as Intel Iris Xe / AMD Radeon 780M.)*

### 3.4 Display Presentation
- [ ] Scroll continuously through a large playlist or search results (`Ctrl+F`) — confirm smooth frame pacing, no visual tearing, and clean ellipsis truncation.
- [ ] Resize the window smoothly down to **`1024x600`** (and fullscreen/maximized) — confirm the Queue Drawer (`Q`) collapses cleanly and no primary transport button disappears.

### 3.5 Memory (OS Monitor Spot-Check)
- [ ] Check OS memory monitor (**Windows:** Task Manager -> Details -> *Memory (active private working set)*; **Linux:** `ps -o rss,vsz,comm -p $(pidof native-music-player)`; **macOS:** Activity Monitor -> *Memory*):
  - Idle (app open, paused, hands off 15 s) — record MiB in `test-checklist.md` (native idle budget: `<= 30 MiB`).
  - Interactive (browsing/searching library) — record MiB (budget: `<= 60 MiB`).
  - Active local playback (with EQ open) — record MiB (budget: `<= 100 MiB`).

### 3.6 Energy & Battery Observation (Gate `A7`)
- [ ] Unplug laptop from AC power (run on battery). Open **Settings (`Ctrl+,`)** and verify power status shows **`BATTERY`**.
- [ ] Leave ZeroLog open and idle (paused) for 5 minutes: confirm CPU stays near `0.0%` and laptop fans stay silent.
- [ ] Play local audio for 10 minutes in **`Automatic`** and **`Eco`** profiles; note subjective heat/battery feel (and optionally attach an OS energy snippet — e.g. Windows `powercfg /batteryreport`, Linux `powerstat`, macOS `powermetrics`, or USB-C PD watt meter readings — after redacting any device serial numbers).

### 3.7 Accessibility Verification (Gate `A6`)
- [ ] **Keyboard-only navigation (no mouse):** Press `Tab` / `Shift+Tab` across Sidebar, Search (`Ctrl+F`), Track List, Queue Drawer (`Q`), Transport Bar, Settings (`Ctrl+,`), EQ, and Transfer Workbench (`Ctrl+Shift+T`). Confirm crisp `2 dp` visible focus rings and `Esc` closes every modal cleanly.
- [ ] **`200%` Text Scaling:** In **Settings (`Ctrl+,`)**, click the **`200%`** scaling preset. Test at both your native resolution and a **`1024x600`** window — record any clipped labels or overlapping controls in `test-checklist.md`!
- [ ] **Themes & High Contrast:** Switch through **Dark**, **Light**, **High Contrast Dark**, and **High Contrast Light**, plus toggle **Reduced Motion** — confirm clean contrast and instant transitions.
- [ ] **Screen Reader Spot-Check:** Turn on your OS built-in screen reader (**Windows:** Microsoft Narrator `Win+Ctrl+Enter` or NVDA; **Linux:** GNOME Orca `Super+Alt+S`; **macOS:** VoiceOver `Cmd+F5`) and run through launching, tabbing, searching (`Ctrl+F`), starting/pausing a local track, and opening Settings. Record exact spoken issues in `test-checklist.md` (be brutally honest — defects found here directly guide Gate `A6` fixes!).

### 3.8 Power Modes (`Automatic`, `Balanced`, `Eco`, `Extreme Performance`)
- [ ] Open **Settings (`Ctrl+,`) -> Leistung & Energieprofil** and test all 4 modes:
  1. **`Automatic (Default)`:** Confirm it is selected by default on clean start and NEVER activates `Extreme Performance` while on battery.
  2. **`Balanced`:** Confirm smooth normal animations and responsive playback.
  3. **`Eco`:** Confirm cover-cache budget drops to `8 MiB`, animations/ambient tint are disabled, and playback stays smooth.
  4. **`Extreme Performance`:** Confirm an explicit **thermal & battery warning banner** appears when selected, and switch back to `Automatic` afterward.

---

## 4. Smartphone Validation Guide — Android `arm64-v8a` (Section 7.2)

### 4.1 Safe Installation (No Disabling Android Security)
- Install the built `arm64-v8a` APK via standard USB debugging (`adb install -r ZeroLogMusic-arm64-v8a.apk`) from your own laptop. Do **NOT** disable Google Play Protect or unlock the bootloader.
- Grant **`READ_MEDIA_AUDIO`** only when prompted for local music scanning; do NOT grant unrelated permissions (ZeroLog does not request location, camera, microphone, or contacts).
- Prepare a small local test folder on the phone containing:
  - 1× FLAC, 1× MP3, 1× M4A/AAC, 1× OGG/WAV track
  - At least 2 tracks with **Unicode & special characters** in filenames/tags (e.g., `Zürich_ÄÖÜ_ß.flac`, `Café_Été_日本語_🎵.mp3`)
  - 1× exported `.json` or `.csv` playlist file (including a track titled `=SUM(1,2)` or `＝TEST` to verify safe CSV import/export!)

### 4.2 Smartphone Test Checklist (Record Results in `test-checklist.md`)

1. **Portrait & Landscape Rotation (4-Inset Handling):**
   - [ ] Rotate the phone smoothly between Portrait, Landscape Left, and Landscape Right while browsing playlists, viewing Now Playing, and opening Settings.
   - [ ] Confirm status bar, bottom gesture/nav bar, camera punch-hole/notch, and rounded corners NEVER overlap buttons, headers, or the transport bar.
2. **`48 dp` Touch Targets:**
   - [ ] Tap every bottom navigation tab, track row, play/pause, previous/next, seek bar, favorite/like button, EQ slider, and close icon one-handed with your thumb. Confirm comfortable hit accuracy (`>= 48 dp` effective targets) with zero accidental neighbor taps.
3. **Android TalkBack (Accessibility — Gate `A6`):**
   - [ ] Enable **Settings -> Accessibility -> TalkBack** on Android.
   - [ ] Swipe right/left through the main screen, track list, Now Playing transport buttons, and Settings. Verify logical reading order, clear spoken button names, and double-tap activation. Disable TalkBack when done.
4. **`200%` System Font Scaling:**
   - [ ] Set **Android Settings -> Display -> Display size and text -> Font size** to maximum (`200%`).
   - [ ] Reopen ZeroLog Music and inspect Home/Library, Search, Now Playing, and Settings. Note any clipped text, cut-off buttons, or layout overflow. Reset font size afterward.
5. **Lifecycle, Suspend & Bluetooth Audio:**
   - [ ] Start local playback, press Home (background), lock the screen, and unlock: confirm clean lifecycle handling and zero crashes on resume.
   - [ ] Connect Bluetooth headphones/earbuds, play/pause, then turn off or disconnect Bluetooth: confirm audio pauses cleanly (never blasts unexpectedly from the phone speaker) and reconnects cleanly.
   - [ ] *(If testing visible official YouTube IFrame playback on a gated build):* Press Home or lock the screen while a YouTube video is playing -> confirm YouTube playback **pauses immediately** (mandatory YouTube RMF visibility rule).
6. **Local Audio Playback & EQ:**
   - [ ] Play FLAC, MP3, AAC/M4A, OGG, and WAV files, seek forward/backward rapidly, and adjust the 10-band EQ. Confirm zero pops, crackles, speed drift, or hangs.
7. **Offline Transfer File Picker:**
   - [ ] Open the Transfer / Import-Export screen and pick a local `LibraryExport` JSON, CSV, M3U8, or Google Takeout ZIP via Android's native system file picker (SAF). Confirm clean import/export without requesting broad storage permissions.
8. **Unicode & Special Filenames:**
   - [ ] Verify tracks with German umlauts (`äöüß`), accented characters (`éèêç`), CJK (`日本語`), emoji, and leading CSV formula characters (`=`, `+`, `＝`) display cleanly, play normally, and export safely.
9. **Thermal & Power Observation:**
   - [ ] Play local music continuously for 15–20 minutes, then pause and leave idle for 5–10 minutes. Note device warmth (cool / slightly warm / hot) and approximate battery `%` drop in `test-checklist.md`.

*(Optional sanitized Android logcat capture ONLY if a crash or bug occurs: `adb logcat -d -s RustStdoutStderr:V ZeroLogMusic:V AndroidRuntime:E > android-log.txt` — inspect and redact any personal filenames before sharing!)*

---

## 5. Inspecting & Manually Returning the Bundle

Each laptop script run creates a single clean folder:

```text
owner-validation-results/
  owner-validation-YYYYMMDD-HHMMSS/
    device-info.json        # Auto-detected hardware/OS/GPU/display/power (privacy-redacted)
    benchmark-summary.md    # Human-readable summary of all executed automated suites
    raw-timings.json        # Structured raw JSON outputs (diagnostics, capabilities, benchmarks)
    test-checklist.md       # Fill in your laptop (§3) + smartphone (§4) manual checks here
    sanitized-run.log       # Redacted console log from the automated run
    manifest-sha256.txt     # SHA-256 checksums of every file in the bundle
```

### 5.1 30-Second Privacy Check Before Sharing
Before zipping and sharing the folder back, run a quick local search to verify **none** of your personal identifiers leaked anywhere inside the folder:

**Windows (PowerShell):**
```powershell
$Dir = ".\owner-validation-results\owner-validation-YYYYMMDD-HHMMSS"
Select-String -Path "$Dir\*" -Pattern $env:USERNAME, $env:COMPUTERNAME -SimpleMatch
# Expected output: NOTHING (zero matches)!
```

**Linux / macOS (Bash):**
```bash
DIR="./owner-validation-results/owner-validation-YYYYMMDD-HHMMSS"
grep -rnF -e "$USER" -e "$(hostname)" "$DIR" || echo "CLEAN: zero username/hostname matches"
```

### 5.2 Recompute Checksums After Editing `test-checklist.md` & Share Manually
Once you have filled in your manual laptop & smartphone notes in `test-checklist.md`:

- **Windows (PowerShell):**
  ```powershell
  $Dir = ".\owner-validation-results\owner-validation-YYYYMMDD-HHMMSS"
  Get-ChildItem -Path $Dir -File | Where-Object { $_.Name -ne "manifest-sha256.txt" } | Sort-Object Name |
    ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant(), $_.Name } |
    Set-Content -Encoding UTF8 (Join-Path $Dir "manifest-sha256.txt")
  Compress-Archive -Path $Dir -DestinationPath "$Dir.zip" -Force
  ```
- **Linux / macOS (Bash):**
  ```bash
  DIR="./owner-validation-results/owner-validation-YYYYMMDD-HHMMSS"
  (cd "$DIR" && find . -maxdepth 2 -type f ! -name "manifest-sha256.txt" | sort | sed 's|^\./||' | xargs sha256sum > manifest-sha256.txt)
  zip -r "${DIR}.zip" "$DIR"
  ```

Share the resulting `.zip` file back directly in your workspace / handoff channel. **Nothing is ever uploaded automatically.**
