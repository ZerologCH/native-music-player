# ZeroLog Native Music Player

**A fast, lightweight, good-looking native Rust alternative to the Spotify app and YouTube Music — built for Windows, Linux, and Android 16.**

YouTube Music has no native desktop app and its Android app lags heavily on modern high-refresh-rate phones, while the official Spotify desktop client ships a heavy embedded browser. **ZeroLog Native Music Player** replaces that bloat with a single, 100% MIT-licensed Rust application powered by **`egui`/`eframe`**, **`wgpu` (Vulkan / DX12 / iGPU-preferred)**, **`Symphonia`**, and **Oboe / AAudio / WASAPI** — running smoothly at **144 Hz** with **zero Electron**, **zero hidden scraping**, **zero DRM bypass**, and **zero telemetry**.

🌐 **Live Web Preview & Docs:** https://zerolog.ch/music-player/  
🏛️ **ZeroLog Public Good:** https://zerolog.ch/public-good  
📦 **Releases (Windows `.exe` & Android 16 `.apk`):** https://github.com/ZerologCH/native-music-player/releases

---

## Why ZeroLog Native Music Player?

- **Switch between 3 familiar looks on the fly — without stopping playback:**
  - **Spotify Look (`Library`):** emerald accent (`#1ED760`), rounded playlist shelves, sleek dark library cards, and quick-play hero controls (`Alt+1` on desktop, 1-tap header pill on Android).
  - **YouTube Music Look (`Discovery`):** crimson accent (`#FF3B30`), search-first header, horizontal visual album/playlist shelf, and Quick Picks feed (`Alt+2`).
  - **VLC Classic Look (`Classic`):** amber accent (`#FF9C40`), dense numbered track table, and monospace audio engine telemetry (`Alt+3`).
- **Built for Spotify & YouTube Music users first (not just self-hosting):**
  - **Spotify:** Connect via official **Spotify Web API v1 (OAuth 2.0 PKCE `zerologmusic://callback`)** or Bearer token to browse your playlists, Liked Songs, live search, and trigger **Spotify Connect** playback (or open tracks directly in Spotify).
  - **YouTube Music:** Import any public/unlisted YouTube Music playlist URL instantly (no login needed), sign in with **Google OAuth 2.0 PKCE / YouTube Data API v3** for private playlists and search, or connect your own optional **BYO resolver / Piped server** at your own risk (strictly fail-closed by default under `ADR-002`).
  - **Local Audio, Radio & Optional Self-Hosted Servers:** Plays local FLAC, MP3, AAC, Ogg Vorbis, and WAV files natively with a real-time **10-band biquad EQ** and ReplayGain, streams curated live HTTPS radio (Radio Swiss Pop/Jazz/Classic, FluxFM, SomaFM), and also supports Subsonic / Navidrome, Jellyfin, and Plex if you run a personal server.
- **Native Performance, Zero Bloat:**
  - Pure Rust UI & audio pipeline (`egui 0.31` + `wgpu 24` + `Symphonia 0.5`).
  - **Android 16 (API 36) native `arm64-v8a` APK:** 16 KB page-size aligned (`-Wl,-z,max-page-size=16384`, `extractNativeLibs=false`, `zipalign -P 16 4`), Vulkan 1.3 + GLES fallback, native Oboe / AAudio 48 kHz stereo output.
  - **Windows 11 x64 native `.exe`:** DX12 / Vulkan iGPU-preferred rendering, WASAPI audio, Windows Credential Manager.

---

## Downloads

| Platform | Asset | Link |
|---|---|---|
| **Android 16 (`arm64-v8a`)** | `native-music-player-v0.1.4-android16-arm64.apk` | [Download APK (v0.1.4)](https://github.com/ZerologCH/native-music-player/releases/download/v0.1.4/native-music-player-v0.1.4-android16-arm64.apk) |
| **Windows 11 (`x64`)** | `native-music-player-v0.1.1-windows-x64.exe` | [Download EXE (v0.1.1)](https://github.com/ZerologCH/native-music-player/releases/download/v0.1.1/native-music-player-v0.1.1-windows-x64.exe) |
| **Checksums** | `SHA256SUMS.txt` | [v0.1.4 SHA256SUMS](https://github.com/ZerologCH/native-music-player/releases/download/v0.1.4/SHA256SUMS.txt) · [v0.1.1 SHA256SUMS](https://github.com/ZerologCH/native-music-player/releases/download/v0.1.1/SHA256SUMS.txt) |

---

## Architecture & Workspace Layout

```text
apps/desktop/       Native Rust desktop app (Windows x64 / Linux x64)
apps/mobile/        Pure Rust Android 16 (API 36) app (Vulkan + Oboe/AAudio + OAuth PKCE)
crates/core/        Player state machine, queue isolation, policy gates, layout modes
crates/audio/       Symphonia decoding, lock-free ring buffer, 10-band EQ, cpal/Oboe output
crates/auth/        PKCE S256 OAuth 2.0, SecretString zeroing, OS keyring token store
crates/gpu/         iGPU-preferred wgpu adapter selection, render-on-demand, LRU texture cache
crates/providers/   14-provider honest capability & compliance matrix (ADR-001 through ADR-012)
crates/storage/     Bundled SQLite library, playlists, and settings
crates/ui/          Unified egui desktop UI (Spotify / YT Music / VLC Classic layouts)
web/                ZeroLog /music-player/ interactive local Web Audio preview & docs site
```

---

## Build From Source

### Desktop (Windows / Linux)
```bash
cargo run --release --locked -p native-music-player
```

### Android 16 (`arm64-v8a`, 16 KB page-aligned)
```bash
RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-undefined -C link-arg=-lc++_static -C link-arg=-lc++abi" \
  cargo ndk -t arm64-v8a --platform 28 -o ./jniLibs \
  build -p native-music-player-android --release
```

### Tests & Verification
```bash
cargo test --workspace --locked
```

---

## Privacy, Compliance & License

- **100% MIT Licensed** — see [LICENSE](LICENSE).
- **Zero Telemetry** — no analytics, crash beacons, or background tracking.
- **Honest Provider Policy Gates** — see [ARCHITECTURE.md](ARCHITECTURE.md), [SUPPORT_MATRIX.md](SUPPORT_MATRIX.md), and `docs/adr/` for full compliance boundaries.
