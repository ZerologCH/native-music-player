//! Transfer-ONLY Spotify Web API client aligned to February 2026 endpoint changes.
//!
//! # Strictly Transfer-Only
//! Exposes ZERO playback methods, ZERO Spotify Connect controls, ZERO audio preview downloads,
//! and ZERO media stream extraction.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use parking_lot::RwLock;
use reqwest::{Client, Method, Response, StatusCode};
use serde::Deserialize;
use serde_json::json;
use transfer_core::{
    parse_retry_after_header, DestinationSnapshot, ProviderKind, ProviderTrackRef,
    TransferPlaylist, TransferTrack,
};
use transfer_provider_api::{
    AddItemsResult, CreatePlaylistRequest, CreatedPlaylist, PageCursor, ProviderApiError,
    TransferCapabilityManifest, TransferPage, TransferProvider,
};
use url::{Host, Url};
use zeroize::Zeroizing;

use crate::manifest::{
    spotify_capability_manifest, SpotifyQuotaMode, SPOTIFY_API_BASE_URL,
    SPOTIFY_DEV_MODE_SEARCH_LIMIT, SPOTIFY_MAX_WRITE_BATCH, SPOTIFY_OPEN_BASE_URL,
    SPOTIFY_READ_PAGE_LIMIT,
};

/// Optional async OAuth access-token refresher hooked into [`TransferProvider::refresh_auth`].
#[async_trait]
pub trait SpotifyTokenRefresher: Send + Sync {
    /// Exchanges the user's refresh token (managed outside this crate, e.g. OS keyring)
    /// for a fresh Spotify OAuth access token.
    async fn refresh_access_token(&self) -> Result<Zeroizing<String>, ProviderApiError>;
}

/// Configuration for [`SpotifyTransferAdapter`].
#[derive(Clone)]
pub struct SpotifyTransferConfig {
    /// Base URL for Spotify Web API (must be `https://api.spotify.com/v1` in production;
    /// loopback `http://127.0.0.1` / `http://localhost` allowed only for explicit test rigs).
    pub api_base_url: String,
    pub allow_loopback_http: bool,
    pub quota_mode: SpotifyQuotaMode,
    pub search_limit_cap: usize,
    pub request_timeout: Duration,
}

impl Default for SpotifyTransferConfig {
    fn default() -> Self {
        Self {
            api_base_url: SPOTIFY_API_BASE_URL.to_string(),
            allow_loopback_http: false,
            quota_mode: SpotifyQuotaMode::DevelopmentMode,
            search_limit_cap: SPOTIFY_DEV_MODE_SEARCH_LIMIT,
            request_timeout: Duration::from_secs(20),
        }
    }
}

impl SpotifyTransferConfig {
    /// Creates a loopback test configuration pointing at a local mock HTTP server.
    pub fn for_loopback_test(base_url: impl Into<String>) -> Self {
        Self {
            api_base_url: base_url.into(),
            allow_loopback_http: true,
            quota_mode: SpotifyQuotaMode::DevelopmentMode,
            search_limit_cap: SPOTIFY_DEV_MODE_SEARCH_LIMIT,
            request_timeout: Duration::from_secs(5),
        }
    }
}

/// Validates that `id` is a strict 22-character Spotify Base62 identifier (`[0-9A-Za-z]{22}`).
///
/// Prevents URL path traversal, query injection, and malformed URI submission.
pub fn validate_spotify_base62_id(id: &str) -> Result<&str, ProviderApiError> {
    if id.len() != 22 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(ProviderApiError::InvalidInput(format!(
            "invalid Spotify base62 ID '{id}': must be exactly 22 ASCII alphanumeric characters"
        )));
    }
    Ok(id)
}

/// Validates `id` and formats a canonical Spotify track URI (`spotify:track:<base62>`).
pub fn format_spotify_track_uri(id: &str) -> Result<String, ProviderApiError> {
    let valid = validate_spotify_base62_id(id)?;
    Ok(format!("spotify:track:{valid}"))
}

