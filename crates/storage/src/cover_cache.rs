//! Policy-aware SQLite cover artwork cache with per-provider TTL and byte-capped LRU eviction.

use chrono::Utc;
use nmp_core::{AccountId, ProviderId};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{StorageError, StorageResult};

/// Default maximum total size of cached cover artwork (64 MiB).
pub const DEFAULT_COVER_CACHE_MAX_TOTAL_BYTES: usize = 64 * 1024 * 1024;
/// Default maximum size of a single cached cover image (2 MiB).
pub const DEFAULT_COVER_CACHE_MAX_ITEM_BYTES: usize = 2 * 1024 * 1024;
/// Default TTL for cached cover artwork (7 days).
pub const DEFAULT_COVER_CACHE_TTL_SECS: i64 = 7 * 24 * 60 * 60;
/// Maximum TTL cap for commercial streaming provider artwork (24 hours).
const STREAMING_PROVIDER_MAX_TTL_SECS: i64 = 24 * 60 * 60;

/// Retention and size bounds governing the cover artwork cache.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverCachePolicy {
    pub max_total_bytes: usize,
    pub max_item_bytes: usize,
    pub default_ttl_secs: i64,
}

impl Default for CoverCachePolicy {
    fn default() -> Self {
        Self {
            max_total_bytes: DEFAULT_COVER_CACHE_MAX_TOTAL_BYTES,
            max_item_bytes: DEFAULT_COVER_CACHE_MAX_ITEM_BYTES,
            default_ttl_secs: DEFAULT_COVER_CACHE_TTL_SECS,
        }
    }
}

impl CoverCachePolicy {
    /// Returns the effective TTL (in seconds) for artwork belonging to `provider`.
    ///
    /// Commercial streaming providers are capped at 24 hours to stay aligned with
    /// upstream CDN/API artwork expiry norms, while local and self-hosted providers
    /// use `default_ttl_secs`.
    pub fn ttl_for_provider(&self, provider: ProviderId) -> i64 {
        match provider {
            ProviderId::Local | ProviderId::Subsonic | ProviderId::Jellyfin | ProviderId::Plex => {
                self.default_ttl_secs
            }
            ProviderId::Radio | ProviderId::Bandcamp => {
                self.default_ttl_secs.min(DEFAULT_COVER_CACHE_TTL_SECS)
            }
            ProviderId::YouTubeMusic
            | ProviderId::Spotify
            | ProviderId::AppleMusic
            | ProviderId::Tidal
            | ProviderId::SoundCloud
            | ProviderId::Deezer
            | ProviderId::Qobuz
            | ProviderId::AmazonMusic => self.default_ttl_secs.min(STREAMING_PROVIDER_MAX_TTL_SECS),
        }
    }
}

/// A cached cover image entry loaded from SQLite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedCover {
    pub cache_key: String,
    pub provider_id: ProviderId,
    pub account_id: AccountId,
    pub mime_type: String,
    pub bytes: Vec<u8>,
    pub expires_at: i64,
    pub last_accessed_at: i64,
}

/// Current occupancy metrics for the cover cache table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoverCacheStats {
    pub total_bytes: usize,
    pub entry_count: usize,
}

/// Builds a collision-free storage key scoped strictly to `(provider, account)`.
pub fn scoped_cache_key(provider: ProviderId, account: &AccountId, key: &str) -> String {
    format!(
        "{}:{}:{}:{}",
        provider.as_str(),
        account.as_str().len(),
        account.as_str(),
        key
    )
}

/// Inserts or updates a cached cover image using the current wall clock and policy TTL.
pub fn put_cover(
    conn: &mut Connection,
    policy: &CoverCachePolicy,
    provider: ProviderId,
    account: &AccountId,
    cache_key: &str,
    mime_type: &str,
    bytes: &[u8],
) -> StorageResult<()> {
    let now_secs = Utc::now().timestamp();
    let ttl_secs = policy.ttl_for_provider(provider);
    put_cover_at(
        conn, policy, provider, account, cache_key, mime_type, bytes, now_secs, ttl_secs,
    )
}

