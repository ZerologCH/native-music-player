# ZeroLog Music — Executive Partnership Brief (`docs/partnership/EXECUTIVE_BRIEF.md`)

**Prepared By:** ZeroLog (`info@zerolog.ch`) — *Maintainer note: verify legal operator entity details and live public repository commit before external distribution.*  
**Date:** 2026-12-08  
**Target Partners (Priority Order):** **1. YouTube Music (Google LLC)** · **2. Spotify (Spotify AB)**  
**Status:** Internal Review Draft — Pending Merged Remediation (`feat/compliance-security-v021`) & Owner Approval (Gate G7)

> ### Core Engineering Mission (Non-Negotiable)
> **"20x minimum performance advantage and 50x engineering target against Spotify Desktop and YouTube Music Web on defined, equivalent, permitted primary workloads — MUST HAVE, NON-NEGOTIABLE."**

---

## 1. Executive Summary

Desktop listeners increasingly run music streaming all day alongside development tools, video calls, and productivity suites — often on thin-and-light laptops, corporate machines, or older dual-core hardware. Browser-based web apps and Chromium-shell desktop clients carry heavy multi-process memory, idle wakeup, and battery overhead simply to keep a music UI alive.

**ZeroLog Music** is a 100% open-source (MIT-licensed), pure-Rust native music player engine (`egui`/`eframe` + `wgpu` iGPU-preferred + `Symphonia` + SQLite FTS5) engineered for Windows 10/11, Linux, and Android 16 with **zero Electron runtime**, **zero ZeroLog telemetry**, and **true `0 Hz` render-on-demand idle discipline**.

We are **not** seeking to scrape APIs, bypass advertisements, circumvent DRM, extract raw audio streams, or replace official streaming ecosystems. Instead, we propose partnering — **starting with YouTube Music first, and Spotify second** — to evaluate **dedicated, single-provider, lightweight native desktop pilot builds** powered by our shared Rust engine that **preserve 100% of provider authentication, ads, subscriptions, DRM, attribution, and policy boundaries** while delivering dramatic efficiency gains for desktop users.

---

## 2. Priority 1: YouTube Music (Google LLC) — Dedicated Lightweight Desktop Opportunity

### Why YouTube Music First
- YouTube Music currently serves Windows and Linux desktop listeners primarily via browser tabs or Chromium PWA windows — there is no lightweight native Rust/GPU desktop client option.
- Our **Edition 3 (`YouTube Music Integration Proposal`)** demonstrates a clean single-provider shell that:
  1. Uses **official Google OAuth 2.0 PKCE (`S256`)** in the system browser / Android Chrome Custom Tabs exclusively (zero embedded WebViews, zero cookie scraping, zero User-Agent modification).
  2. Calls **documented YouTube Data API v3** endpoints only (`playlists`, `playlistItems`, `videos?myRating=like`, `search`).
  3. Uses the **visible official YouTube IFrame Player (`controls=1`)** adhering strictly to YouTube Required Minimum Functionality (RMF: `>= 220x220 dp` mobile / `>= 480x320` desktop, pauses immediately when hidden or backgrounded, ads and YouTube attribution completely unmodified), plus explicit **Open in YouTube Music** handoff.
  4. Enforces zero audio/video separation, zero offline downloading, zero local DSP/EQ on YouTube content (`PlaybackDomain::YouTube`), bounded caches (`<= 30`-day metadata rule, currently volatile RAM-only), and full Disconnect / `401` purge.
  5. Purges all third-party stream extractors (`Piped`, `yt-dlp`, InnerTube) completely from the repository.

### What We Request From Google / YouTube Music
1. Guidance on Google OAuth consent screen verification (`youtube.readonly`) and YouTube API Services Audit / quota extension for an open-source desktop client.
2. Evaluation of a **bounded technical pilot** exploring whether a dedicated, policy-compliant native desktop experience for YouTube Music (potentially with partner-authorized metadata/playback surfaces that preserve YouTube Premium, ads, and rights-holder reporting) is of interest to the YouTube Music team.
3. Written authorization to conduct and publish reproducible, apples-to-apples performance benchmarks against YouTube Music Web on agreed equivalent workloads (Gate G5).

