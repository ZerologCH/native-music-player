//! Thread-safe SQLite storage facade for ZeroLog Native Music Player.

use std::collections::HashSet;
use std::path::Path;

use chrono::Utc;
use nmp_core::{AccountId, AccountStatus, ArtworkRef, Playlist, ProviderId, Track, TrackRef};
use parking_lot::{Mutex, RwLock};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::cover_cache::{self, CachedCover, CoverCachePolicy, CoverCacheStats};
use crate::migrations;
use crate::settings::{AppSettings, PlaybackSession};
use crate::{provider_from_str, StorageError, StorageResult};

const APP_SETTINGS_KEY: &str = "app_settings";
/// Stride between cached SQLite `rowid` anchors for O(log N) deep-offset sliding windows.
const ROWID_ANCHOR_STRIDE: usize = 1024;

/// Sparse `rowid` landmark index for a single `(provider_id, account_id)` partition.
///
/// For 100,000 tracks at stride 1024 this holds just 98 `i64` values (< 1 KiB RAM)
/// and turns arbitrary deep-offset jumps (`offset = 50_000`, `offset = 99_900`) into
/// sub-millisecond indexed keyset seeks without touching skipped table heap pages.
struct RowidKeysetCache {
    provider: ProviderId,
    account: AccountId,
    data_version: i64,
    anchors: Vec<i64>,
}

/// Persisted non-secret account metadata record.
///
/// Passwords, API keys, and OAuth tokens are NEVER stored in this table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountRecord {
    pub provider_id: ProviderId,
    pub account_id: AccountId,
    pub display_name: String,
    pub status: AccountStatus,
    pub updated_at: i64,
}

/// Thread-safe SQLite storage engine enforcing strict `(provider_id, account_id)` isolation.
pub struct Storage {
    conn: Mutex<Connection>,
    cover_policy: RwLock<CoverCachePolicy>,
    rowid_cache: Mutex<Option<RowidKeysetCache>>,
}

impl std::fmt::Debug for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Storage")
            .field("cover_policy", &*self.cover_policy.read())
            .finish_non_exhaustive()
    }
}

impl Storage {
    /// Opens (or creates) a SQLite database at `path`, applies pragmas and migrations,
    /// and sets restrictive `0o600` permissions on newly created Unix database files.
    pub fn open(path: &Path) -> StorageResult<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        #[cfg(unix)]
        let is_new = !path.exists();

        #[cfg(unix)]
        if is_new {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

            std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .mode(0o600)
                .open(path)?;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }

        let mut conn = Connection::open(path)?;
        migrations::configure_connection(&conn)?;
        migrations::run_migrations(&mut conn)?;
        ensure_columnar_track_columns(&conn)?;

        #[cfg(unix)]
        if is_new {
            restrict_sidecar_permissions(path);
        }

