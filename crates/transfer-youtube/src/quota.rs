//! Explicit YouTube Data API v3 Quota Cost Estimator.
//!
//! Official YouTube Data API v3 unit costs:
//! - Default daily project quota: `10,000` units/day
//! - `playlists.list` / `playlistItems.list` / `videos.list`: `1` unit per request
//! - `playlists.insert`: `50` units per request
//! - `playlistItems.insert`: `50` units per item (no batch insert endpoint exists)
//! - `search.list`: `100` units per request
//!
//! Because inserting a single track costs 50 units (and searching + inserting costs 150 units),
//! a default 10,000-unit daily project quota supports at most ~200 inserts/day (or ~66 search+inserts/day).
//! This estimator surfaces truthful multi-day checkpointing projections to the UI and NEVER
//! promises 10,000 tracks in a single day.

use serde::{Deserialize, Serialize};

/// Standard YouTube Data API v3 default daily quota allocation (units/day).
pub const DEFAULT_DAILY_QUOTA_UNITS: u64 = 10_000;

/// Quota unit cost for `playlists.list`, `playlistItems.list`, and `videos.list`.
pub const COST_LIST_OPERATION: u64 = 1;

/// Quota unit cost for `playlists.insert`.
pub const COST_PLAYLIST_INSERT: u64 = 50;

/// Quota unit cost for `playlistItems.insert` (1 item per HTTP request).
pub const COST_PLAYLIST_ITEM_INSERT: u64 = 50;

/// Quota unit cost for `search.list`.
pub const COST_SEARCH_LIST: u64 = 100;

/// Input parameters for estimating YouTube Data API v3 quota usage for a transfer plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaEstimateRequest {
    pub playlists_to_create: u64,
    pub tracks_to_insert: u64,
    /// Number of tracks that do not already have a known YouTube video ID and need `search.list`.
    pub tracks_requiring_search: u64,
    /// Number of paginated list/read/snapshot/hydration requests (`playlists.list`,
    /// `playlistItems.list`, `videos.list`).
    pub read_and_hydration_pages: u64,
    /// Project daily quota allocation (defaults to [`DEFAULT_DAILY_QUOTA_UNITS`] = 10,000).
    pub daily_quota_limit: u64,
    /// Units reserved for snapshot verification and retries each day (defaults to 200).
    pub daily_safety_reserve: u64,
}

impl Default for QuotaEstimateRequest {
    fn default() -> Self {
        Self {
            playlists_to_create: 1,
            tracks_to_insert: 0,
            tracks_requiring_search: 0,
            read_and_hydration_pages: 1,
            daily_quota_limit: DEFAULT_DAILY_QUOTA_UNITS,
            daily_safety_reserve: 200,
        }
    }
}

/// Itemized quota cost breakdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaBreakdown {
    pub read_units: u64,
    pub search_units: u64,
    pub playlist_create_units: u64,
    pub item_insert_units: u64,
}

/// Truthful quota projection returned to callers and UI surfaces.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaEstimate {
    pub total_units: u64,
    pub breakdown: QuotaBreakdown,
    pub daily_quota_limit: u64,
    pub usable_daily_units: u64,
    /// Ceiling number of daily quota windows required (`>= 1` whenever `total_units > 0`).
    pub estimated_days: u64,
    /// Maximum tracks insertable per day when video IDs are already known (`50` units/track).
    pub max_tracks_per_day_insert_only: u64,
    /// Maximum tracks searchable + insertable per day (`150` units/track).
    pub max_tracks_per_day_with_search: u64,
    pub requires_multi_day_checkpointing: bool,
    pub honest_user_summary: String,
}