---

## 3. Priority 2: Spotify (Spotify AB) — Isolated Single-Provider Desktop & Connect Pilot

### Why Spotify Second & How We Respect Spotify Policy Structurally
- We explicitly acknowledge and enforce Spotify Developer Policy **§III.5** (no multi-service mixing), **§III.7** (no audio mixing/EQ/DSP), **§III.11** (independent added value, no core experience replacement without written approval), **§III (3.13)** (no benchmarking without written permission), and Spotify's 2026 **Development Mode (5-user cap) / Extended Quota Mode** framework.
- Our **Edition 4 (`Spotify Integration Proposal`)** is built via a dedicated compile-time Cargo feature profile (`--no-default-features --features spotify-standalone`) that **excludes every competing commercial music service at compile time** (`compile_error!` if combined without explicit written approval):
  1. Official **OAuth 2.0 PKCE (`S256`)** via system browser (`http://127.0.0.1:<port>/callback`, rejecting `localhost`) requesting only **4 minimal scopes** (`playlist-read-private`, `user-library-read`, `user-read-playback-state`, `user-modify-playback-state`) with zero embedded `client_secret` and zero `sp_dc` cookie capture.
  2. Official **Spotify Web API v1 + Spotify Connect** (`PUT /v1/me/player/play`) plus direct `https://open.spotify.com/track/{id}` attribution backlinks — zero raw audio extraction, zero `librespot`, zero audio caching, and local 10-band EQ/DSP hard-blocked (`PlaybackDomain::Spotify`).
  3. **Gate G5 Compliance:** Default benchmark harnesses never launch or profile `Spotify.exe`; competitor comparisons remain explicitly `BLOCKED / NOT VERIFIED` pending written Spotify permission under §III (3.13).

### What We Request From Spotify
1. Written policy review and guidance on **Edition 4 (`spotify-standalone`)** under Policy **§III.5** and **§III.11** (and whether a strictly workspace-isolated local-files + Spotify Connect build can be reviewed, or must remain standalone-only).
2. Clarity on a **bounded technical pilot / quota pathway** given that Development Mode is capped at 5 users and Extended Quota Mode targets registered commercial services at 250,000 MAU.
3. Written permission under Policy **§III (3.13)** to execute and publish transparent, reproducible performance benchmarks comparing ZeroLog's native Rust shell against Spotify Desktop on agreed, equivalent, permitted workloads.

---

## 4. Mutual Value Proposition & Guardrails

| Stakeholder Priority | How ZeroLog Music Delivers |
| --- | --- |
| **Provider Revenue, Ads & Rights Holders** | 100% preserved. Zero ad blocking, zero DRM bypass, zero stream extraction, zero offline ripping; subscriptions and territory rules enforced by provider runtimes. |
| **User Trust & Security** | Zero ZeroLog telemetry, zero cloud relay, OS-native encrypted token storage (Windows Credential Manager, Linux Secret Service, Android Keystore `AES-256-GCM`), 1-click Disconnect purge. |
| **Desktop & Low-End Hardware Performance** | Pure Rust single binary, `wgpu` iGPU-preferred `0 Hz` idle render-on-demand, 100k SQLite FTS5 + virtualized UI — engineered to meet our 20x minimum / 50x target mission once permitted benchmarks run. |
| **Auditability & Governance** | Open-source MIT code, deterministic `Cargo.lock`, CycloneDX 1.5 SBOM, machine-readable [`policy/approval-registry.json`](../../policy/approval-registry.json), and explicit release gates [`docs/RELEASE_GATES.md`](../RELEASE_GATES.md). |

---

## 5. Verification & Non-Fabrication Commitment

No user counts, third-party competitor timings, or ungranted compliance claims appear anywhere in this dossier. ZeroLog Music internal `v2.0.0` benchmark metrics are reproduced deterministically from [`scripts/bench/`](../../scripts/bench/) and recorded in [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md); all competitor comparison slots remain transparently marked `BLOCKED / NOT VERIFIED` until written permission is granted.
