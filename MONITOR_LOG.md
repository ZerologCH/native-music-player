# ZeroLog Native Music Player — Monitor Log (`MONITOR_LOG.md`)

**License:** MIT (`LICENSE`, Copyright (c) 2026 ZeroLog)
**Monitoring Contract:** [`MONITOR.md`](./MONITOR.md)
**Release History:** [`CHANGELOG.md`](./CHANGELOG.md)
**Canonical URL:** `https://zerolog.ch/music-player/`

---

## Run #1 — 2026-12-07 (Initial Release Scaffolding `0.1.0`)

- **Date:** `2026-12-07`
- **Version:** `0.1.0`
- **Status:** `SCAFFOLDED / PENDING_VERIFICATION` (initial release scaffolding authored; automated build, test, and live deployment verification pending execution in integration pass)
- **Scope Recorded:**
  - Workspace metadata and license policy established (`Cargo.toml`, `LICENSE` MIT, `deny.toml`, `docs/INTERNAL_CONTRACT.md`).
  - ZeroLog Public Good operational and deployment manifests created:
    - `MONITOR.md`: Standardized monitoring contract covering `/healthz`, `/api/v1/status` (`/status.json`), `/version.json`, Playwright `smoke` and `deep` suites, P1/P2/P3 alert thresholds, zero-telemetry checks, honest `BLOCKED` / `RequiresApproval` / `ExternalOnly` provider regression checks, and rollback rules.
    - `CHANGELOG.md`: Keep-a-Changelog `0.1.0` entry (`2026-12-07`) documenting implemented workspace/web/operational capabilities and transparent upstream provider gates.
    - `deploy/Caddyfile`: Zero-log origin (`log { output discard }`), `/healthz`, `/api/v1/status` rewrite to `/status.json`, strict CSP including `media-src 'self' blob:` for browser-local audio playback, security headers, immutable `/assets/*`, and revalidate caching for HTML/status/SEO files.
    - `deploy/_headers`: Matching Cloudflare Pages headers with strict CSP and security headers.
    - `deploy/wrangler.toml`: Cloudflare Pages static deployment configuration (`name = "zerolog-music-player"`, `pages_build_output_dir = "../web/dist"`).
    - `deploy/deploy.sh`: Atomic release deployment script supporting `cloudflare-pages` and `ssh-origin` with fail-closed symlink and forbidden storage (`wdc-ssd|teamspace-vmstore|mdl-vms`) abort guards.
- **Verification Checkpoints (Status as of 2026-12-07):**
  - `[PENDING]` `cargo test --workspace` (all 9 crates + `apps/desktop`, incl. `PolicyGate`, `MultiServicePolicy`, `SecretString` redaction, URL validation, SQLite partitioning, and `BLOCKED` provider assertions)
  - `[PENDING]` `cargo clippy --workspace --all-targets` (0 warnings)
  - `[PENDING]` `cargo deny check` (100% MIT / permissive license compliance, zero wildcard deps, crates.io-only sources)
  - `[PENDING]` Static web bundle build (`web/dist/` containing `index.html`, `status.json`, `version.json`, `healthz`, `robots.txt`, `sitemap.xml`, `manifest.webmanifest`, `404.html`, self-hosted `Inter` fonts, and ZeroLog Crystal-ZL assets)
  - `[PENDING]` Playwright `smoke` suite (`tests/e2e/smoke/run-smoke.mjs`, budget `< 2 min`, strict CSP & security headers, `/healthz`, `/api/v1/status`, `/status.json`, `/version.json`, 0 console/page errors)
  - `[PENDING]` Playwright `deep` suite (`tests/e2e/deep/run-deep.mjs`, Light/Dark token parity vs `converter.zerolog.ch`, `1440x900` & `390x844` zero overflow, `EN`/`DE-CH` copy check, browser-local `blob:` playback with 0 outbound requests, honest `BLOCKED` provider matrix regression checks, SEO & WCAG 2.2 AA checks)
  - `[PENDING]` Production deployment (`cloudflare-pages` or non-WDC `ssh-origin`) and two consecutive GREEN live monitor runs per `MONITOR.md` Section 5
- **Next Actions:**
  1. Complete integration verification pass running Rust tests, `cargo deny check`, web build, and local Playwright `smoke` + `deep` suites against `web/dist/`.
  2. Record first full build and E2E test results in Run #2 before scheduling production deployment.
  3. Confirm live DNS/routing for `https://zerolog.ch/music-player/` (or Cloudflare Pages project `zerolog-music-player`) and verify two consecutive GREEN live runs.

