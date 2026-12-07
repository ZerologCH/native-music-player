# ZeroLog Native Music Player — Monitor Runbook (`MONITOR.md`)

**License:** MIT (`LICENSE`, Copyright (c) 2026 ZeroLog)
**Canonical URL:** `https://zerolog.ch/music-player/`
**Cloudflare Pages Project:** `zerolog-music-player`
**Repository Path:** `public-good/native-music-player/`
**Source Repository:** `https://github.com/ZerologCH/native-music-player`
**Design Reference:** `https://converter.zerolog.ch/`
**Hard Boundaries:** Never touch `MDL-VMs`. Prefer NAS `mediahub` for new disks; `MDL-SSD` is allowed only if at least 15% free space remains (verify before writing). **`WDC-SSD` and `teamspace-vmstore` (Tomek) are strictly forbidden** (never read, write, or host anything on them; enforced fail-closed by `deploy/deploy.sh`).

---

## 1. Definition of "Healthy & Correct"

A monitoring run is **GREEN** if and only if ALL of the following conditions pass:

### 1.1 Availability & Monitoring Contract Endpoints

1. **`GET /healthz`**
   - Returns HTTP `200`.
   - Response headers include `Content-Type: text/plain; charset=utf-8` and `Cache-Control: no-store`.
   - Response body is exact plain text `ok`.
2. **`GET /api/v1/status` and `GET /status.json`**
   - Both routes return HTTP `200`.
   - Response headers include `Content-Type: application/json; charset=utf-8` and `Cache-Control: public, max-age=0, must-revalidate`.
   - Payload is valid JSON containing:
     - `"status": "ok"`
     - `"local_only": true`
     - `"telemetry": "none"`
     - `"license": "MIT"`
     - Accurate semantic `version` matching `Cargo.toml` (`0.1.0`) and `build_sha` matching `/version.json`
     - Accurate provider policy summary enumerating all 14 `ProviderId` entries and their honest `PolicyStatus` (`ApprovedNative`, `UserAuthorizedServer`, `ExternalOnly`, `RequiresApproval`, `Blocked`).
3. **`GET /version.json`**
   - Returns HTTP `200`.
   - Response headers include `Content-Type: application/json; charset=utf-8` and `Cache-Control: public, max-age=0, must-revalidate`.
   - Payload is valid JSON containing `version` and `build_sha` identical to `/status.json`.
4. **Core Site, Assets & Crawlability**
   - `GET /`, `/index.html`, `/robots.txt`, `/sitemap.xml`, `/manifest.webmanifest`, and `/404.html` return expected HTTP status codes (`200` for valid pages, `404` for unknown routes).
   - Every URL listed in `/sitemap.xml` resolves with HTTP `200`, valid canonical URL, and valid `hreflang` (`en`, `de-CH`, `x-default`).
   - Zero `console.error`, zero uncaught `pageerror`, zero failed same-origin asset requests (`status >= 400`), and zero broken internal links.

### 1.2 Design, Localization, Responsive & Accessibility Parity

- Computed CSS custom properties in `web/src/styles/tokens.css` match `converter.zerolog.ch` exactly:
  - Light Mode: `--bg: #FFFFFF`, `--card: #FAFAFA`, `--input: #FFFFFF`, `--border: #E4E4E7`, `--fg: #09090B`, `--accent: #633BFF`.
  - Dark Mode: `--bg: #0D0D10`, `--card: #141417`, `--input: #111114`, `--border: #303036`, `--fg: #FAFAFA`, `--accent: #633BFF`.
- Self-hosted `Inter` (`woff2`) fonts and official ZeroLog Crystal-ZL assets (`/assets/zerolog-klein.webp`, `/assets/zerolog.webp`, `/favicon.ico`, `/assets/icon-32.png`, `/assets/icon-128.png`, `/assets/icon-192.png`, `/assets/icon-512.png`, `/assets/apple-touch-icon.png`) load from same-origin `/assets/*` with `Cache-Control: public, max-age=31536000, immutable`.
- Theme toggle persists via `localStorage` (`zl-theme`) and initializes via `/theme-init.js` with zero theme flash.
- Both `1440x900` (desktop) and `390x844` (mobile) viewports pass in Light and Dark modes with zero horizontal overflow (`scrollWidth <= innerWidth`).
- Both `EN` and `DE-CH` (Swiss German spelling with `ss`, real umlauts `ä/ö/ü`, zero emojis) render cleanly.
- Semantic landmarks, keyboard focus visibility, and WCAG 2.2 AA contrast pass.

