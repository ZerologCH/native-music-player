//! Core provider trait, pagination structures, error types, and bounded retry utilities.

use std::future::Future;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use nmp_core::{
    AccountStatus, Album, Artist, CapabilitySet, PlaybackSource, Playlist, PolicyGate, ProviderId,
    Track, TrackRef,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default page size when constructing a [`PageRequest`] via [`Default`].
pub const DEFAULT_PAGE_LIMIT: u32 = 50;

/// Default and hard maximum number of retries permitted by [`retry_with_backoff`].
///
/// Bounded to 3 retries (4 total attempts) so provider calls can never enter an infinite retry loop.
pub const MAX_RETRY_ATTEMPTS: u32 = 3;

/// Default initial exponential backoff delay in milliseconds when no `Retry-After` header is present.
pub const DEFAULT_BASE_BACKOFF_MS: u64 = 200;

/// Hard upper bound (in seconds) on a single backoff sleep duration.
pub const MAX_BACKOFF_SECS: u64 = 60;

/// Default deterministic seed for backoff jitter computation.
pub const DEFAULT_JITTER_SEED: u64 = 0x5EED_CAFE_1234_5678;

/// Cursor-based pagination request passed to provider listing and search operations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRequest {
    pub cursor: Option<String>,
    pub limit: u32,
}

impl Default for PageRequest {
    fn default() -> Self {
        Self {
            cursor: None,
            limit: DEFAULT_PAGE_LIMIT,
        }
    }
}

impl PageRequest {
    /// Creates a first-page request with the specified `limit`.
    pub fn new(limit: u32) -> Self {
        Self {
            cursor: None,
            limit,
        }
    }

    /// Creates a paginated request starting from `cursor` with the specified `limit`.
    pub fn with_cursor(cursor: impl Into<String>, limit: u32) -> Self {
        Self {
            cursor: Some(cursor.into()),
            limit,
        }
    }

    /// Returns a clamped positive page size bounded by `max_limit`.
    ///
    /// A requested `limit` of `0` falls back to [`DEFAULT_PAGE_LIMIT`] before clamping.
    pub fn effective_limit(&self, max_limit: u32) -> u32 {
        let cap = max_limit.max(1);
        let requested = if self.limit == 0 {
            DEFAULT_PAGE_LIMIT
        } else {
            self.limit
        };
        requested.min(cap)
    }
}

/// Paginated response envelope returned by provider listing endpoints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
    pub total: Option<u64>,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next_cursor: None,
            total: None,
        }
    }
}

impl<T> Page<T> {
    /// Returns an empty page with `total: Some(0)`.
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            next_cursor: None,
            total: Some(0),
        }
    }

    /// Wraps a complete collection into a single terminal page.
    pub fn from_items(items: Vec<T>) -> Self {
        let total = Some(items.len() as u64);
        Self {
            items,
            next_cursor: None,
            total,
        }
    }

    /// Returns `true` if the page contains no items.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns the number of items in this page.
    pub fn len(&self) -> usize {
        self.items.len()
    }
}

/// Unified search result returned by [`MusicProvider::search`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchResult {
    pub tracks: Page<Track>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    pub playlists: Vec<Playlist>,
}

impl SearchResult {
    /// Returns an empty [`SearchResult`].
    pub fn empty() -> Self {
        Self {
            tracks: Page::empty(),
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
        }
    }
}

/// Error variants produced by [`MusicProvider`] implementations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProviderError {
    #[error("unauthorized: authentication required or expired")]
    Unauthorized,
    #[error("forbidden: insufficient permissions for requested resource")]
    Forbidden,
    #[error("rate limited by upstream provider (retry_after_secs={retry_after_secs:?})")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("network error: {0}")]
    Network(String),
    #[error("upstream HTTP {0}: {1}")]
    Upstream(u16, String),
    #[error("blocked by policy ({adr_ref}): {reason}")]
    Blocked { reason: String, adr_ref: String },
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

impl ProviderError {
    /// Returns `true` if this error represents a transient condition suitable for bounded retry.
    pub fn is_retryable(&self) -> bool {
        match self {
            ProviderError::RateLimited { .. } | ProviderError::Network(_) => true,
            ProviderError::Upstream(status, _) => matches!(*status, 408 | 429 | 500..=599),
            ProviderError::Unauthorized
            | ProviderError::Forbidden
            | ProviderError::Blocked { .. }
            | ProviderError::Unsupported(_)
            | ProviderError::InvalidInput(_) => false,
        }
    }

    /// Extracts an explicit `Retry-After` delay (in seconds), if carried by this error.
    pub fn retry_after_secs(&self) -> Option<u64> {
        match self {
            ProviderError::RateLimited { retry_after_secs } => *retry_after_secs,
            _ => None,
        }
    }
}

/// Core abstraction implemented by every static music provider in `nmp-providers`.
#[async_trait]
pub trait MusicProvider: Send + Sync {
    /// Canonical identifier of this provider.
    fn id(&self) -> ProviderId;

    /// Runtime capability flags and declared [`nmp_core::PlaybackBackend`].
    fn capabilities(&self) -> CapabilitySet;

