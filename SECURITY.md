# Security Policy — ZeroLog Native Music Player

ZeroLog Native Music Player is an open-source, 100% MIT-licensed desktop music player written in Rust (`egui`/`eframe`, `wgpu`, Symphonia, CPAL) accompanied by a static Public Good documentation and download website (`https://zerolog.ch/music-player/`).

This document defines the project's security guarantees, cryptographic and network controls, supply-chain standards, and vulnerability disclosure process.

---

## 1. Core Security & Privacy Guarantees

1. **Zero Telemetry & Offline-First Operation:**
   - The desktop application and companion website contain zero telemetry, zero analytics scripts, zero crash-report uploaders, zero ad SDKs, and zero background tracking beacons.
   - Local library indexing, playback, equalizer processing, ReplayGain, and playlist management operate 100% offline with zero network egress.
   - Outbound network requests occur exclusively when the user explicitly connects an authorized music provider, configures a self-hosted server (OpenSubsonic/Navidrome, Jellyfin, Plex), plays an authorized HTTP(S) radio stream, or opens an external HTTPS link.
   - No forced ZeroLog cloud account or relay server is required.

2. **Strict Transport Security (TLS Verification Never Disabled):**
   - All HTTPS client connections (`nmp-audio::AuthorizedHttpAudioStream` and `nmp-providers` HTTP adapters) use `reqwest` configured with pure-Rust `rustls-tls` (`default-features = false, features = ["json", "rustls-tls", "stream"]`).
   - TLS certificate chain validation and hostname verification are never disabled in production builds (`danger_accept_invalid_certs` and `danger_accept_invalid_hostnames` are strictly prohibited).
   - Every outbound request enforces explicit connect and read timeouts, bounded redirect counts with per-hop URL re-validation, and hard response and cover-artwork size caps (2-4 MiB per image).

3. **Zero Embedded Client Secrets & OAuth 2.0 PKCE:**
   - Desktop OAuth flows (`nmp-auth`) implement Authorization Code with PKCE (`PkceChallenge` using `S256` SHA-256 code challenge, high-entropy verifier, and single-use cryptographically random `state` token verified via `verify_oauth_callback`).
   - Authentication occurs in the user's system browser using minimal required scopes. The player never prompts for third-party passwords and never reads browser cookies.
   - Loopback OAuth redirects (`validate_loopback_redirect`) are strictly restricted to `http://127.0.0.1:<ephemeral-port>/...` (`OAuthConfig.redirect_host = "127.0.0.1"`).
   - Confidential client secrets, developer signing keys (such as Apple Media Services private keys), and service account credentials are never compiled into or distributed with desktop binaries. If a provider requires a confidential server-side token signer that conflicts with the no-cloud architecture, that provider remains `Blocked` until an explicit architectural decision is approved.

4. **OS Keyring Credential Storage & Partitioned State:**
   - OAuth access tokens and refresh tokens (`OAuthTokenSet`) are stored exclusively in the operating system's native secret store via `nmp-auth::OsKeyringTokenStore` (`keyring` crate: Windows Credential Manager on Windows 11, Secret Service / KWallet on Linux).
   - Credentials and local SQLite records (`nmp-storage`) are strictly partitioned by `(ProviderId, AccountId)`. Tokens are never written to SQLite, settings files, logs, or exported archives.
   - Local configuration, database, and cache directories inherit user-scoped OS filesystem permissions.

5. **Secret Redaction (`SecretString`) & Log Hygiene:**
   - All sensitive tokens and PKCE verifiers are wrapped in `nmp-auth::SecretString`, whose `Debug` and `Display` implementations unconditionally emit `[REDACTED]`.
   - Diagnostic logs (`tracing`) never record access tokens, refresh tokens, `Authorization` headers, cookies, signed playback URLs, or personal search histories by default.
   - The UI layer (`nmp-ui::AppViewModel`) receives domain metadata and playback states only; raw OAuth tokens and signed stream URLs are never held in UI state.

