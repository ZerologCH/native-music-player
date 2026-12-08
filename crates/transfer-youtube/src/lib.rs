//! `transfer-youtube`: transfer-only YouTube Data API v3 adapter explicitly separating
//! YouTube Data API v3 (with truthful quota cost estimator), Google Data Portability API
//! (blocked pending Google Verification & regional check), Google Takeout (local), and
//! blocked YouTube Music Liked Songs / Saved Albums direct writes.

pub mod api;
pub mod portability;
pub mod quota;

pub use api::{
    parse_iso8601_duration_ms, validate_youtube_playlist_id, validate_youtube_video_id,
    YouTubeTokenRefresher, YouTubeTransferAdapter, YouTubeTransferConfig, YOUTUBE_MAX_RESULTS,
};
pub use portability::{
    youtube_capability_manifest, LikedFallbackOptIn, GOOGLE_DATA_PORTABILITY_DOCS_URL,
    LIKED_FALLBACK_LABEL_PREFIX, YOUTUBE_DATA_API_BASE_URL, YOUTUBE_MUSIC_WEB_BASE_URL,
};
pub use quota::{
    estimate_quota_cost, QuotaBreakdown, QuotaEstimate, QuotaEstimateRequest,
    COST_LIST_OPERATION, COST_PLAYLIST_INSERT, COST_PLAYLIST_ITEM_INSERT, COST_SEARCH_LIST,
    DEFAULT_DAILY_QUOTA_UNITS,
};
