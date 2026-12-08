# ZeroLog Music — Design & Architecture Council Record

**Document Status:** Active Engineering & Design Governance Record  
**Initiative:** ZeroLog Music Native Performance & Partnership Initiative  
**Repository:** `native-music-player` · **Branch:** `feat/compliance-security-v021` (base audited commit `d414a86`)  
**Date:** 2026-12-08  
**Council Skill Reference:** `/home/jarvis/.claude/skills/council/SKILL.md`

---

## 1. Council Invocation & Governance Protocol

All major architectural, UX, performance, and compliance decisions for the ZeroLog Music Native Performance & Partnership Initiative are reviewed through the multi-member Council protocol defined in `/home/jarvis/.claude/skills/council/SKILL.md`.

### Key Governance Rules Enforced
1. **No Self-Approval on Critical Tracks:** Independent read-only review delegates evaluate the exact repository state (code, benchmarks, docs, and compliance claims) without editing files during review.
2. **Evidence-Only Scoring:** Every Council member assigns an explicit score out of `10` backed by file/line citations and concrete remediation criteria. Scores are never fabricated, inflated, or smoothed over.
3. **Bounded Parallelism & Clean Handoff:** At most three delegates execute concurrently; every finding is verified directly against source files before remediation begins.
4. **Iterative Convergence (Rounds 1 -> 2 -> 3):** Known defects are fixed in dedicated specialist workstreams before invoking the next full Council re-review round.

---

## 2. Round 1 — Product Strategy, Architecture & Original Design Concept Selection

**Round 1 Roster (Standard Council Composition):**
- **Opus 5.5** — Architecture, Compliance & Strategic Positioning
- **Fable 5.2** — Product Design, Information Hierarchy & Accessibility
- **Gemini 4 Neon** — Native Rust Performance Engineering, GPU/Audio Pipeline & Cross-Platform Ergonomics

### 2.1 Mandate
Replace legacy provider-imitation layouts (`"Spotify"`, `"YT Music"`, `"VLC"` in `v0.2.0`) and establish an unmistakable, original ZeroLog design language capable of:
1. Scaling smoothly to **100,000+ tracks** with zero Electron/Chromium runtime overhead and true **render-on-demand** idle behavior (`0 FPS` when idle).
2. Delivering **WCAG 2.2 AA** contrast, full keyboard navigation, AccessKit screen-reader semantics, and crisp `100% / 150% / 200%` DPI scaling across Windows 11, Linux, and Android 16.
3. Supporting cleanly auditable product editions (`ZeroLog Music Core`, `ZeroLog Music Multi-Provider [Gated]`, `YouTube Music Integration Proposal`, and `Spotify Integration Proposal`) without brand cloning or trade-dress conflict.

### 2.2 Three Original ZeroLog Design Concepts Evaluated

#### Concept A — "ZeroLog Swiss Console" (**Weighted Score: 9.36 / 10 — SELECTED**)
- **Visual Direction:** Precision Swiss typographic grid inspired by studio mastering consoles and ZeroLog's Public Good visual system (`Figtree` + tabular `JetBrains Mono`). Neutral matte charcoal/graphite surfaces (`#0D0D10` / `#141417` dark; `#FFFFFF` / `#FAFAFA` light), crisp `1 px` structural hairlines, disciplined single brand accent (`#633BFF` / `#A491FF` accessible ink), and explicit capability/domain status badges.
- **Spatial Architecture:** Resizable left workspace & library rail, search-first central viewport supporting three neutral workflow views (`Library`, `Discovery`, `Classic`) over a single `AppViewModel`, fixed bottom transport bar with tabular timecodes and backend badge, and zero decorative blur/glow shaders.
- **Strengths:** Lowest GPU vertex/fill cost (ideal for the 20x minimum / 50x target performance mission), zero trade-dress overlap with Spotify/YouTube/VLC, highest WCAG 2.2 AA legibility across dark/light themes, clean desktop-to-Android scaling.
- **Weaknesses:** Can feel austere without optional queue inspection or subtle album-artwork warmth.

