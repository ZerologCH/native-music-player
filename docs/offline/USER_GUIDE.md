# ZeroLog Music — User & Owner Guide: Offline Playback & Downloads (`docs/offline/USER_GUIDE.md`)

**Date:** 2026-12-08  
**Applies To:** **ZeroLog Music Core** (`edition-core`) · **ZeroLog Music S** (`edition-spotify-proposal`) · **ZeroLog Music Y** (`edition-youtube-proposal`) · **Multi-Provider `[Gated]`**  
**Platforms:** Windows 10/11 (`x86_64`), Linux (`x86_64`), Android 16 (`arm64-v8a`)  
**Operator:** Gian-Luca Luongo (ZeroLog — Dorfstrasse 77, 5430 Wettingen, Switzerland; `info@zerolog.ch`)  
**Related Documents:** [`PROVIDER_CAPABILITIES.md`](PROVIDER_CAPABILITIES.md) · [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md) · [`COUNCIL.md`](COUNCIL.md) · [`RELEASE_GATES.md`](RELEASE_GATES.md) · [`PRIVACY.md`](../../PRIVACY.md) · [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md)

> ### Truthful Offline Availability Notice
> - **Local Files play offline immediately with zero account required** across every edition of ZeroLog Music (`FLAC`, `MP3`, `AAC/M4A`, `OGG/Vorbis`, `WAV` + 10-band EQ).
> - **Synthetic Offline Demo fixtures** *(available only in internal/developer demonstration builds)* test encrypted vault storage, queue management, and simulated offline licences using generated audio — **they are clearly labeled `Synthetic Demo — Simulated Licence` and are NOT real Spotify or YouTube downloads**.
> - **Spotify & YouTube Music offline downloads are currently unavailable (`ApprovalRequired`):** ZeroLog Music does **not** download, cache, extract, or copy protected Spotify or YouTube audio unless and until those providers grant explicit written authorization and an approved interface (`O5-S` / `O5-Y`). A personal Spotify Premium or YouTube Premium subscription covers official provider apps, not unauthorized third-party downloads.

---

## 1. What Plays Offline Today vs. What Requires Provider Approval

| Content Type | Visual & Screen-Reader Badge | Account Needed? | Plays Offline Today? | Notes |
| --- | --- | :---: | :---: | --- |
| **Your Local Audio Files** | `Local File` | **No** | **Yes — Always** | Plays directly from folders you choose on your computer or phone. Never expires and is **never deleted** when you log out of a service or purge the offline vault. |
| **Synthetic Offline Demo** *(internal/test builds only)* | `Synthetic Demo` (`Simulated Licence`) | **No** | **Yes (Demo Fixtures Only)** | Uses locally generated synthetic audio inside ZeroLog's encrypted `ZLOF` v1 vault to verify queueing, pause/resume, expiry, revocation, and storage budgets. |
| **Public Internet Radio & Bandcamp** | `Streaming` | **No** | **No** *(Unsupported)* | Live radio cannot be downloaded; purchased Bandcamp files can be downloaded from Bandcamp and added as **Local Files**. |
| **Spotify (`ZeroLog Music S`)** | `Approval Required` | Spotify account (online streaming/Connect only) | **No — Provider Approval Required** | Shows non-actionable notice: *"Provider approval required — offline downloads are not available for this service in this edition."* |
| **YouTube Music (`ZeroLog Music Y`)** | `Approval Required` | Google account (online metadata + visible official IFrame only) | **No — Provider Approval Required** | Shows non-actionable notice: *"Provider approval required — offline downloads are not available for this service in this edition."* |

---

## 2. Navigating the Native `Downloads` Screen

Open **Downloads** from the desktop navigation sidebar (or the bottom navigation bar on Android 16). The screen is organized into eight clear sections:

1. **Available Offline:** Lists every verified, currently playable offline item alongside your Local Files, with instant search, origin filters, `Play`, and `Remove from Offline`.
2. **Queued:** Items waiting for an open download slot. You can reorder, pause, or cancel queued items at any time.
3. **Downloading:** Active transfers with live bytes transferred, percentage, `Pause`, and `Cancel`. Progress updates are coalesced to keep CPU/GPU usage low and immediately return to `0 Hz` idle when downloads finish or pause.
4. **Paused:** Suspended downloads showing the exact reason (`User Paused`, `Wi-Fi Only`, `Battery Restriction`, `Storage Budget Reached`, `Low Memory Pressure`, or `Rate Limited`), with `Resume` and `Cancel`.
5. **Failed:** Any transfer that hit a recoverable error (disk full, permission error, network drop, or corrupted container verification) with a clear recovery action (`Retry` / `Redownload` / `Remove`). Corrupted files are always refused before playback.
6. **Expired:** Items whose offline licence expired while offline or needs an online check (`RefreshRequired` / `Expired`). Expired items cannot play until renewed online (where supported) or removed.
7. **Storage Management:** Displays your **Vault Usage**, **User Storage Budget**, and **Available Disk Space** side by side, plus `Remove All Expired` and `Purge Offline Vault` (protected by a confirmation dialog).
8. **Settings:** Lets you control storage budgets, Wi-Fi-only rules, battery restrictions, and *(only where supported and permitted)* download quality, storage location, or opt-in playlist auto-refresh.

---

## 3. Using the `Offline Mode` Switch

The **Offline Mode** toggle sits in the top utility strip and the `Downloads` header:

- **What stays playable:** Your **Local Files** and any verified, non-expired **Available Offline** (or **Synthetic Demo**) items remain immediately playable.
- **What stays unavailable:** Online streaming tracks, live radio, and any `Expired` or `Revoked` offline items remain unplayable until you reconnect.
- **Reduced network activity:** While Offline Mode is ON, ZeroLog suppresses optional background network requests (catalog browsing, remote cover-art fetches, and optional refreshes).
- **No licence bypass or fake connectivity:** Turning on Offline Mode **never** skips required entitlement/expiry checks and **never** spoofs OS connectivity to any service.

---

## 4. Storage Budgets, Wi-Fi, Battery & Power Profiles

ZeroLog imposes **zero artificial track limits and zero paid tiers** — you configure your own storage ceiling based on your device's free space:

- **Configurable Storage Budget:** In **Downloads -> Storage Management** or **Settings**, pick a local vault budget (for example `512 MiB`, `2 GiB`, `8 GiB`, or unlimited up to available disk headroom). ZeroLog checks both your budget and real OS free disk space before and during writes so downloads never silently fill your drive.
- **Wi-Fi Only (Mobile / Metered Networks):** Enabled **by default on Android 16**. When your phone switches to cellular data, active downloads pause cleanly (`Paused: Wi-Fi Only`) and resume when Wi-Fi returns.
- **Battery & Adaptive Power Integration (`music-power`):**
  - On **`1 GiB` RAM systems**, **`Eco`** profile, or **Battery power**, ZeroLog limits active downloads to **`1` concurrent job** and small (`<= 64 KiB`) streaming buffers so audio playback never stutters.
  - Enable **"Pause downloads on low battery (`<= 20%`)"** in **Downloads -> Settings** to preserve battery life on laptops and smartphones.
  - On AC power (`Balanced` / `Automatic` on `>= 4 GiB` systems), up to `2` local/fixture jobs run concurrently (provider concurrency caps always take precedence where applicable).
- **Download Quality & Automatic Playlist Refresh:** Quality options appear **only** when a provider explicitly supports selectable download bitrates. Automatic playlist refresh is **OFF by default** and appears **only** where permitted by the provider and explicitly enabled by you.

---

## 5. Account Switching, Logout, Revocation & Deleting Data