6. **Disconnect Full Data & Credential Wipe:**
   - Disconnecting an account triggers `MusicProvider::disconnect()`, `TokenStore::delete()` / `TokenStore::clear_provider()`, and `nmp-storage::Storage::purge_provider_account(provider, account)`.
   - Disconnect atomically cancels any active `PlaybackLease` for that `(ProviderId, AccountId)`, removes all associated tokens from the OS keyring, and deletes all provider/account-scoped rows from `tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, and `playback_session` without affecting other connected accounts or local media.

---

## 2. Input Validation & Boundary Hardening

| Boundary | Threat Class | Enforced Control |
|---|---|---|
| Remote playlist & stream URLs (`nmp-core::playlist_io::validate_remote_audio_url`) | SSRF to loopback/RFC 1918/metadata IPs, `file://` disclosure, credential smuggling | Rejects non-`http(s)` schemes, `file://`, embedded `user:pass@` URL credentials, loopback (`127.0.0.0/8`, `::1`, `localhost`), RFC 1918 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), link-local/metadata (`169.254.0.0/16`, `fe80::/10`), ULA (`fc00::/7`), and unspecified/multicast addresses. Re-validated across HTTP redirects. User-authorized self-hosted servers require explicit server configuration by the user. |
| Local M3U/M3U8/PLS playlists (`nmp-core::playlist_io::validate_local_playlist_path`) | Path traversal (`../`), UNC/device escape, NUL byte injection | Canonicalizes paths, rejects `..` traversal outside authorized roots, rejects NUL bytes and control characters, and enforces line/entry count limits. |
| External links (`nmp-platform::open_external_https_url`) | Command / shell injection via track metadata or URLs | Strictly validates `https://` scheme, rejects control characters and non-HTTPS schemes (`file:`, `javascript:`, `cmd:`, custom OS handlers), and invokes OS URL APIs directly without shell execution (`cmd /c`, `sh -c`, PowerShell). Zero shell strings are constructed from track titles, artist names, or URLs. |
| Audio decoding & cover artwork (`nmp-audio`, `nmp-gpu`, `nmp-storage`) | Malformed media parsers, OOM / decompression bombs | Memory-safe pure-Rust Symphonia decoding (`FLAC`, `MP3`, `AAC`, `Ogg/Vorbis`, `WAV`), lock-free bounded `SpscRingBuffer` (no allocations, locks, file I/O, or network calls on the audio callback), hard 2-4 MiB cover-image cap, worker-thread image decode, bounded byte-cap LRU `TextureCache`, and TTL + byte-cap `CoverCachePolicy`. |
| Optional SDK WebView2 host (if explicitly approved & enabled) | Origin escape, token theft, arbitrary navigation | Main UI remains native Rust/egui/wgpu. Optional SDK host is lazy-loaded only when needed, isolated by process/origin, restricted to an explicit origin allowlist, denies arbitrary navigation and `file://`, exposes a narrow typed playback IPC boundary, and never receives credentials from other providers. |
| FFI & `unsafe` code | Memory corruption | Static provider compilation via `nmp-providers::ProviderRegistry` (no dynamic third-party DLL/SO plugins). Any required OS or optional media FFI is encapsulated behind minimal safe Rust wrappers with documented safety invariants. |

---

## 3. Provider Compliance as a Security Boundary

Provider terms and data-isolation boundaries are enforced in code rather than documentation alone:

- **Typed Identity Isolation:** Tracks and playlists are keyed by `TrackRef { provider, account_scope, opaque_id }`. Provider identities are never merged heuristically by track title.
- **Policy Enforcement (`nmp-core::PolicyGate` & `MultiServicePolicy`):** Cross-provider queue mixing (`can_combine_queue`), cross-provider search (`can_combine_search`), DSP/EQ application (`can_apply_dsp`), and audio caching (`allows_audio_cache`) are blocked by default unless every participating provider explicitly permits them.
- **Exclusive Playback Lease:** `PlayerActor` enforces a single active `PlaybackLease` with monotonic `GenerationId` cancellation so two providers never overlap audio output.
- **Build-Time Profile Separation:** Incompatible provider combinations (such as unapproved multi-service Spotify builds under Spotify Developer Policy III.5/III.7/III.11) are prevented at build/distribution time via separate Cargo feature profiles (`spotify-standalone` vs. `multi-service`). Feature flags never substitute for written provider approval.
- **No Autoplay on Restart:** `PlaybackSession.autoplay_on_restart` is permanently `false` to prevent unexpected audio or network activity on launch.

---

## 4. License & Supply-Chain Controls

