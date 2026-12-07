# Build and Packaging Guide — Windows 11 x64 (Primary) & Linux x64 (Secondary)

**Applies to:** `native-music-player` v0.1.0 (100% MIT License)  
**Primary Release Target:** Windows 11 x64 (`x86_64-pc-windows-msvc`)  
**Secondary Release Target:** Linux x64 (`x86_64-unknown-linux-gnu`)

This guide covers reproducible release builds, native audio/keyring feature activation, non-admin Windows portable ZIP packaging, per-user installer requirements (WiX / NSIS), SHA-256 checksums, CycloneDX 1.5 SBOM generation, Linux x64 builds, and the mandatory manual Windows 11 hardware verification matrix.

---

## 1. Windows 11 x64 Prerequisites

Install the following toolchain components on a clean Windows 11 x64 build host:

1. **Rust Toolchain (`>= 1.81`, MSVC target):**
   - Install `rustup-init.exe` from https://rustup.rs/
   - Ensure the default host triple is `x86_64-pc-windows-msvc`:
     ```powershell
     rustup default stable-x86_64-pc-windows-msvc
     rustc --version
     cargo --version
     ```
2. **Visual Studio 2022 Build Tools (MSVC):**
   - Install **Visual Studio 2022 Build Tools** (or Community/Professional) with the workload **Desktop development with C++**, including:
     - MSVC v143 - VS 2022 C++ x64/x86 build tools
     - Windows 11 SDK (`10.0.22621.0` or newer)
3. **Optional Packaging, Security & Signing Tools:**
   - Supply-chain checks: `cargo install cargo-deny cargo-audit`
   - SBOM generation: Node.js `>= 20` (zero external npm packages required for `sbom/generate-sbom.mjs`)
   - MSI installer: WiX Toolset v4 or v5 (`dotnet tool install --global wix`)
   - NSIS installer (alternative): NSIS `3.x` (`makensis.exe`)
   - Code signing: `signtool.exe` (included with Windows 11 SDK)

---

## 2. Building on Windows 11 x64

All release builds use `--locked` to enforce exact `Cargo.lock` reproducibility and the workspace release profile (`opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = "symbols"`, `panic = "abort"`).

### 2.1 Default Multi-Service MIT Release (WASAPI + Windows Credential Manager)

```powershell
cargo build --release --locked -p native-music-player --features cpal-output,os-keyring
```

What these features enable:
- `multi-service` (default): enables `Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp` (`external-only`), and policy-gated/blocked commercial roadmap adapters with strict non-mixing enforcement.
- `cpal-output`: enables native `cpal` (`0.15`) WASAPI shared-mode audio output, hardware device enumeration, and hotplug recovery.
- `os-keyring`: enables `keyring` (`3.6`) backed by **Windows Credential Manager** so OAuth tokens and self-hosted server credentials never touch plaintext config files or SQLite.

Output binary: `target\release\native-music-player.exe`

### 2.2 Isolated Spotify Standalone Candidate Profile (Policy-Separated)

Per [ADR-003](adr/ADR-003-spotify.md) and Spotify Developer Policy III.5 / III.7 / III.11, Spotify must never be distributed in a combined multi-service build without prior written Spotify approval. To compile the isolated standalone candidate profile:

```powershell
cargo build --release --locked -p native-music-player --no-default-features --features spotify-standalone,cpal-output,os-keyring
```

- Competing commercial providers are excluded at compile time.
- Native DSP (`TenBandEq`, `ReplayGainConfig`) is bypassed for Spotify playback paths.
- Never enable `spotify-approved-combined` unless written Spotify approval is documented in `docs/adr/ADR-003-spotify.md`.

### 2.3 Pre-Packaging Verification Commands

```powershell
# Quality and policy regression checks
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p nmp-providers --no-default-features --features spotify-standalone
cargo deny check
cargo audit

# Runtime sanity checks on the compiled binary
.\target\release\native-music-player.exe --diagnostics
.\target\release\native-music-player.exe --print-capabilities
.\target\release\native-music-player.exe --bench-10k
```

---

## 3. Portable ZIP Packaging (Zero Admin Privileges Required)