### 1.3 Zero-Telemetry & Browser-Local Privacy Contract

1. **Strict CSP & Security Headers (Origin & Cloudflare Pages):**
   - `Content-Security-Policy`:
     `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; font-src 'self'; media-src 'self' blob:; connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`
   - `media-src 'self' blob:` allows browser-local audio files dropped or selected by the user to play via `URL.createObjectURL` without ever leaving the browser.
   - `Permissions-Policy: geolocation=(), microphone=(), camera=(), payment=()`
   - `Referrer-Policy: no-referrer`
   - `X-Content-Type-Options: nosniff`
   - `X-Frame-Options: DENY`
   - `Cross-Origin-Opener-Policy: same-origin`
   - `Cross-Origin-Resource-Policy: same-origin`
   - `Strict-Transport-Security: max-age=31536000; includeSubDomains`
   - `Server` header stripped on origin (`-Server` in `deploy/Caddyfile`).
2. **Zero-Log Origin Posture:**
   - `deploy/Caddyfile` enforces `log { output discard }`, `admin off`, and `auto_https off`. No HTTP request logs, client IP addresses, user agents, or query strings are persisted.
3. **Zero Outbound Telemetry (Web):**
   - Playwright network interception during initial load, theme/language toggle, layout switching (`Library`, `Discovery`, `Classic`), local audio file drop/playback (`blob:`), and provider-matrix inspection MUST observe **0 third-party network requests** and **0 `POST`/`PUT`/`PATCH` requests**.
   - Zero analytics scripts, zero tracking pixels, zero third-party CDNs, zero external font loads.
4. **Zero Telemetry & Security Boundaries (Native Rust Desktop):**
   - Zero analytics or crash-telemetry dependencies (enforced by `Cargo.toml` and `deny.toml`).
   - `nmp-auth::SecretString` redacts all secrets in `Debug` and `Display` as `[REDACTED]`.
   - OAuth 2.0 loopback callback enforces `127.0.0.1` redirect host, PKCE `S256`, and `state` verification.
   - `nmp-core::playlist_io::validate_remote_audio_url` rejects non-HTTP(S) schemes, loopback/private IPs, embedded URL credentials, and `file://`.
   - `nmp-platform::open_external_https_url` enforces `https://` with zero shell execution.
   - `nmp-storage::PlaybackSession.autoplay_on_restart` is strictly `false`.

### 1.4 Honest `BLOCKED` & Restricted Provider Regression Checks

The workspace defines 14 `ProviderId` entries in `nmp-core` (`Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp`, `YouTubeMusic`, `Spotify`, `AppleMusic`, `Tidal`, `SoundCloud`, `Deezer`, `Qobuz`, `AmazonMusic`), each bound to an immutable `PolicyGate` (`crates/core`, `crates/providers`) and ADR reference (`adr_ref` under `docs/adr/`).

Every monitoring run and CI pass MUST verify the following non-negotiable honesty invariants:

1. **No False Native Playback Claims:**
   - Providers with `PolicyStatus::Blocked` (e.g., upstream services lacking an authorized open playback API or prohibited by upstream terms such as `YouTubeMusic`, `AmazonMusic`) MUST return `AccountStatus::Blocked { reason, adr_ref }` and `PlaybackSource::Blocked { reason, adr_ref }`.
   - Providers with `PolicyStatus::RequiresApproval` (upstream commercial services requiring written partner approval, official SDK integration, or standalone isolation such as `Spotify`, `AppleMusic`, `Tidal`, `SoundCloud`, `Deezer`, `Qobuz`) MUST remain clearly marked as approval-gated and MUST NOT claim native unapproved streaming.
   - Providers with `PolicyStatus::ExternalOnly` (e.g., `Bandcamp`) MUST resolve only to `PlaybackSource::ExternalOnly { url, reason }` and open externally via `open_external_https_url`.
2. **No Scraping or DRM Circumvention:**
   - No adapter may fall back to unofficial web scraping, private API reverse-engineering, cookie harvesting, or DRM bypass.
