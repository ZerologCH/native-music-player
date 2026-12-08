//! Deterministic, fault-injecting [`MockTransferProvider`] with synthetic 1k/10k/100k catalogs
//! for thoroughly testing pagination, batching, reconcile-before-retry, concurrent edit detection,
//! `429 Retry-After`, `401` refresh, `403` permanent abort, and quota exhaustion.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use async_trait::async_trait;
use parking_lot::RwLock;
use transfer_core::{
    DestinationSnapshot, ProviderKind, ProviderTrackRef, TransferPlaylist, TransferTrack,
};

use crate::error::ProviderApiError;
use crate::manifest::{
    CapabilityEntry, CapabilityStatus, TransferCapabilityManifest, TransferDataType,
    TransferDirection,
};
use crate::traits::{
    AddItemsResult, CreatePlaylistRequest, CreatedPlaylist, PageCursor, TransferPage,
    TransferProvider,
};

/// Provider operation selector used to target injected faults accurately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MockOp {
    Any,
    ReadPlaylists,
    ReadPlaylistItems,
    ReadLikedTracks,
    SearchCandidates,
    CreatePlaylist,
    AddPlaylistItems,
    ReadDestinationSnapshot,
    RefreshAuth,
}

/// Fault injected into [`MockTransferProvider`] to simulate real-world failure modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FaultAction {
    RateLimit429 { retry_after_s: Option<u64> },
    Unauthorized401,
    Forbidden403 { reason: String },
    QuotaExhausted { reset_at: Option<String> },
    /// Commits the requested batch to the destination playlist AND THEN returns a timeout,
    /// exercising true reconcile-before-retry idempotency!
    LostWriteResponse,
    /// Injects an external out-of-band edit into the target playlist immediately before returning
    /// the snapshot or write, exercising concurrent destination edit detection!
    ConcurrentEdit {
        playlist_id: String,
        injected_track_id: String,
    },
}

/// Call telemetry recorded by [`MockTransferProvider`] for test assertions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MockMetrics {
    pub read_playlists_calls: usize,
    pub read_playlist_items_calls: usize,
    pub read_liked_tracks_calls: usize,
    pub search_candidates_calls: usize,
    pub create_playlist_calls: usize,
    pub add_playlist_items_calls: usize,
    pub read_snapshot_calls: usize,
    pub refresh_auth_calls: usize,
}

#[derive(Debug)]
struct MockPlaylistState {
    meta: TransferPlaylist,
    item_ids: Vec<String>,
    snapshot_seq: u64,
}

#[derive(Debug)]
struct MockState {
    provider: ProviderKind,
    max_write_batch_size: usize,
    playlists: HashMap<String, MockPlaylistState>,
    playlist_order: Vec<String>,
    liked_tracks: Vec<TransferTrack>,
    catalog: Vec<TransferTrack>,
    faults: VecDeque<(MockOp, FaultAction)>,
    metrics: MockMetrics,
    next_playlist_seq: u64,
}

/// Thread-safe deterministic mock implementation of [`TransferProvider`].
#[derive(Debug, Clone)]
pub struct MockTransferProvider {
    state: Arc<RwLock<MockState>>,
}

impl MockTransferProvider {
    pub fn new(provider: ProviderKind) -> Self {
        Self {
            state: Arc::new(RwLock::new(MockState {
                provider,
                max_write_batch_size: 100,
                playlists: HashMap::new(),
                playlist_order: Vec::new(),
                liked_tracks: Vec::new(),
                catalog: Vec::new(),
                faults: VecDeque::new(),
                metrics: MockMetrics::default(),
                next_playlist_seq: 1,
            })),
        }
    }

    /// Generates a deterministic synthetic catalog of `count` tracks (e.g., 1_000, 10_000, 100_000).
    pub fn with_synthetic_catalog(provider: ProviderKind, count: usize) -> Self {
        let mock = Self::new(provider.clone());
        let catalog = generate_synthetic_catalog(&provider, count);
        mock.state.write().catalog = catalog;
        mock
    }

    pub fn set_max_write_batch_size(&self, size: usize) {
        self.state.write().max_write_batch_size = size.max(1);
    }

