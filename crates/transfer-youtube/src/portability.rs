//! YouTube / Google Data Portability API / Google Takeout capability manifest
//! and explicit Liked Songs fallback opt-in contract.
//!
//! # Honesty & Separation Guarantees
//! - Clearly separates **YouTube Data API v3** (`playlists`, `playlistItems`, `search`, `videos`),
//!   **Google Data Portability API** (`Blocked` — requires Google Verification & regional eligibility),
//!   and **Google Takeout** (`Pass` — local offline metadata archive import via `transfer-formats`).
//! - Marks direct **YouTube Music Liked Songs** and **Saved Albums** writes as **`Blocked`**
//!   because Google provides no official public YouTube Music library write API.
//! - NEVER silently creates a fake playlist claiming to be Liked Songs; only offers an explicit
//!   opt-in labelled fallback playlist requiring `user_confirmed: true`.

use serde::{Deserialize, Serialize};
use transfer_core::ProviderKind;
use transfer_provider_api::{
    CapabilityEntry, CapabilityStatus, ProviderApiError, TransferCapabilityManifest,
    TransferDataType, TransferDirection,
};

use crate::quota::DEFAULT_DAILY_QUOTA_UNITS;

/// Official YouTube Data API v3 base URL.
pub const YOUTUBE_DATA_API_BASE_URL: &str = "https://www.googleapis.com/youtube/v3";

/// Official YouTube Music canonical web base URL.
pub const YOUTUBE_MUSIC_WEB_BASE_URL: &str = "https://music.youtube.com";

/// Official Google Data Portability API documentation URL.
pub const GOOGLE_DATA_PORTABILITY_DOCS_URL: &str =
    "https://developers.google.com/data-portability";

/// Explicit transparent prefix prepended to opt-in Liked Songs fallback playlists.
pub const LIKED_FALLBACK_LABEL_PREFIX: &str = "[Imported Fallback - Not Native Liked Songs]";

/// Explicit opt-in request required to create a transparently labelled fallback playlist
/// in place of unsupported native YouTube Music Liked Songs writes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LikedFallbackOptIn {
    /// MUST be explicitly `true` — refuses if caller has not obtained user confirmation.
    pub user_confirmed: bool,
    /// Custom base name appended after [`LIKED_FALLBACK_LABEL_PREFIX`].
    pub base_playlist_name: String,
    /// Optional additional description note (always paired with transparency disclosure).
    pub extra_description: Option<String>,
}

impl LikedFallbackOptIn {
    /// Validates explicit user confirmation and returns the transparently labelled
    /// `(playlist_title, playlist_description)`.
    pub fn build_labelled_playlist_meta(&self) -> Result<(String, String), ProviderApiError> {
        if !self.user_confirmed {
            return Err(ProviderApiError::Blocked {
                reason: "Creating a fallback playlist for YouTube Music Liked Songs requires \
                    explicit user confirmation (user_confirmed = true); ZeroLog Music never \
                    silently creates a fake playlist claiming to be native Liked Songs."
                    .to_string(),
                policy_ref: "ZeroLog Honesty & YouTube API Platform Limits".to_string(),
            });
        }
        let clean_name = self.base_playlist_name.trim();
        let name = if clean_name.is_empty() {
            LIKED_FALLBACK_LABEL_PREFIX.to_string()
        } else {
            format!("{LIKED_FALLBACK_LABEL_PREFIX} {clean_name}")
        };
        let mut desc = "Created via explicit user opt-in because Google/YouTube does not expose \
            an official public API to write directly to YouTube Music Liked Songs or Saved Albums."
            .to_string();
        if let Some(extra) = &self.extra_description {
            let trimmed = extra.trim();
            if !trimmed.is_empty() {
                desc.push(' ');
                desc.push_str(trimmed);
            }
        }
        Ok((name, desc))
    }
}

