//! Strictly transfer-only [`TransferProvider`] trait.
//!
//! # Architectural Isolation Guarantee
//! This trait intentionally contains ONLY metadata read, search, playlist creation,
//! playlist item insertion, destination snapshot verification, and capability reporting.
//! It exposes **ZERO playback methods, ZERO audio streams, ZERO media URLs, and ZERO player state**.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use transfer_core::{DestinationSnapshot, ProviderKind, TransferPlaylist, TransferTrack};

use crate::error::ProviderApiError;
use crate::manifest::TransferCapabilityManifest;

/// Pagination cursor supporting both offset-based (Spotify) and token-based (YouTube) APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageCursor {
    pub offset: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub limit: usize,
}

impl PageCursor {
    pub fn first(limit: usize) -> Self {
        Self {
            offset: 0,
            token: None,
            limit: limit.max(1),
        }
    }

    pub fn with_offset(offset: usize, limit: usize) -> Self {
        Self {
            offset,
            token: None,
            limit: limit.max(1),
        }
    }

    pub fn with_token(token: impl Into<String>, limit: usize) -> Self {
        Self {
            offset: 0,
            token: Some(token.into()),
            limit: limit.max(1),
        }
    }
}

/// Paginated response envelope for transfer reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferPage<T> {
    pub items: Vec<T>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<PageCursor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<usize>,
}

/// Request to create a destination playlist. Always defaults to `is_public = false`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatePlaylistRequest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Defaults to `false` (private playlist) per ZeroLog safe-default policy.
    pub is_public: bool,
}

impl CreatePlaylistRequest {
    pub fn private(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: None,
            is_public: false,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// Metadata returned after creating a destination playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedPlaylist {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canonical_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
}

/// Result of appending a batch of destination item IDs to a playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddItemsResult {
    pub added_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
}

/// Transfer-ONLY provider interface (ZERO playback, ZERO audio streams, ZERO player state).
#[async_trait]
pub trait TransferProvider: Send + Sync {
    /// Identifies the provider backing this adapter.
    fn provider_kind(&self) -> ProviderKind;

    /// Returns the provider's honest capability, scope, quota, and policy manifest.
    fn capabilities(&self) -> TransferCapabilityManifest;

    /// Reads one page of the user's playlists (metadata only).
    async fn read_playlists(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferPlaylist>, ProviderApiError>;

    /// Reads one page of track metadata belonging to `playlist_id`, preserving order and duplicates.
    async fn read_playlist_items(
        &self,
        playlist_id: &str,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError>;

    /// Reads one page of the user's liked/saved tracks (metadata only).
    async fn read_liked_tracks(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError>;

    /// Searches the destination catalog for candidate tracks matching `track` (metadata only).
    async fn search_candidates(
        &self,
        track: &TransferTrack,
        limit: usize,
    ) -> Result<Vec<TransferTrack>, ProviderApiError>;

    /// Creates a destination playlist (defaults to private).
    async fn create_playlist(
        &self,
        req: CreatePlaylistRequest,
    ) -> Result<CreatedPlaylist, ProviderApiError>;

    /// Appends a batch of validated destination track/video IDs to `playlist_id`.
    async fn add_playlist_items(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<AddItemsResult, ProviderApiError>;

    /// Reads the current ordered destination item IDs and optional snapshot ID for
    /// reconcile-before-retry idempotency and concurrent modification detection.
    async fn read_destination_snapshot(
        &self,
        playlist_id: &str,
    ) -> Result<DestinationSnapshot, ProviderApiError>;

    /// Optional single-shot OAuth token refresh hook invoked once on HTTP `401 Unauthorized`.
    async fn refresh_auth(&self) -> Result<(), ProviderApiError> {
        Err(ProviderApiError::NotSupported(
            "provider adapter has no interactive token refresher configured".to_string(),
        ))
    }
}
