# Threat Model — ZeroLog Native Music Player

## 1. Scope & Assets

### System Boundary

ZeroLog Native Music Player consists of:

1. **Native Desktop Application (`apps/desktop` + `crates/*`):** A Rust desktop binary using `egui`/`eframe` and `wgpu` (iGPU-preferred) with `nmp-core`, `nmp-gpu`, `nmp-audio`, `nmp-storage`, `nmp-auth`, `nmp-platform`, `nmp-providers`, and `nmp-ui`.
2. **Local Persistent State:** Partitioned SQLite database (`nmp-storage`), bounded cover-art disk cache, and OS keyring credential entries (`nmp-auth::OsKeyringTokenStore`).
3. **External Network Interfaces:** User-authorized music provider APIs, authorized HTTP(S) radio streams, user-configured self-hosted servers (OpenSubsonic/Navidrome, Jellyfin, Plex), and loopback OAuth 2.0 callback listener (`127.0.0.1`).
4. **Optional Isolated SDK Host (Deferred / Opt-In Only):** An optional WebView2 host process for provider SDKs requiring browser-based playback (e.g., Apple MusicKit JS or approved Spotify Web Playback SDK), enabled only after explicit approval and never used for the main UI.
5. **Static Public Good Companion Website (`web/`, `https://zerolog.ch/music-player/`):** Static documentation, provider capability matrix, interactive mock layout preview, and release download/verification pages with zero backend server.

There is **no ZeroLog telemetry server**, no ZeroLog cloud account service, and no dynamic third-party plugin loader.

### Assets to Protect

1. **User Credentials & OAuth Tokens:** Provider `OAuthTokenSet` (`access_token`, `refresh_token`), PKCE verifiers, and self-hosted server credentials.
2. **User Privacy & Library Data:** Listening history, search queries, playlists, account identities, and local filesystem contents.
3. **Host Workstation Integrity & Availability:** CPU, GPU VRAM, system RAM, filesystem boundaries, audio device handles, and protection against arbitrary command/code execution.
4. **Provider Policy & Contractual Compliance:** Strict separation of provider identities, queues, searches, DSP pipelines, and distribution profiles (including Spotify Developer Policy III.5, III.7, and III.11 and YouTube Developer Policies).
5. **Release & Companion Website Integrity:** Authentic MIT-licensed binaries, pinned dependencies, and tamper-free static web origin.

---

## 2. Trust Boundaries

| Boundary | Untrusted Side | Trusted Side | Enforcement Mechanism |
|---|---|---|---|
| **TB-1: Local Files & Playlists -> Core/Audio** | Arbitrary local audio files (FLAC/MP3/AAC/OGG/WAV), embedded tags/covers, and imported `.m3u`/`.m3u8`/`.pls` playlists | `nmp-core::playlist_io`, `nmp-audio::AudioDecoder`, `nmp-gpu::TextureCache` | Path canonicalization and traversal rejection, pure-Rust Symphonia parsing, 2-4 MiB cover cap, bounded `SpscRingBuffer` and LRU caches |
| **TB-2: Remote URLs & Streams -> Network Client** | Remote playlist entries, HTTP redirect targets, provider JSON metadata, remote cover art, and audio streams | `nmp-audio::AuthorizedHttpAudioStream`, `nmp-providers` | `validate_remote_audio_url` (SSRF/RFC1918/loopback/`file://` blocking), `rustls-tls` strict cert validation, timeouts, per-hop redirect checks, response byte caps |
| **TB-3: System Browser -> Loopback OAuth Callback** | Local HTTP requests reaching the ephemeral `127.0.0.1` OAuth redirect port | `nmp-auth` (`verify_oauth_callback`, `OsKeyringTokenStore`) | Ephemeral loopback-only listener, PKCE `S256`, single-use cryptographic `state` validation, short timeout |
| **TB-4: Provider Adapter -> Core/Storage/Audio** | Multiple provider adapters with distinct legal and technical constraints | `PlayerActor`, `Queue`, `PolicyGate`, `MultiServicePolicy`, `Storage` | Typed `TrackRef { provider, account_scope, opaque_id }`, exclusive `PlaybackLease` + `GenerationId`, partitioned SQLite keys, DSP bypass, build profile gating |
| **TB-5: Track Metadata / External Links -> OS Shell & Platform** | Untrusted track titles, artist names, album strings, and `external_url` values | `nmp-platform` (`open_external_https_url`, SMTC/MPRIS), OS launcher | Strict `https://` URL validation, zero shell construction, direct OS API invocation, text-only UI rendering |
| **TB-6: Optional SDK WebView2 Host <-> Native App** | Third-party JavaScript SDK executing inside optional WebView2 host | Native Rust desktop process, local filesystem, other provider tokens | Separate process/profile, strict origin allowlist, navigation/new-window blocking, narrow typed playback IPC, zero cross-provider token exposure |
| **TB-7: Build Dependencies & Releases -> User Machine** | Upstream crates.io/npm packages, build pipeline, download mirrors | User workstation | `Cargo.lock` (`--locked`), `deny.toml`, `cargo audit`, static registration (no DLL plugins), CycloneDX/SPDX SBOM, SHA-256 hashes, code signing, no auto-exec updater |
| **TB-8: Browser Visitor -> Public Good Companion Site** | URL parameters, browser DOM, network intermediaries | `https://zerolog.ch/music-player/` origin | Strict CSP (`script-src 'self'`, `connect-src 'self'`, `frame-ancestors 'none'`), self-hosted assets, `theme-init.js` (no inline script), escaped DOM updates |

