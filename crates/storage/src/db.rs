//! Thread-safe SQLite storage facade for ZeroLog Native Music Player.

use std::path::Path;

use chrono::Utc;
use nmp_core::{AccountId, AccountStatus, Playlist, ProviderId, Track, TrackRef};
use parking_lot::{Mutex, RwLock};
use rusqlite::{params, Connection, OptionalExtension};

use crate::cover_cache::{self, CachedCover, CoverCachePolicy, CoverCacheStats};
use crate::migrations;
use crate::settings::{AppSettings, PlaybackSession};
use crate::{provider_from_str, StorageError, StorageResult};

const APP_SETTINGS_KEY: &str = "app_settings";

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

        #[cfg(unix)]
        if is_new {
            restrict_sidecar_permissions(path);
        }

        Ok(Self {
            conn: Mutex::new(conn),
            cover_policy: RwLock::new(CoverCachePolicy::default()),
        })
    }

    /// Opens an ephemeral in-memory SQLite database with all migrations applied.
    pub fn open_in_memory() -> StorageResult<Self> {
        let mut conn = Connection::open_in_memory()?;
        migrations::configure_connection(&conn)?;
        migrations::run_migrations(&mut conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            cover_policy: RwLock::new(CoverCachePolicy::default()),
        })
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
    pub fn upsert_tracks(&self, tracks: &[Track]) -> StorageResult<usize> {
        if tracks.is_empty() {
            return Ok(0);
        }

        let now = Utc::now().timestamp();
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO tracks (
                     provider_id, account_id, opaque_id, title, artist, album,
                     duration_ms, metadata_json, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(provider_id, account_id, opaque_id) DO UPDATE SET
                     title = excluded.title,
                     artist = excluded.artist,
                     album = excluded.album,
                     duration_ms = excluded.duration_ms,
                     metadata_json = excluded.metadata_json,
                     updated_at = excluded.updated_at",
            )?;

            for track in tracks {
                let metadata_json = serde_json::to_string(track)?;
                let duration_ms = i64::try_from(track.duration_ms).unwrap_or(i64::MAX);
                stmt.execute(params![
                    track.id.provider.as_str(),
                    track.id.account_scope.as_str(),
                    track.id.opaque_id.as_str(),
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_str(),
                    duration_ms,
                    metadata_json,
                    now,
                ])?;
            }
        }

        tx.commit()?;
        Ok(tracks.len())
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
            let mut track_stmt = tx.prepare(
                "INSERT INTO tracks (
                     provider_id, account_id, opaque_id, title, artist, album,
                     duration_ms, metadata_json, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(provider_id, account_id, opaque_id) DO UPDATE SET
                     title = excluded.title,
                     artist = excluded.artist,
                     album = excluded.album,
                     duration_ms = excluded.duration_ms,
                     metadata_json = excluded.metadata_json,
                     updated_at = excluded.updated_at",
            )?;

            for track in &playlist.tracks {
                let metadata_json = serde_json::to_string(track)?;
                let duration_ms = i64::try_from(track.duration_ms).unwrap_or(i64::MAX);
                track_stmt.execute(params![
                    track.id.provider.as_str(),
                    track.id.account_scope.as_str(),
                    track.id.opaque_id.as_str(),
                    track.title.as_str(),
                    track.artist.as_str(),
                    track.album.as_str(),
                    duration_ms,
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
        Ok(())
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