/// Inserts or updates a cached cover image at an explicit timestamp and TTL.
///
/// Rejects items exceeding `policy.max_item_bytes` or `policy.max_total_bytes`,
/// purges expired entries, and evicts least-recently-used entries until total
/// stored bytes are within `policy.max_total_bytes`.
#[allow(clippy::too_many_arguments)]
pub fn put_cover_at(
    conn: &mut Connection,
    policy: &CoverCachePolicy,
    provider: ProviderId,
    account: &AccountId,
    cache_key: &str,
    mime_type: &str,
    bytes: &[u8],
    now_secs: i64,
    ttl_secs: i64,
) -> StorageResult<()> {
    if cache_key.is_empty() {
        return Err(StorageError::InvalidData(
            "cover cache key must not be empty".to_string(),
        ));
    }

    let effective_max_item = policy.max_item_bytes.min(policy.max_total_bytes);
    if bytes.len() > effective_max_item {
        return Err(StorageError::CoverTooLarge {
            size_bytes: bytes.len(),
            max_item_bytes: effective_max_item,
        });
    }

    let size_bytes = i64::try_from(bytes.len()).map_err(|_| StorageError::CoverTooLarge {
        size_bytes: bytes.len(),
        max_item_bytes: effective_max_item,
    })?;
    let mime = if mime_type.trim().is_empty() {
        "application/octet-stream"
    } else {
        mime_type
    };
    let scoped_key = scoped_cache_key(provider, account, cache_key);
    let expires_at = now_secs.saturating_add(ttl_secs);

    let tx = conn.transaction()?;

    // Reclaim expired items before checking byte budget.
    tx.execute(
        "DELETE FROM cover_cache WHERE expires_at <= ?1",
        params![now_secs],
    )?;

    let accessed_at = next_access_ts(&tx, now_secs)?;

    tx.execute(
        "INSERT INTO cover_cache (
             cache_key, provider_id, account_id, mime_type, bytes, size_bytes, expires_at, last_accessed_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(cache_key) DO UPDATE SET
             provider_id = excluded.provider_id,
             account_id = excluded.account_id,
             mime_type = excluded.mime_type,
             bytes = excluded.bytes,
             size_bytes = excluded.size_bytes,
             expires_at = excluded.expires_at,
             last_accessed_at = excluded.last_accessed_at",
        params![
            &scoped_key,
            provider.as_str(),
            account.as_str(),
            mime,
            bytes,
            size_bytes,
            expires_at,
            accessed_at,
        ],
    )?;

    let total_bytes: i64 = tx.query_row(
        "SELECT COALESCE(SUM(size_bytes), 0) FROM cover_cache",
        [],
        |row| row.get(0),
    )?;
    let max_total = i64::try_from(policy.max_total_bytes).unwrap_or(i64::MAX);

    if total_bytes > max_total {
        let candidates: Vec<(String, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT cache_key, size_bytes
                 FROM cover_cache
                 WHERE cache_key != ?1
                 ORDER BY last_accessed_at ASC",
            )?;
            let rows = stmt.query_map(params![&scoped_key], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };

        let mut remaining_bytes = total_bytes;
        let mut evicted_count = 0usize;
        {
            let mut delete_stmt = tx.prepare("DELETE FROM cover_cache WHERE cache_key = ?1")?;
            for (evict_key, evict_size) in candidates {
                if remaining_bytes <= max_total {
                    break;
                }
                delete_stmt.execute(params![&evict_key])?;
                remaining_bytes = remaining_bytes.saturating_sub(evict_size);
                evicted_count += 1;
            }
        }
        if evicted_count > 0 {
            tracing::debug!(
                evicted_count,
                remaining_bytes,
                max_total,
                "evicted LRU cover cache entries"
            );
        }
    }

    tx.commit()?;
    Ok(())
}

/// Looks up a cached cover image using the current wall clock.
///
/// Expired entries are deleted on access and return `Ok(None)`.
/// Non-expired hits update `last_accessed_at` for LRU tracking.
pub fn get_cover(
    conn: &Connection,
    provider: ProviderId,
    account: &AccountId,
    cache_key: &str,
) -> StorageResult<Option<CachedCover>> {
    get_cover_at(conn, provider, account, cache_key, Utc::now().timestamp())
}

/// Looks up a cached cover image at an explicit Unix epoch timestamp (in seconds).
pub fn get_cover_at(
    conn: &Connection,
    provider: ProviderId,
    account: &AccountId,
    cache_key: &str,
    now_secs: i64,
) -> StorageResult<Option<CachedCover>> {
    let scoped_key = scoped_cache_key(provider, account, cache_key);

    let row = conn
        .query_row(
            "SELECT mime_type, bytes, expires_at, last_accessed_at
             FROM cover_cache
             WHERE cache_key = ?1 AND provider_id = ?2 AND account_id = ?3",
            params![&scoped_key, provider.as_str(), account.as_str()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )
        .optional()?;

    let Some((mime_type, bytes, expires_at, _prev_accessed)) = row else {
        return Ok(None);
    };

    if expires_at <= now_secs {
        conn.execute(
            "DELETE FROM cover_cache WHERE cache_key = ?1",
            params![&scoped_key],
        )?;
        return Ok(None);
    }

    let accessed_at = next_access_ts(conn, now_secs)?;
    conn.execute(
        "UPDATE cover_cache SET last_accessed_at = ?1 WHERE cache_key = ?2",
        params![accessed_at, &scoped_key],
    )?;

    Ok(Some(CachedCover {
        cache_key: cache_key.to_string(),
        provider_id: provider,
        account_id: account.clone(),
        mime_type,
        bytes,
        expires_at,
        last_accessed_at: accessed_at,
    }))
}

/// Deletes all expired cover cache entries using the current wall clock.
///
/// Returns the number of deleted rows.
pub fn purge_expired(conn: &Connection) -> StorageResult<usize> {
    purge_expired_at(conn, Utc::now().timestamp())
}

/// Deletes all cover cache entries whose `expires_at <= now_secs`.
///
/// Returns the number of deleted rows.
pub fn purge_expired_at(conn: &Connection, now_secs: i64) -> StorageResult<usize> {
    let deleted = conn.execute(
        "DELETE FROM cover_cache WHERE expires_at <= ?1",
        params![now_secs],
    )?;
    Ok(deleted)
}

/// Returns total cached bytes and entry count across the cover cache.
pub fn cache_stats(conn: &Connection) -> StorageResult<CoverCacheStats> {
    let (total_bytes, entry_count): (i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(size_bytes), 0), COUNT(*) FROM cover_cache",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(CoverCacheStats {
        total_bytes: usize::try_from(total_bytes.max(0)).unwrap_or(0),
        entry_count: usize::try_from(entry_count.max(0)).unwrap_or(0),
    })
}

/// Computes a strictly monotonic access timestamp so LRU ordering remains deterministic
/// even when multiple operations occur within the same second.
fn next_access_ts(conn: &Connection, now_secs: i64) -> StorageResult<i64> {
    let max_ts: i64 = conn.query_row(
        "SELECT COALESCE(MAX(last_accessed_at), 0) FROM cover_cache",
        [],
        |row| row.get(0),
    )?;
    let now_micros = now_secs.saturating_mul(1_000_000);
    Ok(now_micros.max(max_ts.saturating_add(1)))
}
