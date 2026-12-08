# Security Policy — ZeroLog Music (`native-music-player`)

ZeroLog Music is an open-source, MIT-licensed native music player written in pure Rust (`egui`/`eframe`, `wgpu`, `Symphonia`, `CPAL` / `Oboe`) for **Windows 10/11 x64**, **Linux x64**, and **Android 16 (API 36, `arm64-v8a`)**, accompanied by a static Public Good documentation and download website (`https://zerolog.ch/music-player/`).

Full Desktop + Android 16 threat analysis across all seven security categories is maintained in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md).

---

## 1. Core Security & Privacy Guarantees

1. **Zero Telemetry & Offline-First Operation:**
   - Desktop, Android 16, and companion web builds contain zero analytics SDKs, zero crash-reporting beacons, zero ad SDKs, and zero ZeroLog backend relays (`startup_network_calls == 0`, `telemetry_enabled == false`).
   - Local library indexing (SQLite FTS5), playback, 10-band EQ, ReplayGain, and playlists operate 100% offline.
2. **Strict Transport Security (TLS Verification Never Disabled):**
   - All outbound HTTPS clients (`reqwest` + pure-Rust `rustls-tls`) enforce full certificate-chain and hostname verification (`danger_accept_invalid_certs` and `danger_accept_invalid_hostnames` are strictly prohibited).
   - Requests enforce explicit connect/read timeouts, bounded redirects with per-hop SSRF re-validation, `429 Retry-After` + jitter backoff, and artwork size caps (`<= 4 MiB` download / `<= 2 MiB` SQLite cover item).
3. **System Browser / Custom Tabs OAuth 2.0 PKCE (`S256`) Only — Zero Client Secrets:**
   - Desktop uses the system browser with RFC 8252 loopback redirects (`http://127.0.0.1:<port>/callback`, rejecting `localhost`); Android 16 uses Chrome Custom Tabs (`zerologmusic://callback`, App Links migration planned prior to store release).
   - Embedded login WebViews, `; wv` User-Agent stripping, `SAPISID`/`sp_dc` cookie capture, `/ytm-connect` cookie pasting, and third-party password prompts are permanently removed.
   - Strict callback verification validates exact redirect URI, CSRF `state`, single-use replay rejection, and `?error=access_denied` cancellation. Zero confidential `client_secret` values are embedded in distributed binaries.
   - Minimal scopes only: Spotify requests 4 scopes (`playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`); Google/YouTube requests 1 read-only scope (`https://www.googleapis.com/auth/youtube.readonly`).
4. **OS-Backed Encrypted Credential Storage (Zero Plaintext Disk Fallback):**
   - **Windows / Linux:** `nmp-auth::OsKeyringTokenStore` (`service = "ch.zerolog.native-music-player"`, key `<provider>:<account>`) backed by Windows Credential Manager or Linux Secret Service / KWallet (`keyring` 3.6). If no keyring daemon is available, tokens remain RAM-only for the session — never written to plaintext JSON or SQLite.
   - **Android 16:** **Android Keystore (`AES-256-GCM`, master key alias `zerolog_music_token_aes256`)** encrypting tokens into app-private `sec_<key>.enc` files with `android:allowBackup="false"`. Encryption failures refuse plaintext fallback.
5. **Secret Redaction (`SecretString`) & Automatic `401` / Disconnect Wipe:**
   - Tokens and PKCE verifiers use `nmp-auth::SecretString` (`[REDACTED]` in `Debug`/`Display`, zeroized on drop) and never enter `AppViewModel` or logs.
   - **Disconnect** or **HTTP `401 Unauthorized`** expiry wipes stored credentials, clears in-memory provider lists/queues, purges `(provider_id, account_id)` SQLite rows (`purge_provider_account`), evicts provider-scoped artwork, and clears Android WebView cookies (`clearProviderCookiesInstance`).

---

## 2. Input Validation & Platform Boundary Hardening