#### Concept B — "Atmospheric Stage" (**Weighted Score: 8.66 / 10**)
- **Visual Direction:** Full-bleed artwork-driven backdrop washes, oversized editorial hero headers, soft gradient transitions between active tracks, and floating translucent transport controls.
- **Strengths:** Strongest emotional impact for album-centric casual listening and visual showcase screenshots.
- **Weaknesses:** Continuous color transitions and large translucent fill passes increase GPU overdraw and repaint frequency on low-end iGPUs; arbitrary album artwork colors frequently break WCAG 2.2 AA `4.5:1` text contrast unless aggressively clamped; lower row density slows 100k library triage.

#### Concept C — "Modular Cockpit" (**Weighted Score: 9.03 / 10**)
- **Visual Direction:** Multi-pane power-user audio workstation with simultaneous docked Queue Inspector, inline spectral/technical telemetry strip, multi-column facet filters (artist/album/genre/codec), and dense keyboard-chord workflows.
- **Strengths:** Exceptional efficiency for audiophiles managing 100k+ local FLAC libraries and rapid queue reordering; persistent Queue Drawer eliminates context switching.
- **Weaknesses:** High initial visual complexity for mainstream desktop and mobile listeners; three-to-four simultaneous panes compress poorly on `1280x800` laptops and `390x844` Android viewports.

### 2.3 Round 1 Weighted Evaluation Matrix

| Evaluation Criterion | Weight | Concept A: Swiss Console | Concept B: Atmospheric Stage | Concept C: Modular Cockpit |
| --- | ---: | ---: | ---: | ---: |
| Brand Independence & Policy Safety (Zero Trade-Dress Risk) | 20% | `9.6` (`1.92`) | `8.4` (`1.68`) | `9.2` (`1.84`) |
| 50x Performance & Render-on-Demand Budget | 25% | `9.6` (`2.40`) | `8.2` (`2.05`) | `9.0` (`2.25`) |
| 100k Library & Queue Ergonomics | 15% | `9.2` (`1.38`) | `8.4` (`1.26`) | `9.6` (`1.44`) |
| Accessibility (WCAG 2.2 AA, Keyboard, Focus, DPI) | 15% | `9.4` (`1.41`) | `8.6` (`1.29`) | `8.8` (`1.32`) |
| Visual Craft & Desktop/Android 16 Cohesion | 15% | `9.0` (`1.35`) | `9.6` (`1.44`) | `8.4` (`1.26`) |
| Edition & Partnership Adaptability (4 Editions) | 10% | `9.0` (`0.90`) | `9.4` (`0.94`) | `9.2` (`0.92`) |
| **Weighted Total** | **100%** | **`9.36 / 10`** | **`8.66 / 10`** | **`9.03 / 10`** |

### 2.4 Explicit Dissent & Tradeoffs Recorded in Round 1
- **Fable 5.2 Dissent on Pure Austerity:** Argued that pure monochrome Swiss Console surfaces risked feeling clinical during long listening sessions compared to Concept B, and that removing a dedicated Queue panel hurt playback control compared to Concept C.
- **Gemini 4 Neon Performance Counter-Constraint:** Rejected continuous animated gradients or unthrottled backdrop blurs from Concept B as incompatible with the `0 FPS` idle GPU budget and 2-core low-end hardware targets.
- **Opus 5.5 Compliance Counter-Constraint:** Rejected any accent color mapping that mirrors third-party streaming brand palettes (`#1ED760` Spotify green, `#FF0033` YouTube red, `#FF8800` VLC orange) in default multi-provider views.

### 2.5 Selected Design Resolution (Concept A + Targeted Borrowings)
The Council unanimously selected **Concept A ("ZeroLog Swiss Console")** enhanced with exactly **two bounded borrowings**:
1. **Collapsible Queue Drawer (borrowed from Concept C):** Optional right-hand slide/dock drawer (`Ctrl+Shift+Q` or transport button) preserving full queue visibility, reordering, and single-provider domain status without crowding the default viewport.
2. **Opt-In OKLCH-Clamped Artwork Tint (borrowed from Concept B):** User-opt-in subtle header/now-playing surface tint derived from dominant cover color, strictly clamped in OKLCH lightness/chroma space (`L <= 0.24`, `C <= 0.05` on dark surfaces) so WCAG 2.2 AA contrast (`>= 4.5:1` normal / `>= 7:1` primary) is mathematically preserved and `0 FPS` idle repainting is unaffected.

