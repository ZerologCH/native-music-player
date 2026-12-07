# ADR-010: Bandcamp Provider (Local Purchased Files and External Links)

## 1. Date & Gate Status

- **ADR ID:** `ADR-010`
- **Provider:** Bandcamp (`ProviderId::Bandcamp`, module `crates/providers/bandcamp`, paired with `ProviderId::Local` for user-downloaded purchased audio files)
- **Project:** ZeroLog Native Music Player (`native-music-player`, 100% MIT licensed)
- **Date:** `2026-12-07`
- **Test Region:** Switzerland (`CH`)
- **Gate Status:** `READY (ExternalLink + Local Purchased Files)`
- **Contract Mapping:**
  - Bandcamp web references (`ProviderId::Bandcamp`):
    - `PolicyStatus`: `PolicyStatus::ExternalOnly`
    - `PlaybackBackend`: `PlaybackBackend::ExternalLink`
    - `PlaybackSource`: `PlaybackSource::ExternalOnly { url, reason }`
  - User's own purchased local audio files (indexed via `ProviderId::Local`, see `ADR-011`):
    - `PolicyStatus`: `PolicyStatus::ApprovedNative`
    - `PlaybackBackend`: `PlaybackBackend::NativeAuthorized`
    - `PlaybackSource`: `PlaybackSource::NativeFile { path }`

### Decision Summary

Bandcamp does **not** provide a general public full-streaming API for third-party consumer desktop music players. Accordingly, ZeroLog Native Music Player NEVER assumes a Bandcamp streaming API, NEVER scrapes Bandcamp pages, NEVER captures Bandcamp credentials or browser cookies, and NEVER automates downloads.

Bandcamp support is scoped cleanly and transparently to two authorized user workflows:
1. **User's Own Purchased Local Audio Files (`NativeAuthorized`):** Users download their legitimately purchased Bandcamp releases (FLAC, MP3, AAC, Ogg/Vorbis, WAV) using their own browser and point the Local library scanner (`ADR-011`) at their local folder(s). Playback is 100% native, offline-first, and uses the full CPU audio engine (`nmp-audio`: Symphonia + CPAL).
2. **Clearly Marked External Links (`ExternalLink`):** Bandcamp artist, album, or track URLs (`https://...`) open exclusively in the user's default system browser via `nmp-platform::open_external_https_url` with strict URL validation and zero shell execution. The UI clearly marks these actions as external links and never misrepresents them as in-app streaming.

---

## 2. Official Sources

- Specification Section 02 (Provider Matrix — Bandcamp): User's own purchased local files and permitted external links; do not assume a full streaming API; mark external playback clearly.
- Specification Section 06 (Official Start Sources): Deliberately lists no Bandcamp consumer streaming API URL because no public full-streaming API exists for third-party desktop players.
- Official Bandcamp web platform (external link destination only):
  - https://bandcamp.com/
- Internal Architecture and Policy Contract:
  - `docs/INTERNAL_CONTRACT.md` (`ProviderId::Bandcamp`, `PlaybackBackend::ExternalLink`, `PlaybackSource::ExternalOnly`, `nmp-platform::open_external_https_url`)
- Companion ADR for Local File Playback:
  - `docs/adr/ADR-011-internet-radio-and-local.md` (`ADR-011`)

---

## 3. Authentication (Auth)

- **Mechanism:** None required.
- **Rules:**
  - Zero Bandcamp login forms, zero OAuth flows, zero password collection, and zero reading of browser cookies or Bandcamp session tokens.
  - No secrets are stored in `OsKeyringTokenStore` for `ProviderId::Bandcamp`.
  - Users authenticate only with Bandcamp directly inside their own system browser when purchasing, downloading, or listening on Bandcamp web pages.
  - `AccountStatus` for the Bandcamp external-link provider reports a clear, honest non-authenticated/external status (no fabricated "Logged in to Bandcamp API" state).

---

## 4. Metadata