3. **Policy Gate Enforcement:**
   - `MultiServicePolicy::can_combine_queue` and `can_combine_search` MUST block combining providers whose `PolicyGate` disallows multi-service mixing (including compile-time separation between `spotify-standalone` and `multi-service` in `ProviderRegistry`).
   - `MultiServicePolicy::can_apply_dsp` MUST bypass `TenBandEq` / DSP whenever `!policy.can_apply_dsp(gate, backend)`.
   - Disconnecting an account MUST execute `Storage::purge_provider_account(provider, &account)` and clear associated tokens via `TokenStore::clear_provider`.
4. **Web & `/status.json` Parity:**
   - The public web site provider matrix and `/status.json` (`/api/v1/status`) MUST display the exact `PolicyStatus`, honest limitation rationale, and ADR reference for every `Blocked`, `RequiresApproval`, and `ExternalOnly` provider. Any regression displaying a `Blocked` or `RequiresApproval` provider as natively supported is a P1 failure.

---

## 2. Verification Suites & Commands

Run from `public-good/native-music-player/`.

### 2.1 Prerequisites (Headless Linux / Chromium Shared Libraries)

On minimal Linux hosts without global GTK/NSS libraries, export `LD_LIBRARY_PATH` and `FONTCONFIG_FILE` before invoking Playwright:

```bash
export LD_LIBRARY_PATH="/home/jarvis/arbeit/chromelibs/root/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export FONTCONFIG_FILE="/home/jarvis/arbeit/chromelibs/fc/fonts.conf"
```

### 2.2 Native Rust Workspace & Policy Verification

```bash
# 1. Full Rust unit & integration tests (core, gpu, audio, storage, auth, platform, providers, ui)
cargo test --workspace

# 2. Strict lints across all targets
cargo clippy --workspace --all-targets

# 3. License, advisory, wildcard & source policy verification (100% MIT / permissive deps)
cargo deny check
```

### 2.3 Web Build & Playwright Suites (`smoke` and `deep`)

```bash
# 1. Build static web bundle (output: web/dist/)
(cd web && npm ci && npm run build)

# 2. Playwright Smoke Suite (budget < 2 min)
#    Verifies: HTTP 200 on /, /healthz, /status.json, /api/v1/status, /version.json;
#    strict CSP & security headers; zero console/page errors; zero third-party requests;
#    initial UI render and local blob: audio playback readiness.
TARGET_URL=https://zerolog.ch/music-player node tests/e2e/smoke/run-smoke.mjs

# 3. Playwright Deep Suite
#    Verifies: Dark & Light tokens vs converter.zerolog.ch with zero theme flash;
#    1440x900 & 390x844 viewports with zero horizontal overflow; EN & DE-CH (no eszett, no emojis);
#    local audio file drop/playback via URL.createObjectURL (0 outbound requests);
#    layout switching (Library / Discovery / Classic) preserving queue & position;
#    honest BLOCKED / RequiresApproval / ExternalOnly provider matrix regression checks;
#    SEO metadata, canonical, hreflang, sitemap, robots.txt, manifest.webmanifest, and WCAG 2.2 AA checks.
TARGET_URL=https://zerolog.ch/music-player node tests/e2e/deep/run-deep.mjs
```

If `TARGET_URL` is omitted, the E2E runners boot a local strict-CSP static server against `web/dist/` on an ephemeral localhost port.

### 2.4 Quick HTTP Endpoint Probes

```bash
curl -fsSI https://zerolog.ch/music-player/healthz
curl -fsS  https://zerolog.ch/music-player/healthz
curl -fsS  https://zerolog.ch/music-player/api/v1/status | jq .
curl -fsS  https://zerolog.ch/music-player/status.json | jq .
curl -fsS  https://zerolog.ch/music-player/version.json | jq .
```

---

## 3. Alert Thresholds & Severity Classification