- **Separate Editions, Separate Vaults:** **ZeroLog Music Core**, **ZeroLog Music S**, and **ZeroLog Music Y** store their offline vaults in separate edition-scoped private folders and separate OS credential namespaces.
- **Switching Accounts:** Each account has its own isolated vault partition and encryption key. Switching from Account A to Account B immediately clears Account A's vault key from memory and prevents Account B from seeing or decrypting Account A's offline items.
- **Logging Out / Disconnecting / Entitlement Revocation:** Clicking **Disconnect** or **Log Out** (or receiving an entitlement revocation) immediately deletes that account's vault encryption key from your OS Keyring / Android Keystore, deletes all scoped `.zlof` vault files, and clears its offline manifest rows.
- **Your Personal Local Files Are Safe:** Logging out, revoking access, or clicking **Purge Offline Vault** **NEVER deletes or modifies** your personal music files stored in your OS Music folders outside ZeroLog's private `offline_vault` directory.

---

## 6. Privacy, Encryption & Exclusion from Transfer Exports

- **Zero ZeroLog Telemetry & Zero Cloud Storage:** ZeroLog operates no cloud storage, no key escrow, no analytics, and never uploads your offline files or listening lists to ZeroLog servers or external NAS devices.
- **Encrypted Local Vault (`ZLOF` v1):** Local/synthetic vaulted tracks are encrypted in `<= 64 KiB` authenticated AES-256-GCM chunks using keys stored in your OS Keyring (Windows Credential Manager / Linux Secret Service) or Android Keystore (`android:allowBackup="false"`, `.nomedia`), with **zero plaintext temporary files** written to disk.
- **Strictly Excluded from Import/Export Transfer & Diagnostics:** The **Import & Export Transfer Workbench** handles **playlist/track metadata only** (`.json`, `.csv`, `.m3u8`, Takeout). Encrypted offline vault audio files, vault keys, and manifests are **never** included in Transfer exports, cloud backups, or diagnostic bundles.
- **Honest Security Limits:** Local encryption protects against casual file snooping and accidental backup/export leaks, **but** cannot defend against malware running under your own OS user account or on a rooted device, and deleting files on modern SSDs/flash storage does not guarantee physical block-level forensic erasure (see [`SECURITY_AND_DRM.md`](SECURITY_AND_DRM.md)).

---

## 7. Owner Local-Only Validation Walkthrough (Laptop & Android 16)

Once Wave 5A (`crates/music-offline`) and Wave 5C (Native Downloads UI) are built, the ZeroLog Owner (**Gian-Luca Luongo**) can verify local/synthetic offline behavior on real hardware without touching any real Spotify or YouTube media:

1. **Build Local Demo Locally:** Follow [`OWNER_TEST_GUIDE.md`](../../OWNER_TEST_GUIDE.md) and launch the internal demo profile (`--features offline-synthetic-demo`) on your Windows/Linux laptop or Android 16 phone.
2. **Verify Local & Synthetic Flows:**
   - Confirm Local Files play offline with zero accounts connected.
   - Enqueue a `SYN-STD-FLAC` synthetic fixture; verify `Queued -> Downloading -> Verified -> Playable`, check `Synthetic Demo — Simulated Licence` badges, toggle **Offline Mode ON**, and confirm playback succeeds with zero network activity.
   - Trigger simulated **Expiry**, **Revocation**, **Pause/Resume**, **Cancel**, **Storage Budget Cap**, and **Purge Offline Vault**; confirm Local Files remain untouched and zero plaintext temp files exist.
3. **Verify Blocked Commercial Providers:** Open `ZeroLog Music S` and `ZeroLog Music Y` builds and confirm Spotify/YouTube display the exact non-actionable notice (`Provider approval required — offline downloads are not available for this service in this edition.`) with zero fake downloaded tracks and zero offline network egress.
4. **Verify Accessibility & Low-Resource Ergonomics:** Check `1024×600`, `200%` text scale, High-Contrast Light/Dark, keyboard navigation (`Tab`/`F6`/`Arrows`/`Esc`), focus restoration, Narrator/NVDA/Orca/VoiceOver (desktop), and Android 16 `48 dp` targets + TalkBack + Wi-Fi-only toggle.
5. **Local-Only Report Output:** Save validation logs strictly to a local folder on your test device (no automatic upload, no telemetry, no device identifiers committed to git).