- **Local Purchased Files (`NativeAuthorized` via Local Scanner):**
  - Bandcamp's DRM-free audio downloads (FLAC, WAV, MP3, AAC, Ogg/Vorbis) contain standard embedded tags (Vorbis Comments, ID3v2, MP4 atoms, RIFF/INFO) and typically include embedded or folder cover art (`cover.jpg`, `folder.png`).
  - Metadata (title, artist, album, track/disc number, year, genre, duration, codec, sample rate, ReplayGain tags if present, and optional Bandcamp URL comment tags) is extracted locally offline without any network call.
  - Stored in SQLite (`nmp-storage`) under the Local provider partition with opaque file-derived IDs.
- **Bandcamp External Links (`ExternalLink`):**
  - Stores only user-provided or locally imported Bandcamp `https://` URLs (`Track.external_url`) and user-supplied labels/metadata.
  - Zero automated HTML/JSON scraping of `bandcamp.com` or custom artist domains.
  - All external URLs are validated to require `https://` scheme, reject embedded credentials (`user:pass@`), reject `file://`/`javascript:`/non-HTTPS schemes, and reject loopback/private IP hosts.

---

## 5. Playback Backend

- **Path A — Purchased Local Files (`NativeAuthorized`):**
  - Decoded and played natively through `nmp-audio` (Symphonia + CPAL on CPU) via `ProviderId::Local` (`PlaybackSource::NativeFile { path }`).
  - Full native capabilities: accurate seek, gapless playback, 10-band EQ (`TenBandEq`), `ReplayGainConfig`, output device selection, hotplug, and offline playback.
- **Path B — Bandcamp Web Pages (`ExternalLink`):**
  - `ProviderId::Bandcamp` resolves Bandcamp web entries exclusively to `PlaybackSource::ExternalOnly { url, reason: "Bandcamp web playback opens in your default browser; download purchased files to play natively offline." }`.
  - Invoking the external action calls `nmp-platform::open_external_https_url(&url)` which opens the validated `https://` URL in the user's system browser without invoking a shell command.
  - Never uses an embedded WebView to host or automate Bandcamp web pages.
  - UI strictly labels external actions as "Open on Bandcamp (External)" and disables native transport controls (Seek, Pause, Gapless, EQ) for `ExternalLink` items so no button implies in-app streaming.
  - Opening an external link does not acquire an active in-app audio `PlaybackLease`; if local audio is currently playing, the app clearly indicates that external playback occurs in the browser (and pauses or avoids claiming control over browser audio).

---

## 6. Background Mode

- **Local Purchased Files:** Full native background playback, Windows SMTC / Linux MPRIS media keys, optional minimize-to-tray (opt-in), and clean sleep/resume recovery (inherited from `ADR-011`).
- **ExternalLink:** Managed entirely by the user's external system browser. Zero background network tasks, zero polling, and zero hidden processes in ZeroLog Native Music Player.

---

## 7. Region (`CH` — Switzerland)

- **Test Region:** Switzerland (`CH`).
- **Assessment:**
  - Local playback of the user's purchased Bandcamp audio files works 100% offline in Switzerland (`CH`) and globally without geographic restrictions.
  - External `https://` Bandcamp links open directly in the user's Swiss system browser subject only to Bandcamp's standard web availability in `CH`.

---

## 8. Subscription

- **Requirement:** None.
- Bandcamp does not require a recurring streaming subscription to buy and download DRM-free music or visit artist pages. Users play the local files they own and open public/purchased Bandcamp web pages in their browser.

---

## 9. Quotas & Rate Limits

- **API Quotas:** Not applicable (`0` outbound Bandcamp API or scraping requests).
- Local file scanning is bounded by filesystem I/O and worker-thread limits; external URL launches are strictly user-initiated actions (never triggered automatically in loops or on queue auto-advance).

---

## 10. Cache, DSP, and Branding Rules

- **Audio Cache:**
  - `ProviderId::Bandcamp` (`ExternalLink`): `allows_audio_cache = false` (no remote audio is fetched or cached).
  - Purchased local files (`ProviderId::Local`): Files already reside on the user's local storage; no secondary audio cache is created.