/// Computes an exact, conservative YouTube Data API v3 quota cost and multi-day estimate.
pub fn estimate_quota_cost(req: &QuotaEstimateRequest) -> QuotaEstimate {
    let read_units = req
        .read_and_hydration_pages
        .saturating_mul(COST_LIST_OPERATION);
    let search_units = req.tracks_requiring_search.saturating_mul(COST_SEARCH_LIST);
    let playlist_create_units = req
        .playlists_to_create
        .saturating_mul(COST_PLAYLIST_INSERT);
    let item_insert_units = req
        .tracks_to_insert
        .saturating_mul(COST_PLAYLIST_ITEM_INSERT);

    let total_units = read_units
        .saturating_add(search_units)
        .saturating_add(playlist_create_units)
        .saturating_add(item_insert_units);

    let daily_limit = req.daily_quota_limit.max(1);
    let usable_daily = daily_limit
        .saturating_sub(req.daily_safety_reserve.min(daily_limit.saturating_sub(1)))
        .max(1);

    let estimated_days = if total_units == 0 {
        0
    } else {
        total_units.div_ceil(usable_daily)
    };

    let max_tracks_per_day_insert_only = usable_daily / COST_PLAYLIST_ITEM_INSERT;
    let max_tracks_per_day_with_search =
        usable_daily / (COST_SEARCH_LIST + COST_PLAYLIST_ITEM_INSERT);
    let requires_multi_day_checkpointing = estimated_days > 1;

    let honest_user_summary = if total_units == 0 {
        "No YouTube Data API v3 quota units required.".to_string()
    } else if requires_multi_day_checkpointing {
        format!(
            "Estimated {total_units} YouTube Data API v3 quota units across ~{estimated_days} \
             day(s) at {usable_daily} usable units/day (insert=50 units/track, search=100 units/track; \
             up to ~{max_tracks_per_day_insert_only} inserts/day without search or \
             ~{max_tracks_per_day_with_search} tracks/day with search). Automatic multi-day \
             resumable checkpointing will pause cleanly on quota exhaustion."
        )
    } else {
        format!(
            "Estimated {total_units} YouTube Data API v3 quota units (fits within 1 daily window \
             of {usable_daily} usable units/day)."
        )
    };

    QuotaEstimate {
        total_units,
        breakdown: QuotaBreakdown {
            read_units,
            search_units,
            playlist_create_units,
            item_insert_units,
        },
        daily_quota_limit: daily_limit,
        usable_daily_units: usable_daily,
        estimated_days,
        max_tracks_per_day_insert_only,
        max_tracks_per_day_with_search,
        requires_multi_day_checkpointing,
        honest_user_summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_thousand_tracks_honestly_requires_multi_day_checkpointing() {
        // Insert-only (IDs already known, e.g. from Takeout): 10,000 * 50 = 500,000 units!
        let insert_only = estimate_quota_cost(&QuotaEstimateRequest {
            playlists_to_create: 1,
            tracks_to_insert: 10_000,
            tracks_requiring_search: 0,
            read_and_hydration_pages: 200,
            daily_quota_limit: DEFAULT_DAILY_QUOTA_UNITS,
            daily_safety_reserve: 200,
        });
        assert_eq!(insert_only.breakdown.item_insert_units, 500_000);
        assert!(insert_only.requires_multi_day_checkpointing);
        assert!(
            insert_only.estimated_days >= 50,
            "10,000 inserts on 10,000/day quota MUST take >= 50 days, got {}",
            insert_only.estimated_days
        );
        assert!(insert_only.max_tracks_per_day_insert_only <= 200);

        // Search + insert (e.g. Spotify -> YouTube): 10,000 * 150 = 1,500,000 units!
        let with_search = estimate_quota_cost(&QuotaEstimateRequest {
            playlists_to_create: 1,
            tracks_to_insert: 10_000,
            tracks_requiring_search: 10_000,
            read_and_hydration_pages: 10,
            daily_quota_limit: DEFAULT_DAILY_QUOTA_UNITS,
            daily_safety_reserve: 200,
        });
        assert_eq!(with_search.breakdown.search_units, 1_000_000);
        assert!(with_search.estimated_days >= 150);
        assert!(with_search.max_tracks_per_day_with_search <= 66);
        assert!(with_search.honest_user_summary.contains("multi-day"));
    }

    #[test]
    fn small_playlist_fits_in_single_day() {
        let small = estimate_quota_cost(&QuotaEstimateRequest {
            playlists_to_create: 1,
            tracks_to_insert: 25,
            tracks_requiring_search: 25,
            read_and_hydration_pages: 2,
            ..Default::default()
        });
        assert_eq!(small.total_units, 2 + 2500 + 50 + 1250);
        assert_eq!(small.estimated_days, 1);
        assert!(!small.requires_multi_day_checkpointing);
    }
}
