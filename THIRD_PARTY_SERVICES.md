# Third-Party Services, Trademarks & Open-Source Notices

ZeroLog Music's own source code is released under the [MIT License](LICENSE). **The MIT License applies exclusively to ZeroLog-authored code.** It does **not** license third-party APIs, streaming services, musical recordings, album artwork, trademarks, or third-party fonts and crates.

See also: [`LEGAL.md`](LEGAL.md) · [`TERMS.md`](TERMS.md) · [`PRIVACY.md`](PRIVACY.md) · [`policy/PROVIDER_COMPLIANCE.md`](policy/PROVIDER_COMPLIANCE.md).

---

## 1. Independent Status & Trademarks

ZeroLog Music is an independent open-source project maintained by ZeroLog (`info@zerolog.ch`) and is **not** affiliated with, sponsored by, or endorsed by Spotify AB, Google LLC, YouTube, Apple Inc., TIDAL, SoundCloud, Deezer, Qobuz, Amazon, Bandcamp, or VideoLAN.

- **Spotify** and the Spotify logo are registered trademarks of Spotify AB.
- **YouTube**, **YouTube Music**, **Google**, and **Android** are trademarks of Google LLC.
- **VLC** and the VLC traffic cone are trademarks of VideoLAN.
- **Windows** is a trademark of Microsoft Corporation.
- All third-party marks, album artwork, metadata, and audio/video content remain the property of their respective owners. ZeroLog Music uses its own neutral visual identity (**Concept A — "ZeroLog Swiss Console"**) and neutral layout names (`Library`, `Discovery`, `Classic`).

---

## 2. Third-Party Services & Applicable Terms

| Service | Integration Scope in ZeroLog Music (`feat/compliance-security-v021`) | Official Terms & Policies |
|---|---|---|
| **YouTube / Google** | Optional user-authorised Google OAuth 2.0 PKCE (`youtube.readonly`) connection to YouTube Data API v3, visible official YouTube IFrame Player (`youtube.com/iframe_api`, `controls=1`, pauses on hide/background), and official YouTube Music (`https://music.youtube.com/`) handoff. Broad multi-user OAuth requires Google verification & YouTube API audit (`docs/compliance/permissions.md`). | [YouTube Terms of Service](https://www.youtube.com/t/terms) · [YouTube API Services Terms](https://developers.google.com/youtube/terms/api-services-terms-of-service) · [Google API User Data Policy](https://developers.google.com/terms/api-services-user-data-policy) · [Google Privacy Policy](https://policies.google.com/privacy) |
| **Spotify** | Optional user-authorised OAuth 2.0 PKCE connection (4 minimal scopes) to Spotify Web API v1 (`playlists`, `tracks`, `search`, Spotify Connect device control) and official `https://open.spotify.com/` handoff. Zero stream extraction, zero local EQ/DSP. Subject to Spotify Development Mode (5-user cap) / Extended Quota Mode & written policy approval (§III.5, §III.11, §III 3.13; `docs/compliance/permissions.md`). | [Spotify Terms of Use](https://www.spotify.com/legal/end-user-agreement/) · [Spotify Developer Terms](https://developer.spotify.com/terms) · [Spotify Developer Policy](https://developer.spotify.com/policy) |
| **Public Internet Radio** | Direct HTTPS streaming of user-selected public radio stations (e.g., SRG SSR Radio Swiss Pop/Jazz/Classic, FluxFM Berlin, SomaFM). Operated by their respective broadcasters under their own terms. | Individual broadcaster websites |
| **Self-Hosted Media Servers** | Optional connection to user-operated OpenSubsonic/Navidrome, Jellyfin, or Plex servers on user-controlled hardware. | User-operated server software licenses |
| **Bandcamp** | External HTTPS link handoff (`https://bandcamp.com/`) and local playback of user-purchased downloaded audio files (`FLAC`/`MP3`/`WAV`). | [Bandcamp Terms of Use](https://bandcamp.com/terms_of_use) |

---

## 3. Bundled Fonts & Visual Assets

| Asset | License | Attribution |
|---|---|---|
| **Figtree** (`Figtree-400/500/600/700.ttf`) | SIL Open Font License 1.1 (OFL-1.1) | Erik Kennedy / Figtree Font Project (<https://github.com/erikdkennedy/figtree>) |
| **JetBrains Mono** (`JetBrainsMono-400/500.ttf`) | SIL Open Font License 1.1 (OFL-1.1) | JetBrains s.r.o. (<https://www.jetbrains.com/lp/mono/>) |
| **Inter** (`.woff2` self-hosted in `web/`) | SIL Open Font License 1.1 (OFL-1.1) | Rasmus Andersson / Inter Project (<https://rsms.me/inter/>) |
| **ZeroLog App Icons & Swiss Console Marks** | MIT License | Original vector geometry authored for ZeroLog Music |

---

## 4. Major Open-Source Dependencies & SBOM

Full transitive Rust and npm dependency inventories are pinned in [`Cargo.lock`](Cargo.lock) and `web/package-lock.json`, enforced via [`deny.toml`](deny.toml), and exported as a CycloneDX 1.5 SBOM via [`sbom/generate-sbom.mjs`](sbom/generate-sbom.mjs) (`sbom/sbom.cdx.json`). Core Rust crates include:

- **`eframe` / `egui` / `epaint` / `egui-wgpu` / `wgpu`** — MIT OR Apache-2.0
- **`symphonia`** — **MPL-2.0** (pure-Rust audio decoders; unmodified upstream crate)
- **`cpal`** / **`oboe`** — Apache-2.0
- **`rusqlite` (bundled SQLite)** — MIT (SQLite is Public Domain)
- **`reqwest` / `rustls` / `tokio`** — MIT OR Apache-2.0
- **`keyring`** — MIT OR Apache-2.0
- **`serde` / `serde_json` / `sha2` / `base64`** — MIT OR Apache-2.0

*MPL-2.0 §3.2 Notice:* Any binary distribution incorporating unmodified `symphonia` (`MPL-2.0`) keeps exact upstream crate versions and repository links publicly accessible via [`Cargo.lock`](Cargo.lock) and the release SBOM.

---

## 5. Rights-Holder & Compliance Contact

For licensing, trademark, copyright, or API compliance inquiries, contact:

- **Email:** `info@zerolog.ch`
- **Repository:** <https://github.com/ZerologCH/native-music-player>