| Boundary | Threat Class | Enforced Control |
| --- | --- | --- |
| Remote playlists & audio streams (`nmp-core::playlist_io`) | SSRF to loopback/RFC 1918/metadata IPs, `file://`, credential smuggling | Rejects non-`http(s)`, `file://`, `user:pass@`, loopback, RFC 1918, link-local (`169.254.0.0/16`), ULA, and IPv4-mapped IPv6 across all redirect hops. |
| Local M3U/M3U8/PLS playlists | Path traversal (`../`), UNC NTLM leak, NUL bytes | Canonicalizes paths, rejects `..` escapes, UNC `\\...` paths, NUL/control bytes, and oversized lists. |
| External links (`open_external_https_url`, `MainActivity::openExternalUrlInstance`) | Command / shell injection | Validates `https://` strictly, rejects control characters and non-HTTPS schemes, invokes OS APIs directly with zero shell execution (`cmd /c`, `sh -c`, PowerShell). |
| Audio decoding & artwork (`nmp-audio`, `artwork.rs`, `nmp-storage`) | Malformed media parsers, OOM / decompression bombs | Memory-safe pure-Rust Symphonia off-thread decode, lock-free bounded `SpscRingBuffer`, `<= 4 MiB` download cap + `<= 320 px` downscale, `MAX_GPU_TEXTURES = 96` LRU, SQLite `CoverCachePolicy` (`64 MiB` total / `2 MiB` item / `24h` commercial TTL). |
| Android 16 visible YouTube IFrame host & Desktop loopback bridge | Origin escape, unauthorized WebView permissions, localhost CSRF, hidden background playback | Narrow telemetry-only bridge (`NmpBridge::onState`), `videoId` `[A-Za-z0-9_-]+` validation, visible `>= 220x220 dp` / `>= 480x320` enforcement, immediate pause on `onPause`/`onStop`/`visibilitychange`, origin & `PermissionRequest` hardening (`docs/THREAT_MODEL.md` §2 Cat. 4). |
| Static provider compilation & stream-extractor ban | Malicious plugins, unauthorized stream extraction | Static `ProviderRegistry` (zero dynamic DLL/SO plugins); `Piped`, InnerTube, and `BYO yt-dlp` completely purged. |

---

## 3. CI, Supply Chain & SBOM Controls

- **Deterministic Locked Builds:** `Cargo.lock` and `web/package-lock.json` pinned; release builds require `cargo build --release --locked`.
- **Automated CI Gates (`.github/workflows/ci.yml`):**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`
  - Compile-time Policy III.5 check (`spotify-standalone` compiles cleanly; `multi-service,spotify-standalone` fails closed via `compile_error!`)
  - Web `npm run typecheck`, `npm test`, `npm run build`
- **License & Advisory Auditing (`deny.toml`):** Enforces permissive license allowlist, `wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, crates.io-only resolution, and continuous RustSec advisory scanning (`cargo deny check` / `cargo audit`).
- **SBOM & Artifact Integrity:** CycloneDX 1.5 SBOM generated by [`sbom/generate-sbom.mjs`](sbom/generate-sbom.mjs) (`sbom/sbom.cdx.json`), published alongside SHA-256 checksums, 16 KB ELF alignment verification (`zipalign -P 16 4`) on Android 16, and Windows Authenticode / Android APK v2/v3 signing prior to public GA release. Zero silent auto-executing updaters.

---

## 4. Supported Versions

| Version / Branch | Security Support Status | Notes |
| --- | --- | --- |
| **`0.2.x`** (`feat/compliance-security-v021` -> upcoming `0.2.1`) | **Supported (Active Hardening)** | Recommended baseline for all desktop (Windows/Linux) and Android 16 security and compliance fixes. |
| **`0.2.0`** (`dd0e871`) | **Unsupported — Withdrawal Recommended** | Contains pre-remediation auth, plaintext token, and hidden mobile playback defects (`docs/compliance/permissions.md`). Maintainer advised to unpublish legacy `v0.2.0` binaries immediately. |
| **`0.1.x`** | **End of Life / Unsupported** | Initial desktop scaffolding; superseded by `0.2.x`. |

---

## 5. Reporting a Vulnerability

If you discover a security vulnerability in ZeroLog Music (Desktop, Android 16, or companion website):

1. **Contact Privately:** Email **`info@zerolog.ch`** with subject prefix `[SECURITY] native-music-player` or open a GitHub Private Vulnerability Report at <https://github.com/ZerologCH/native-music-player>.
2. **Never Send Real Secrets:** Do not attach real OAuth tokens, production API keys, or private credentials; use synthetic reproduction fixtures.
3. **Include Actionable Details:** Affected component (`apps/desktop`, `apps/mobile`, `crates/*`, or `web/`), version/commit SHA, OS/architecture, build profile, minimal reproduction steps, and assessed impact.
4. **Disclosure Timeline:** Initial acknowledgment target within **72 hours**; triage and remediation plan within **7 days** for critical/high issues; coordinated disclosure after patched release and regression tests merge.