/// Validates `base_url` against official `https://api.spotify.com` (or loopback if explicitly enabled).
fn validate_api_base_url(raw: &str, allow_loopback: bool) -> Result<String, ProviderApiError> {
    let parsed = Url::parse(raw)
        .map_err(|e| ProviderApiError::InvalidInput(format!("invalid Spotify base URL: {e}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderApiError::InvalidInput(
            "Spotify base URL must not contain embedded credentials".to_string(),
        ));
    }
    match parsed.scheme() {
        "https" => {
            let is_official = matches!(
                parsed.host(),
                Some(Host::Domain(d)) if d.trim_end_matches('.').eq_ignore_ascii_case("api.spotify.com")
            );
            if !is_official && !allow_loopback {
                return Err(ProviderApiError::InvalidInput(
                    "production Spotify base URL must target https://api.spotify.com".to_string(),
                ));
            }
        }
        "http" if allow_loopback => {
            let is_loopback = matches!(
                parsed.host(),
                Some(Host::Ipv4(ip)) if ip.is_loopback()
            ) || matches!(
                parsed.host(),
                Some(Host::Domain(d)) if d.eq_ignore_ascii_case("localhost")
            );
            if !is_loopback {
                return Err(ProviderApiError::InvalidInput(
                    "HTTP is strictly restricted to loopback test servers".to_string(),
                ));
            }
        }
        other => {
            return Err(ProviderApiError::InvalidInput(format!(
                "unsupported Spotify base URL scheme '{other}'"
            )));
        }
    }
    Ok(raw.trim_end_matches('/').to_string())
}

/// Transfer-ONLY Spotify Web API adapter.
pub struct SpotifyTransferAdapter {
    client: Client,
    api_base_url: String,
    quota_mode: SpotifyQuotaMode,
    search_limit_cap: usize,
    /// Access token held strictly in zeroized memory; never serialized or logged.
    access_token: RwLock<Zeroizing<String>>,
    refresher: Option<Arc<dyn SpotifyTokenRefresher>>,
}

impl fmt::Debug for SpotifyTransferAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpotifyTransferAdapter")
            .field("api_base_url", &self.api_base_url)
            .field("quota_mode", &self.quota_mode)
            .field("access_token", &"<REDACTED>")
            .finish()
    }
}

impl SpotifyTransferAdapter {
    pub fn new(
        config: SpotifyTransferConfig,
        access_token: impl Into<String>,
        refresher: Option<Arc<dyn SpotifyTokenRefresher>>,
    ) -> Result<Self, ProviderApiError> {
        let base = validate_api_base_url(&config.api_base_url, config.allow_loopback_http)?;
        let token = access_token.into();
        if token.trim().is_empty() {
            return Err(ProviderApiError::InvalidInput(
                "Spotify access token must not be empty".to_string(),
            ));
        }
        let client = Client::builder()
            .timeout(config.request_timeout)
            .user_agent(concat!("zerolog-transfer-spotify/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| ProviderApiError::Network(format!("HTTP client init failed: {e}")))?;

        Ok(Self {
            client,
            api_base_url: base,
            quota_mode: config.quota_mode,
            search_limit_cap: config.search_limit_cap.clamp(1, 50),
            access_token: RwLock::new(Zeroizing::new(token)),
            refresher,
        })
    }

    fn enforce_policy_gate(&self) -> Result<(), ProviderApiError> {
        if self.quota_mode == SpotifyQuotaMode::PolicyBlockedMultiService {
            return Err(ProviderApiError::Blocked {
                reason: "Spotify multi-service transfer requires prior written Spotify approval \
                    and Extended Quota clearance (Dev Mode is limited to 5 users)."
                    .to_string(),
                policy_ref: "Spotify Developer Policy III.5 / III.9 / III.11".to_string(),
            });
        }
        Ok(())
    }

    async fn send_json_request<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        url: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<T, ProviderApiError> {
        self.enforce_policy_gate()?;
        let token = self.access_token.read().clone();
        let mut req = self.client.request(method, url).bearer_auth(&*token);
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                ProviderApiError::Timeout(format!("Spotify request timed out: {e}"))
            } else {
                ProviderApiError::Network(format!("Spotify network error: {e}"))
            }
        })?;
        self.decode_response(resp).await
    }

    async fn decode_response<T: serde::de::DeserializeOwned>(
        &self,
        resp: Response,
    ) -> Result<T, ProviderApiError> {
        let status = resp.status();
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_retry_after_header);

        if status.is_success() {
            return resp.json::<T>().await.map_err(|e| {
                ProviderApiError::InvalidResponse(format!("Spotify JSON decode error: {e}"))
            });
        }

        let err_body = resp.text().await.unwrap_or_default();
        let detail = extract_spotify_error_message(&err_body).unwrap_or_else(|| {
            if err_body.is_empty() {
                status.to_string()
            } else {
                err_body.chars().take(256).collect()
            }
        });

        match status {
            StatusCode::TOO_MANY_REQUESTS => Err(ProviderApiError::RateLimited {
                retry_after_secs: retry_after,
            }),
            StatusCode::UNAUTHORIZED => Err(ProviderApiError::Unauthorized(detail)),
            StatusCode::FORBIDDEN => Err(ProviderApiError::Forbidden(detail)),
            StatusCode::NOT_FOUND => Err(ProviderApiError::NotFound(detail)),
            StatusCode::GATEWAY_TIMEOUT | StatusCode::REQUEST_TIMEOUT => {
                Err(ProviderApiError::Timeout(detail))
            }
            s if s.is_server_error() => Err(ProviderApiError::InvalidResponse(format!(
                "Spotify server HTTP {}: {detail}",
                s.as_u16()
            ))),
            s => Err(ProviderApiError::InvalidInput(format!(
                "Spotify HTTP {}: {detail}",
                s.as_u16()
            ))),
        }
    }

    /// Convenience helper that splits arbitrarily large track ID slices into compliant
    /// `<= 100` URI batches against `POST /v1/playlists/{playlist_id}/items`.
    pub async fn add_playlist_items_batched(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<AddItemsResult, ProviderApiError> {
        validate_spotify_base62_id(playlist_id)?;
        let mut total_added = 0usize;
        let mut last_snapshot = None;
        for chunk in track_ids.chunks(SPOTIFY_MAX_WRITE_BATCH) {
            let res = self.add_playlist_items(playlist_id, chunk).await?;
            total_added += res.added_count;
            if res.snapshot_id.is_some() {
                last_snapshot = res.snapshot_id;
            }
        }
        Ok(AddItemsResult {
            added_count: total_added,
            snapshot_id: last_snapshot,
        })
    }
}

