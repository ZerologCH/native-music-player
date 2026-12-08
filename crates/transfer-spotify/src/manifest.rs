//! Spotify Web API transfer capability manifest and policy honesty declarations.
//!
//! Explicitly encodes Spotify Developer Policy III.5, III.9, III.11, February 2026 Web API
//! endpoint updates, and Development Mode (5-user) vs Extended Quota Mode (250k MAU) limits.

use serde::{Deserialize, Serialize};
use transfer_core::ProviderKind;
use transfer_provider_api::{
    CapabilityEntry, CapabilityStatus, TransferCapabilityManifest, TransferDataType,
    TransferDirection,
};

/// Official Spotify Web API v1 base URL.
pub const SPOTIFY_API_BASE_URL: &str = "https://api.spotify.com/v1";

/// Official Spotify public web base URL for canonical track/playlist references.
pub const SPOTIFY_OPEN_BASE_URL: &str = "https://open.spotify.com";

/// Official Spotify Developer Policy reference URL.
pub const SPOTIFY_POLICY_URL: &str = "https://developer.spotify.com/policy";

/// Official Spotify Web API changelog reference (February 2026 updates).
pub const SPOTIFY_FEB_2026_MIGRATION_NOTE: &str = "Aligned to February 2026 Spotify Web API \
    changes: uses /v1/playlists/{id}/items (not deprecated /tracks), /v1/me/playlists (not \
    deprecated /users/{id}/playlists), /v1/me/library, and search limit caps.";

/// Maximum items per read page on Spotify Web API.
pub const SPOTIFY_READ_PAGE_LIMIT: usize = 50;

/// Maximum track URIs accepted per `POST /v1/playlists/{playlist_id}/items` write batch.
pub const SPOTIFY_MAX_WRITE_BATCH: usize = 100;

/// Default maximum search limit aligned to February 2026 Development Mode caps (`1..=10`).
pub const SPOTIFY_DEV_MODE_SEARCH_LIMIT: usize = 10;

/// Deployment/compliance profile governing honest capability reporting for Spotify transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpotifyQuotaMode {
    /// Default Spotify Developer Dashboard mode: capped at 5 allowlisted users, requires
    /// Premium owner account, search limit <= 10, no general public distribution.
    #[default]
    DevelopmentMode,
    /// Spotify-approved Extended Quota Mode (requires commercial entity eligibility,
    /// >= 250k MAU threshold for commercial review, and explicit written policy clearance).
    ExtendedQuotaApproved,
    /// Unapproved multi-service commercial transfer distribution (Policy III.5 / III.9 gate).
    PolicyBlockedMultiService,
}

