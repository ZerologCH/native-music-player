//! Transactional SQLite schema migrations for `nmp-storage`.
//!
//! All provider/account data is strictly partitioned by `(provider_id, account_id)`.
//! The `accounts` table stores display metadata and connection state only — it NEVER
//! stores passwords, API keys, or OAuth tokens (those belong exclusively in `nmp-auth`).

use std::collections::HashSet;

use chrono::Utc;
use rusqlite::{params, Connection};

use crate::{StorageError, StorageResult};

/// A single versioned, transactional SQLite schema migration.
#[derive(Clone, Copy, Debug)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

/// Ordered list of schema migrations applied to the player database.
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "initial_partitioned_schema",
    sql: r#"
-- Account metadata only. NEVER stores passwords or OAuth tokens.
CREATE TABLE IF NOT EXISTS accounts (
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    display_name TEXT NOT NULL,
    status_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (provider_id, account_id)
);

-- Strictly partitioned track catalog keyed by (provider_id, account_id, opaque_id).
CREATE TABLE IF NOT EXISTS tracks (
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    opaque_id TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    duration_ms INTEGER NOT NULL,
    metadata_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (provider_id, account_id, opaque_id)
);

-- Covering index for fast 10k+ track search strictly within one (provider_id, account_id).
CREATE INDEX IF NOT EXISTS idx_tracks_search
    ON tracks (provider_id, account_id, title, artist, album);

-- Strictly partitioned playlists.
CREATE TABLE IF NOT EXISTS playlists (
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    opaque_id TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    owner TEXT,
    editable INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (provider_id, account_id, opaque_id)
);

CREATE INDEX IF NOT EXISTS idx_playlists_scope
    ON playlists (provider_id, account_id, name);

-- Ordered track entries belonging to a playlist within the same (provider_id, account_id).
CREATE TABLE IF NOT EXISTS playlist_tracks (
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    playlist_id TEXT NOT NULL,
    position INTEGER NOT NULL,
    track_opaque_id TEXT NOT NULL,
    PRIMARY KEY (provider_id, account_id, playlist_id, position),
    FOREIGN KEY (provider_id, account_id, playlist_id)
        REFERENCES playlists (provider_id, account_id, opaque_id)
        ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_playlist_tracks_track
    ON playlist_tracks (provider_id, account_id, track_opaque_id);

-- Policy-governed artwork cache partitioned by (provider_id, account_id).
CREATE TABLE IF NOT EXISTS cover_cache (
    cache_key TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    mime_type TEXT NOT NULL,
    bytes BLOB NOT NULL,
    size_bytes INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    last_accessed_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_cover_cache_scope
    ON cover_cache (provider_id, account_id);

CREATE INDEX IF NOT EXISTS idx_cover_cache_lru
    ON cover_cache (last_accessed_at ASC);

CREATE INDEX IF NOT EXISTS idx_cover_cache_expiry
    ON cover_cache (expires_at ASC);

-- Application preferences key-value JSON store.
CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- Singleton persisted playback session (id = 1). Never triggers autoplay on restart.
CREATE TABLE IF NOT EXISTS playback_session (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    session_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
"#,
},
Migration {
    version: 2,
    name: "tracks_fts5_trigram_search",
    sql: r#"
-- External-content FTS5 trigram index over columnar track search fields (`title`, `artist`, `album`).
-- Keeps zero duplicate text copies and stays transactionally synced on insert/update/delete.
CREATE VIRTUAL TABLE IF NOT EXISTS tracks_fts USING fts5(
    title,
    artist,
    album,
    content='tracks',
    content_rowid='rowid',
    tokenize='trigram'
);

CREATE TRIGGER IF NOT EXISTS tracks_fts_ai AFTER INSERT ON tracks BEGIN
    INSERT INTO tracks_fts(rowid, title, artist, album)
    VALUES (new.rowid, new.title, new.artist, new.album);
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_ad AFTER DELETE ON tracks BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album)
    VALUES ('delete', old.rowid, old.title, old.artist, old.album);
END;

CREATE TRIGGER IF NOT EXISTS tracks_fts_au AFTER UPDATE ON tracks BEGIN
    INSERT INTO tracks_fts(tracks_fts, rowid, title, artist, album)
    VALUES ('delete', old.rowid, old.title, old.artist, old.album);
    INSERT INTO tracks_fts(rowid, title, artist, album)
    VALUES (new.rowid, new.title, new.artist, new.album);
END;

-- Backfill any pre-existing rows from v1 databases into the FTS5 index idempotently.
INSERT INTO tracks_fts(tracks_fts) VALUES ('rebuild');
"#,
}];

/// Configures required SQLite connection pragmas (WAL mode, foreign keys, busy timeout).
///
/// Must be called outside any transaction because SQLite ignores `PRAGMA foreign_keys`
/// inside an active transaction.
pub fn configure_connection(conn: &Connection) -> StorageResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

/// Applies all pending schema migrations transactionally and idempotently.
///
/// Returns the number of newly applied migrations.
pub fn run_migrations(conn: &mut Connection) -> StorageResult<usize> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             version INTEGER PRIMARY KEY,
             name TEXT NOT NULL,
             applied_at INTEGER NOT NULL
         );",
    )?;

    let applied = load_applied_versions(conn)?;
    let mut newly_applied = 0usize;

    for migration in MIGRATIONS {
        if applied.contains(&migration.version) {
            continue;
        }

        let now = Utc::now().timestamp();
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)
            .map_err(|err| StorageError::MigrationFailed {
                version: migration.version,
                message: err.to_string(),
            })?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            params![migration.version, migration.name, now],
        )
        .map_err(|err| StorageError::MigrationFailed {
            version: migration.version,
            message: err.to_string(),
        })?;
        tx.commit()?;

        tracing::info!(
            version = migration.version,
            name = migration.name,
            "applied SQLite schema migration"
        );
        newly_applied += 1;
    }

    Ok(newly_applied)
}

/// Returns the highest applied migration version, or `0` if none have been applied.
pub fn current_schema_version(conn: &Connection) -> StorageResult<i64> {
    let version: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    Ok(version)
}

fn load_applied_versions(conn: &Connection) -> StorageResult<HashSet<i64>> {
    let mut stmt = conn.prepare("SELECT version FROM schema_migrations")?;
    let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
    let mut versions = HashSet::new();
    for row in rows {
        versions.insert(row?);
    }
    Ok(versions)
}