---

## 3. Threat Domain Index

The STRIDE analysis in Section 4 directly addresses all eight mandatory threat domains:

| Domain | Scope | STRIDE Threat IDs |
|---|---|---|
| **D1** | Malicious M3U/PLS playlists, path traversal, `file://`, and SSRF to RFC 1918 / loopback | `T-T1`, `T-I1`, `T-E1` |
| **D2** | Malformed audio files (FLAC/MP3/AAC/OGG/WAV) and oversized cover images (bounded LRU + 2-4 MiB caps) | `T-D1`, `T-D2`, `T-D3` |
| **D3** | OAuth redirect hijacking, CSRF `state`, token exfiltration, and accidental log leaks | `T-S1`, `T-S2`, `T-I2`, `T-I3` |
| **D4** | Cross-provider data/identity leakage and Spotify Policy III.5 / III.7 / III.11 violations | `T-T2`, `T-R1`, `T-I4` |
| **D5** | Command / shell injection via track titles or external URLs | `T-E2` |
| **D6** | Optional SDK WebView2 host isolation (origin allowlist, IPC boundary, no arbitrary navigation) | `T-S3`, `T-I5`, `T-E3` |
| **D7** | Supply chain compromise and unsigned / auto-executing updates | `T-S4`, `T-T3`, `T-E4` |
| **D8** | Web companion XSS, clickjacking, and CSP hardening | `T-T4`, `T-I6` |

---

## 4. Structured STRIDE Threat Analysis

### S — Spoofing

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-S1** | D3 | **OAuth Redirect Hijacking / Authorization Code Interception:** A malicious local process or crafted redirect URI intercepts the OAuth authorization code or tricks the client into redirecting to an attacker-controlled host. | Account takeover of the user's music provider account. | `nmp-auth::validate_loopback_redirect` accepts only `http://127.0.0.1:<ephemeral-port>/...`; `PkceChallenge` binds the code exchange to a high-entropy `S256` verifier held in memory (`SecretString`); listener binds exclusively to `127.0.0.1` and shuts down immediately after one callback or timeout. | Unit tests in `nmp-auth` rejecting non-loopback hosts, embedded credentials, and invalid PKCE verifiers. |
| **T-S2** | D3 | **OAuth CSRF via Forged Callback:** An attacker triggers a victim's browser to open `http://127.0.0.1:<port>/callback?code=attacker_code`, linking the victim's desktop app to an attacker-controlled account (login CSRF). | Attacker tracks or manipulates victim playback/library state. | Every OAuth flow generates a fresh cryptographically random `state` token; `verify_oauth_callback(expected_state, callback_url)` rejects missing, empty, or mismatched `state` values before any token exchange occurs. | Unit tests in `nmp-auth` for `state` mismatch, replay, and missing query parameters. |
| **T-S3** | D6 | **SDK Origin Spoofing / Phishing Inside Optional WebView2 Host:** A compromised script or open redirect navigates the optional WebView2 host to a spoofed login page or untrusted origin. | Credential harvesting or unauthorized script execution inside the SDK container. | Optional SDK host enforces a strict per-provider HTTPS origin allowlist (`NavigationStarting` and `NewWindowRequested` handlers block all non-allowlisted origins and popups); OAuth sign-in always happens in the system browser, never inside WebView2. | SDK host isolation tests verifying blocked navigation to non-allowlisted origins, `http://`, `file://`, and `javascript:`. |
| **T-S4** | D7 | **Tampered or Spoofed Release Binaries / Supply-Chain Package Hijack:** A compromised mirror, typosquatted crate, or malicious git dependency substitutes code in the distributed binary. | Arbitrary code execution on user workstations. | `Cargo.lock` + `--locked` builds; `deny.toml` sets `wildcards = "deny"`, `unknown-registry = "deny"`, `unknown-git = "deny"`, and allows only `crates.io-index`; releases ship with SHA-256 checksums, SBOM (`sbom/`), and code signing where provisioned; no silent auto-updater downloads or executes binaries. | CI `cargo deny check`, `cargo audit`, `cargo build --release --locked`, and release checksum verification. |