---

## 3. Round 2 — Independent Deep Audit of `feat/compliance-security-v021` (`d414a86`)

**Round 2 Roster (3-Member Gemini 4 Neon `xhigh` Specialist Audit Panel):**
In accordance with the Council review discipline, three independent read-only Gemini 4 Neon (`thinking_level: xhigh`) reviewers audited commit `d414a86` across three orthogonal domains.

| Council Member | Review Domain | Round 2 Score | Verdict |
| --- | --- | ---: | --- |
| **Reviewer 1** (`Gemini 4 Neon xhigh`) | Design System, UX, Brand Neutrality & Accessibility | **`4.5 / 10`** | **CHANGES REQUIRED** |
| **Reviewer 2** (`Gemini 4 Neon xhigh`) | Architecture, 4-Edition Separation & 20x/50x Benchmark Rigor | **`4.2 / 10`** | **CHANGES REQUIRED** |
| **Reviewer 3** (`Gemini 4 Neon xhigh`) | Provider Compliance, Security, Privacy, Legal & Threat Model | **`4.5 / 10`** | **CHANGES REQUIRED** |

### 3.1 Summary of Round 2 Findings

#### Reviewer 1 — Design, UX & Accessibility (`4.5 / 10`)
1. **Residual Brand-Imitation Accents:** `apps/desktop/src/theme.rs` still hardcoded `#1ED760` (`Library`), `#FF0033` (`Discovery`), and `#FF8800` (`Classic`) alongside legacy comments referencing Spotify/YouTube/VLC palettes, contradicting Concept A Swiss Console neutrality.
2. **Desktop Interaction & Focus Regressions:** `apply_mobile_visuals` set `v.widgets.hovered = v.widgets.inactive` and stripped focus outlines, causing missing desktop hover affordances and non-compliant keyboard focus visibility (WCAG 2.4.7 / 2.4.11).
3. **Missing Queue Drawer & Opt-In OKLCH Tint:** Selected Round 1 borrowings (Collapsible Queue Drawer and OKLCH-clamped opt-in artwork tint) were not yet implemented in `apps/desktop`.
4. **Shortcut Documentation Drift:** `README.md` advertised `Alt+1/2/3` while `apps/desktop/src/app.rs:1681-1689` implemented `Ctrl+1/2/3` only.
5. **100k List Virtualization Gap:** Desktop track lists needed strict `ScrollArea::show_rows` virtualization and cached search indexing to hold `< 1 ms` frame times at 100,000 tracks.

#### Reviewer 2 — Architecture, Editions & 50x Performance/Benchmarks (`4.2 / 10`)
1. **Gate G5 Policy Violation in Benchmark Scripts:** `scripts/bench/run-benchmarks.ps1` automatically launched and measured `Spotify.exe` and YouTube Music browser instances by default without written permission, conflicting with **Spotify Developer Policy §III (3.13)** (prohibiting benchmarking the Spotify Service without written approval).
2. **Statistical Rigor Deficits in `benchmarks.rs`:** Warm startup ran only `10` samples with no warmup separation, no IQR/MAD/stddev dispersion, no **10,000-resample bootstrap 95% CI**, no **1k / 10k / 100k** fixture scaling, and no `SyntheticProvider` parity workload.
3. **Linux Wakeup Undercounting:** `read_process_context_switches()` read `/proc/self/status` (main thread only) instead of summing `/proc/<pid>/task/*/status` across all process threads (missing Tokio/audio/bridge worker wakeups).
4. **Windows Process-Tree & Double-Run Defects:** `run-benchmarks.ps1` matched `Get-Process -Name` globally (risking unrelated browser tabs) instead of scoped Process/Job-Object trees; `run-benchmarks.sh` executed `--bench-full` twice per profile (once for JSON, once for Markdown) instead of single-run JSON rendered to Markdown.
5. **Idle Repaint Timer Violation:** `apps/desktop/src/app.rs:1702` called `ctx.request_repaint_after(Duration::from_millis(500))` even when completely idle, violating true `0 Hz` render-on-demand (`RepaintPolicy`).
6. **Missing 100k SQLite FTS5 & 4-Edition Audit Matrix:** SQLite search relied on `LIKE` index scans rather than FTS5 for 100k-scale sub-millisecond search, and the 4 cleanly auditable product editions lacked formal documentation and Cargo feature separation.