#[async_trait]
impl TransferProvider for SpotifyTransferAdapter {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Spotify
    }

    fn capabilities(&self) -> TransferCapabilityManifest {
        spotify_capability_manifest(self.quota_mode)
    }

    async fn read_playlists(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferPlaylist>, ProviderApiError> {
        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor
            .as_ref()
            .map(|c| c.limit)
            .unwrap_or(SPOTIFY_READ_PAGE_LIMIT)
            .clamp(1, SPOTIFY_READ_PAGE_LIMIT);

        let url = format!(
            "{}/me/playlists?limit={limit}&offset={offset}",
            self.api_base_url
        );
        let page: SpotifyPage<SpotifyPlaylistDto> =
            self.send_json_request(Method::GET, &url, None).await?;

        let items = page
            .items
            .into_iter()
            .filter_map(|dto| {
                if dto.id.is_empty() {
                    return None;
                }
                let mut pl = TransferPlaylist::new(dto.name);
                pl.id = Some(dto.id.clone());
                pl.description = dto.description.filter(|d| !d.trim().is_empty());
                pl.is_public = dto.public;
                pl.provider_ref = Some(
                    ProviderTrackRef::new(ProviderKind::Spotify, &dto.id)
                        .with_uri(format!("spotify:playlist:{}", dto.id))
                        .with_canonical_url(format!(
                            "{SPOTIFY_OPEN_BASE_URL}/playlist/{}",
                            dto.id
                        )),
                );
                Some(pl)
            })
            .collect();

        let next_cursor = next_offset_cursor(&page.next, offset, limit, page.total);
        Ok(TransferPage {
            items,
            next_cursor,
            total: page.total,
        })
    }

    async fn read_playlist_items(
        &self,
        playlist_id: &str,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        let valid_id = validate_spotify_base62_id(playlist_id)?;
        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor
            .as_ref()
            .map(|c| c.limit)
            .unwrap_or(SPOTIFY_READ_PAGE_LIMIT)
            .clamp(1, SPOTIFY_READ_PAGE_LIMIT);

        // February 2026 Spotify Web API endpoint: /v1/playlists/{id}/items (NOT deprecated /tracks!)
        let url = format!(
            "{}/playlists/{valid_id}/items?limit={limit}&offset={offset}",
            self.api_base_url
        );
        let page: SpotifyPage<SpotifyPlaylistItemWrapper> =
            self.send_json_request(Method::GET, &url, None).await?;

        let mut items = Vec::with_capacity(page.items.len());
        for (i, wrapper) in page.items.into_iter().enumerate() {
            if let Some(dto) = wrapper.into_track() {
                items.push(dto.into_transfer_track(offset + i));
            }
        }
        let next_cursor = next_offset_cursor(&page.next, offset, limit, page.total);
        Ok(TransferPage {
            items,
            next_cursor,
            total: page.total,
        })
    }

    async fn read_liked_tracks(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        let offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);
        let limit = cursor
            .as_ref()
            .map(|c| c.limit)
            .unwrap_or(SPOTIFY_READ_PAGE_LIMIT)
            .clamp(1, SPOTIFY_READ_PAGE_LIMIT);

        // February 2026 Spotify Web API unified library endpoint: /v1/me/library
        let url = format!(
            "{}/me/library?type=track&limit={limit}&offset={offset}",
            self.api_base_url
        );
        let page: SpotifyPage<SpotifyPlaylistItemWrapper> =
            self.send_json_request(Method::GET, &url, None).await?;

        let mut items = Vec::with_capacity(page.items.len());
        for (i, wrapper) in page.items.into_iter().enumerate() {
            if let Some(dto) = wrapper.into_track() {
                items.push(dto.into_transfer_track(offset + i));
            }
        }
        let next_cursor = next_offset_cursor(&page.next, offset, limit, page.total);
        Ok(TransferPage {
            items,
            next_cursor,
            total: page.total,
        })
    }

    async fn search_candidates(
        &self,
        track: &TransferTrack,
        limit: usize,
    ) -> Result<Vec<TransferTrack>, ProviderApiError> {
        let cap = limit.clamp(1, self.search_limit_cap);
        let query = if let Some(isrc) = track.normalized_isrc() {
            format!("isrc:{isrc}")
        } else if let Some(artist) = track.primary_artist() {
            format!("track:{} artist:{}", track.title.trim(), artist.trim())
        } else {
            track.title.trim().to_string()
        };

        if query.is_empty() {
            return Ok(Vec::new());
        }

        let mut url = Url::parse(&format!("{}/search", self.api_base_url))
            .map_err(|e| ProviderApiError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("q", &query)
            .append_pair("type", "track")
            .append_pair("limit", &cap.to_string());

        let resp: SpotifySearchResponse = self
            .send_json_request(Method::GET, url.as_str(), None)
            .await?;

        Ok(resp
            .tracks
            .map(|p| {
                p.items
                    .into_iter()
                    .enumerate()
                    .map(|(i, dto)| dto.into_transfer_track(i))
                    .collect()
            })
            .unwrap_or_default())
    }

    async fn create_playlist(
        &self,
        req: CreatePlaylistRequest,
    ) -> Result<CreatedPlaylist, ProviderApiError> {
        if req.name.trim().is_empty() {
            return Err(ProviderApiError::InvalidInput(
                "playlist name must not be empty".to_string(),
            ));
        }
        // February 2026 endpoint: POST /v1/me/playlists (NOT deprecated /users/{id}/playlists)
        let url = format!("{}/me/playlists", self.api_base_url);
        let body = json!({
            "name": req.name,
            "description": req.description.unwrap_or_default(),
            "public": req.is_public,
        });
        let dto: SpotifyCreatedPlaylistDto = self
            .send_json_request(Method::POST, &url, Some(&body))
            .await?;
        let valid_id = validate_spotify_base62_id(&dto.id)?.to_string();
        Ok(CreatedPlaylist {
            canonical_url: Some(format!("{SPOTIFY_OPEN_BASE_URL}/playlist/{valid_id}")),
            id: valid_id,
            name: dto.name,
            snapshot_id: dto.snapshot_id,
        })
    }

    async fn add_playlist_items(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<AddItemsResult, ProviderApiError> {
        let valid_pl = validate_spotify_base62_id(playlist_id)?;
        if track_ids.is_empty() {
            return Ok(AddItemsResult {
                added_count: 0,
                snapshot_id: None,
            });
        }
        if track_ids.len() > SPOTIFY_MAX_WRITE_BATCH {
            return Err(ProviderApiError::InvalidInput(format!(
                "Spotify add_playlist_items accepts at most {SPOTIFY_MAX_WRITE_BATCH} URIs per request (got {}); use add_playlist_items_batched or TransferRunner",
                track_ids.len()
            )));
        }

        let mut uris = Vec::with_capacity(track_ids.len());
        for raw_id in track_ids {
            uris.push(format_spotify_track_uri(raw_id)?);
        }

        // February 2026 Spotify Web API endpoint: POST /v1/playlists/{id}/items
        let url = format!("{}/playlists/{valid_pl}/items", self.api_base_url);
        let body = json!({ "uris": uris });
        let dto: SpotifySnapshotDto = self
            .send_json_request(Method::POST, &url, Some(&body))
            .await?;
        Ok(AddItemsResult {
            added_count: uris.len(),
            snapshot_id: dto.snapshot_id,
        })
    }

    async fn read_destination_snapshot(
        &self,
        playlist_id: &str,
    ) -> Result<DestinationSnapshot, ProviderApiError> {
        let valid_pl = validate_spotify_base62_id(playlist_id)?;

        // Fetch current playlist header to capture authoritative Spotify snapshot_id
        let header_url = format!(
            "{}/playlists/{valid_pl}?fields=id,snapshot_id",
            self.api_base_url
        );
        let header: SpotifySnapshotDto = self
            .send_json_request(Method::GET, &header_url, None)
            .await?;

        // Paginate all current item IDs via /v1/playlists/{id}/items
        let mut all_ids = Vec::new();
        let mut cursor = Some(PageCursor::first(SPOTIFY_READ_PAGE_LIMIT));
        while let Some(c) = cursor {
            let page = self.read_playlist_items(valid_pl, Some(c)).await?;
            for track in page.items {
                if let Some(pref) = track.provider_ref {
                    all_ids.push(pref.id);
                }
            }
            cursor = page.next_cursor;
        }

        Ok(DestinationSnapshot::new(
            valid_pl.to_string(),
            header.snapshot_id,
            all_ids,
        ))
    }

    async fn refresh_auth(&self) -> Result<(), ProviderApiError> {
        let Some(refresher) = &self.refresher else {
            return Err(ProviderApiError::NotSupported(
                "no SpotifyTokenRefresher configured".to_string(),
            ));
        };
        let fresh = refresher.refresh_access_token().await?;
        if fresh.trim().is_empty() {
            return Err(ProviderApiError::Unauthorized(
                "token refresher returned empty access token".to_string(),
            ));
        }
        *self.access_token.write() = fresh;
        Ok(())
    }
}

// ============================================================================
// Minimal Spotify Web API DTOs (metadata ONLY — zero playback/audio fields)
// ============================================================================

#[derive(Debug, Deserialize)]
struct SpotifyPage<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    next: Option<String>,
    total: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SpotifyPlaylistDto {
    id: String,
    name: String,
    description: Option<String>,
    public: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SpotifyCreatedPlaylistDto {
    id: String,
    name: String,
    snapshot_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpotifySnapshotDto {
    snapshot_id: Option<String>,
}

/// Supports both Feb 2026 `/items` & `/me/library` (`item`) and legacy (`track`) wrapper keys.
#[derive(Debug, Deserialize)]
struct SpotifyPlaylistItemWrapper {
    item: Option<SpotifyTrackDto>,
    track: Option<SpotifyTrackDto>,
}

impl SpotifyPlaylistItemWrapper {
    fn into_track(self) -> Option<SpotifyTrackDto> {
        self.item.or(self.track).filter(|t| !t.id.is_empty())
    }
}

#[derive(Debug, Deserialize)]
struct SpotifyTrackDto {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<SpotifyArtistDto>,
    album: Option<SpotifyAlbumDto>,
    duration_ms: Option<u64>,
    external_ids: Option<SpotifyExternalIdsDto>,
}

impl SpotifyTrackDto {
    fn into_transfer_track(self, occurrence_index: usize) -> TransferTrack {
        let id = self.id;
        let provider_ref = if !id.is_empty() {
            Some(
                ProviderTrackRef::new(ProviderKind::Spotify, &id)
                    .with_uri(format!("spotify:track:{id}"))
                    .with_canonical_url(format!("{SPOTIFY_OPEN_BASE_URL}/track/{id}")),
            )
        } else {
            None
        };
        TransferTrack {
            title: self.name,
            artists: self.artists.into_iter().map(|a| a.name).collect(),
            album: self.album.map(|a| a.name),
            duration_ms: self.duration_ms,
            isrc: self.external_ids.and_then(|e| e.isrc),
            provider_ref,
            occurrence_index,
        }
    }
}

#[derive(Debug, Deserialize)]
struct SpotifyArtistDto {
    name: String,
}

#[derive(Debug, Deserialize)]
struct SpotifyAlbumDto {
    name: String,
}

#[derive(Debug, Deserialize)]
struct SpotifyExternalIdsDto {
    isrc: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SpotifySearchResponse {
    tracks: Option<SpotifyPage<SpotifyTrackDto>>,
}

fn next_offset_cursor(
    next_url: &Option<String>,
    current_offset: usize,
    limit: usize,
    total: Option<usize>,
) -> Option<PageCursor> {
    let next_str = next_url.as_deref()?;
    if let Ok(parsed) = Url::parse(next_str) {
        let parsed_offset = parsed
            .query_pairs()
            .find(|(k, _)| k == "offset")
            .and_then(|(_, v)| v.parse::<usize>().ok());
        let parsed_limit = parsed
            .query_pairs()
            .find(|(k, _)| k == "limit")
            .and_then(|(_, v)| v.parse::<usize>().ok())
            .unwrap_or(limit);
        if let Some(off) = parsed_offset {
            return Some(PageCursor::with_offset(off, parsed_limit));
        }
    }
    let next_off = current_offset.saturating_add(limit);
    let has_more = match total {
        None => true,
        Some(t) => next_off < t,
    };
    if has_more {
        Some(PageCursor::with_offset(next_off, limit))
    } else {
        None
    }
}

fn extract_spotify_error_message(body: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(body).ok()?;
    val.get("error")
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .map(ToString::to_string)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use parking_lot::Mutex;
    use serde_json::Value;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use transfer_core::{
        CandidateIndex, JobPhase, MatchEngine, RateLimitConfig, RateLimitScheduler, TransferJob,
        TransferJournal, TransferOptions,
    };
    use transfer_provider_api::{
        CapabilityStatus, RunnerConfig, TransferDataType, TransferDirection, TransferRunner,
    };

    use super::*;

    struct TestMockResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    }

    async fn spawn_mock_http<F>(handler: F) -> String
    where
        F: Fn(&str, &str, &str, &str) -> TestMockResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let h = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 65536];
                    let mut total = 0usize;
                    let header_end = loop {
                        let n = stream.read(&mut buf[total..]).await.unwrap_or(0);
                        if n == 0 {
                            return;
                        }
                        total += n;
                        if let Some(pos) = buf[..total].windows(4).position(|w| w == b"\r\n\r\n") {
                            break pos + 4;
                        }
                    };
                    let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let content_len: usize = head_str
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse().ok())
                                .flatten()
                        })
                        .unwrap_or(0);
                    while total < header_end + content_len {
                        let n = stream.read(&mut buf[total..]).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        total += n;
                    }
                    let req_line = head_str.lines().next().unwrap_or("");
                    let mut parts = req_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let auth = head_str
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("authorization")
                                .then(|| v.trim().to_string())
                        })
                        .unwrap_or_default();
                    let body =
                        String::from_utf8_lossy(&buf[header_end..header_end + content_len])
                            .to_string();

                    let resp = h(method, path, &auth, &body);
                    let mut raw = format!(
                        "HTTP/1.1 {} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
                        resp.status,
                        resp.body.len()
                    );
                    for (k, v) in resp.headers {
                        raw.push_str(&format!("{k}: {v}\r\n"));
                    }
                    raw.push_str("\r\n");
                    raw.push_str(&resp.body);
                    let _ = stream.write_all(raw.as_bytes()).await;
                    let _ = stream.shutdown().await;
                });
            }
        });

        format!("http://{addr}/v1")
    }

    fn mk_id(n: usize) -> String {
        format!("4uLU6hMCjMI75M{:08}", n)
    }

    struct StaticRefresher {
        new_token: String,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl SpotifyTokenRefresher for StaticRefresher {
        async fn refresh_access_token(&self) -> Result<Zeroizing<String>, ProviderApiError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(Zeroizing::new(self.new_token.clone()))
        }
    }

    #[test]
    fn validates_strict_base62_ids_and_honest_manifest() {
        assert!(validate_spotify_base62_id("4uLU6hMCjMI75M1A2tKUQC").is_ok());
        assert!(validate_spotify_base62_id("../playlists/evil12345").is_err());
        assert!(validate_spotify_base62_id("short").is_err());
        assert!(validate_spotify_base62_id("4uLU6hMCjMI75M1A2tKUQ!").is_err());

        let dev = spotify_capability_manifest(SpotifyQuotaMode::DevelopmentMode);
        assert_eq!(
            dev.status_for(TransferDirection::Write, TransferDataType::PlaylistItems),
            CapabilityStatus::Partial
        );
        assert!(dev.policy_references.iter().any(|p| p.contains("III.9")));
        assert!(dev.policy_references.iter().any(|p| p.contains("III.5")));
        assert!(dev.policy_references.iter().any(|p| p.contains("III.11")));

        let blocked = spotify_capability_manifest(SpotifyQuotaMode::PolicyBlockedMultiService);
        assert_eq!(
            blocked.status_for(TransferDirection::Read, TransferDataType::Playlists),
            CapabilityStatus::Blocked
        );
    }

    #[tokio::test]
    async fn pagination_feb2026_items_and_library_plus_batched_writes() {
        let recorded_paths: Arc<Mutex<Vec<(String, String)>>> = Arc::new(Mutex::new(Vec::new()));
        let paths_clone = Arc::clone(&recorded_paths);
        let batch_sizes: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let batches_clone = Arc::clone(&batch_sizes);

        let base = spawn_mock_http(move |method, path, _auth, body| {
            paths_clone.lock().push((method.to_string(), path.to_string()));
            if method == "GET" && path.starts_with("/v1/playlists/") && path.contains("/items") {
                if path.contains("offset=0") {
                    let items: Vec<Value> = (0..50)
                        .map(|i| {
                            json!({
                                "item": {
                                    "id": mk_id(i),
                                    "name": format!("Track {i}"),
                                    "artists": [{"name": "Artist"}],
                                    "duration_ms": 200000,
                                    "external_ids": {"isrc": format!("USZ{:09}", i)}
                                }
                            })
                        })
                        .collect();
                    return TestMockResponse {
                        status: 200,
                        headers: vec![],
                        body: json!({
                            "items": items,
                            "next": "https://api.spotify.com/v1/playlists/4uLU6hMCjMI75M00000001/items?limit=50&offset=50",
                            "total": 75
                        })
                        .to_string(),
                    };
                } else {
                    let items: Vec<Value> = (50..75)
                        .map(|i| {
                            json!({
                                "item": {
                                    "id": mk_id(i),
                                    "name": format!("Track {i}"),
                                    "artists": [{"name": "Artist"}],
                                    "duration_ms": 200000
                                }
                            })
                        })
                        .collect();
                    return TestMockResponse {
                        status: 200,
                        headers: vec![],
                        body: json!({"items": items, "next": null, "total": 75}).to_string(),
                    };
                }
            }
            if method == "GET" && path.starts_with("/v1/me/library") {
                return TestMockResponse {
                    status: 200,
                    headers: vec![],
                    body: json!({
                        "items": [{
                            "item": {
                                "id": mk_id(999),
                                "name": "Liked Song",
                                "artists": [{"name": "Band"}],
                                "duration_ms": 180000
                            }
                        }],
                        "next": null,
                        "total": 1
                    })
                    .to_string(),
                };
            }
            if method == "POST" && path.contains("/items") {
                let v: Value = serde_json::from_str(body).unwrap();
                let count = v["uris"].as_array().unwrap().len();
                batches_clone.lock().push(count);
                return TestMockResponse {
                    status: 201,
                    headers: vec![],
                    body: json!({"snapshot_id": format!("snap_{count}")}).to_string(),
                };
            }
            TestMockResponse {
                status: 404,
                headers: vec![],
                body: "{}".to_string(),
            }
        })
        .await;

        let adapter = SpotifyTransferAdapter::new(
            SpotifyTransferConfig::for_loopback_test(base),
            "test-token",
            None,
        )
        .unwrap();

        // Paginated read of 75 items via Feb 2026 /items endpoint
        let pl_id = mk_id(1);
        let p1 = adapter.read_playlist_items(&pl_id, None).await.unwrap();
        assert_eq!(p1.items.len(), 50);
        assert!(p1.next_cursor.is_some());
        let p2 = adapter
            .read_playlist_items(&pl_id, p1.next_cursor)
            .await
            .unwrap();
        assert_eq!(p2.items.len(), 25);
        assert!(p2.next_cursor.is_none());

        // Feb 2026 /me/library read
        let liked = adapter.read_liked_tracks(None).await.unwrap();
        assert_eq!(liked.items.len(), 1);
        assert_eq!(liked.items[0].title, "Liked Song");

        // Batched write of 135 track IDs -> split into 100 + 35!
        let ids: Vec<String> = (0..135).map(mk_id).collect();
        let added = adapter.add_playlist_items_batched(&pl_id, &ids).await.unwrap();
        assert_eq!(added.added_count, 135);
        assert_eq!(*batch_sizes.lock(), vec![100, 35]);

        // Assert we NEVER hit deprecated /tracks endpoint!
        for (_, p) in recorded_paths.lock().iter() {
            assert!(!p.contains("/tracks"), "must not call deprecated /tracks endpoint: {p}");
        }
    }

    #[tokio::test]
    async fn mock_http_429_401_refresh_403_and_reconcile_before_retry() {
        let playlist_items_store: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let store_clone = Arc::clone(&playlist_items_store);
        let post_attempt = Arc::new(AtomicUsize::new(0));
        let post_clone = Arc::clone(&post_attempt);
        let pl_id = mk_id(42);
        let pl_id_srv = pl_id.clone();

        let base = spawn_mock_http(move |method, path, auth, body| {
            // Forbidden test route
            if path.contains("forbidden0000000000000") {
                return TestMockResponse {
                    status: 403,
                    headers: vec![],
                    body: json!({"error": {"status": 403, "message": "Insufficient client scope"}}).to_string(),
                };
            }
            if method == "POST" && path == "/v1/me/playlists" {
                return TestMockResponse {
                    status: 201,
                    headers: vec![],
                    body: json!({
                        "id": pl_id_srv,
                        "name": "Synced",
                        "snapshot_id": "snap_0"
                    })
                    .to_string(),
                };
            }
            if method == "GET" && path.contains("fields=id,snapshot_id") {
                let len = store_clone.lock().len();
                return TestMockResponse {
                    status: 200,
                    headers: vec![],
                    body: json!({"snapshot_id": format!("snap_{len}")}).to_string(),
                };
            }
            if method == "GET" && path.contains("/items") {
                let items: Vec<Value> = store_clone
                    .lock()
                    .iter()
                    .map(|id| {
                        json!({
                            "item": {
                                "id": id,
                                "name": "Track",
                                "artists": [{"name": "Artist"}]
                            }
                        })
                    })
                    .collect();
                let total = items.len();
                return TestMockResponse {
                    status: 200,
                    headers: vec![],
                    body: json!({"items": items, "next": null, "total": total}).to_string(),
                };
            }
            if method == "POST" && path.contains("/items") {
                let n = post_clone.fetch_add(1, Ordering::SeqCst);
                if n == 0 {
                    // First call: 429 Retry-After: 7
                    return TestMockResponse {
                        status: 429,
                        headers: vec![("Retry-After".into(), "7".into())],
                        body: json!({"error": {"status": 429, "message": "Rate limited"}})
                            .to_string(),
                    };
                }
                if n == 1 && auth == "Bearer expired-token" {
                    // Second call: 401 Unauthorized -> triggers single refresh!
                    return TestMockResponse {
                        status: 401,
                        headers: vec![],
                        body: json!({"error": {"status": 401, "message": "Token expired"}})
                            .to_string(),
                    };
                }
                if n == 2 {
                    // Third call (now refreshed token): COMMITS items to server, then returns 504 Lost Response!
                    let v: Value = serde_json::from_str(body).unwrap();
                    let mut st = store_clone.lock();
                    for u in v["uris"].as_array().unwrap() {
                        let id = u.as_str().unwrap().trim_start_matches("spotify:track:");
                        st.push(id.to_string());
                    }
                    return TestMockResponse {
                        status: 504,
                        headers: vec![],
                        body: json!({"error": {"status": 504, "message": "Gateway Timeout"}})
                            .to_string(),
                    };
                }
                let v: Value = serde_json::from_str(body).unwrap();
                let mut st = store_clone.lock();
                for u in v["uris"].as_array().unwrap() {
                    let id = u.as_str().unwrap().trim_start_matches("spotify:track:");
                    st.push(id.to_string());
                }
                return TestMockResponse {
                    status: 201,
                    headers: vec![],
                    body: json!({"snapshot_id": format!("snap_{}", st.len())}).to_string(),
                };
            }
            TestMockResponse {
                status: 404,
                headers: vec![],
                body: "{}".to_string(),
            }
        })
        .await;

        let refresher = Arc::new(StaticRefresher {
            new_token: "fresh-token".to_string(),
            calls: AtomicUsize::new(0),
        });
        let adapter = SpotifyTransferAdapter::new(
            SpotifyTransferConfig::for_loopback_test(base),
            "expired-token",
            Some(refresher.clone()),
        )
        .unwrap();

        // Check immediate 403 error mapping
        let forbidden_err = adapter
            .read_playlist_items("forbidden0000000000000", None)
            .await
            .unwrap_err();
        assert!(matches!(forbidden_err, ProviderApiError::Forbidden(_)));

        // End-to-end TransferRunner with 429 -> 401 refresh -> 504 lost response -> reconcile!
        let tracks: Vec<TransferTrack> = (10..13)
            .map(|i| {
                TransferTrack::new(format!("Song {i}"), vec!["Artist".into()])
                    .with_duration_ms(200_000)
                    .with_provider_ref(ProviderTrackRef::new(ProviderKind::Spotify, mk_id(i)))
            })
            .collect();
        let index = CandidateIndex::build(tracks.clone(), Some(ProviderKind::Spotify));
        let dir = tempdir().unwrap();
        let journal = TransferJournal::new(dir.path().join("spotify-reconcile.json"));
        let mut job = TransferJob::new(
            ProviderKind::YouTubeMusic,
            ProviderKind::Spotify,
            "Synced",
            TransferOptions::default(),
        )
        .unwrap();

        let mut runner = TransferRunner::new(
            &adapter,
            &journal,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        runner.run_with_index(&mut job, &tracks, &index).await.unwrap();

        assert_eq!(job.phase, JobPhase::Completed);
        assert_eq!(refresher.calls.load(Ordering::SeqCst), 1);
        assert_eq!(runner.scheduler().total_waited_ms(), 7_000);
        // Server has EXACTLY 3 items — zero duplicates after 504 Lost Write Response!
        assert_eq!(playlist_items_store.lock().len(), 3);
    }
}