- **Metadata & Cover Art Cache:**
  - Local purchased files use bounded `TextureCache` / SQLite `cover_cache` thumbnails derived from local embedded/folder artwork, clearable via Settings > Clear Cache.
  - No remote artwork scraping from Bandcamp web pages.
- **DSP Pipeline:**
  - `ProviderId::Bandcamp` (`ExternalLink`): `allows_dsp_pipeline = false` (no in-app audio stream exists).
  - Purchased local files (`ProviderId::Local`): `allows_dsp_pipeline = true` (`TenBandEq`, `ReplayGainConfig`, gapless enabled natively via `MultiServicePolicy::can_apply_dsp`).
- **Branding & Attribution (`requires_attribution = true`):**
  - Clearly attribute external links as opening Bandcamp in the external browser (`Open on Bandcamp`).
  - Do not use Bandcamp trademarks or logos as ZeroLog Native Music Player app branding.
  - Compatible with all three independent native layouts (`Library`, `Discovery`, `Classic`).

---

## 11. Multi-Service Admissibility

- **Policy Gate Configuration (`ProviderId::Bandcamp`):**

| Field | Value | Rationale |
| --- | --- | --- |
| `provider` | `ProviderId::Bandcamp` | Static workspace provider ID |
| `status` | `PolicyStatus::ExternalOnly` | No public streaming API; external links only |
| `allows_multi_service_search` | `false` | External link catalog does not merge into unified streaming search |
| `allows_multi_service_queue` | `false` | External links must never auto-advance or launch browser tabs from a playback queue |
| `allows_audio_cache` | `false` | No remote stream caching or downloading |
| `allows_dsp_pipeline` | `false` | No in-app audio stream for `ExternalLink` |
| `requires_attribution` | `true` | External Bandcamp destination must be clearly marked |
| `requires_written_approval` | `false` | No proprietary streaming API usage; standard browser link + user's local files |
| `adr_ref` | `"ADR-010"` | Links UI and policy checks to this ADR |

- **Isolation Rules:**
  - `ExternalLink` items cannot be inserted into an automated native playback queue (`allows_multi_service_queue = false`), preventing unexpected browser-tab launches when a track ends.
  - User-owned purchased files scanned via `ProviderId::Local` are governed by `ADR-011` and never silently resolve or fall back to commercial streaming providers.
  - Track identities remain strictly partitioned by `(provider, account_scope, opaque_id)`.

---

## 12. Release Gate

Gate Status is **`READY (ExternalLink + Local Purchased Files)`**. Before any release build marks Bandcamp as available under this scoped status, the following verification criteria must pass:

1. **Local Purchased File Verification (in `CH`, offline):**
   - Scan and play real Bandcamp-format local files (FLAC, MP3, AAC, Ogg/Vorbis, WAV) with embedded tags and cover art via `ProviderId::Local`.
   - Verify seek, gapless transitions, 10-band EQ, ReplayGain, and M3U/M3U8 playlist import.
2. **External Link Security Verification:**
   - Unit and integration tests on `nmp-platform::open_external_https_url` confirming strict `https://` enforcement, rejection of `http://`, `file://`, `javascript:`, credentials-in-URL, loopback/private IPs, and zero shell command interpolation.
   - Verify that external Bandcamp links only open on explicit user click, never automatically during queue playback or provider switching.
3. **UI Honesty & Layout Matrix:**
   - Verify across `Library`, `Discovery`, and `Classic` layouts that Bandcamp external entries display a clear external-link indicator and never show misleading in-app streaming Play buttons.
   - Verify zero Bandcamp login prompts, zero credential storage, and zero outbound scraping requests.
4. **CI Policy Regression:**
   - Automated tests verify `ProviderId::Bandcamp` reports `PolicyStatus::ExternalOnly`, `PlaybackBackend::ExternalLink`, `allows_multi_service_queue == false`, and `allows_dsp_pipeline == false`.