    /// Compliance policy gate governing search/queue mixing, caching, and DSP.
    fn policy_gate(&self) -> PolicyGate;

    /// Current authentication/connection state for this provider.
    fn account_status(&self) -> AccountStatus;

    /// Searches tracks, albums, artists, and playlists exposed by this provider.
    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError>;

    /// Lists tracks in the user's library for this provider.
    async fn library_tracks(&self, page: PageRequest) -> Result<Page<Track>, ProviderError>;

    /// Lists playlists available from this provider.
    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError>;

    /// Resolves a [`TrackRef`] into a concrete, policy-compliant [`PlaybackSource`].
    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError>;

    /// Disconnects the current provider account and clears in-memory session state.
    async fn disconnect(&self) -> Result<(), ProviderError>;
}

/// Configuration for [`retry_with_backoff_config`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryConfig {
    /// Maximum retries after the initial attempt (hard-clamped to [`MAX_RETRY_ATTEMPTS`]).
    pub max_retries: u32,
    /// Base delay for exponential backoff when `Retry-After` is absent.
    pub base_delay: Duration,
    /// Hard upper bound on any single sleep duration.
    pub max_delay: Duration,
    /// Deterministic seed used to derive per-attempt jitter.
    pub jitter_seed: u64,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            max_retries: MAX_RETRY_ATTEMPTS,
            base_delay: Duration::from_millis(DEFAULT_BASE_BACKOFF_MS),
            max_delay: Duration::from_secs(MAX_BACKOFF_SECS),
            jitter_seed: DEFAULT_JITTER_SEED,
        }
    }
}

/// Parses an HTTP `Retry-After` header value (either delta-seconds or an RFC 2822 HTTP-date)
/// into a non-negative delay in seconds.
pub fn parse_retry_after_header(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs);
    }
    if let Ok(parsed_dt) = DateTime::parse_from_rfc2822(trimmed) {
        let delta = parsed_dt.with_timezone(&Utc) - Utc::now();
        return Some(delta.num_seconds().max(0) as u64);
    }
    None
}