| Severity | Condition / Metric | Threshold | Required Action |
| --- | --- | --- | --- |
| **P1 Critical** | `GET /healthz` non-`200` or body != `ok` | 2 consecutive probes (15 s apart) | Halt deploy, investigate origin/Cloudflare Pages, rollback if regression |
| **P1 Critical** | `GET /api/v1/status`, `/status.json`, or `/version.json` invalid JSON, HTTP != `200`, or `version`/`build_sha` mismatch | Any occurrence | Halt deploy, fix build metadata pipeline, re-verify |
| **P1 Critical** | Zero-telemetry violation: any outbound third-party request, analytics beacon, or `POST`/`PUT`/`PATCH` during local usage | `> 0` requests | Immediate rollback, add regression assertion in `deep` suite |
| **P1 Critical** | CSP or security header missing/weakened (e.g., `unsafe-inline`, `unsafe-eval`, missing `frame-ancestors 'none'`, or missing `media-src 'self' blob:`) | Any missing/weakened header | Immediate rollback of `_headers` / `Caddyfile` |
| **P1 Critical** | Honest provider regression: any `Blocked` or `RequiresApproval` provider shown as `ApprovedNative`, missing `adr_ref`, or bypassing `PolicyGate` | Any occurrence | Block release, add targeted unit + E2E regression test |
| **P2 High** | Browser `console.error`, uncaught `pageerror`, or failed same-origin asset (`status >= 400`) | `> 0` errors | Open defect, fix before next release |
| **P2 High** | Visual/UX parity drift: token mismatch vs `converter.zerolog.ch`, theme flash, horizontal overflow (`scrollWidth > innerWidth`) at `1440x900` or `390x844`, or WCAG 2.2 AA landmark/keyboard failure | `> 0` failures | Open defect, add targeted `deep` suite regression check |
| **P2 High** | Localization violation: German `ß` (`\u00df`) in `DE-CH` copy or any emoji in UI/docs | `> 0` matches | Fix copy and enforce automated check |
| **P3 Warning** | Static HTML/JSON p95 response latency | `> 500 ms` across 3 consecutive runs | Inspect CDN cache headers (`immutable` / `must-revalidate`) and origin load |
| **P3 Warning** | Playwright `smoke` suite total duration | `> 120 s` | Profile runner startup and static asset payload size |

---

## 4. Deploy & Rollback Procedures

- **Static bundle output:** `public-good/native-music-player/web/dist/`
- **Caddy origin config:** `public-good/native-music-player/deploy/Caddyfile`
- **Cloudflare Pages config & headers:** `public-good/native-music-player/deploy/wrangler.toml`, `public-good/native-music-player/deploy/_headers`
- **Atomic release deployer:** `public-good/native-music-player/deploy/deploy.sh`

### 4.1 Deployment Modes

1. **Cloudflare Pages (default):**
   ```bash
   DEPLOY_MODE=cloudflare-pages ./deploy/deploy.sh
   ```
   Copies `deploy/_headers` into `web/dist/_headers` and deploys via `wrangler pages deploy` to project `zerolog-music-player`.
2. **Self-Hosted Zero-Log Origin (`ssh-origin`):**
   ```bash
   DEPLOY_MODE=ssh-origin DEPLOY_HOST=<non-wdc-origin-host> REMOTE_BASE=/srv/native-music-player ./deploy/deploy.sh
   ```
   Performs fail-closed precheck, upload, and swap storage guards verifying zero symlinks in the deploy path, single `df -P -T` mount resolution, and aborting immediately (exit code `99`) if any path resolves to `wdc-ssd`, `teamspace-vmstore`, or `mdl-vms`. Extracts into an exclusive `/srv/native-music-player/releases/<sha>` directory and switches `/srv/native-music-player/current` atomically via `ln -sfn` + `mv -Tf`, followed by Caddy reload.

### 4.2 Rollback

- **Cloudflare Pages:** Roll back the `zerolog-music-player` project to the last verified production deployment ID in Cloudflare Pages, then run Playwright `smoke` and `deep` suites against the live URL.
- **SSH Origin (`Caddy`):** Atomically repoint `/srv/native-music-player/current` to `/srv/native-music-player/releases/<prev_sha>` via `ln -sfn` + `mv -Tf`, run `sudo systemctl reload caddy`, and verify `/healthz`, `/api/v1/status`, and `/version.json`.

---

## 5. Fix Verification Rule

Every discovered defect MUST receive a targeted regression test (Rust unit/integration test and/or Playwright E2E check) before closing. A defect is marked resolved only after **two consecutive GREEN monitor runs** recorded in [`MONITOR_LOG.md`](./MONITOR_LOG.md).