    /// Seeds a playlist on this mock provider.
    pub fn seed_playlist(&self, mut playlist: TransferPlaylist) -> String {
        let mut st = self.state.write();
        let id = playlist.id.clone().unwrap_or_else(|| {
            let seq = st.next_playlist_seq;
            st.next_playlist_seq += 1;
            format!("mock_pl_{seq}")
        });
        playlist.id = Some(id.clone());
        let item_ids: Vec<String> = playlist
            .tracks
            .iter()
            .filter_map(|t| t.provider_ref.as_ref().map(|p| p.id.clone()))
            .collect();
        st.playlist_order.push(id.clone());
        st.playlists.insert(
            id.clone(),
            MockPlaylistState {
                meta: playlist,
                item_ids,
                snapshot_seq: 1,
            },
        );
        id
    }

    /// Seeds liked tracks on this mock provider.
    pub fn seed_liked_tracks(&self, tracks: Vec<TransferTrack>) {
        self.state.write().liked_tracks = tracks;
    }

    /// Seeds searchable catalog tracks.
    pub fn seed_catalog(&self, tracks: Vec<TransferTrack>) {
        self.state.write().catalog = tracks;
    }

    /// Enqueues a deterministic fault to fire on the next matching [`MockOp`].
    pub fn inject_fault(&self, op: MockOp, fault: FaultAction) {
        self.state.write().faults.push_back((op, fault));
    }

    /// Simulates an external out-of-band edit to `playlist_id` immediately.
    pub fn simulate_external_append(&self, playlist_id: &str, track_id: impl Into<String>) {
        let mut st = self.state.write();
        if let Some(pl) = st.playlists.get_mut(playlist_id) {
            pl.item_ids.push(track_id.into());
            pl.snapshot_seq += 1;
        }
    }

    /// Returns a snapshot of current playlist item IDs for test assertions.
    pub fn playlist_item_ids(&self, playlist_id: &str) -> Option<Vec<String>> {
        self.state
            .read()
            .playlists
            .get(playlist_id)
            .map(|p| p.item_ids.clone())
    }

    /// Returns recorded call metrics.
    pub fn metrics(&self) -> MockMetrics {
        self.state.read().metrics.clone()
    }

    /// Returns a cloned copy of the seeded catalog (for building local [`transfer_core::CandidateIndex`]).
    pub fn catalog_tracks(&self) -> Vec<TransferTrack> {
        self.state.read().catalog.clone()
    }

    fn pop_matching_fault(st: &mut MockState, op: MockOp) -> Option<FaultAction> {
        let pos = st
            .faults
            .iter()
            .position(|(target, _)| *target == MockOp::Any || *target == op)?;
        st.faults.remove(pos).map(|(_, action)| action)
    }

    fn apply_standard_fault(st: &mut MockState, fault: FaultAction) -> Result<(), ProviderApiError> {
        match fault {
            FaultAction::RateLimit429 { retry_after_s } => Err(ProviderApiError::RateLimited {
                retry_after_secs: retry_after_s,
            }),
            FaultAction::Unauthorized401 => {
                Err(ProviderApiError::Unauthorized("mock 401 token expired".into()))
            }
            FaultAction::Forbidden403 { reason } => Err(ProviderApiError::Forbidden(reason)),
            FaultAction::QuotaExhausted { reset_at } => Err(ProviderApiError::QuotaExhausted {
                reset_at,
                message: "mock daily quota exhausted".into(),
            }),
            FaultAction::LostWriteResponse => Err(ProviderApiError::Timeout(
                "mock lost write response".into(),
            )),
            FaultAction::ConcurrentEdit {
                playlist_id,
                injected_track_id,
            } => {
                if let Some(pl) = st.playlists.get_mut(&playlist_id) {
                    pl.item_ids.push(injected_track_id);
                    pl.snapshot_seq += 1;
                }
                Ok(())
            }
        }
    }
}