### T — Tampering

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-T1** | D1 | **Malicious M3U/PLS Redirect or Scheme Smuggling:** A crafted `.m3u`/`.m3u8`/`.pls` playlist embeds `file://`, `ftp://`, `javascript:`, or HTTP redirects from a public stream URL to an internal RFC 1918 or loopback service. | Unauthorized access to local files or tampering with internal network services (SSRF). | `nmp-core::playlist_io::validate_remote_audio_url` permits only validated `http(s)` URLs and blocks `file://`, embedded credentials, loopback, RFC 1918, link-local (`169.254.0.0/16`), and ULA ranges; `AuthorizedHttpAudioStream` re-validates every redirect target hop and caps redirect depth; TLS verification (`rustls-tls`) is never disabled. | Unit tests in `nmp-core::playlist_io` and mock HTTP redirect-to-loopback integration tests. |
| **T-T2** | D4 | **Unauthorized DSP Pipeline / Audio Mixing / Cross-Service Queue Tampering (Policy III.5 & III.7):** Code path combines Spotify tracks with another provider's tracks in one queue/search, overlaps playback from two providers, or routes restricted provider audio through the 10-band EQ / ReplayGain / crossfade pipeline. | Breach of Spotify Developer Policy III.5 (multi-service mixing) and III.7 (no audio mixing/DSP), causing API revocation and compliance failure. | `Queue` validates every insertion via `MultiServicePolicy::can_combine_queue`; unified search checks `MultiServicePolicy::can_combine_search`; `AudioEngine` enforces `MultiServicePolicy::can_apply_dsp(gate, backend)` and bypasses EQ/ReplayGain whenever `false`; `PlayerActor` enforces an exclusive `PlaybackLease` with `GenerationId` cancellation; `ProviderRegistry` isolates `spotify-standalone` vs `multi-service` compile-time profiles. | CI Provider Policy Regression suite + 100-provider-switch zero-overlap stress test. |
| **T-T3** | D7 | **Unsigned / Unverified Update Execution:** A MITM attacker or compromised CDN serves a trojanized update payload to an auto-updater. | Persistent malware compromise of desktop users. | Architectural ban on automatic download-and-execute updates. Releases are distributed via explicit portable ZIP and installer downloads accompanied by published SHA-256 digests and SBOMs. | Architecture audit confirming zero auto-update download/exec logic in `apps/desktop` and `crates/*`. |
| **T-T4** | D8 | **XSS or Clickjacking on Companion Website (`web/`):** Crafted URL query parameters, tampered preview strings, or iframe framing injects scripts or hijacks user clicks on `https://zerolog.ch/music-player/`. | Arbitrary JS execution in the `zerolog.ch` origin or download-link spoofing. | Strict CSP (`default-src 'none'`, `script-src 'self'`, `style-src 'self'`, `object-src 'none'`, `base-uri 'none'`, `form-action 'none'`, `frame-ancestors 'none'`), `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff`, external `theme-init.js` without inline scripts, and escaped DOM rendering (no raw HTML injection from untrusted inputs). | Playwright deep suite header/CSP assertions and DOM XSS negative tests. |