---

## Run #2 — 2026-12-07 (Full Local Verification, Benchmark, SBOM & Design Audit)

- **Date:** `2026-12-07`
- **Version:** `0.1.0`
- **Status:** `LOCAL_VERIFIED / READY_FOR_DEPLOY` (all local Rust, Web, ZeroLog Public Good, benchmark, SBOM, and Playwright visual/runtime checks passed; awaiting live origin rollout for two consecutive live monitor runs)
- **Standalone Repository:** `https://github.com/ZerologCH/native-music-player` (MIT)
- **Verification Checkpoints:**
  - `[PASS]` `cargo fmt --all -- --check` — 0 formatting diffs across all 10 workspace crates.
  - `[PASS]` `cargo clippy --workspace --all-targets -- -D warnings` — 0 warnings, 0 errors across all 10 crates.
  - `[PASS]` `cargo test --workspace` — **170 / 170 tests passed** (`native-music-player`: 8, `nmp-audio`: 21, `nmp-auth`: 23, `nmp-core`: 15, `nmp-gpu`: 18, `nmp-platform`: 20, `nmp-providers`: 49, `nmp-storage`: 6, `nmp-test-support`: 4, `nmp-ui`: 6).
  - `[PASS]` Spotify Policy III.5 / III.11 isolation:
    - `cargo test -p nmp-providers --no-default-features --features spotify-standalone` — **49 / 49 passed**.
    - `cargo build -p nmp-providers --features multi-service,spotify-standalone` — **failed closed** with `Spotify Policy III.5/III.11` `compile_error!`.
  - `[PASS]` Release binary (`target/release/native-music-player`, `20 MB` stripped):
    - `--diagnostics`: `telemetry_enabled: false`, `startup_network_calls: 0`, `wgpu_power_preference: "LowPower"`, 14 registered providers.
    - `--print-capabilities`: Full 14-provider JSON matrix (`Local: ApprovedNative`, `YouTube Music: Blocked`, `Spotify: RequiresApproval`, `Apple Music: RequiresApproval`, `Bandcamp: ExternalOnly`).
    - `--bench-10k` (recorded in [`docs/BENCHMARK_REPORT.md`](./docs/BENCHMARK_REPORT.md), **261.42 ms total, ALL PASS**):
      - SQLite 10k bulk insert `49.25 ms`, search median `2.703 ms` / p95 `4.445 ms` (target `< 100 ms`).
      - LocalProvider 10k index `11.09 ms`, search median `0.241 ms` / p95 `0.473 ms`.
      - Symphonia 48 kHz 2ch 5s WAV decode (`480,000` samples): median `1.766 ms` / p95 `2.801 ms`.
      - 10-Band Biquad EQ throughput: `49.37 Msamples/s` (`514.2x` realtime), `dsp_policy_local_allowed: true`, `dsp_policy_spotify_blocked: true`.
      - 100 rapid provider switches: `0.261 ms`, `100/100` stale callbacks rejected, `0` lease overlaps, `0` token leaks, `0` unexpected autoplays.
      - 300 all-3 layout switches (`Library` / `Discovery` / `Classic`): `0.030 us` median, `0` state/queue/position loss.
  - `[PASS]` CycloneDX 1.5 SBOM generated at [`sbom/sbom.cdx.json`](./sbom/sbom.cdx.json) (**764 components**: `551` Cargo + `213` npm).
  - `[PASS]` Web TypeScript, unit tests, and static bundle:
    - `tsc --noEmit`: 0 errors.
    - `vitest run`: **7 / 7 passed**.
    - `vite build && node scripts/generate-seo.mjs`: built cleanly and synced to `public/music-player/`.
  - `[PASS]` Playwright live render & telemetry audit (`1440x900` dark/light, `390x844` mobile, `320x568` compact):
    - `0` console errors, `0` page errors, `0` failed requests, `0` external requests, `0` broken images, `overflowX: false` across all viewports, obsidian `#09090B` dark default verified, self-hosted Barlow & Inter fonts verified.
  - `[PASS]` ZeroLog Public Good integration (`node tools/public-good-build.mjs --pruefen` & `node test/public-good.mjs`): **11 / 11 passed**.
  - `[PENDING]` Production deployment (`https://zerolog.ch/music-player/`) and two consecutive GREEN live monitor runs per `MONITOR.md` Section 5.