/// Deterministically generates `count` synthetic tracks (1k / 10k / 100k scale) with
/// consistent titles, artists, albums, durations, ISRCs, and provider refs.
pub fn generate_synthetic_catalog(provider: &ProviderKind, count: usize) -> Vec<TransferTrack> {
    let mut tracks = Vec::with_capacity(count);
    for i in 0..count {
        let id = format!("mock_tr_{i:07}");
        let mut t = TransferTrack::new(
            format!("Synthetic Song {i}"),
            vec![format!("Synthetic Artist {}", i % 10_000)],
        )
        .with_album(format!("Synthetic Album {}", i % 2_500))
        .with_duration_ms(180_000 + ((i as u64) % 150) * 1_000)
        .with_provider_ref(ProviderTrackRef::new(provider.clone(), id))
        .with_occurrence_index(i);
        if i % 2 == 0 {
            t = t.with_isrc(format!("USM{:09}", i));
        }
        tracks.push(t);
    }
    tracks
}

#[async_trait]
impl TransferProvider for MockTransferProvider {
    fn provider_kind(&self) -> ProviderKind {
        self.state.read().provider.clone()
    }

    fn capabilities(&self) -> TransferCapabilityManifest {
        let st = self.state.read();
        TransferCapabilityManifest {
            provider: st.provider.clone(),
            display_name: format!("Mock ({})", st.provider),
            api_surface: "in-memory deterministic mock".to_string(),
            policy_references: vec!["test-only mock provider".to_string()],
            capabilities: vec![
                CapabilityEntry {
                    direction: TransferDirection::Read,
                    data_type: TransferDataType::Playlists,
                    status: CapabilityStatus::Pass,
                    required_scopes: vec![],
                    quota_cost_notes: "0 (mock)".to_string(),
                    policy_notes: "Mock test provider".to_string(),
                    limitations: vec![],
                },
                CapabilityEntry {
                    direction: TransferDirection::Read,
                    data_type: TransferDataType::PlaylistItems,
                    status: CapabilityStatus::Pass,
                    required_scopes: vec![],
                    quota_cost_notes: "0 (mock)".to_string(),
                    policy_notes: "Mock test provider".to_string(),
                    limitations: vec![],
                },
                CapabilityEntry {
                    direction: TransferDirection::Write,
                    data_type: TransferDataType::PlaylistItems,
                    status: CapabilityStatus::Pass,
                    required_scopes: vec![],
                    quota_cost_notes: "0 (mock)".to_string(),
                    policy_notes: "Mock test provider".to_string(),
                    limitations: vec![],
                },
            ],
            max_write_batch_size: st.max_write_batch_size,
            supports_snapshot_id: true,
            daily_quota_units: None,
        }
    }