### R — Repudiation

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-R1** | D4 | **Misrepresented Provider Capabilities or Undisclosed External/Preview Playback (Policy III.11 & V3 Gate):** UI implies native full-track playback for a `Blocked`, `ExternalOnly`, `Preview`, or `RemoteControl` provider, or fails to display required provider attribution and links, or merges tracks across providers by song title without provenance. | Policy III.11 violation (cloning/replacing core provider experiences), user confusion, and unverifiable playback provenance. | `PlaybackBackend` (`NativeAuthorized`, `OfficialSdk`, `RemoteControl`, `Preview`, `ExternalLink`, `Unavailable`), `CapabilitySet`, `AccountStatus`, and `PolicyGate` (`requires_attribution`, `adr_ref`) drive UI controls directly. Unavailable actions are visibly disabled with factual status; `TrackRef` binds every item to `(provider, account_scope, opaque_id)`; remote state requires confirmed `ReconcileRemoteState` rather than optimistic playback reporting. | Provider Policy Regression CI tests + Layout x Provider x Status UI matrix tests. |

### I — Information Disclosure

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-I1** | D1 | **SSRF Information Disclosure via Remote Metadata / Playlists:** Remote radio playlists, cover art URLs, or untrusted provider responses reference `http://169.254.169.254/`, `http://127.0.0.1:<port>/`, or internal RFC 1918 LAN endpoints, leaking internal service reachability or responses. | Reconnaissance of local host ports or internal corporate/cloud metadata services. | `validate_remote_audio_url` and cover-fetch validators resolve and reject loopback, RFC 1918, link-local, ULA, and unspecified/multicast addresses on untrusted remote URLs and all HTTP redirect hops. Self-hosted servers (Subsonic/Jellyfin/Plex) are reachable only at the exact base URL explicitly configured by the user. | Unit tests covering IPv4/IPv6 loopback, RFC 1918, link-local, mapped IPv4-in-IPv6 (`::ffff:127.0.0.1`), and redirect SSRF attempts. |
| **T-I2** | D3 | **Accidental Token, Cookie, or Signed URL Leakage in Logs or UI State:** Debug formatting, HTTP error traces, panic messages, or UI state snapshots expose OAuth `access_token`, `refresh_token`, PKCE verifiers, `Authorization` headers, or signed stream URLs. | Credential theft via shared log files, crash reports, or screenshots. | `nmp-auth::SecretString` prints `[REDACTED]` for `Debug` and `Display`; `tracing` instrumentation redacts headers, tokens, signed URLs, and personal search histories by default; `nmp-ui::AppViewModel` never stores raw tokens or signed stream URLs. | Unit tests verifying `SecretString` formatting + integration log-capture assertions across 100 provider switches confirming zero token substrings in logs. |
| **T-I3** | D3 | **Plaintext Token Persistence or Binary Secret Extraction:** Storing tokens in SQLite/JSON config files or embedding confidential OAuth client secrets / developer private keys in the executable exposes credentials to filesystem readers or reverse engineers. | Compromise of user accounts or project developer credentials. | Tokens reside exclusively in OS keyring (`OsKeyringTokenStore`); zero client secrets or private keys are compiled into desktop binaries; local config/cache directories inherit user-only OS ACLs. | Static binary/source scan for embedded secrets + storage inspection verifying zero token columns in SQLite schema. |
| **T-I4** | D4 | **Cross-Provider / Cross-Account Data Leakage & Incomplete Disconnect Wipe:** Switching accounts or disconnecting a provider leaves cached tracks, playlists, artwork, playback sessions, or tokens accessible to another account or remaining on disk in violation of provider privacy rules. | Leakage of one account's listening data into another scope; retention of personal data after Disconnect. | Every SQLite table (`tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, `playback_session`) is keyed by `(provider_id, account_id)`; `TokenStore` namespaces keys by `(ProviderId, AccountId)`; Disconnect invokes `purge_provider_account` + `TokenStore::delete` atomically. | Automated Disconnect purge integration test + 100-switch cross-provider isolation test verifying provider A tokens never reach provider B. |
| **T-I5** | D6 | **Cross-Origin / Token Exfiltration from Optional SDK WebView2 Host:** Script running inside an optional SDK WebView2 container attempts to read host files, localStorage from another provider, or desktop keyring tokens. | Theft of other providers' credentials or local user files. | Per-provider isolated WebView2 user-data directory; narrow IPC allowlist exposing only playback control messages; desktop process never forwards other providers' tokens or filesystem APIs to WebView2; `file://` navigation disabled; container torn down on Disconnect. | SDK IPC boundary contract tests and Disconnect cleanup checks (when SDK feature is enabled). |
| **T-I6** | D8 | **Unexpected Telemetry or Third-Party Tracking on Companion Website:** External CDN fonts, scripts, or analytics leak visitor IP/referrer data. | Violation of ZeroLog zero-telemetry guarantee. | 100% self-hosted assets; `connect-src 'self'`; `Referrer-Policy: no-referrer`; zero analytics/tracking scripts. | Playwright `page.on('request')` deep audit asserting zero external origin requests. |

