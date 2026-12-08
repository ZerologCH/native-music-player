# ZeroLog Music — Bounded Technical Pilot Proposal (`docs/partnership/PILOT_PROPOSAL.md`)

**Prepared By:** ZeroLog (`info@zerolog.ch`)  
**Date:** 2026-12-08  
**Partner Sequence:** **Track 1: YouTube Music (Google LLC)** · **Track 2: Spotify (Spotify AB)**  
**Status:** Proposal Ready for Partner Discussion (Pending Owner Approval — Gate G7)

---

## 1. Pilot Objective

Offer each streaming partner a **low-risk, tightly bounded, fully reversible technical pilot** evaluating a dedicated, single-provider lightweight native Rust desktop experience built on ZeroLog Music's open-source engine — strictly preserving authentication, subscriptions, advertisements, DRM, attribution, and policy enforcement — while jointly measuring real-world desktop efficiency on agreed, equivalent workloads.

---

## 2. Track 1 (Priority 1): YouTube Music Technical Pilot

### 2.1 Proposed Pilot Scope
- **Build Target:** Dedicated **Edition 3 (`YouTube Music Integration Proposal`)** binary for Windows 10/11 `x86_64` and Linux `x86_64` (with optional Android 16 `arm64-v8a` companion review). Zero competing commercial streaming services compiled in.
- **Duration & Cohort:** 8-week closed evaluation cohort (e.g., partner-approved test accounts only; zero public distribution during pilot).
- **Technical Scope (Phased):**
  - **Phase A — Compliance & OAuth Verification (Weeks 1–2):** Joint review of Google OAuth 2.0 PKCE (`youtube.readonly`), YouTube Data API v3 call budgets, visible official YouTube IFrame Player (`controls=1`, pause-on-hide/background), Android App Links migration plan, and `PRIVACY.md` Limited Use disclosures.
  - **Phase B — Equivalent Permitted Benchmarking (Weeks 3–4, Gate G5):** With written Google/YouTube benchmarking authorization, run our open `v2.0.0` harness on identical Windows/Linux reference hardware (standard + constrained 2-core laptops) measuring cold/warm startup, total process-tree RAM, idle CPU/GPU wakeups, 10k/100k library interaction latency, and battery discharge rate against YouTube Music Web.
  - **Phase C — Partner Feedback & Architecture Assessment (Weeks 5–8):** Evaluate whether YouTube Music engineering wants to pilot official YTM-specific metadata or playback surfaces inside the native Rust shell, or keep integration scoped strictly to verified YouTube Data API v3 + visible official IFrame Player + official app handoff.

### 2.2 Explicit YouTube Music Pilot Guardrails
- Zero ad blocking, zero DRM/geo bypass, zero audio-video separation, zero hidden/background IFrame playback, zero stream downloading, zero telemetry to ZeroLog servers.
- Google/YouTube may terminate pilot credentials at any time with immediate effect; Disconnect purges all local tokens and session data.

---

## 3. Track 2 (Priority 2): Spotify Technical Pilot

### 3.1 Proposed Pilot Scope
- **Build Target:** Dedicated **Edition 4 (`Spotify Integration Proposal`)** compiled strictly with `--no-default-features --features spotify-standalone` (zero competing streaming providers in binary, enforcing Policy §III.5 at compile time).
- **Duration & Cohort:** 8-week closed evaluation cohort using Spotify-authorized test accounts (respecting Development Mode's 5-user limit unless Spotify grants a pilot quota exception).
- **Technical Scope (Phased):**
  - **Phase A — Policy & Design Review (Weeks 1–2):** Joint review of Policy §III.5, §III.7 (DSP hard-blocked), §III.11 (independent added value: lightweight native Rust UI, 100k local/playlist responsiveness, WCAG 2.2 AA accessibility, zero Electron overhead), Spotify Design & Branding Guidelines, and exact 4-scope PKCE (`127.0.0.1`).
  - **Phase B — Permitted Comparative Benchmarking (Weeks 3–4, Gate G5 / Policy §III 3.13):** Only upon **explicit written Spotify permission** under Policy §III (3.13), execute reproducible same-machine benchmarks comparing ZeroLog's native Rust shell + Spotify Connect (and, if approved, isolated Web Playback SDK host measured both separately and in aggregate) against Spotify Desktop on agreed, equivalent workloads.
  - **Phase C — Quota & Distribution Decision (Weeks 5–8):** Determine whether Spotify authorizes (i) a standalone pilot / Extended Quota path for Edition 4, (ii) a strictly workspace-isolated Edition 2 build, or (iii) keeping ZeroLog Music permanently scoped to local/self-hosted Core + official `open.spotify.com` handoff.

### 3.2 Explicit Spotify Pilot Guardrails
- Zero `librespot` or reverse-engineered protocol usage; zero raw audio stream access; zero EQ/crossfade/mixing/analysis on Spotify content; zero Spotify audio caching; full Disconnect / `401` data wipe.
- Zero unauthorized benchmarking prior to written Policy §III (3.13) permission.

---

## 4. Measurable Pilot Exit Criteria

| Criterion | Target / Gate | Verification Artifact |
| --- | --- | --- |
| **Security & Policy Audit** | `0` P0/P1 compliance or security defects | [`policy/approval-registry.json`](../../policy/approval-registry.json) + [`docs/THREAT_MODEL.md`](../THREAT_MODEL.md) |
| **Reliability & Isolation** | `0` audio overlaps, `0` token leaks, `0` orphaned processes across 100 rapid switches + 8 h stability soak | Automated `v2.0.0` suite + partner test sign-off |
| **Performance Verification (Post-G5 Permission)** | Verify `>= 20x` minimum advantage (targeting `50x`) on defined, equivalent, permitted primary workloads (with 10k-bootstrap 95% CI) | Reproducible JSON (`benchmarks/schema-v2.json`) + [`docs/PERFORMANCE_REPORT.md`](../PERFORMANCE_REPORT.md) |
| **Written Outcome Record** | Explicit written approval, scoped pilot extension, or documented decline recorded cleanly | Updated [`policy/approval-registry.json`](../../policy/approval-registry.json) & [`docs/compliance/permissions.md`](../compliance/permissions.md) |