    async fn read_playlists(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferPlaylist>, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.read_playlists_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::ReadPlaylists) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor.as_ref().map(|c| c.limit).unwrap_or(50).max(1);
        let total = st.playlist_order.len();
        let end = (offset + limit).min(total);
        let items: Vec<TransferPlaylist> = st.playlist_order[offset.min(total)..end]
            .iter()
            .filter_map(|id| st.playlists.get(id).map(|p| p.meta.clone()))
            .collect();
        let next_cursor = (end < total).then(|| PageCursor::with_offset(end, limit));
        Ok(TransferPage {
            items,
            next_cursor,
            total: Some(total),
        })
    }

    async fn read_playlist_items(
        &self,
        playlist_id: &str,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.read_playlist_items_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::ReadPlaylistItems) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let pl = st
            .playlists
            .get(playlist_id)
            .ok_or_else(|| ProviderApiError::NotFound(playlist_id.to_string()))?;
        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor.as_ref().map(|c| c.limit).unwrap_or(50).max(1);
        let total = pl.meta.tracks.len();
        let end = (offset + limit).min(total);
        let items = pl.meta.tracks[offset.min(total)..end].to_vec();
        let next_cursor = (end < total).then(|| PageCursor::with_offset(end, limit));
        Ok(TransferPage {
            items,
            next_cursor,
            total: Some(total),
        })
    }

    async fn read_liked_tracks(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.read_liked_tracks_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::ReadLikedTracks) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor.as_ref().map(|c| c.limit).unwrap_or(50).max(1);
        let total = st.liked_tracks.len();
        let end = (offset + limit).min(total);
        let items = st.liked_tracks[offset.min(total)..end].to_vec();
        let next_cursor = (end < total).then(|| PageCursor::with_offset(end, limit));
        Ok(TransferPage {
            items,
            next_cursor,
            total: Some(total),
        })
    }

    async fn search_candidates(
        &self,
        track: &TransferTrack,
        limit: usize,
    ) -> Result<Vec<TransferTrack>, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.search_candidates_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::SearchCandidates) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let needle_title = track.title.to_lowercase();
        let needle_isrc = track.normalized_isrc();
        let mut results = Vec::new();
        for cand in &st.catalog {
            let isrc_hit = needle_isrc.is_some() && cand.normalized_isrc() == needle_isrc;
            let title_hit =
                !needle_title.is_empty() && cand.title.to_lowercase().contains(&needle_title);
            if isrc_hit || title_hit {
                results.push(cand.clone());
                if results.len() >= limit.max(1) {
                    break;
                }
            }
        }
        Ok(results)
    }

    async fn create_playlist(
        &self,
        req: CreatePlaylistRequest,
    ) -> Result<CreatedPlaylist, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.create_playlist_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::CreatePlaylist) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let seq = st.next_playlist_seq;
        st.next_playlist_seq += 1;
        let id = format!("mock_pl_{seq}");
        let mut pl = TransferPlaylist::new(req.name.clone());
        pl.id = Some(id.clone());
        pl.description = req.description;
        pl.is_public = Some(req.is_public);
        st.playlist_order.push(id.clone());
        st.playlists.insert(
            id.clone(),
            MockPlaylistState {
                meta: pl,
                item_ids: Vec::new(),
                snapshot_seq: 1,
            },
        );
        Ok(CreatedPlaylist {
            id: id.clone(),
            name: req.name,
            canonical_url: None,
            snapshot_id: Some("snap_1".to_string()),
        })
    }

    async fn add_playlist_items(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<AddItemsResult, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.add_playlist_items_calls += 1;

        if track_ids.len() > st.max_write_batch_size {
            return Err(ProviderApiError::InvalidInput(format!(
                "batch size {} exceeds provider maximum {}",
                track_ids.len(),
                st.max_write_batch_size
            )));
        }

        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::AddPlaylistItems) {
            match fault {
                FaultAction::LostWriteResponse => {
                    // ACTUALLY commit the items to the destination playlist, then return Timeout!
                    let pl = st
                        .playlists
                        .get_mut(playlist_id)
                        .ok_or_else(|| ProviderApiError::NotFound(playlist_id.to_string()))?;
                    pl.item_ids.extend(track_ids.iter().cloned());
                    pl.snapshot_seq += 1;
                    return Err(ProviderApiError::Timeout(
                        "simulated lost HTTP response after server committed batch".to_string(),
                    ));
                }
                other => {
                    Self::apply_standard_fault(&mut st, other)?;
                }
            }
        }

        let pl = st
            .playlists
            .get_mut(playlist_id)
            .ok_or_else(|| ProviderApiError::NotFound(playlist_id.to_string()))?;
        pl.item_ids.extend(track_ids.iter().cloned());
        pl.snapshot_seq += 1;
        let snap = format!("snap_{}", pl.snapshot_seq);
        Ok(AddItemsResult {
            added_count: track_ids.len(),
            snapshot_id: Some(snap),
        })
    }

    async fn read_destination_snapshot(
        &self,
        playlist_id: &str,
    ) -> Result<DestinationSnapshot, ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.read_snapshot_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::ReadDestinationSnapshot) {
            Self::apply_standard_fault(&mut st, fault)?;
        }

        let pl = st
            .playlists
            .get(playlist_id)
            .ok_or_else(|| ProviderApiError::NotFound(playlist_id.to_string()))?;
        Ok(DestinationSnapshot::new(
            playlist_id.to_string(),
            Some(format!("snap_{}", pl.snapshot_seq)),
            pl.item_ids.clone(),
        ))
    }

    async fn refresh_auth(&self) -> Result<(), ProviderApiError> {
        let mut st = self.state.write();
        st.metrics.refresh_auth_calls += 1;
        if let Some(fault) = Self::pop_matching_fault(&mut st, MockOp::RefreshAuth) {
            Self::apply_standard_fault(&mut st, fault)?;
        }
        Ok(())
    }
}