### D — Denial of Service

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-D1** | D2 | **Malformed Audio Files (FLAC, MP3, AAC/MP4, Ogg/Vorbis, WAV):** Crafted container headers, corrupt seek tables, extreme frame sizes, or truncated streams trigger panics, infinite decode loops, or out-of-memory allocations. | Application crash or hung playback thread. | Pure-Rust memory-safe Symphonia decoder (`nmp-audio::AudioDecoder`); decode runs off the UI and audio-callback threads; bounded decode buffers and error propagation into `PlayerState::Error`; audio output callback reads exclusively from a fixed-capacity lock-free `SpscRingBuffer` with zero allocations, locks, or I/O. | Unit tests with malformed/truncated/corrupt FLAC, MP3, AAC, OGG, and WAV fixtures asserting clean error return without panic. |
| **T-D2** | D2 | **Oversized Cover Images & Decompression Bombs:** Embedded album art or remote cover URLs supply multi-megabyte files or highly compressed PNG/JPEG bombs (e.g., 20000x20000 px) to exhaust RAM or GPU VRAM. | OOM crash, GPU driver reset, or UI freeze. | Hard payload limit of 2-4 MiB enforced before full image decoding (`CoverCachePolicy` + HTTP streaming byte counter); dimension validation before RGBA allocation; decoding offloaded to worker threads; GPU upload bounded by byte-capped LRU `nmp-gpu::TextureCache`; disk cache bounded by byte-capped LRU + per-provider TTL. | Unit tests rejecting >4 MiB artwork payloads and verifying LRU eviction under byte-cap pressure. |
| **T-D3** | D2 | **Slowloris Streams, Unbounded Retries, or Render-Loop Resource Exhaustion:** Slow HTTP streams, `429` retry storms, or continuous 144 FPS redrawing starve network tasks, CPU, or hybrid/integrated GPU battery life. | Unresponsive UI, provider IP ban, or high idle CPU/GPU consumption. | Explicit connect/read timeouts and bounded stream buffers in `AuthorizedHttpAudioStream`; `429 Retry-After` honoring with bounded exponential backoff + jitter and finite retry cap; `GenerationId` cancels obsolete requests on rapid skip; `nmp-gpu::RepaintPolicy` enforces render-on-demand (near-0% idle GPU, no redraw when minimized). | Mock HTTP slow-stream/timeout/429 integration tests + `RepaintPolicy` unit tests + Windows 11 idle/soak verification. |

### E — Elevation of Privilege

