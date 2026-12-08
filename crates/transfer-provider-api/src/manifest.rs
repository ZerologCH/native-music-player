//! Rich transfer capability manifest describing exact provider capabilities,
//! required OAuth scopes, quota cost notes, and policy honesty statuses.

use serde::{Deserialize, Serialize};
use transfer_core::ProviderKind;

/// Honest compliance/support classification for a transfer capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityStatus {
    /// Fully supported via documented official API or local format.
    Pass,
    /// Works with material platform, policy, quota, or mode restrictions explicitly documented.
    Partial,
    /// Blocked by platform policy, missing official API, or pending external approval.
    Blocked,
    /// Not yet implemented in this build.
    NotImplemented,
}

/// Direction of a transfer capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Read,
    Write,
    Search,
}

/// Transferable library entity type (strictly metadata — zero audio/video streams!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDataType {
    Playlists,
    PlaylistItems,
    LikedTracks,
    SavedAlbums,
    TakeoutArchive,
    DataPortabilityApi,
}

/// Single capability row inside a [`TransferCapabilityManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityEntry {
    pub direction: TransferDirection,
    pub data_type: TransferDataType,
    pub status: CapabilityStatus,
    #[serde(default)]
    pub required_scopes: Vec<String>,
    pub quota_cost_notes: String,
    pub policy_notes: String,
    #[serde(default)]
    pub limitations: Vec<String>,
}

/// Complete capability and policy-honesty manifest exposed by every [`crate::TransferProvider`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferCapabilityManifest {
    pub provider: ProviderKind,
    pub display_name: String,
    pub api_surface: String,
    #[serde(default)]
    pub policy_references: Vec<String>,
    pub capabilities: Vec<CapabilityEntry>,
    /// Maximum items accepted in a single `add_playlist_items` API request.
    pub max_write_batch_size: usize,
    /// Whether the provider exposes a playlist version/snapshot identifier for concurrency checks.
    pub supports_snapshot_id: bool,
    /// Documented default daily quota units, if applicable (e.g., `Some(10_000)` for YouTube Data API v3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily_quota_units: Option<u64>,
}

impl TransferCapabilityManifest {
    /// Looks up the declared [`CapabilityStatus`] for a `(direction, data_type)` pair,
    /// defaulting to [`CapabilityStatus::NotImplemented`] when absent.
    pub fn status_for(
        &self,
        direction: TransferDirection,
        data_type: TransferDataType,
    ) -> CapabilityStatus {
        self.capabilities
            .iter()
            .find(|c| c.direction == direction && c.data_type == data_type)
            .map(|c| c.status)
            .unwrap_or(CapabilityStatus::NotImplemented)
    }

    /// Returns the full [`CapabilityEntry`] for `(direction, data_type)`, if declared.
    pub fn entry_for(
        &self,
        direction: TransferDirection,
        data_type: TransferDataType,
    ) -> Option<&CapabilityEntry> {
        self.capabilities
            .iter()
            .find(|c| c.direction == direction && c.data_type == data_type)
    }
}
