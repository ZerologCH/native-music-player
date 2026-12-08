# Legal & Compliance Notice — ZeroLog Music

**Effective / Draft Date:** 2026-12-08  
**Maintainer / Operator Contact:** ZeroLog (`info@zerolog.ch`) — *Maintainer note: confirm registered legal operator name and Swiss postal address before commercial filings, store listings, or formal partner agreements.*

---

## 1. Independent Open-Source Status & Non-Affiliation

ZeroLog Music (`native-music-player`) is an independent, free, open-source software project released under the [MIT License](LICENSE). ZeroLog Music is **not** affiliated with, endorsed by, sponsored by, or officially certified by **Spotify AB**, **Google LLC**, **YouTube**, **Apple Inc.**, **TIDAL**, **SoundCloud**, **Deezer**, **Qobuz**, **Amazon**, **Bandcamp**, or **VideoLAN**.

All product names, service marks, logos, album artwork, and audio/video recordings remain the exclusive property of their respective rights holders.

---

## 2. License Scope (MIT vs. Third-Party Materials)

- **ZeroLog-Authored Code:** Licensed under the [MIT License](LICENSE).
- **Third-Party Open-Source Crates & Fonts:** Governed by their respective permissive open-source licenses (including MIT, Apache-2.0, BSD, SIL OFL-1.1, and MPL-2.0 for unmodified `symphonia`), tracked in [`THIRD_PARTY_SERVICES.md`](THIRD_PARTY_SERVICES.md), [`deny.toml`](deny.toml), and the CycloneDX SBOM (`sbom/sbom.cdx.json`).
- **Third-Party Music Services & Content:** ZeroLog Music does **not** host, redistribute, license, or convey any rights to third-party musical recordings, streaming catalogs, or APIs. Users remain solely responsible for their own local media rights and for complying with the terms of any optional third-party service they connect.

---

## 3. Zero-Circumvention & Provider Compliance Commitment

ZeroLog Music enforces technical compliance controls directly in source code (`policy/PROVIDER_COMPLIANCE.md`, `policy/approval-registry.json`):
- **No DRM, Ad, Subscription, or Region Bypass:** ZeroLog Music does not strip DRM, block or modify provider advertisements, bypass paid subscription tiers, or circumvent regional/age controls.
- **No Unofficial Stream Extractors or Cookie Harvesting:** Third-party extractors (`Piped`, `yt-dlp`), undocumented internal endpoints (InnerTube), embedded login WebViews, and browser cookie scraping (`SAPISID`, `sp_dc`) are excluded from executable builds.
- **Permission-Gated Commercial Integrations & Benchmarks:** Where a streaming provider requires written policy authorization, OAuth verification, Extended Quota approval, or written benchmarking permission (including Spotify Developer Policy §III.5, §III.11, and §III 3.13), those capabilities remain gated/blocked until explicit written permission is obtained (`docs/compliance/permissions.md`, `docs/RELEASE_GATES.md`).

---

## 4. Not Legal Advice

Compliance matrices, architecture decision records (`docs/adr/`), threat models (`docs/THREAT_MODEL.md`), and approval registries (`policy/approval-registry.json`) in this repository are **engineering audit records**, not formal legal opinions or third-party compliance certifications.

---

## 5. Rights-Holder, Trademark & Takedown Contact

If you represent a rights holder, streaming service, or open-source project and believe any file, notice, trademark usage, or integration path requires correction or removal, contact us directly:

- **Email:** `info@zerolog.ch`
- **Repository:** <https://github.com/ZerologCH/native-music-player>