| ID | Domain | Threat | Impact | Mitigation | Verification |
|---|---|---|---|---|---|
| **T-E1** | D1 | **Path Traversal via Malicious M3U/PLS Playlists:** Crafted local playlist contains `../../../../Windows/System32/...`, Windows UNC paths (`\\attacker\share\file`), or NUL bytes to probe or access unauthorized files or trigger outbound SMB NTLM authentication on Windows. | Unauthorized local file probing or Windows NTLM hash leakage over SMB. | `nmp-core::playlist_io::validate_local_playlist_path` rejects `..` traversal escaping the playlist/library root, rejects UNC paths (`\\...`), rejects NUL bytes and control characters, and normalizes paths strictly before opening. | Unit tests for Unix/Windows traversal (`../`, `..\\`), UNC paths, absolute escape paths, and NUL bytes. |
| **T-E2** | D5 | **Command / Shell Injection via Track Titles or External URLs:** Malicious track metadata (`title`, `artist`, `album`) or `external_url` (`https://example.com/$(calc)` or `ms-msdt:...` or `file:///C:/Windows/System32/cmd.exe`) executes commands when opening links or updating OS media controls. | Arbitrary command execution on the user's workstation. | Zero shell invocation (`cmd /c`, `sh -c`, PowerShell) anywhere in the codebase. `nmp-platform::open_external_https_url` parses via `url::Url`, requires `scheme() == "https"`, rejects control characters/whitespace injection, and invokes direct OS APIs without shell interpolation. Track titles are passed strictly as typed UTF-8 strings to `egui` and SMTC/MPRIS. | Unit tests in `nmp-platform` rejecting `file://`, `javascript:`, `cmd:`, `ms-msdt:`, control characters, and shell metacharacter payloads; static audit confirming no shell execution paths. |
| **T-E3** | D6 | **WebView2 IPC Privilege Escalation:** Compromised JS inside an optional SDK host sends malformed or unauthorized IPC messages attempting to invoke filesystem, OS keyring, or native process operations. | Code execution or host data compromise from web context. | Strict deserialized IPC schema limited to playback state/commands (`Play`, `Pause`, `Seek`, `StateUpdate`); zero arbitrary command dispatch, zero filesystem or shell bridge, zero credential read bridge. | Typed IPC schema negative tests (when optional SDK adapter is enabled). |
| **T-E4** | D7 | **Untrusted Native Plugin / Code Execution or Excessive Installer Privileges:** Dynamic plugin DLLs or privileged installers escalate from user context to Administrator. | Local privilege escalation or arbitrary native code execution. | Static provider registration only (`ProviderRegistry` — zero runtime DLL/SO plugin loading); Windows portable ZIP and user-scope installer require zero Administrator privileges for normal operation. | Architecture review + Windows 11 standard-user installation and execution check. |

---

## 5. Architectural Invariants Summary

1. **No TLS Bypass:** `rustls-tls` certificate verification is mandatory on all HTTPS connections.
2. **No Shell Execution:** Zero shell command construction from metadata, playlists, or URLs.
3. **No Secret Leakage:** `SecretString` redacts to `[REDACTED]`; OS keyring holds all tokens; zero embedded secrets in binaries.
4. **Strict Bounded Resources:** 2-4 MiB artwork cap, byte-capped LRU GPU `TextureCache` and disk `CoverCachePolicy`, fixed-size lock-free `SpscRingBuffer`, bounded HTTP reads and retries.
5. **Single Active Playback Lease:** Exclusive `PlaybackLease` + `GenerationId` prevents audio overlap across providers and cancels stale async requests.
6. **Clean Isolation & Wipe:** `(ProviderId, AccountId)` partitioning across SQLite and `TokenStore`, with atomic purge on Disconnect.
7. **Build-Time Policy Enforcement:** Unapproved multi-service combinations (e.g., Spotify Policy III.5/III.7/III.11) are blocked structurally via Cargo profiles and `PolicyGate`.

---

## 6. Residual Risks & Explicit Non-Goals

- **Compromised Host OS / User-Space Malware:** If malware already executes under the same OS user account, it can read the user's OS keyring, local audio files, or process memory. Host OS compromise is outside the threat boundary of a desktop application.
- **Self-Hosted LAN Servers:** When a user explicitly configures a local Navidrome, Jellyfin, or Plex server on an RFC 1918 or loopback address, traffic to that user-designated origin is intentional. SSRF protections still block untrusted remote playlists, radio metadata, and third-party redirect chains from reaching private/loopback networks.
- **Third-Party Provider Policy or API Changes:** Upstream providers may revoke API scopes, close app registrations (as currently observed for Deezer), or alter playback entitlements. Affected providers transition to `Restricted` or `Blocked` rather than introducing unofficial scraping or DRM bypasses.
- **Optional Third-Party SDK Runtime Vulnerabilities:** If an optional WebView2 SDK host is explicitly approved and enabled in a future release, browser-engine vulnerabilities inside WebView2 depend on Windows Edge WebView2 security updates; process/origin/IPC isolation limits blast radius rather than eliminating browser-engine risk entirely.