#### Reviewer 3 — Compliance, Security, Privacy & Threat Model (`4.5 / 10`)
1. **Six Factual Misstatements in `PRIVACY.md`:**
   - Incorrect desktop data directories (`~/.config/zerolog-music/`, `%APPDATA%\zerolog-music\`) instead of actual `$XDG_DATA_HOME/zerolog-native-music-player` (`~/.local/share/zerolog-native-music-player`) and `%LOCALAPPDATA%\ZeroLog\NativeMusicPlayer`.
   - Incorrect Spotify scope list (listed 6 scopes including `user-read-private` and `playlist-read-collaborative`, whereas code requests 4: `playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`).
   - Incorrect Android Keystore file reference (`zerolog_secure_vault` instead of `sec_<key>.enc` AES-256-GCM blobs under Keystore alias `zerolog_music_token_aes256`).
   - Incomplete native keyring backend & RAM-only fallback disclosure when no desktop secret daemon is available.
   - Incorrect artwork LRU limit (`<= 128` stated vs actual `MAX_GPU_TEXTURES = 96` in `artwork.rs`, `64 MiB / 2 MiB` SQLite `CoverCachePolicy` with 24h commercial TTL).
   - Inaccurate revocation claim (`invalid_grant` refresh-token wipe claimed when current code stores access tokens only and handles HTTP `401` expiry -> auto-wipe + re-auth).
2. **Residual `BYO yt-dlp` Surfaces:** `docs/adr/ADR-002-youtube-music.md` (Addendum), `crates/providers/src/youtube.rs`, `crates/ui/src/layouts.rs`, `web/src/data/providers.ts`, and `web/src/components/PlayerWorkspace.tsx` still exposed "Connect at your own risk (BYO yt-dlp)" options and copy.
3. **Spotify Quota & Policy Gaps in `docs/compliance/permissions.md`:** Omitted Spotify's **5-user Development Mode cap**, **registered business + launched service + 250,000 MAU Extended Quota** eligibility reality, **Policy §III (3.13)** competitor-benchmarking restriction, and an explicit maintainer escalation to **withdraw/unpublish non-compliant `v0.2.0` binaries** immediately.
4. **Android 16 Security & Threat Model Coverage:** `THREAT_MODEL.md` covered desktop only and omitted Android 16 threats (deep-link callback hijacking, Keystore `sec_<key>.enc`, `MainActivity.java` `NmpBridge` `@JavascriptInterface` / `PermissionRequest` / `WebViewClient` origin allowlist, `android:versionName` drift).
5. **Missing Legal / Policy Artifacts:** Missing `LEGAL.md`, `TERMS.md`, machine-readable `policy/approval-registry.json`, `policy/PROVIDER_COMPLIANCE.md`, and stale `0.1.x` version claim in `SECURITY.md`.

---

## 4. Concrete Wave 2 Remediation Ledger (Tracked for Round 3 Re-Review)

Every Round 2 finding is mapped to an explicit owner, target files, and Round 3 verification check:

| Fix ID | Round 2 Source | Defect Summary | Assigned Specialist | Concrete Exit Criterion for Round 3 |
| --- | --- | --- | --- | --- |
| **R2-UX-01** | Reviewer 1 | Replace Spotify/YTM/VLC brand hex accents with Concept A Swiss Console palette + WCAG 2.2 AA contrast | Specialist A (UI/UX) | Zero `#1ED760`/`#FF0033`/`#FF8800` brand clones; WCAG AA contrast verified across Dark/Light |
| **R2-UX-02** | Reviewer 1 | Restore desktop hover states, visible focus rings, `Ctrl+1/2/3` & `Alt+1/2/3`, Queue Drawer, opt-in OKLCH tint | Specialist A (UI/UX) | Interactive focus rings visible; Queue Drawer toggleable; OKLCH tint strictly clamped |
| **R2-PERF-01** | Reviewer 2 | Remove 500 ms idle repaint timer; enforce true `0 Hz` idle render-on-demand | Specialist A / B | Idle GPU repaint count = `0` over idle observation window |
| **R2-PERF-02** | Reviewer 2 | Add SQLite FTS5 + 100k virtualized UI scrolling + `benchmarks.rs` v2.0.0 (30–100 trials, 10k bootstrap CI, 1k/10k/100k, `SyntheticProvider`, all-thread `/proc/<pid>/task/*/status`) | Specialist B (Perf/Bench) | Fresh verified `v2.0.0` JSON report passing schema `benchmarks/schema-v2.json` |
| **R2-PERF-03** | Reviewer 2 + 3 | **Gate G5 Fix:** Remove default Spotify/YTM competitor launching from `run-benchmarks.ps1`/`.sh`; single-run JSON->MD; Job-Object tree tracking; explicit `-WrittenProviderPermissionGranted` lock | Specialist D (Docs/Bench Scripts) | Default scripts execute ZeroLog-only + synthetic workloads; competitor cells marked `BLOCKED / NOT VERIFIED` |
| **R2-SEC-01** | Reviewer 3 | Purge `BYO yt-dlp` from `crates/providers`, `crates/ui`, `docs/adr/ADR-002-youtube-music.md`, `web/src/data/providers.ts`, `web/src/components/PlayerWorkspace.tsx` | Specialist C (Rust) + D (Docs/Web) | `grep -rn "yt-dlp"` returns zero active code/UI/opt-in paths (historical audit notes only) |
| **R2-SEC-02** | Reviewer 3 | Harden Android 16 WebView bridge (`shouldOverrideUrlLoading`, `PermissionRequest`), desktop localhost bridge, `401` auto-wipe/re-auth, provider-scoped Disconnect artwork purge | Specialist C (Security/Android) | Regression tests green on Desktop + Android 16 manifest/bridge audit clean |
| **R2-DOC-01** | Reviewer 3 | Fix all 6 `PRIVACY.md` misstatements; add `LEGAL.md`, `TERMS.md`, `policy/PROVIDER_COMPLIANCE.md`, `policy/approval-registry.json`, Desktop+Android `docs/THREAT_MODEL.md`, updated `permissions.md`, `SECURITY.md`, `README.md` | Specialist D (Docs/Compliance) | Zero factual drift between docs and source code; JSON schema & web tests pass |
| **R2-PART-01** | Reviewer 2 + 3 | Deliver grounded `docs/partnership/` dossier (YouTube Music first, Spotify second), `docs/FEATURE_PARITY.md`, `docs/RELEASE_GATES.md`, `docs/PERFORMANCE_REPORT.md` | Specialist D (Docs/Partnership) | Zero fabricated numbers; outreach drafts explicitly marked `DO NOT SEND` |

---

## 5. Round 3 Re-Review Readiness Criteria

Round 3 Council re-review will be invoked **only after** all four Wave 2 specialists complete their scoped deliverables, workspace Rust tests and web tests pass, and fresh `v2.0.0` benchmark measurements are captured on real hardware and recorded in `docs/PERFORMANCE_REPORT.md` and `docs/BENCHMARKS.md`.

| Round | Roster | Scores | Status |
| --- | --- | --- | --- |
| **Round 1** | Opus 5.5, Fable 5.2, Gemini 4 Neon | Concept A `9.36/10`, Concept C `9.03/10`, Concept B `8.66/10` | **COMPLETED** (Concept A + 2 borrowings selected) |
| **Round 2** | 3× Gemini 4 Neon (`xhigh`) | R1 `4.5/10`, R2 `4.2/10`, R3 `4.5/10` | **COMPLETED** (Remediations active in Wave 2) |
| **Round 3** | Planned post-Wave-2 verification | *Pending Wave 2 completion & fresh v2.0.0 benchmark runs* | **PENDING** |