/// Builds the honest, auditable [`TransferCapabilityManifest`] for Spotify transfer operations.
pub fn spotify_capability_manifest(mode: SpotifyQuotaMode) -> TransferCapabilityManifest {
    let base_status = match mode {
        SpotifyQuotaMode::DevelopmentMode => CapabilityStatus::Partial,
        SpotifyQuotaMode::ExtendedQuotaApproved => CapabilityStatus::Pass,
        SpotifyQuotaMode::PolicyBlockedMultiService => CapabilityStatus::Blocked,
    };

    let shared_limitations = match mode {
        SpotifyQuotaMode::DevelopmentMode => vec![
            "Spotify Development Mode is restricted to at most 5 allowlisted users and requires a Premium developer account.".to_string(),
            "Public multi-user distribution requires Spotify Extended Quota approval (250k MAU / commercial entity criteria).".to_string(),
            "Spotify Developer Policy III.5 (multi-service integration), III.9 (transferring/scraping Spotify data), and III.11 (core UX replication) govern production distribution.".to_string(),
            "February 2026 API: search limit capped at 10; uses /v1/playlists/{id}/items and /v1/me/library.".to_string(),
        ],
        SpotifyQuotaMode::ExtendedQuotaApproved => vec![
            "Subject to ongoing Spotify Developer Policy III.5, III.9, and III.11 compliance.".to_string(),
            "February 2026 API endpoints active (/v1/playlists/{id}/items, /v1/me/playlists, /v1/me/library).".to_string(),
        ],
        SpotifyQuotaMode::PolicyBlockedMultiService => vec![
            "Blocked without prior written Spotify approval under Developer Policy III.5 (no multi-service integration) and III.9 (data transfer restrictions).".to_string(),
            "Development Mode cannot be used for public distribution (5-user limit); Extended Quota requires 250k MAU / Spotify review.".to_string(),
        ],
    };

    let policy_note = "Spotify Developer Policy III.5, III.9, III.11; Dev Mode (5 users) vs Extended Quota (250k MAU). Metadata transfer only — ZERO playback or audio stream extraction.".to_string();

    TransferCapabilityManifest {
        provider: ProviderKind::Spotify,
        display_name: "Spotify Web API (Transfer-Only, Feb 2026)".to_string(),
        api_surface: "Spotify Web API v1 (/v1/me/playlists, /v1/playlists/{id}/items, /v1/me/library, /v1/search)".to_string(),
        policy_references: vec![
            SPOTIFY_POLICY_URL.to_string(),
            "Spotify Developer Policy Section III.5 (Multi-Service Integration)".to_string(),
            "Spotify Developer Policy Section III.9 (Data Transfer / Scraping Prohibition)".to_string(),
            "Spotify Developer Policy Section III.11 (No Core UX Replication)".to_string(),
            SPOTIFY_FEB_2026_MIGRATION_NOTE.to_string(),
        ],
        capabilities: vec![
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::Playlists,
                status: base_status,
                required_scopes: vec![
                    "playlist-read-private".to_string(),
                    "playlist-read-collaborative".to_string(),
                ],
                quota_cost_notes: "Rolling 30s rate window; 50 playlists per page; honors 429 Retry-After.".to_string(),
                policy_notes: policy_note.clone(),
                limitations: shared_limitations.clone(),
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::PlaylistItems,
                status: base_status,
                required_scopes: vec![
                    "playlist-read-private".to_string(),
                    "playlist-read-collaborative".to_string(),
                ],
                quota_cost_notes: "GET /v1/playlists/{id}/items?limit=50 (Feb 2026 endpoint).".to_string(),
                policy_notes: policy_note.clone(),
                limitations: shared_limitations.clone(),
            },
            CapabilityEntry {
                direction: TransferDirection::Read,
                data_type: TransferDataType::LikedTracks,
                status: base_status,
                required_scopes: vec!["user-library-read".to_string()],
                quota_cost_notes: "GET /v1/me/library?type=track&limit=50 (Feb 2026 library endpoint).".to_string(),
                policy_notes: policy_note.clone(),
                limitations: shared_limitations.clone(),
            },
            CapabilityEntry {
                direction: TransferDirection::Search,
                data_type: TransferDataType::PlaylistItems,
                status: base_status,
                required_scopes: vec![],
                quota_cost_notes: "GET /v1/search?type=track (limit capped at 10 in Feb 2026 Dev Mode).".to_string(),
                policy_notes: policy_note.clone(),
                limitations: shared_limitations.clone(),
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::Playlists,
                status: base_status,
                required_scopes: vec!["playlist-modify-private".to_string()],
                quota_cost_notes: "POST /v1/me/playlists (creates private playlist by default).".to_string(),
                policy_notes: policy_note.clone(),
                limitations: shared_limitations.clone(),
            },
            CapabilityEntry {
                direction: TransferDirection::Write,
                data_type: TransferDataType::PlaylistItems,
                status: base_status,
                required_scopes: vec!["playlist-modify-private".to_string()],
                quota_cost_notes: "POST /v1/playlists/{id}/items (<= 100 URIs per request; returns snapshot_id).".to_string(),
                policy_notes: policy_note,
                limitations: shared_limitations,
            },
        ],
        max_write_batch_size: SPOTIFY_MAX_WRITE_BATCH,
        supports_snapshot_id: true,
        daily_quota_units: None,
    }
}