        Ok(Self {
            conn: Mutex::new(conn),
            cover_policy: RwLock::new(CoverCachePolicy::default()),
            rowid_cache: Mutex::new(None),
        })
    }

    /// Opens an ephemeral in-memory SQLite database with all migrations applied.
    pub fn open_in_memory() -> StorageResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        migrations::configure_connection(&conn)?;
        migrations::run_migrations(&mut conn)?;
        ensure_columnar_track_columns(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            cover_policy: RwLock::new(CoverCachePolicy::default()),
            rowid_cache: Mutex::new(None),
        })
    }

    /// Applies bounded low-memory SQLite pragmas suitable for 100k+ track sliding-window
    /// pagination (`cache_size = -2048` / 2 MiB page cache cap, `mmap_size = 0`, `temp_store = FILE`).
    pub fn apply_low_memory_pragmas(&self) -> StorageResult<()> {
        let conn = self.conn.lock();
        conn.execute_batch(
            "PRAGMA cache_size = -2048;
             PRAGMA mmap_size = 0;
             PRAGMA temp_store = FILE;
             PRAGMA shrink_memory;",
        )?;
        Ok(())
    }

    /// Checkpoints WAL (when disk-backed) and asks SQLite to release unused heap pages.
    pub fn checkpoint_and_shrink(&self) -> StorageResult<()> {
        let conn = self.conn.lock();
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        conn.execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }

    fn invalidate_rowid_cache(&self) {
        *self.rowid_cache.lock() = None;
    }

    /// Configures a custom [`CoverCachePolicy`] on this storage instance.
    pub fn with_cover_policy(self, policy: CoverCachePolicy) -> Self {
        *self.cover_policy.write() = policy;
        self
    }

    /// Updates the active [`CoverCachePolicy`].
    pub fn set_cover_policy(&self, policy: CoverCachePolicy) {
        *self.cover_policy.write() = policy;
    }

    /// Returns a clone of the active [`CoverCachePolicy`].
    pub fn cover_policy(&self) -> CoverCachePolicy {
        self.cover_policy.read().clone()
    }

    /// Returns the highest applied SQLite schema migration version.
    pub fn schema_version(&self) -> StorageResult<i64> {
        let conn = self.conn.lock();
        migrations::current_schema_version(&conn)
    }

    /// Re-runs schema migrations idempotently, returning the number of newly applied migrations.
    pub fn run_migrations(&self) -> StorageResult<usize> {
        let mut conn = self.conn.lock();
        migrations::run_migrations(&mut conn)
    }

    /// Inserts or updates non-secret account metadata for `(provider, account)`.
    pub fn upsert_account(
        &self,
        provider: ProviderId,
        account: &AccountId,
        display_name: &str,
        status: &AccountStatus,
    ) -> StorageResult<()> {
        let status_json = serde_json::to_string(status)?;
        let now = Utc::now().timestamp();
        let conn = self.conn.lock();

        conn.execute(
            "INSERT INTO accounts (provider_id, account_id, display_name, status_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(provider_id, account_id) DO UPDATE SET
                 display_name = excluded.display_name,
                 status_json = excluded.status_json,
                 updated_at = excluded.updated_at",
            params![
                provider.as_str(),
                account.as_str(),
                display_name,
                status_json,
                now
            ],
        )?;
        Ok(())
    }

    /// Loads account metadata for `(provider, account)`.
    pub fn get_account(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> StorageResult<Option<AccountRecord>> {
        let conn = self.conn.lock();
        let row = conn
            .query_row(
                "SELECT display_name, status_json, updated_at
                 FROM accounts
                 WHERE provider_id = ?1 AND account_id = ?2",
                params![provider.as_str(), account.as_str()],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;

        let Some((display_name, status_json, updated_at)) = row else {
            return Ok(None);
        };

        let status: AccountStatus = serde_json::from_str(&status_json)?;
        Ok(Some(AccountRecord {
            provider_id: provider,
            account_id: account.clone(),
            display_name,
            status,
            updated_at,
        }))
    }

    /// Lists all stored account metadata records.
    pub fn list_accounts(&self) -> StorageResult<Vec<AccountRecord>> {
        let conn = self.conn.lock();
        let rows: Vec<(String, String, String, String, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT provider_id, account_id, display_name, status_json, updated_at
                 FROM accounts
                 ORDER BY provider_id ASC, account_id ASC",
            )?;
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?;
            mapped.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut out = Vec::with_capacity(rows.len());
        for (provider_str, account_str, display_name, status_json, updated_at) in rows {
            let provider_id = provider_from_str(&provider_str)?;
            let status: AccountStatus = serde_json::from_str(&status_json)?;
            out.push(AccountRecord {
                provider_id,
                account_id: AccountId(account_str),
                display_name,
                status,
                updated_at,
            });
        }
        Ok(out)
    }

    /// Inserts or updates a batch of tracks in a single SQLite transaction.
    ///
    /// Each track is stored strictly under its own `(track.id.provider, track.id.account_scope)`.
    /// Populates both columnar fields (for zero-JSON sliding-window pagination) and `metadata_json`.
    pub fn upsert_tracks(&self, tracks: &[Track]) -> StorageResult<usize> {
        if tracks.is_empty() {
            return Ok(0);
        }

        let now = Utc::now().timestamp();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut json_buf = Vec::with_capacity(512);

        {
            let mut stmt = tx.prepare(
                "INSERT INTO tracks (
                     provider_id, account_id, opaque_id, title, artist, album,
                     album_artist, duration_ms, track_number, disc_number, year, genre,
                     codec, sample_rate_hz, bitrate_kbps, external_url, attribution,
                     replay_gain_db, artwork_kind, artwork_uri, metadata_json, updated_at
                 ) VALUES (
                     ?1, ?2, ?3, ?4, ?5, ?6,
                     ?7, ?8, ?9, ?10, ?11, ?12,
                     ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22
                 )
                 ON CONFLICT(provider_id, account_id, opaque_id) DO UPDATE SET
                     title = excluded.title,
                     artist = excluded.artist,
                     album = excluded.album,
                     album_artist = excluded.album_artist,
                     duration_ms = excluded.duration_ms,
                     track_number = excluded.track_number,
                     disc_number = excluded.disc_number,
                     year = excluded.year,
                     genre = excluded.genre,
                     codec = excluded.codec,
                     sample_rate_hz = excluded.sample_rate_hz,
                     bitrate_kbps = excluded.bitrate_kbps,
                     external_url = excluded.external_url,
                     attribution = excluded.attribution,
                     replay_gain_db = excluded.replay_gain_db,
                     artwork_kind = excluded.artwork_kind,
                     artwork_uri = excluded.artwork_uri,
                     metadata_json = excluded.metadata_json,
                     updated_at = excluded.updated_at",
            )?;

            for track in tracks {
                json_buf.clear();
                serde_json::to_writer(&mut json_buf, track)?;
                let metadata_json = std::str::from_utf8(&json_buf).unwrap_or("{}");
                let duration_ms = i64::try_from(track.duration_ms).unwrap_or(i64::MAX);
                let (artwork_kind, artwork_uri) = encode_artwork_ref(&track.artwork);
                stmt.execute(params![
                    track.id.provider.as_str(),
                    track.id.account_scope.as_str(),
                    track.id.opaque_id.as_str(),
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_str(),
                    track.album_artist.as_deref(),
                    duration_ms,
                    track.track_number.map(i64::from),
                    track.disc_number.map(i64::from),
                    track.year.map(i64::from),
                    track.genre.as_deref(),
                    track.codec.as_deref(),
                    track.sample_rate_hz.map(i64::from),
                    track.bitrate_kbps.map(i64::from),
                    track.external_url.as_deref(),
                    track.attribution.as_deref(),
                    track.replay_gain_db.map(i64::from),
                    artwork_kind,
                    artwork_uri,
                    metadata_json,
                    now,
                ])?;
            }
        }

        tx.commit()?;
        drop(conn);
        self.invalidate_rowid_cache();
        Ok(tracks.len())
    }

    /// Loads a columnar sliding window of tracks strictly within `(provider, account)`
    /// ordered deterministically by `rowid ASC`, WITHOUT deserializing `metadata_json`.
    ///
    /// Uses a tiny sparse `rowid` keyset landmark cache (1024-row stride, < 1 KiB at 100k
    /// tracks) + deferred-join index seek so deep offsets (`offset = 50_000`, `99_900`) and
    /// random jumps complete in sub-millisecond time without touching skipped table heap pages.
    pub fn load_track_window(
        &self,
        provider: ProviderId,
        account: &AccountId,
        offset: usize,
        limit: usize,
    ) -> StorageResult<Vec<Track>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let conn = self.conn.lock();
        let provider_str = provider.as_str();
        let account_str = account.as_str();

        // Keyset/rowid anchor lookup for deep offsets (`offset >= ROWID_ANCHOR_STRIDE`).
        if offset >= ROWID_ANCHOR_STRIDE {
            if let Some((anchor_rowid, rem_offset)) =
                self.resolve_rowid_anchor(&conn, provider, account, offset)?
            {
                let rem_i64 = i64::try_from(rem_offset).unwrap_or(i64::MAX);
                let mut stmt = conn.prepare_cached(
                    "SELECT t.opaque_id, t.title, t.artist, t.album, t.album_artist,
                            t.duration_ms, t.track_number, t.disc_number, t.year, t.genre,
                            t.codec, t.sample_rate_hz, t.bitrate_kbps, t.external_url,
                            t.attribution, t.replay_gain_db, t.artwork_kind, t.artwork_uri
                     FROM tracks t
                     WHERE t.rowid IN (
                         SELECT rowid
                         FROM tracks
                         WHERE provider_id = ?1 AND account_id = ?2 AND rowid >= ?3
                         ORDER BY rowid ASC
                         LIMIT ?4 OFFSET ?5
                     )
                     ORDER BY t.rowid ASC",
                )?;
                let rows = stmt.query_map(
                    params![provider_str, account_str, anchor_rowid, limit_i64, rem_i64],
                    |r| hydrate_track_from_columns(r, provider, account),
                )?;
                return rows
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(StorageError::from);
            }
            // Offset is beyond the end of this partition.
            return Ok(Vec::new());
        }

        let offset_i64 = i64::try_from(offset).unwrap_or(i64::MAX);
        let mut stmt = conn.prepare_cached(
            "SELECT t.opaque_id, t.title, t.artist, t.album, t.album_artist,
                    t.duration_ms, t.track_number, t.disc_number, t.year, t.genre,
                    t.codec, t.sample_rate_hz, t.bitrate_kbps, t.external_url,
                    t.attribution, t.replay_gain_db, t.artwork_kind, t.artwork_uri
             FROM tracks t
             WHERE t.rowid IN (
                 SELECT rowid
                 FROM tracks
                 WHERE provider_id = ?1 AND account_id = ?2
                 ORDER BY rowid ASC
                 LIMIT ?3 OFFSET ?4
             )
             ORDER BY t.rowid ASC",
        )?;
        let rows = stmt.query_map(
            params![provider_str, account_str, limit_i64, offset_i64],
            |r| hydrate_track_from_columns(r, provider, account),
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(StorageError::from)
    }

    /// Counts tracks matching `query` strictly within `(provider, account)`.
    ///
    /// Uses `tracks_fts` trigram index whenever `query.trim().chars().count() >= 3`,
    /// falling back cleanly to case-insensitive `LIKE` for 1–2 char queries.
    pub fn count_search_tracks(
        &self,
        provider: ProviderId,
        account: &AccountId,
        query: &str,
    ) -> StorageResult<usize> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.count_tracks(provider, account);
        }

        let conn = self.conn.lock();
        let provider_str = provider.as_str();
        let account_str = account.as_str();

        let count: i64 = if trimmed.chars().count() >= 3 {
            let fts_query = build_fts5_query(trimmed);
            if is_single_scope_table(&conn, provider_str, account_str)? {
                // Fast FTS5-only count when 100% of rows belong to `(provider, account)`
                // (verified in O(log N) via MIN/MAX bounds on `idx_tracks_scope_rowid`).
                let mut stmt = conn.prepare_cached(
                    "SELECT COUNT(*) FROM tracks_fts WHERE tracks_fts MATCH ?1",
                )?;
                stmt.query_row(params![fts_query], |r| r.get(0))?
            } else {
                let mut stmt = conn.prepare_cached(
                    "SELECT COUNT(*)
                     FROM tracks_fts
                     INNER JOIN tracks t ON t.rowid = tracks_fts.rowid
                     WHERE tracks_fts MATCH ?1
                       AND t.provider_id = ?2
                       AND t.account_id = ?3",
                )?;
                stmt.query_row(params![fts_query, provider_str, account_str], |r| r.get(0))?
            }
        } else {
            let pattern_lower = escape_like_pattern(&trimmed.to_lowercase());
            let pattern_raw = escape_like_pattern(trimmed);
            let mut stmt = conn.prepare_cached(
                "SELECT COUNT(*)
                 FROM tracks
                 WHERE provider_id = ?1
                   AND account_id = ?2
                   AND (
                       LOWER(title) LIKE ?3 ESCAPE '\\'
                       OR LOWER(artist) LIKE ?3 ESCAPE '\\'
                       OR LOWER(album) LIKE ?3 ESCAPE '\\'
                       OR title LIKE ?4 ESCAPE '\\'
                       OR artist LIKE ?4 ESCAPE '\\'
                       OR album LIKE ?4 ESCAPE '\\'
                   )",
            )?;
            stmt.query_row(
                params![provider_str, account_str, pattern_lower, pattern_raw],
                |r| r.get(0),
            )?
        };

        Ok(usize::try_from(count.max(0)).unwrap_or(0))
    }

    /// Searches tracks strictly within `(provider, account)` and returns a paginated
    /// columnar window (`offset`, `limit`) ordered deterministically by `rowid ASC`,
    /// with ZERO `serde_json::from_str` per row.
    ///
    /// Uses `tracks_fts` trigram index when `query.trim().chars().count() >= 3`.
    pub fn search_track_window(
        &self,
        provider: ProviderId,
        account: &AccountId,
        query: &str,
        offset: usize,
        limit: usize,
    ) -> StorageResult<Vec<Track>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.load_track_window(provider, account, offset, limit);
        }

        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let offset_i64 = i64::try_from(offset).unwrap_or(i64::MAX);
        let conn = self.conn.lock();
        let provider_str = provider.as_str();
        let account_str = account.as_str();

        if trimmed.chars().count() >= 3 {
            let fts_query = build_fts5_query(trimmed);
            if is_single_scope_table(&conn, provider_str, account_str)? {
                let mut stmt = conn.prepare_cached(
                    "SELECT t.opaque_id, t.title, t.artist, t.album, t.album_artist,
                            t.duration_ms, t.track_number, t.disc_number, t.year, t.genre,
                            t.codec, t.sample_rate_hz, t.bitrate_kbps, t.external_url,
                            t.attribution, t.replay_gain_db, t.artwork_kind, t.artwork_uri
                     FROM tracks t
                     WHERE t.rowid IN (
                         SELECT rowid
                         FROM tracks_fts
                         WHERE tracks_fts MATCH ?1
                         ORDER BY rowid ASC
                         LIMIT ?2 OFFSET ?3
                     )
                     ORDER BY t.rowid ASC",
                )?;
                let rows = stmt.query_map(params![fts_query, limit_i64, offset_i64], |r| {
                    hydrate_track_from_columns(r, provider, account)
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(StorageError::from)
            } else {
                let mut stmt = conn.prepare_cached(
                    "SELECT t.opaque_id, t.title, t.artist, t.album, t.album_artist,
                            t.duration_ms, t.track_number, t.disc_number, t.year, t.genre,
                            t.codec, t.sample_rate_hz, t.bitrate_kbps, t.external_url,
                            t.attribution, t.replay_gain_db, t.artwork_kind, t.artwork_uri
                     FROM tracks_fts
                     INNER JOIN tracks t ON t.rowid = tracks_fts.rowid
                     WHERE tracks_fts MATCH ?1
                       AND t.provider_id = ?2
                       AND t.account_id = ?3
                     ORDER BY t.rowid ASC
                     LIMIT ?4 OFFSET ?5",
                )?;
                let rows = stmt.query_map(
                    params![fts_query, provider_str, account_str, limit_i64, offset_i64],
                    |r| hydrate_track_from_columns(r, provider, account),
                )?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(StorageError::from)
            }
        } else {
            let pattern_lower = escape_like_pattern(&trimmed.to_lowercase());
            let pattern_raw = escape_like_pattern(trimmed);
            let mut stmt = conn.prepare_cached(
                "SELECT opaque_id, title, artist, album, album_artist,
                        duration_ms, track_number, disc_number, year, genre,
                        codec, sample_rate_hz, bitrate_kbps, external_url,
                        attribution, replay_gain_db, artwork_kind, artwork_uri
                 FROM tracks
                 WHERE provider_id = ?1
                   AND account_id = ?2
                   AND (
                       LOWER(title) LIKE ?3 ESCAPE '\\'
                       OR LOWER(artist) LIKE ?3 ESCAPE '\\'
                       OR LOWER(album) LIKE ?3 ESCAPE '\\'
                       OR title LIKE ?4 ESCAPE '\\'
                       OR artist LIKE ?4 ESCAPE '\\'
                       OR album LIKE ?4 ESCAPE '\\'
                   )
                 ORDER BY rowid ASC
                 LIMIT ?5 OFFSET ?6",
            )?;
            let rows = stmt.query_map(
                params![
                    provider_str,
                    account_str,
                    pattern_lower,
                    pattern_raw,
                    limit_i64,
                    offset_i64
                ],
                |r| hydrate_track_from_columns(r, provider, account),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(StorageError::from)
        }
    }

    /// Resolves `(anchor_rowid, remainder_offset)` for `offset` using the sparse
    /// 1024-row `rowid` keyset cache, rebuilding it lazily from `idx_tracks_scope_rowid`
    /// only when absent or invalidated.
    fn resolve_rowid_anchor(
        &self,
        conn: &Connection,
        provider: ProviderId,
        account: &AccountId,
        offset: usize,
    ) -> StorageResult<Option<(i64, usize)>> {
        let data_version: i64 = conn
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap_or(0);
        let mut cache_guard = self.rowid_cache.lock();
        let needs_rebuild = match cache_guard.as_ref() {
            Some(c) => {
                c.provider != provider
                    || &c.account != account
                    || c.data_version != data_version
            }
            None => true,
        };

        if needs_rebuild {
            let mut stmt = conn.prepare_cached(
                "SELECT rowid
                 FROM tracks
                 WHERE provider_id = ?1 AND account_id = ?2
                 ORDER BY rowid ASC",
            )?;
            let mut anchors = Vec::new();
            let mut idx = 0usize;
            let mut rows = stmt.query(params![provider.as_str(), account.as_str()])?;
            while let Some(row) = rows.next()? {
                if idx % ROWID_ANCHOR_STRIDE == 0 {
                    anchors.push(row.get::<_, i64>(0)?);
                }
                idx += 1;
            }
            *cache_guard = Some(RowidKeysetCache {
                provider,
                account: account.clone(),
                data_version,
                anchors,
            });
        }

        let cache = cache_guard.as_ref().expect("rowid cache initialized");
        let bucket = offset / ROWID_ANCHOR_STRIDE;
        let rem = offset % ROWID_ANCHOR_STRIDE;
        Ok(cache.anchors.get(bucket).copied().map(|r| (r, rem)))
    }

    /// Searches tracks strictly within a single `(provider, account)` partition.
    ///
    /// Matches case-insensitively against `title`, `artist`, and `album`, and NEVER
    /// leaks tracks from any other provider or account.
    pub fn search_tracks(
        &self,
        provider: ProviderId,
        account: &AccountId,
        query: &str,
        limit: usize,
    ) -> StorageResult<Vec<Track>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let trimmed = query.trim();
        let conn = self.conn.lock();

        let json_rows: Vec<String> = if trimmed.is_empty() {
            let mut stmt = conn.prepare_cached(
                "SELECT metadata_json
                 FROM tracks
                 WHERE provider_id = ?1 AND account_id = ?2
                 ORDER BY title ASC, artist ASC, album ASC, opaque_id ASC
                 LIMIT ?3",
            )?;
            let rows = stmt.query_map(
                params![provider.as_str(), account.as_str(), limit_i64],
                |r| r.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        } else if trimmed.chars().count() >= 3 {
            // Fast FTS5 trigram lookup over indexed columnar fields, strictly scoped
            // to the requested `(provider_id, account_id)` partition.
            let fts_query = escape_fts5_phrase(trimmed);
            let mut stmt = conn.prepare_cached(
                "SELECT t.metadata_json
                 FROM tracks_fts
                 INNER JOIN tracks t ON t.rowid = tracks_fts.rowid
                 WHERE tracks_fts MATCH ?1
                   AND t.provider_id = ?2
                   AND t.account_id = ?3
                 ORDER BY t.title ASC, t.artist ASC, t.album ASC, t.opaque_id ASC
                 LIMIT ?4",
            )?;
            let rows = stmt.query_map(
                params![fts_query, provider.as_str(), account.as_str(), limit_i64],
                |r| r.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            // Clean fallback for 1–2 char queries (below FTS5 trigram minimum length).
            let pattern = escape_like_pattern(&trimmed.to_lowercase());
            let mut stmt = conn.prepare_cached(
                "SELECT metadata_json
                 FROM tracks
                 WHERE provider_id = ?1
                   AND account_id = ?2
                   AND (
                       LOWER(title) LIKE ?3 ESCAPE '\\'
                       OR LOWER(artist) LIKE ?3 ESCAPE '\\'
                       OR LOWER(album) LIKE ?3 ESCAPE '\\'
                   )
                 ORDER BY title ASC, artist ASC, album ASC, opaque_id ASC
                 LIMIT ?4",
            )?;
            let rows = stmt.query_map(
                params![provider.as_str(), account.as_str(), pattern, limit_i64],
                |r| r.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        deserialize_scoped_tracks(json_rows, provider, account)
    }

    /// Lists tracks strictly within a single `(provider, account)` partition with pagination.
    pub fn list_tracks(
        &self,
        provider: ProviderId,
        account: &AccountId,
        offset: usize,
        limit: usize,
    ) -> StorageResult<Vec<Track>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let offset_i64 = i64::try_from(offset).unwrap_or(i64::MAX);
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let conn = self.conn.lock();

        let json_rows: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT metadata_json
                 FROM tracks
                 WHERE provider_id = ?1 AND account_id = ?2
                 ORDER BY title ASC, artist ASC, album ASC, opaque_id ASC
                 LIMIT ?3 OFFSET ?4",
            )?;
            let rows = stmt.query_map(
                params![provider.as_str(), account.as_str(), limit_i64, offset_i64],
                |r| r.get::<_, String>(0),
            )?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        deserialize_scoped_tracks(json_rows, provider, account)
    }

    /// Returns the total number of tracks stored for `(provider, account)`.
    pub fn count_tracks(&self, provider: ProviderId, account: &AccountId) -> StorageResult<usize> {
        let conn = self.conn.lock();
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tracks WHERE provider_id = ?1 AND account_id = ?2",
            params![provider.as_str(), account.as_str()],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count.max(0)).unwrap_or(0))
    }

    /// Inserts or updates a playlist and its ordered track list in a single transaction.
    ///
    /// Rejects cross-provider or cross-account tracks to preserve strict partitioning.
    pub fn upsert_playlist(&self, playlist: &Playlist) -> StorageResult<()> {
        let provider = playlist.id.provider;
        let account = &playlist.id.account_scope;

        for track in &playlist.tracks {
            if track.id.provider != provider || &track.id.account_scope != account {
                return Err(StorageError::InvalidData(format!(
                    "playlist '{}' cannot contain track '{}' from a different provider/account scope",
                    playlist.id.opaque_id, track.id.opaque_id
                )));
            }
        }

        let now = Utc::now().timestamp();
        let editable_i64 = if playlist.editable { 1_i64 } else { 0_i64 };
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        tx.execute(
            "INSERT INTO playlists (
                 provider_id, account_id, opaque_id, name, description, owner, editable, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(provider_id, account_id, opaque_id) DO UPDATE SET
                 name = excluded.name,
                 description = excluded.description,
                 owner = excluded.owner,
                 editable = excluded.editable,
                 updated_at = excluded.updated_at",
            params![
                provider.as_str(),
                account.as_str(),
                playlist.id.opaque_id.as_str(),
                playlist.name.as_str(),
                playlist.description.as_deref(),
                playlist.owner.as_deref(),
                editable_i64,
                now,
            ],
        )?;

        if !playlist.tracks.is_empty() {
            let mut json_buf = Vec::with_capacity(512);
            let mut track_stmt = tx.prepare(
                "INSERT INTO tracks (
                     provider_id, account_id, opaque_id, title, artist, album,
                     album_artist, duration_ms, track_number, disc_number, year, genre,
                     codec, sample_rate_hz, bitrate_kbps, external_url, attribution,
                     replay_gain_db, artwork_kind, artwork_uri, metadata_json, updated_at
                 ) VALUES (
                     ?1, ?2, ?3, ?4, ?5, ?6,
                     ?7, ?8, ?9, ?10, ?11, ?12,
                     ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22
                 )
                 ON CONFLICT(provider_id, account_id, opaque_id) DO UPDATE SET
                     title = excluded.title,
                     artist = excluded.artist,
                     album = excluded.album,
                     album_artist = excluded.album_artist,
                     duration_ms = excluded.duration_ms,
                     track_number = excluded.track_number,
                     disc_number = excluded.disc_number,
                     year = excluded.year,
                     genre = excluded.genre,
                     codec = excluded.codec,
                     sample_rate_hz = excluded.sample_rate_hz,
                     bitrate_kbps = excluded.bitrate_kbps,
                     external_url = excluded.external_url,
                     attribution = excluded.attribution,
                     replay_gain_db = excluded.replay_gain_db,
                     artwork_kind = excluded.artwork_kind,
                     artwork_uri = excluded.artwork_uri,
                     metadata_json = excluded.metadata_json,
                     updated_at = excluded.updated_at",
            )?;

            for track in &playlist.tracks {
                json_buf.clear();
                serde_json::to_writer(&mut json_buf, track)?;
                let metadata_json = std::str::from_utf8(&json_buf).unwrap_or("{}");
                let duration_ms = i64::try_from(track.duration_ms).unwrap_or(i64::MAX);
                let (artwork_kind, artwork_uri) = encode_artwork_ref(&track.artwork);
                track_stmt.execute(params![
                    track.id.provider.as_str(),
                    track.id.account_scope.as_str(),
                    track.id.opaque_id.as_str(),
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_str(),
                    track.album_artist.as_deref(),
                    duration_ms,
                    track.track_number.map(i64::from),
                    track.disc_number.map(i64::from),
                    track.year.map(i64::from),
                    track.genre.as_deref(),
                    track.codec.as_deref(),
                    track.sample_rate_hz.map(i64::from),
                    track.bitrate_kbps.map(i64::from),
                    track.external_url.as_deref(),
                    track.attribution.as_deref(),
                    track.replay_gain_db.map(i64::from),
                    artwork_kind,
                    artwork_uri,
                    metadata_json,
                    now,
                ])?;
            }
        }

        tx.execute(
            "DELETE FROM playlist_tracks
             WHERE provider_id = ?1 AND account_id = ?2 AND playlist_id = ?3",
            params![
                provider.as_str(),
                account.as_str(),
                playlist.id.opaque_id.as_str()
            ],
        )?;

        if !playlist.tracks.is_empty() {
            let mut link_stmt = tx.prepare(
                "INSERT INTO playlist_tracks (
                     provider_id, account_id, playlist_id, position, track_opaque_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;

            for (position, track) in playlist.tracks.iter().enumerate() {
                let pos_i64 = i64::try_from(position).unwrap_or(i64::MAX);
                link_stmt.execute(params![
                    provider.as_str(),
                    account.as_str(),
                    playlist.id.opaque_id.as_str(),
                    pos_i64,
                    track.id.opaque_id.as_str(),
                ])?;
            }
        }

        tx.commit()?;
        drop(conn);
        self.invalidate_rowid_cache();
        Ok(())
    }

    /// Lists all playlists strictly belonging to `(provider, account)` with ordered tracks.
    pub fn list_playlists(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> StorageResult<Vec<Playlist>> {
        let conn = self.conn.lock();
        let provider_str = provider.as_str();
        let account_str = account.as_str();

        type PlaylistHeaderRow = (String, String, Option<String>, Option<String>, bool);
        let headers: Vec<PlaylistHeaderRow> = {
            let mut stmt = conn.prepare(
                "SELECT opaque_id, name, description, owner, editable
                 FROM playlists
                 WHERE provider_id = ?1 AND account_id = ?2
                 ORDER BY name ASC, opaque_id ASC",
            )?;
            let rows = stmt.query_map(params![provider_str, account_str], |r| {
                let editable: i64 = r.get(4)?;
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    editable != 0,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut track_stmt = conn.prepare(
            "SELECT t.metadata_json
             FROM playlist_tracks pt
             INNER JOIN tracks t
                 ON t.provider_id = pt.provider_id
                AND t.account_id = pt.account_id
                AND t.opaque_id = pt.track_opaque_id
             WHERE pt.provider_id = ?1
               AND pt.account_id = ?2
               AND pt.playlist_id = ?3
             ORDER BY pt.position ASC",
        )?;

        let mut playlists = Vec::with_capacity(headers.len());
        for (opaque_id, name, description, owner, editable) in headers {
            let json_rows: Vec<String> = {
                let rows = track_stmt
                    .query_map(params![provider_str, account_str, &opaque_id], |r| {
                        r.get::<_, String>(0)
                    })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };

            let tracks = deserialize_scoped_tracks(json_rows, provider, account)?;
            let track_count = u32::try_from(tracks.len()).unwrap_or(u32::MAX);

            playlists.push(Playlist {
                id: TrackRef {
                    provider,
                    account_scope: account.clone(),
                    opaque_id,
                },
                name,
                description,
                owner,
                track_count,
                tracks,
                editable,
            });
        }

        Ok(playlists)
    }

    /// Saves application settings to the `app_settings` table.
    pub fn save_settings(&self, settings: &AppSettings) -> StorageResult<()> {
        let sanitized = settings.sanitized();
        let value_json = serde_json::to_string(&sanitized)?;
        let now = Utc::now().timestamp();
        let conn = self.conn.lock();

        conn.execute(
            "INSERT INTO app_settings (key, value_json, updated_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET
                 value_json = excluded.value_json,
                 updated_at = excluded.updated_at",
            params![APP_SETTINGS_KEY, value_json, now],
        )?;
        Ok(())
    }

    /// Loads application settings, falling back to [`AppSettings::default`] if none are stored.
    pub fn load_settings(&self) -> StorageResult<AppSettings> {
        let conn = self.conn.lock();
        let value_json: Option<String> = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                params![APP_SETTINGS_KEY],
                |r| r.get(0),
            )
            .optional()?;

        match value_json {
            Some(json) => {
                let parsed: AppSettings = serde_json::from_str(&json)?;
                Ok(parsed.sanitized())
            }
            None => Ok(AppSettings::default()),
        }
    }

    /// Persists the playback session. Always forces `autoplay_on_restart = false`.
    pub fn save_session(&self, session: &PlaybackSession) -> StorageResult<()> {
        let normalized = session.clone().normalized();
        debug_assert!(!normalized.autoplay_on_restart);

        let session_json = serde_json::to_string(&normalized)?;
        let now = Utc::now().timestamp();
        let conn = self.conn.lock();

        conn.execute(
            "INSERT INTO playback_session (id, session_json, updated_at)
             VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET
                 session_json = excluded.session_json,
                 updated_at = excluded.updated_at",
            params![session_json, now],
        )?;
        Ok(())
    }

    /// Loads the persisted playback session, if any. Always forces `autoplay_on_restart = false`.
    pub fn load_session(&self) -> StorageResult<Option<PlaybackSession>> {
        let conn = self.conn.lock();
        let session_json: Option<String> = conn
            .query_row(
                "SELECT session_json FROM playback_session WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;

        match session_json {
            Some(json) => {
                let parsed: PlaybackSession = serde_json::from_str(&json)?;
                Ok(Some(parsed.normalized()))
            }
            None => Ok(None),
        }
    }

    /// Clears the persisted playback session.
    pub fn clear_session(&self) -> StorageResult<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM playback_session WHERE id = 1", [])?;
        Ok(())
    }

    /// Stores a cover artwork image under `(provider, account, cache_key)` using the active [`CoverCachePolicy`].
    pub fn put_cover(
        &self,
        provider: ProviderId,
        account: &AccountId,
        cache_key: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> StorageResult<()> {
        let policy = self.cover_policy.read().clone();
        let mut conn = self.conn.lock();
        cover_cache::put_cover(
            &mut conn, &policy, provider, account, cache_key, mime_type, bytes,
        )
    }

    /// Stores a cover artwork image using an explicit timestamp and TTL (in seconds).
    #[allow(clippy::too_many_arguments)]
    pub fn put_cover_at(
        &self,
        provider: ProviderId,
        account: &AccountId,
        cache_key: &str,
        mime_type: &str,
        bytes: &[u8],
        now_secs: i64,
        ttl_secs: i64,
    ) -> StorageResult<()> {
        let policy = self.cover_policy.read().clone();
        let mut conn = self.conn.lock();
        cover_cache::put_cover_at(
            &mut conn, &policy, provider, account, cache_key, mime_type, bytes, now_secs, ttl_secs,
        )
    }

    /// Retrieves a non-expired cover artwork image for `(provider, account, cache_key)` and updates LRU access time.
    pub fn get_cover(
        &self,
        provider: ProviderId,
        account: &AccountId,
        cache_key: &str,
    ) -> StorageResult<Option<CachedCover>> {
        let conn = self.conn.lock();
        cover_cache::get_cover(&conn, provider, account, cache_key)
    }

    /// Retrieves a cover artwork image evaluated against an explicit timestamp (in seconds).
    pub fn get_cover_at(
        &self,
        provider: ProviderId,
        account: &AccountId,
        cache_key: &str,
        now_secs: i64,
    ) -> StorageResult<Option<CachedCover>> {
        let conn = self.conn.lock();
        cover_cache::get_cover_at(&conn, provider, account, cache_key, now_secs)
    }

    /// Purges all expired cover artwork entries using the current wall clock.
    pub fn purge_expired_covers(&self) -> StorageResult<usize> {
        let conn = self.conn.lock();
        cover_cache::purge_expired(&conn)
    }

    /// Purges all cover artwork entries expired at or before `now_secs`.
    pub fn purge_expired_covers_at(&self, now_secs: i64) -> StorageResult<usize> {
        let conn = self.conn.lock();
        cover_cache::purge_expired_at(&conn, now_secs)
    }

    /// Returns total cached bytes and entry count across the cover cache.
    pub fn cover_cache_stats(&self) -> StorageResult<CoverCacheStats> {
        let conn = self.conn.lock();
        cover_cache::cache_stats(&conn)
    }

    /// Atomically deletes ALL tracks, playlists, playlist track links, cached covers,
    /// and the account record for `(provider, account)` in a single transaction.
    ///
    /// If the persisted `playback_session` belongs to the disconnected `(provider, account)`,
    /// it is cleared as well. Data belonging to all other providers/accounts is untouched.
    pub fn purge_provider_account(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> StorageResult<()> {
        let provider_str = provider.as_str();
        let account_str = account.as_str();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        let deleted_playlist_tracks = tx.execute(
            "DELETE FROM playlist_tracks WHERE provider_id = ?1 AND account_id = ?2",
            params![provider_str, account_str],
        )?;
        let deleted_playlists = tx.execute(
            "DELETE FROM playlists WHERE provider_id = ?1 AND account_id = ?2",
            params![provider_str, account_str],
        )?;
        let deleted_tracks = tx.execute(
            "DELETE FROM tracks WHERE provider_id = ?1 AND account_id = ?2",
            params![provider_str, account_str],
        )?;
        let deleted_covers = tx.execute(
            "DELETE FROM cover_cache WHERE provider_id = ?1 AND account_id = ?2",
            params![provider_str, account_str],
        )?;
        let deleted_accounts = tx.execute(
            "DELETE FROM accounts WHERE provider_id = ?1 AND account_id = ?2",
            params![provider_str, account_str],
        )?;

        let session_json: Option<String> = tx
            .query_row(
                "SELECT session_json FROM playback_session WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(json) = session_json {
            if let Ok(session) = serde_json::from_str::<PlaybackSession>(&json) {
                if session.provider_id == provider && &session.account_id == account {
                    tx.execute("DELETE FROM playback_session WHERE id = 1", [])?;
                }
            }
        }

        tx.commit()?;
        drop(conn);
        self.invalidate_rowid_cache();

        tracing::info!(
            provider = provider_str,
            account = account_str,
            deleted_tracks,
            deleted_playlists,
            deleted_playlist_tracks,
            deleted_covers,
            deleted_accounts,
            "purged provider account data on disconnect"
        );
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn execute_sql_for_test(&self, sql: &str) -> StorageResult<()> {
        let conn = self.conn.lock();
        conn.execute_batch(sql)?;
        drop(conn);
        self.invalidate_rowid_cache();
        Ok(())
    }
}

/// Idempotently adds columnar metadata columns and the `(provider_id, account_id)` rowid
/// covering index to `tracks` without changing schema migration version.
fn ensure_columnar_track_columns(conn: &Connection) -> StorageResult<()> {
    let existing: HashSet<String> = {
        let mut stmt = conn.prepare("PRAGMA table_info(tracks)")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        rows.collect::<rusqlite::Result<HashSet<_>>>()?
    };

    const EXTRA_COLUMNS: &[(&str, &str)] = &[
        ("album_artist", "TEXT"),
        ("track_number", "INTEGER"),
        ("disc_number", "INTEGER"),
        ("year", "INTEGER"),
        ("genre", "TEXT"),
        ("codec", "TEXT"),
        ("sample_rate_hz", "INTEGER"),
        ("bitrate_kbps", "INTEGER"),
        ("external_url", "TEXT"),
        ("attribution", "TEXT"),
        ("replay_gain_db", "INTEGER"),
        ("artwork_kind", "INTEGER"),
        ("artwork_uri", "TEXT"),
    ];

    for &(col_name, col_type) in EXTRA_COLUMNS {
        if !existing.contains(col_name) {
            conn.execute_batch(&format!(
                "ALTER TABLE tracks ADD COLUMN {col_name} {col_type};"
            ))?;
        }
    }

    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_tracks_scope_rowid
             ON tracks (provider_id, account_id);",
    )?;
    Ok(())
}

/// Returns `true` iff every single row in `tracks` belongs strictly to `(provider_str, account_str)`,
/// verified in O(log N) via the first and last entries of `idx_tracks_scope_rowid`.
fn is_single_scope_table(
    conn: &Connection,
    provider_str: &str,
    account_str: &str,
) -> StorageResult<bool> {
    let min_scope: Option<(String, String)> = conn
        .prepare_cached(
            "SELECT provider_id, account_id
             FROM tracks
             ORDER BY provider_id ASC, account_id ASC
             LIMIT 1",
        )?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    let Some((min_p, min_a)) = min_scope else {
        return Ok(true);
    };
    if min_p != provider_str || min_a != account_str {
        return Ok(false);
    }

    let max_scope: Option<(String, String)> = conn
        .prepare_cached(
            "SELECT provider_id, account_id
             FROM tracks
             ORDER BY provider_id DESC, account_id DESC
             LIMIT 1",
        )?
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?;
    Ok(matches!(max_scope, Some((max_p, max_a)) if max_p == provider_str && max_a == account_str))
}

fn encode_artwork_ref(artwork: &ArtworkRef) -> (Option<i64>, Option<&str>) {
    match artwork {
        ArtworkRef::None => (None, None),
        ArtworkRef::LocalPath(p) => (Some(1), Some(p.as_str())),
        ArtworkRef::RemoteHttps(u) => (Some(2), Some(u.as_str())),
    }
}

fn decode_artwork_ref(kind: Option<i64>, uri: Option<String>) -> ArtworkRef {
    match (kind, uri) {
        (Some(1), Some(p)) => ArtworkRef::LocalPath(p),
        (Some(2), Some(u)) => ArtworkRef::RemoteHttps(u),
        _ => ArtworkRef::None,
    }
}

fn hydrate_track_from_columns(
    r: &Row<'_>,
    provider: ProviderId,
    account: &AccountId,
) -> rusqlite::Result<Track> {
    let opaque_id: String = r.get(0)?;
    let title: String = r.get(1)?;
    let artist: String = r.get(2)?;
    let album: String = r.get(3)?;
    let album_artist: Option<String> = r.get(4)?;
    let duration_ms_i64: i64 = r.get(5)?;
    let track_number: Option<i64> = r.get(6)?;
    let disc_number: Option<i64> = r.get(7)?;
    let year: Option<i64> = r.get(8)?;
    let genre: Option<String> = r.get(9)?;
    let codec: Option<String> = r.get(10)?;
    let sample_rate_hz: Option<i64> = r.get(11)?;
    let bitrate_kbps: Option<i64> = r.get(12)?;
    let external_url: Option<String> = r.get(13)?;
    let attribution: Option<String> = r.get(14)?;
    let replay_gain_db: Option<i64> = r.get(15)?;
    let artwork_kind: Option<i64> = r.get(16)?;
    let artwork_uri: Option<String> = r.get(17)?;

    Ok(Track {
        id: TrackRef {
            provider,
            account_scope: account.clone(),
            opaque_id,
        },
        title,
        artist,
        album,
        album_artist,
        track_number: track_number.and_then(|v| u32::try_from(v).ok()),
        disc_number: disc_number.and_then(|v| u32::try_from(v).ok()),
        duration_ms: u64::try_from(duration_ms_i64.max(0)).unwrap_or(0),
        year: year.and_then(|v| u32::try_from(v).ok()),
        genre,
        artwork: decode_artwork_ref(artwork_kind, artwork_uri),
        codec,
        sample_rate_hz: sample_rate_hz.and_then(|v| u32::try_from(v).ok()),
        bitrate_kbps: bitrate_kbps.and_then(|v| u32::try_from(v).ok()),
        external_url,
        attribution,
        replay_gain_db: replay_gain_db.and_then(|v| i32::try_from(v).ok()),
    })
}

/// Builds a safe FTS5 query string for `tracks_fts` (trigram tokenizer).
///
/// - Multi-word queries where every whitespace-separated token has `>= 3` characters are
///   escaped as space-separated FTS5 literals (`"tok1" "tok2"`) so cross-column terms
///   (e.g. `"alpine nocturne"` spanning title + artist) match accurately.
/// - Queries containing a short token (`< 3` chars, e.g. `"vol. 1"`) are escaped as a
///   single contiguous phrase (`"vol. 1"`) so FTS5 trigram indexes the exact substring.
fn build_fts5_query(trimmed: &str) -> String {
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() > 1 && tokens.iter().all(|t| t.chars().count() >= 3) {
        let mut out = String::with_capacity(trimmed.len() + tokens.len() * 3);
        for (i, tok) in tokens.iter().enumerate() {
            if i > 0 {
                out.push(' ');
            }
            out.push_str(&escape_fts5_phrase(tok));
        }
        out
    } else {
        escape_fts5_phrase(trimmed)
    }
}

fn deserialize_scoped_tracks(
    json_rows: Vec<String>,
    provider: ProviderId,
    account: &AccountId,
) -> StorageResult<Vec<Track>> {
    let mut tracks = Vec::with_capacity(json_rows.len());
    for json in json_rows {
        let track: Track = serde_json::from_str(&json)?;
        if track.id.provider != provider || &track.id.account_scope != account {
            return Err(StorageError::InvalidData(format!(
                "stored track '{}' scope mismatch for ({}, {})",
                track.id.opaque_id,
                provider.as_str(),
                account.as_str()
            )));
        }
        tracks.push(track);
    }
    Ok(tracks)
}

fn escape_fts5_phrase(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len() + 2);
    escaped.push('"');
    for ch in input.chars() {
        if ch == '"' {
            escaped.push('"');
        }
        escaped.push(ch);
    }
    escaped.push('"');
    escaped
}

fn escape_like_pattern(input: &str) -> String {
    let mut pattern = String::with_capacity(input.len() + 2);
    pattern.push('%');
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                pattern.push('\\');
                pattern.push(ch);
            }
            _ => pattern.push(ch),
        }
    }
    pattern.push('%');
    pattern
}

#[cfg(unix)]
fn restrict_sidecar_permissions(db_path: &Path) {
    use std::ffi::OsString;
    use std::os::unix::fs::PermissionsExt;

    for suffix in ["-wal", "-shm"] {
        let mut os: OsString = db_path.as_os_str().to_os_string();
        os.push(suffix);
        let sidecar = std::path::PathBuf::from(os);
        if sidecar.exists() {
            let _ = std::fs::set_permissions(&sidecar, std::fs::Permissions::from_mode(0o600));
        }
    }
}
