# ZeroLog Music — User Guide: Native Import, Export & Transfer (`docs/transfer/USER_GUIDE.md`)

**Date:** 2026-12-08  
**Applies To:** ZeroLog Music Core · ZeroLog Music S *(Spotify Edition)* · ZeroLog Music Y *(YouTube Music Edition)*  
**Platforms:** Windows 10/11 (`x86_64`), Linux (`x86_64`), Android 16 (`arm64-v8a`)  
**Related Documents:** [`CAPABILITIES.md`](CAPABILITIES.md) · [`COMPLIANCE.md`](COMPLIANCE.md) · [`ARCHITECTURE.md`](ARCHITECTURE.md) · [`PRIVACY.md`](../../PRIVACY.md)

> ### Truthful Positioning
> **Native music library import and export, entirely processed on your device. No ZeroLog transfer caps, subscriptions or external migration service. Availability and transfer speed depend on provider permissions, quotas and network conditions.**

---

## 1. What Makes ZeroLog Transfer Different

Most playlist transfer tools run in the cloud, ask you to sign in to a third-party server, and place track limits behind monthly subscriptions. ZeroLog Music works differently:

- **100% On-Device Processing:** Matching, file parsing, backup creation, and transfer checkpoints run locally on your Windows PC, Linux machine, or Android 16 phone. ZeroLog operates **no transfer backend servers** and collects **zero telemetry**.
- **No ZeroLog Track Caps or Subscriptions:** ZeroLog imposes no artificial 200-track paywall and charges no subscription fee.
- **Honest About Provider Limits:** Streaming services enforce their own rules, OAuth permissions, regional eligibility, and daily API quotas (for example, Spotify's Development Mode / Extended Quota restrictions and YouTube's daily API quota units). ZeroLog always tells you upfront what is available offline right now versus what depends on provider approvals or quotas ([`CAPABILITIES.md`](CAPABILITIES.md)).
- **Independent Single-Provider Apps:**
  - **ZeroLog Music Core:** 100% offline local music player + local JSON, CSV, M3U8, and Google Takeout import/export (zero cloud account required).
  - **ZeroLog Music S:** Dedicated Spotify edition + built-in local import/export and *(where provider-approved)* transfer adapters.
  - **ZeroLog Music Y:** Dedicated YouTube Music edition + built-in local import/export and *(where provider-approved)* transfer adapters.

---

## 2. Offline Workflows (Zero Account Required)

You do **not** need a Spotify account, a Google account, or an internet connection to back up, inspect, or organize your music library with ZeroLog.

### 2.1 Exporting Your Library or Playlists to Local Files

Open **Transfer -> Export to Local File** and choose the format that fits your goal:

| Format | Best For | Preserves Order & Duplicates? | Preserves Liked Songs Separately? | Lossless Round-Trip? |
| --- | --- | :---: | :---: | :---: |
| **ZeroLog Canonical JSON** (`.json`, `LibraryExport` v1.0.0) | **Recommended.** Complete backups, archiving, moving between ZeroLog installations or devices. | Yes (`occurrence_index`) | Yes (dedicated `liked_tracks` section) | **Yes — 100% lossless** |
| **Spreadsheet-Safe CSV** (`.csv`, RFC 4180) | Viewing, filtering, or printing track lists in Microsoft Excel, LibreOffice Calc, or Google Sheets. | Yes | Yes (labeled separately — never mixed silently) | **No** *(spreadsheet formula safety prefixes leading `=`, `+`, `-`, `@` — see §5)* |
| **Extended M3U8** (`.m3u8`, `#EXTM3U`) | Interoperability with local media players and self-hosted servers (Navidrome, Jellyfin, Plex). | Yes | Playlists only *(Liked Songs is never silently disguised as an ordinary playlist; you may explicitly export a standalone `Liked_Songs.m3u8`)* | Playlist track list only |

### 2.2 Importing Local JSON, CSV, or M3U8 Files

1. Open **Transfer -> Import from Local File**.
2. Select a `.json` (`LibraryExport` v1.0.0), `.csv`, or `.m3u8` file from your device.
3. ZeroLog validates the file locally (checking schema version, safe file paths, and rejecting any unsafe links or embedded secrets) and matches entries against your local library before making any changes.

### 2.3 Importing a Google Takeout Archive (YouTube & YouTube Music — Zero API Quota)

If you want to back up or import your YouTube / YouTube Music playlists completely offline without using YouTube Data API quotas:

1. Visit Google Takeout in your browser: <https://takeout.google.com/>.
2. Click **Deselect all**, then check **YouTube and YouTube Music**.
3. Click **All YouTube data included** and keep at least **playlists** and **music-library-songs** (if available for your account), then request and download the `.zip` archive to your device.
4. In ZeroLog, open **Transfer -> Import from Google Takeout** and select the downloaded `.zip` file (or an extracted Takeout folder). You do **not** need to unpack the archive manually — ZeroLog reads it directly using hardened ZIP-slip and zip-bomb protections.
5. **What to expect:** Google Takeout playlist CSVs often store raw YouTube Video IDs and timestamps without full song titles or artist names. ZeroLog imports all available metadata, flags Video-ID-only entries transparently, and preserves any Liked Songs / Liked Videos separately rather than silently mixing them into ordinary playlists.

---

## 3. Guided 7-Step Import / Export / Transfer Flow

Whether you are exporting to a local file, importing from Google Takeout, or running a provider-authorized direct transfer, ZeroLog walks you through the same clear, predictable **7-step workflow**:

1. **Step 1 — Choose Direction & Mode**
   - Pick **Export to Local File**, **Import from Local File / Takeout**, or **Direct Provider Transfer** *(shown clearly as `Gated / Approval Pending` whenever a commercial provider's external OAuth/quota gate is not yet active)*.
2. **Step 2 — Select Source & Scope**
   - Choose your source file/archive or connected account.
   - Select exactly what you want to include: specific playlists, **Liked Songs** (shown as its own distinct toggle), Saved Albums, or Followed Artists (only where genuinely supported by the source).
3. **Step 3 — Select Destination & Review Safe Defaults**
   - Choose your destination folder/format or authorized target account.
   - Confirm safe defaults before anything runs: **Create new Private playlists by default**, **No silent overwrite**, **Preserve intentional playlist track order/repeats** (with optional deduplication toggle), and **Reconcile-before-retry duplicate protection** on interrupted writes.
4. **Step 4 — Local Matching & Dry-Run Review**
   - ZeroLog runs its deterministic local matching engine on your device (exact IDs/ISRC first, then normalized title + artist + duration with version guards against wrong Live/Remix/Karaoke/Cover matches).
   - Review the complete **Dry-Run Report** before a single write occurs:
     - **Exact / High-Confidence Matches:** Ready to transfer automatically.
     - **Needs Your Review (Ambiguous):** Close candidates or version differences (e.g., Studio vs. Live or Remaster) where you pick the exact match or skip.
     - **Already Present (Skipped):** Tracks already on the destination playlist.
     - **Unmatched:** Tracks not found on the destination, never silently dropped.
5. **Step 5 — Quota & Preflight Confirmation**
   - For local file exports, this shows file path, format, and safety rules (such as CSV formula sanitization).
   - For remote provider writes (when enabled), ZeroLog displays the estimated API requests and quota cost (e.g., YouTube's `50`-unit per-track write cost), verifies required OAuth scopes, and waits for your explicit confirmation.
6. **Step 6 — Resilient Execution (Pause / Resume / Cancel)**
   - Watch live per-playlist and per-track progress.
   - Click **Pause** at any time, close the app, or let your laptop sleep — your progress is safely checkpointed on disk.
   - Click **Resume** later to pick up right where you left off (ZeroLog reconciles the destination first so nothing is duplicated).
   - Click **Cancel** to stop cleanly without harming already-written playlists or tracks.
7. **Step 7 — Summary Report & Unmatched Export**
   - View the exact final breakdown: **Verified**, **Skipped Duplicates**, **Unmatched**, and **Failed**.
   - Click **Export Unmatched / Report** to save any missing or failed tracks as a clean JSON or CSV list so nothing is ever lost.
   - Optionally click **Purge Transfer History** to delete the temporary local job journal immediately.

---

## 4. Safe Defaults & Data Integrity Guarantees

ZeroLog is built so an accidental click never destroys your music collection:

- **Private Playlists by Default:** Every newly created playlist defaults to **Private** (`public: false` on Spotify, `privacyStatus: "private"` on YouTube). Making a playlist public requires an explicit opt-in.
- **No Silent Overwrite or Deletion:** ZeroLog never wipes, replaces, or deletes an existing playlist silently. Any destructive `Replace` mode is blocked unless you explicitly confirm it in a dedicated confirmation prompt (`replace_confirmed = true`), and ZeroLog stops safely if the destination playlist was edited externally while the job was running.
- **Liked Songs Are Never Silently Faked as an Ordinary Playlist:** Your Liked Songs are stored and handled as a first-class collection (`liked_tracks`). If a target format or provider does not support native Liked Songs writes (or lacks write permission), ZeroLog tells you honestly instead of quietly creating a regular playlist behind your back. Creating a clearly named backup playlist (such as `"Imported Liked Songs (Backup)"`) happens **only** if you explicitly opt in.
- **No Duplicate Tracks After Network Drops:** Before retrying an interrupted write, ZeroLog reads back what actually arrived at the destination (**reconcile-before-retry**) and skips anything already saved.

---

## 5. CSV Formula Sanitization vs. Lossless Canonical JSON

### Why Does CSV Add a Leading Apostrophe (`'`) to Some Track Names?
Spreadsheet apps like Microsoft Excel, LibreOffice Calc, and Google Sheets automatically execute cells that begin with `=`, `+`, `-`, or `@` as live formulas — a security risk known as **CSV Formula Injection** (for example, a maliciously crafted playlist name like `=HYPERLINK(...)` or real song titles like `+44`, `= (Equals)`, or `@Midnight`).

To protect you by default:
- When exporting to **CSV**, ZeroLog automatically prefixes any cell starting with `=`, `+`, `-`, `@`, tab, newline, or full-width equivalents (`＝`, `＋`, `－`, `＠`) with a safe single quote (`'`) inside standard CSV double quotes. Spreadsheet programs display the text safely without executing formulas.
- **When to use Canonical JSON (`LibraryExport` v1.0.0) instead:** Whenever you want a **100% lossless backup** (preserving exact original punctuation, album/playlist structure, ISRCs, durations, and separate `liked_tracks` for future re-import into ZeroLog), always choose **ZeroLog Canonical JSON**.

---

## 6. Pause, Resume, Cancel & Managing Transfer History

- **Where are checkpoints stored?** Active and paused transfer jobs save an atomic checkpoint journal in ZeroLog's private app data folder on your device (`0o600` owner-only permissions on Linux; `android:allowBackup="false"` internal storage on Android 16).
- **Zero Secrets in Journals:** Transfer journals **never** store passwords, cookies, or OAuth tokens. Your login credentials stay exclusively in your operating system's secure vault (Windows Credential Manager, Linux Secret Service, or Android Keystore).
- **Clearing History vs. Your Export Files:**
  - Clicking **Purge Transfer History** (or clicking **Disconnect** on a connected provider) immediately deletes ZeroLog's temporary transfer journals and temporary API caches — and removes stored tokens on Disconnect.
  - Export files you explicitly saved to your own folders (like `~/Documents/my-music-backup.json`) belong to **you** and are never deleted by ZeroLog when you clear history or disconnect an account.

---

## 7. Troubleshooting

### "Paused: Provider Rate Limit (HTTP 429)"
- **Why it happens:** Streaming APIs limit how many requests an app can make within a rolling time window and send a `Retry-After` cooldown header.
- **What ZeroLog does:** ZeroLog strictly honors `Retry-After`. For short waits, it counts down and resumes automatically; for long waits (over 5 minutes by default), it saves your journal checkpoint and pauses cleanly (`PausedLongBackoff`) without keeping background threads busy.
- **What to do:** Wait until the cooldown window passes and click **Resume**. ZeroLog reconciles already-written items so nothing is duplicated.

### "Paused: YouTube Daily Quota Reached (`quotaExceeded`)"
- **Why it happens:** YouTube Data API v3 charges **50 quota units** for every playlist creation (`playlists.insert`), every track added (`playlistItems.insert`), and every track liked (`videos.rate`), while default projects share `10,000` units per day (~199 playlist track writes/day max) and `search.list` has a separate daily bucket (`100` calls/day default).
- **What ZeroLog does:** ZeroLog immediately pauses in `AwaitingQuota`, checkpoints your exact track position, and never invents a fake countdown if Google does not return a reset timestamp.
- **What to do:** Resume after YouTube's daily quota resets (typically midnight Pacific Time), or export your library immediately to a local **Canonical JSON** / **Google Takeout** file (zero quota required).

### "Blocked / Restricted: Spotify Development Mode or HTTP 403"
- **Why it happens:** Spotify limits unextended Development Mode apps to **5 allowlisted users** (with an active Premium developer account), and public multi-user distribution requires Spotify's Extended Quota Mode and written policy approval.
- **What to do:** Use **ZeroLog Canonical JSON / CSV / M3U8** offline workflows right now, and check [`CAPABILITIES.md`](CAPABILITIES.md) and [`RELEASE_GATES.md`](RELEASE_GATES.md) for current provider approval status.

### "Paused: Session Expired (HTTP 401 Unauthorized)"
- **Why it happens:** Your OAuth access token expired or was revoked in your Google/Spotify account settings.
- **What ZeroLog does:** After at most one automatic refresh attempt, ZeroLog wipes the invalid credential for your security, keeps your local transfer journal intact, and pauses cleanly.
- **What to do:** Sign in again through your system browser / Chrome Custom Tabs and click **Resume**. Your progress picks up from the last verified track.

### "Some Tracks Are Unmatched or Marked 'Needs Review'"
- **Why it happens:** Catalog differences across services (live vs. studio versions, remasters, covers, regional licensing locks, deleted YouTube videos, or Google Takeout Video-ID-only playlists).
- **What to do:** Resolve ambiguous items directly in **Step 4**, or click **Export Unmatched Report** in **Step 7** so you have a complete list of any tracks that need manual attention.