/// Builds the honest [`TransferCapabilityManifest`] explicitly separating YouTube Data API v3,
/// Google Data Portability API, Google Takeout local import, and blocked Liked Songs / Albums writes.
pub fn youtube_capability_manifest(daily_quota_units: Option<u64>) -> TransferCapabilityManifest {
    let quota = daily_quota_units.unwrap_or(DEFAULT_DAILY_QUOTA_UNITS);
    TransferCapabilityManifest {
        provider: ProviderKind::YouTubeMusic,
        display_name: "YouTube / YouTube Music (Data API v3 + Local Takeout)".to_string(),
        api_surface: "YouTube Data API v3 (/playlists, /playlistItems, /search, /videos); \
            Google Takeout local parser; Data Portability API explicitly separated"
            .to_string(),
        policy_references: vec![
            "https://developers.google.com/youtube/terms/api-services-terms-of-service".to_string(),
            "https://developers.google.com/youtube/terms/developer-policies".to_string(),
            "https://developers.google.com/youtube/v3/determine_quota_cost".to_string(),
            GOOGLE_DATA_PORTABILITY_DOCS_URL.to_string(),
        ],
        capabilities: vec![
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::Playlists,
                status: CapabilityStatus::Pass,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube.readonly".to_string()],
                quota_cost_notes: "1 quota unit per playlists.list page (maxResults=50).".to_string(),
                policy_notes: "Official YouTube Data API v3 metadata read only; zero stream extraction.".to_string(),
                limitations: vec![],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::PlaylistItems,
                status: CapabilityStatus::Pass,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube.readonly".to_string()],
                quota_cost_notes: "1 quota unit per playlistItems.list page (maxResults=50).".to_string(),
                policy_notes: "Official YouTube Data API v3 metadata read only.".to_string(),
                limitations: vec![],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::LikedTracks,
                status: CapabilityStatus::Partial,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube.readonly".to_string()],
                quota_cost_notes: "1 quota unit per page via special 'LL' liked-videos playlist (or 0 units via local Google Takeout).".to_string(),
                policy_notes: "Reads liked videos via official Data API v3 or Google Takeout; includes non-music liked videos if present.".to_string(),
                limitations: vec![
                    "YouTube's 'LL' playlist mixes YouTube Music liked songs with general YouTube liked videos.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Search,
                data_type: TransferDataType::PlaylistItems,
                status: CapabilityStatus::Partial,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube.readonly".to_string()],
                quota_cost_notes: format!(
                    "100 quota units per search.list call (~{} searches/day on {quota} units/day quota).",
                    quota / 100
                ),
                policy_notes: "Official YouTube Data API v3 search (videoCategoryId=10 for Music).".to_string(),
                limitations: vec![
                    "High quota cost (100 units/query) requires multi-day resumable checkpointing for large libraries.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::Playlists,
                status: CapabilityStatus::Partial,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube".to_string()],
                quota_cost_notes: "50 quota units per playlists.insert (creates private playlist by default).".to_string(),
                policy_notes: "Official YouTube Data API v3 write; never extracts audio/video streams.".to_string(),
                limitations: vec![
                    "Subject to strict daily project quota; requires multi-day checkpointing for large imports.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::PlaylistItems,
                status: CapabilityStatus::Partial,
                required_scopes: vec!["https://www.googleapis.com/auth/youtube".to_string()],
                quota_cost_notes: format!(
                    "50 quota units per playlistItems.insert (1 item/request; max ~{} inserts/day on {quota} units/day quota; NEVER promises 10,000 tracks in 1 day).",
                    quota / 50
                ),
                policy_notes: "Official YouTube Data API v3 write; pauses cleanly in AwaitingQuota on quotaExceeded.".to_string(),
                limitations: vec![
                    "No batch insert API exists; each track costs 50 quota units.".to_string(),
                    "10,000 tracks requires >= 50 days on default 10,000 units/day quota without quota increase.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::LikedTracks,
                status: CapabilityStatus::Blocked,
                required_scopes: vec![],
                quota_cost_notes: "Blocked (no official public YouTube Music Liked Songs write API).".to_string(),
                policy_notes: "BLOCKED: Google provides no official public third-party API to write YouTube Music Liked Songs. Never silently creates a fake playlist; explicit opt-in labelled fallback playlist only.".to_string(),
                limitations: vec![
                    "Direct YouTube Music Liked Songs writes are unsupported by Google's public API.".to_string(),
                    "Optional user-confirmed fallback creates a transparently labelled private playlist.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::SavedAlbums,
                status: CapabilityStatus::Blocked,
                required_scopes: vec![],
                quota_cost_notes: "Blocked (no official public YouTube Music Saved Albums write API).".to_string(),
                policy_notes: "BLOCKED: Google provides no official public API for YouTube Music Saved Albums writes.".to_string(),
                limitations: vec![
                    "Direct YouTube Music Saved Albums writes are unsupported by Google's public API.".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::TakeoutArchive,
                status: CapabilityStatus::Pass,
                required_scopes: vec![],
                quota_cost_notes: "0 API quota units (parsed locally via transfer-formats::takeout).".to_string(),
                policy_notes: "Metadata-only local archive parsing (zero audio/video extraction).".to_string(),
                limitations: vec![
                    "Takeout playlist CSVs contain Video IDs and may require videos.list hydration (1 unit per 50 IDs).".to_string(),
                ],
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::DataPortabilityApi,
                status: CapabilityStatus::Blocked,
                required_scopes: vec![
                    "https://www.googleapis.com/auth/dataportability.youtube.public_playlists".to_string(),
                    "https://www.googleapis.com/auth/dataportability.youtube.private_playlists".to_string(),
                ],
                quota_cost_notes: "Blocked / Requires Google Verification & Region Check (EEA / eligible jurisdictions).".to_string(),
                policy_notes: "Direct Google Data Portability API requires Google restricted OAuth verification and regional availability verification; use local Google Takeout import today.".to_string(),
                limitations: vec![
                    "Requires Google OAuth verification & restricted scope approval.".to_string(),
                    "Regional availability varies by user jurisdiction (e.g., EEA/DMA regions).".to_string(),
                ],
            },
        ],
        max_write_batch_size: 1, // YouTube Data API v3 inserts 1 item per request (50 units)
        supports_snapshot_id: false,
        daily_quota_units: Some(quota),
    }
}
