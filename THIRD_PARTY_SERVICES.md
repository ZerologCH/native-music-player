# Third-Party Services, Trademarks & Open-Source Notices

ZeroLog Music's own source code is released under the [MIT License](LICENSE). **The MIT License applies exclusively to ZeroLog-authored code.** It does **not** license third-party APIs, streaming services, musical recordings, artwork, trademarks, or third-party fonts and crates.

---

## 1. Independent Status & Trademarks

ZeroLog Music is an independent open-source project and is **not** affiliated with, sponsored by, or endorsed by Spotify AB, Google LLC, YouTube, or VideoLAN.

- **Spotify** and the Spotify logo are trademarks of Spotify AB.
- **YouTube**, **YouTube Music**, and **Google** are trademarks of Google LLC.
- **VLC** and the VLC traffic cone are trademarks of VideoLAN.
- All third-party marks, album artwork, metadata, and audio/video content remain the property of their respective owners.

---

## 2. Third-Party Services & Applicable Terms

| Service | Integration Scope in ZeroLog Music | Official Terms & Policies |
|---|---|---|
| **Spotify** | Optional user-authorised OAuth 2.0 PKCE connection to Spotify Web API v1 (`playlists`, `tracks`, `search`, Spotify Connect device control) and official app handoff. Requires an authorised Spotify developer client and user account; subject to Spotify Quota Mode and Developer Policy approval. | [Spotify Terms of Use](https://www.spotify.com/legal/end-user-agreement/) · [Spotify Developer Terms](https://developer.spotify.com/terms) · [Spotify Developer Policy](https://developer.spotify.com/policy) |
| **YouTube / Google** | Optional user-authorised Google OAuth 2.0 PKCE (`youtube.readonly`) connection to YouTube Data API v3, visible official YouTube IFrame Player (`youtube.com/embed`, `controls=1`), and official YouTube / YouTube Music app handoff. | [YouTube Terms of Service](https://www.youtube.com/t/terms) · [YouTube API Services Terms](https://developers.google.com/youtube/terms/api-services-terms-of-service) · [Google Privacy Policy](https://policies.google.com/privacy) |
| **Public Internet Radio** | Direct HTTPS streaming of user-selected public radio stations (e.g., Radio Swiss Pop/Jazz/Classic, FluxFM, SomaFM). Stations are operated by their respective broadcasters under their own terms. | Individual broadcaster websites |
| **Self-Hosted Media Servers** | Optional connection to user-operated Subsonic/Navidrome, Jellyfin, or Plex servers on the user's own hardware. | User-operated server software licenses |

---

## 3. Bundled Fonts & Visual Assets

| Asset | License | Attribution |
|---|---|---|
| **Figtree** (`Figtree-Regular.ttf`, `Figtree-SemiBold.ttf`, `Figtree-Bold.ttf`) | SIL Open Font License 1.1 (OFL-1.1) | Erik Kennedy / Figtree Font Project (<https://github.com/erikdkennedy/figtree>) |
| **JetBrains Mono** (`JetBrainsMono-Regular.ttf`) | SIL Open Font License 1.1 (OFL-1.1) | JetBrains s.r.o. (<https://www.jetbrains.com/lp/mono/>) |
| **ZeroLog App Icons & Header Marks** | MIT License | Original vector geometry authored for ZeroLog Music |

---

## 4. Major Rust Dependencies (Summary)

Full transitive dependency versions are pinned in [`Cargo.lock`](Cargo.lock). Core crates include:

- **`eframe` / `egui` / `epaint`** — MIT OR Apache-2.0
- **`wgpu`** — MIT OR Apache-2.0
- **`symphonia`** — MPL-2.0 (dynamically/statically linked audio decoders; unmodified upstream crate)
- **`cpal`** / **`oboe`** — Apache-2.0
- **`rusqlite` (bundled SQLite)** — MIT (SQLite itself is Public Domain)
- **`reqwest` / `rustls` / `tokio`** — MIT OR Apache-2.0
- **`keyring`** — MIT OR Apache-2.0
- **`serde` / `serde_json` / `sha2` / `base64` / `zeroize`** — MIT OR Apache-2.0

*Compliance note:* Before any binary distribution that includes MPL-2.0 crates (`symphonia`), ensure the source repository remains publicly accessible (or include a link to exact upstream crate versions via `Cargo.lock`) to satisfy MPL-2.0 §3.2 notice requirements.

---

## 5. Rights-Holder & Compliance Contact

If you represent a rights holder, streaming provider, or open-source project and wish to report a licensing, trademark, or API compliance concern, please contact:

- **Email:** `info@zerolog.ch`