- **License:** 100% MIT licensed across the entire Rust workspace (`Cargo.toml` `license = "MIT"`) and companion web package.
- **Deterministic Dependencies:** Rust and web dependencies are pinned via `Cargo.lock` and `package-lock.json`. Release builds require `cargo build --release --locked`.
- **Policy Enforcement (`deny.toml` & `cargo-audit`):**
  - `cargo deny check` enforces the permissive license allowlist (`MIT`, `Apache-2.0`, `Apache-2.0 WITH LLVM-exception`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`, `Unicode-3.0`, `Unicode-DFS-2016`, `MPL-2.0`, `CC0-1.0`, `BSL-1.0`, `Unlicense`), denies wildcard versions (`wildcards = "deny"`), denies unknown registries and arbitrary git dependencies (`unknown-registry = "deny"`, `unknown-git = "deny"`), and restricts crate resolution to `https://github.com/rust-lang/crates.io-index`.
  - RustSec advisories are checked continuously via `cargo audit` and `cargo deny check advisories` (`yanked = "warn"`).
- **SBOM & Artifact Verification:**
  - Each release publishes a machine-readable SBOM (`sbom/` in CycloneDX/SPDX format), SHA-256 checksums for the Windows portable ZIP and installer, and Authenticode code signatures once release signing certificates are provisioned.
- **No Unverified Auto-Updates:** The desktop player does not silently download or execute unverified update binaries. Updates require explicit user action and artifact verification.

---

## 5. Public Good Website Hardening (`https://zerolog.ch/music-player/`)

The static Public Good companion site serves documentation, provider capability matrices, and release verification instructions with zero backend state and zero third-party runtime requests:

- **Zero External Assets:** Fonts (Inter WOFF2), icons, and theme initialization (`web/public/theme-init.js`) are 100% self-hosted. Zero CDN scripts, zero external stylesheets, and zero third-party analytics are loaded.
- **Content-Security-Policy (CSP):**
  - `default-src 'none'`
  - `script-src 'self'` (zero `'unsafe-inline'`, zero `'unsafe-eval'`, zero third-party script origins)
  - `style-src 'self'`
  - `img-src 'self' data:`
  - `font-src 'self'`
  - `connect-src 'self'`
  - `manifest-src 'self'`
  - `object-src 'none'`
  - `base-uri 'none'`
  - `form-action 'none'`
  - `frame-ancestors 'none'`
- **Additional Security Headers:**
  - `Strict-Transport-Security: max-age=31536000; includeSubDomains`
  - `X-Content-Type-Options: nosniff`
  - `X-Frame-Options: DENY`
  - `Referrer-Policy: no-referrer`
  - `Cross-Origin-Opener-Policy: same-origin`
  - `Cross-Origin-Resource-Policy: same-origin`
  - `Permissions-Policy: geolocation=(), microphone=(), camera=(), payment=()`
- **XSS Prevention:** All dynamic UI state (layout preview, provider capability table, language selection) is rendered through escaped DOM text nodes without raw HTML injection from URL parameters or untrusted strings.

---

## 6. Supported Versions

Security fixes are provided for the latest tagged release on the `main` branch (`0.1.x` during initial stabilization). Unreleased development branches and third-party forks are unsupported.

---

## 7. Reporting a Vulnerability

If you discover a security vulnerability in ZeroLog Native Music Player or its companion website (including SSRF bypasses, path traversal, OAuth/token leakage, parser crashes or memory exhaustion on crafted audio/image/playlist files, shell injection, WebView2 isolation bypasses, or CSP/XSS defects):

1. **Contact Privately:** Send an email to **`info@zerolog.ch`** with the subject prefix `[SECURITY] native-music-player` (or use GitHub Private Vulnerability Reporting on `https://github.com/ZerologCH/native-music-player`).
2. **Do Not Include Real Secrets:** Never attach real OAuth tokens, production API keys, private account credentials, or personal audio libraries. Provide synthetic reproduction fixtures.
3. **Include Actionable Details:**
   - Affected component (`apps/desktop`, specific `nmp-*` crate, or `web/`) and version/commit hash.
   - Operating system, architecture, and build profile (`multi-service` or `spotify-standalone`).
   - Minimal reproduction steps or crafted test fixture (e.g., M3U/PLS snippet, malformed audio header, mock HTTP response).
   - Observed vs. expected security behavior and assessed impact.
4. **Response & Disclosure Timeline:**
   - Initial acknowledgment target: within 72 hours.
   - Triage and remediation plan: within 7 days for critical/high findings.
   - Coordinated disclosure: after a patched release and regression test are merged, we credit reporters unless anonymity is requested.