/// Computes a deterministic SplitMix64-derived jitter value in `0..=max_jitter_ms`.
fn deterministic_jitter_ms(seed: u64, attempt: u32, max_jitter_ms: u64) -> u64 {
    if max_jitter_ms == 0 {
        return 0;
    }
    let mut z = seed.wrapping_add(
        u64::from(attempt)
            .wrapping_add(1)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let span = max_jitter_ms.saturating_add(1);
    z % span
}

/// Computes the backoff delay for `attempt` (0-indexed retry number), honoring `retry_after_secs`
/// when provided and adding deterministic jitter up to 25% of the base delay, capped at `max_delay`.
pub fn compute_backoff_delay(
    attempt: u32,
    base_delay: Duration,
    max_delay: Duration,
    retry_after_secs: Option<u64>,
    jitter_seed: u64,
) -> Duration {
    let base_ms = if let Some(secs) = retry_after_secs {
        secs.saturating_mul(1_000)
    } else {
        let shift = attempt.min(16);
        let factor = 1u64 << shift;
        let initial_ms = u64::try_from(base_delay.as_millis()).unwrap_or(u64::MAX);
        initial_ms.saturating_mul(factor)
    };

    let max_ms = u64::try_from(max_delay.as_millis()).unwrap_or(u64::MAX);
    let capped_base_ms = base_ms.min(max_ms);
    let jitter_window = capped_base_ms / 4;
    let jitter_ms = deterministic_jitter_ms(jitter_seed, attempt, jitter_window);
    let final_ms = capped_base_ms.saturating_add(jitter_ms).min(max_ms);

    Duration::from_millis(final_ms)
}

/// Executes an async provider operation with bounded exponential backoff (max 3 retries),
/// respecting [`ProviderError::RateLimited::retry_after_secs`] and deterministic jitter.
///
/// Non-retryable errors (such as `Unauthorized`, `Forbidden`, `Blocked`, `Unsupported`,
/// and `InvalidInput`) are returned immediately without retrying.
pub async fn retry_with_backoff<T, F, Fut>(operation: F) -> Result<T, ProviderError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ProviderError>>,
{
    retry_with_backoff_config(RetryConfig::default(), operation).await
}

/// Executes an async provider operation using a custom [`RetryConfig`].
///
/// Regardless of `config.max_retries`, retries are strictly capped at [`MAX_RETRY_ATTEMPTS`] (3)
/// so infinite retry loops are structurally impossible.
pub async fn retry_with_backoff_config<T, F, Fut>(
    config: RetryConfig,
    mut operation: F,
) -> Result<T, ProviderError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, ProviderError>>,
{
    let max_retries = config.max_retries.min(MAX_RETRY_ATTEMPTS);

    for attempt in 0..=max_retries {
        match operation().await {
            Ok(value) => return Ok(value),
            Err(err) => {
                if attempt == max_retries || !err.is_retryable() {
                    return Err(err);
                }
                let delay = compute_backoff_delay(
                    attempt,
                    config.base_delay,
                    config.max_delay,
                    err.retry_after_secs(),
                    config.jitter_seed,
                );
                tracing::warn!(
                    attempt = attempt + 1,
                    max_retries,
                    delay_ms = delay.as_millis() as u64,
                    retry_after_secs = ?err.retry_after_secs(),
                    error = %err,
                    "transient provider failure; backing off before retry"
                );
                if !delay.is_zero() {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }

    unreachable!("loop always returns on attempt == max_retries")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn page_request_default_has_limit_50() {
        let req = PageRequest::default();
        assert_eq!(req.cursor, None);
        assert_eq!(req.limit, 50);
        assert_eq!(req.effective_limit(100), 50);
        assert_eq!(req.effective_limit(25), 25);
        assert_eq!(PageRequest::new(0).effective_limit(100), 50);
    }

    #[test]
    fn parse_retry_after_handles_seconds_and_invalid_input() {
        assert_eq!(parse_retry_after_header("12"), Some(12));
        assert_eq!(parse_retry_after_header(" 0 "), Some(0));
        assert_eq!(parse_retry_after_header(""), None);
        assert_eq!(parse_retry_after_header("not-a-header"), None);
    }

    #[test]
    fn compute_backoff_delay_is_deterministic_and_respects_retry_after() {
        let base = Duration::from_millis(200);
        let max = Duration::from_secs(60);

        let d0_a = compute_backoff_delay(0, base, max, None, DEFAULT_JITTER_SEED);
        let d0_b = compute_backoff_delay(0, base, max, None, DEFAULT_JITTER_SEED);
        assert_eq!(d0_a, d0_b);
        assert!(d0_a >= Duration::from_millis(200));
        assert!(d0_a <= Duration::from_millis(250));

        let d1 = compute_backoff_delay(1, base, max, None, DEFAULT_JITTER_SEED);
        assert!(d1 >= Duration::from_millis(400));
        assert!(d1 <= Duration::from_millis(500));

        // Retry-After is honored (>= Retry-After) and bounded by max_delay.
        let ra = compute_backoff_delay(0, base, max, Some(5), DEFAULT_JITTER_SEED);
        assert!(ra >= Duration::from_secs(5));
        assert!(ra <= Duration::from_millis(6_250));

        let extreme = compute_backoff_delay(0, base, max, Some(999_999), DEFAULT_JITTER_SEED);
        assert_eq!(extreme, max);
    }

    #[tokio::test]
    async fn retry_caps_at_three_retries_even_if_config_requests_more() {
        let attempts = AtomicU32::new(0);
        let config = RetryConfig {
            max_retries: 99,
            base_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
            jitter_seed: DEFAULT_JITTER_SEED,
        };

        let result: Result<(), ProviderError> = retry_with_backoff_config(config, || {
            attempts.fetch_add(1, Ordering::SeqCst);
            async { Err(ProviderError::Network("timeout".to_string())) }
        })
        .await;

        assert!(matches!(result, Err(ProviderError::Network(_))));
        // 1 initial attempt + MAX_RETRY_ATTEMPTS (3) retries = 4 total executions.
        assert_eq!(attempts.load(Ordering::SeqCst), 1 + MAX_RETRY_ATTEMPTS);
    }

    #[tokio::test]
    async fn retry_does_not_retry_non_retryable_errors() {
        let non_retryable = [
            ProviderError::Unauthorized,
            ProviderError::Forbidden,
            ProviderError::Blocked {
                reason: "policy".to_string(),
                adr_ref: "docs/adr/ADR-005-youtube-music-blocked.md".to_string(),
            },
            ProviderError::Unsupported("not supported".to_string()),
            ProviderError::InvalidInput("bad query".to_string()),
            ProviderError::Upstream(404, "not found".to_string()),
        ];

        for expected_err in non_retryable {
            let attempts = AtomicU32::new(0);
            let err_clone = expected_err.clone();
            let config = RetryConfig {
                max_retries: MAX_RETRY_ATTEMPTS,
                base_delay: Duration::ZERO,
                max_delay: Duration::ZERO,
                jitter_seed: DEFAULT_JITTER_SEED,
            };

            let result: Result<(), ProviderError> = retry_with_backoff_config(config, || {
                attempts.fetch_add(1, Ordering::SeqCst);
                let err = err_clone.clone();
                async move { Err(err) }
            })
            .await;

            assert_eq!(result, Err(expected_err));
            assert_eq!(attempts.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn retry_succeeds_after_transient_rate_limit() {
        let attempts = AtomicU32::new(0);
        let config = RetryConfig {
            max_retries: MAX_RETRY_ATTEMPTS,
            base_delay: Duration::ZERO,
            max_delay: Duration::from_secs(1),
            jitter_seed: DEFAULT_JITTER_SEED,
        };

        let result = retry_with_backoff_config(config, || {
            let n = attempts.fetch_add(1, Ordering::SeqCst);
            async move {
                if n < 2 {
                    Err(ProviderError::RateLimited {
                        retry_after_secs: Some(0),
                    })
                } else {
                    Ok("recovered")
                }
            }
        })
        .await;

        assert_eq!(result, Ok("recovered"));
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }
}