The portable distribution runs directly from any user-writable directory (for example `C:\Users\<user>\Apps\NativeMusicPlayer\` or a USB drive) with zero administrator privileges and zero UAC elevation.

### 3.1 Required Portable Archive Layout

```text
native-music-player-0.1.0-windows-x64-portable/
├── native-music-player.exe        # Release binary (--features cpal-output,os-keyring)
├── LICENSE                        # MIT License text
├── README.md                      # Real features, limits, and CLI usage
├── SUPPORT_MATRIX.md              # Honest 14-provider gate & codec matrix
├── sbom.cdx.json                  # Deterministic CycloneDX 1.5 SBOM
└── SHA256SUMS.txt                 # SHA-256 checksums for verification
```

### 3.2 User Data & Security Boundaries

- **Settings, SQLite DB, and Cover Cache:** Stored under `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer\` (protected by standard Windows per-user NTFS ACLs). The executable never attempts to write into `C:\Program Files\` or `HKLM`.
- **Secrets:** Stored exclusively in Windows Credential Manager under scoped `nmp:<provider>:<account>` targets; never written to the portable directory.
- **Zero Auto-Execution of Updates:** The binary does not silently download or execute unverified update payloads.

### 3.3 PowerShell Assembly Script (Portable ZIP + SHA-256)

```powershell
$Version = "0.1.0"
$Stage   = "dist\native-music-player-$Version-windows-x64-portable"
$ZipPath = "dist\native-music-player-$Version-windows-x64-portable.zip"

# Generate deterministic SBOM first
node sbom/generate-sbom.mjs

Remove-Item -Recurse -Force $Stage -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path $Stage | Out-Null

Copy-Item "target\release\native-music-player.exe" "$Stage\"
Copy-Item "LICENSE", "README.md", "SUPPORT_MATRIX.md" "$Stage\"
Copy-Item "sbom\sbom.cdx.json" "$Stage\sbom.cdx.json"

# Compute per-file SHA-256 checksums inside the package
Get-ChildItem -Path $Stage -File | Sort-Object Name | ForEach-Object {
    $h = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$h  $($_.Name)"
} | Set-Content -Encoding UTF8 "$Stage\SHA256SUMS.txt"

Compress-Archive -Path $Stage -DestinationPath $ZipPath -Force

# Compute release archive checksum
$ZipHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
"$ZipHash  $(Split-Path -Leaf $ZipPath)" | Set-Content -Encoding UTF8 "dist\SHA256SUMS.txt"
Get-Content "dist\SHA256SUMS.txt"
```

---

## 4. Windows Installer Checklist (WiX v4/v5 MSI or NSIS)

Both MSI (WiX) and NSIS per-user installers must satisfy every requirement below before release sign-off:

- [ ] **Per-User Scope Only (No Admin Rights Required):**
  - WiX: `<Package Scope="perUser" InstallerVersion="500" ... />` installing to `[LocalAppDataFolder]Programs\ZeroLog\NativeMusicPlayer\`.
  - NSIS: `RequestExecutionLevel user`, `InstallDir "$LOCALAPPDATA\Programs\ZeroLog\NativeMusicPlayer"`.
  - Verified on a standard (non-Administrator) Windows 11 account without triggering UAC elevation.
- [ ] **Shortcuts & Shell Registration:**
  - Creates Start Menu shortcut under `%APPDATA%\Microsoft\Windows\Start Menu\Programs\ZeroLog\ZeroLog Native Music Player.lnk`.
  - Desktop shortcut is optional (checkbox unchecked or user-selectable).
  - Sets explicit `System.AppUserModel.ID` (`ch.zerolog.NativeMusicPlayer`) on the shortcut so Windows SMTC media controls display the proper app identity.
  - Registers Add/Remove Programs metadata strictly under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\ZeroLogNativeMusicPlayer` (display name, version, publisher `ZeroLog`, MIT license link, uninstall string, estimated size).
- [ ] **Installed Payload:**
  - `native-music-player.exe`, `LICENSE`, `README.md`, `SUPPORT_MATRIX.md`, `sbom.cdx.json`.
  - Zero bundled third-party adware, telemetry services, background updater daemons, or global DLL registrations.
- [ ] **Clean Uninstallation:**
  - Gracefully checks for / closes any running `native-music-player.exe` instance before removing files.
  - Removes all installed binaries, Start Menu/Desktop shortcuts, and `HKCU` uninstall registry entries.
- [ ] **Optional Uninstall Data-Purge Dialog:**
  - Displays an explicit, **unchecked-by-default** confirmation checkbox during uninstall: *"Also delete local music library index, settings, cover cache, and saved Windows Credential Manager entries"*.
  - If unchecked: preserves `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer\` and credentials for future reinstalls.
  - If checked: deletes `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer\` recursively and removes stored `nmp:*` credentials from Windows Credential Manager.
- [ ] **Code Signing & Checksums:**
  - Sign `native-music-player.exe` and the `.msi` / `.exe` installer with SHA-256 Authenticode and an RFC 3161 timestamp server when a signing certificate is available:
    ```powershell
    signtool.exe sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /d "ZeroLog Native Music Player" `
        "target\release\native-music-player.exe"
    Get-AuthenticodeSignature "target\release\native-music-player.exe" | Format-List Status, SignerCertificate, TimeStamperCertificate
    ```
  - Publish `SHA256SUMS.txt` covering the portable `.zip`, installer `.msi`/`.exe`, and `sbom.cdx.json`.

---

## 5. Supply-Chain Artifacts: SBOM and SHA-256 Verification

### 5.1 Deterministic CycloneDX 1.5 SBOM

Generate `sbom/sbom.cdx.json` from `Cargo.lock` and `web/package-lock.json` using the zero-dependency Node ESM script:

```bash
node sbom/generate-sbom.mjs --strict
```

The `--strict` flag fails the release build if either lockfile is missing. Output is deterministic for identical lockfile inputs (lexicographically sorted components, PURLs, SHA-256/SHA-512 hashes, and content-derived RFC 4122 serial number).

### 5.2 Verifying Checksums

Windows (PowerShell):

```powershell
Get-FileHash -Algorithm SHA256 .\native-music-player-0.1.0-windows-x64-portable.zip
```

Linux / macOS:

```bash
sha256sum -c SHA256SUMS.txt
```

---

## 6. Linux x64 Build Guide (Secondary Target)

Linux x64 (`Wayland` + `X11`, `Vulkan` / `OpenGL` via `wgpu`, `PipeWire` / `PulseAudio` / `ALSA` via `cpal`, `MPRIS` via D-Bus, and Freedesktop Secret Service via `keyring`) is the secondary build target.

### 6.1 System Dependencies

**Debian / Ubuntu (22.04 / 24.04+):**

```bash
sudo apt-get update
sudo apt-get install -y \
  build-essential \
  pkg-config \
  libasound2-dev \
  libdbus-1-dev \
  libssl-dev \
  libwayland-dev \
  libxkbcommon-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libsecret-1-dev
```

**Fedora (40+):**

```bash
sudo dnf install -y \
  gcc pkg-config alsa-lib-devel dbus-devel openssl-devel \
  wayland-devel libxkbcommon-devel libxcb-devel libsecret-devel
```

**Arch Linux:**

```bash
sudo pacman -S --needed \
  base-devel pkgconf alsa-lib dbus openssl wayland libxkbcommon libxcb libsecret
```

### 6.2 Building and Testing on Linux x64

```bash
# Default multi-service build with native ALSA/PipeWire/PulseAudio and Secret Service keyring
cargo build --release --locked -p native-music-player --features cpal-output,os-keyring

# Isolated Spotify standalone candidate profile
cargo build --release --locked -p native-music-player --no-default-features --features spotify-standalone,cpal-output,os-keyring

# Verification & diagnostics
cargo test --workspace
./target/release/native-music-player --diagnostics
./target/release/native-music-player --print-capabilities
./target/release/native-music-player --bench-10k
```

### 6.3 Linux Archive Packaging

```bash
VERSION="0.1.0"
STAGE="dist/native-music-player-${VERSION}-linux-x64"
node sbom/generate-sbom.mjs
rm -rf "${STAGE}" && mkdir -p "${STAGE}"
cp target/release/native-music-player LICENSE README.md SUPPORT_MATRIX.md "${STAGE}/"
cp sbom/sbom.cdx.json "${STAGE}/sbom.cdx.json"
tar -C dist -czf "dist/native-music-player-${VERSION}-linux-x64.tar.gz" "native-music-player-${VERSION}-linux-x64"
(cd dist && sha256sum "native-music-player-${VERSION}-linux-x64.tar.gz" > SHA256SUMS-linux.txt)
```

Runtime notes on Linux:
- Ensure a Secret Service provider (`gnome-keyring` or KWallet Secret Service portal) is unlocked when using `--features os-keyring`.
- PipeWire users typically route through `pipewire-alsa` / `pipewire-pulse`; `libasound2-dev` is required at compile time by `cpal`.

---

## 7. Manual Windows 11 Hardware Verification Matrix

Execute this matrix on documented physical Windows 11 x64 reference hardware (record CPU model, iGPU/dGPU models, GPU driver versions, RAM, SSD, and Windows build number in the release report) using the signed/locked `--release --features cpal-output,os-keyring` build.

| # | Test Area | Verification Procedure | Pass Criteria | Result (`PASS`/`FAIL`/`N/A`) |
|---|---|---|---|---|
| 1 | **Intel iGPU Selection** | Launch with `--diagnostics` and GUI Settings > GPU on Intel UHD/Iris Xe/Arc iGPU (`Auto` and `Integrated`). | Exact Intel iGPU name, vendor/device ID, and `DX12`/`Vulkan` backend displayed; idle GPU usage approaches `0%` with render-on-demand active. | |
| 2 | **AMD iGPU Selection** | Repeat GPU verification on AMD Radeon integrated graphics (`Auto` and `Integrated`). | Exact AMD iGPU adapter selected regardless of adapter index; idle GPU approaches `0%`. | |
| 3 | **Hybrid GPU Laptop (iGPU + dGPU)** | Test `Auto`, `Integrated`, `HighPerformance`, and `SoftwareFallback` on a dual-GPU laptop while monitoring Task Manager / Windows Performance Recorder. | `Auto`/`Integrated` never wake the discrete NVIDIA/AMD GPU; `HighPerformance` selects dGPU cleanly; `SoftwareFallback` renders on WARP/CPU without crash loop. | |
| 4 | **GPU Reset & Monitor Switch** | Unplug/replug external monitor and trigger display topology change during active playback. | Audio continues uninterrupted; window surface recovers cleanly without panic or blank freeze. | |
| 5 | **DPI Scaling (`100%` / `150%` / `200%`)** | Test all three layouts (`Library`, `Discovery`, `Classic`) and Dark/Light/System themes at `100%`, `150%`, `200%` scaling and drag across mixed-DPI displays. | Crisp text, zero clipped widgets, smooth virtualized scrolling of 10,000 tracks, intact playback across layout switches. | |
| 6 | **Bluetooth Audio Hotplug** | Connect and power off Bluetooth headphones mid-track (local FLAC and live Radio stream). | Clean pause or reroute to default WASAPI output; zero crash, hang, or leaked audio handle. | |
| 7 | **USB DAC / Headset Hotplug & Mixed Sample Rates** | Plug/unplug USB audio device; play consecutive `44.1 kHz`, `48 kHz`, and `96 kHz` tracks across FLAC, MP3, AAC, Ogg/Vorbis, and WAV. | Automatic format adaptation without pitch shift, clipping, or dropouts; 10-band EQ and ReplayGain audible on native sources. | |
| 8 | **Sleep / Resume (Modern Standby & S3)** | Enter system sleep while playing and while paused; wake after 60 seconds. | Clean recovery of WASAPI output, GPU surface, and HTTPS stream reconnection; zero zombie threads. | |
| 9 | **SMTC & Hardware Media Keys** | Verify Windows System Media Transport Controls flyout and keyboard/headset Play/Pause, Next, Previous, Stop keys. | Accurate metadata/state displayed in SMTC; media keys control `PlayerActor` reliably even when minimized. | |
| 10 | **Network Loss & Self-Hosted Recovery** | Disable Wi-Fi/Ethernet mid-stream (Radio / Navidrome / Jellyfin) while keeping local FLAC available. | Clear offline/error status for remote stream; local tracks continue playing uninterrupted; clean recovery when network returns. | |
| 11 | **Credential Manager & Disconnect Purge** | Connect a self-hosted account, confirm entry in Windows Credential Manager, then click Disconnect. | Credential removed from Windows Credential Manager and all `(provider_id, account_id)` rows purged from SQLite; other accounts untouched. | |
| 12 | **Restart & Zero Autoplay** | Quit during active playback, relaunch binary, verify single-instance lock on second launch attempt. | Queue and position restored with `autoplay_on_restart = false` (stays paused until user presses Play); second launch does not spawn duplicate player. | |
| 13 | **Standard-User Portable & Installer Lifecycle** | Run portable ZIP and per-user installer on a non-Administrator Windows account; test uninstall with and without data-purge checkbox. | Zero UAC prompts; clean binary/shortcut/registry removal; optional purge deletes `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer` and credentials only when checked. | |
| 14 | **Performance Budgets & 8h Soak** | Measure 5 cold starts, 10 warm starts, working set RAM, idle/active CPU & GPU, `--bench-10k` search p95, and 8-hour local soak via WPR/Task Manager. | Targets verified against budgets (`< 1 s` cold, `< 500 ms` warm, `< 100 MB` RAM, `< 1%`/`< 3%` CPU, `< 100 ms` p95 search, 0 crashes/dropouts over 8h) and recorded in the release report. | |
