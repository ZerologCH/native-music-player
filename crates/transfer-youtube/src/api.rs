//! Transfer-ONLY YouTube Data API v3 adapter.
//!
//! # Strictly Transfer-Only
//! Uses ONLY official YouTube Data API v3 metadata & playlist endpoints (`playlists`,
//! `playlistItems`, `search`, `videos`). Zero Innertube calls, zero `googlevideo.com`,
//! zero stream extraction, zero playback state.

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

use crate::portability::{
    youtube_capability_manifest, LikedFallbackOptIn, YOUTUBE_DATA_API_BASE_URL,
    YOUTUBE_MUSIC_WEB_BASE_URL,
};
use crate::quota::DEFAULT_DAILY_QUOTA_UNITS;

/// Maximum page size supported by YouTube Data API v3 list/search endpoints.
pub const YOUTUBE_MAX_RESULTS: usize = 50;

/// Optional async Google OAuth access-token refresher hooked into [`TransferProvider::refresh_auth`].
#[async_trait]
pub trait YouTubeTokenRefresher: Send + Sync {
    async fn refresh_access_token(&self) -> Result<Zeroizing<String>, ProviderApiError>;
}

/// Configuration for [`YouTubeTransferAdapter`].
#[derive(Clone)]
pub struct YouTubeTransferConfig {
    pub api_base_url: String,
    pub allow_loopback_http: bool,
    pub daily_quota_units: u64,
    pub request_timeout: Duration,
}

impl Default for YouTubeTransferConfig {
    fn default() -> Self {
        Self {
            api_base_url: YOUTUBE_DATA_API_BASE_URL.to_string(),
            allow_loopback_http: false,
            daily_quota_units: DEFAULT_DAILY_QUOTA_UNITS,
            request_timeout: Duration::from_secs(20),
        }
    }
}

impl YouTubeTransferConfig {
    /// Creates a loopback test configuration pointing at a local mock HTTP server.
    pub fn for_loopback_test(base_url: impl Into<String>) -> Self {
        Self {
            api_base_url: base_url.into(),
            allow_loopback_http: true,
            daily_quota_units: DEFAULT_DAILY_QUOTA_UNITS,
            request_timeout: Duration::from_secs(5),
        }
    }
}

/// Validates a strict 11-character YouTube Video ID (`[0-9A-Za-z_-]{11}`).
pub fn validate_youtube_video_id(id: &str) -> Result<&str, ProviderApiError> {
    if id.len() != 11
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ProviderApiError::InvalidInput(format!(
            "invalid YouTube video ID '{id}': must be 11 characters in [0-9A-Za-z_-]"
        )));
    }
    Ok(id)
}

/// Validates a YouTube Playlist ID (`[0-9A-Za-z_-]{2,128}`, including special `'LL'`).
pub fn validate_youtube_playlist_id(id: &str) -> Result<&str, ProviderApiError> {
    if !(2..=128).contains(&id.len())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ProviderApiError::InvalidInput(format!(
            "invalid YouTube playlist ID '{id}'"
        )));
    }
    Ok(id)
}

/// Parses an ISO 8601 YouTube duration string (e.g. `"PT3M45S"`, `"PT1H2M3S"`, `"PT42S"`)
/// into milliseconds.
pub fn parse_iso8601_duration_ms(raw: &str) -> Option<u64> {
    let body = raw.trim().strip_prefix("PT")?;
    if body.is_empty() {
        return None;
    }
    let mut hours = 0u64;
    let mut mins = 0u64;
    let mut secs = 0u64;
    let mut num_buf = 0u64;
    let mut has_digit = false;

    for ch in body.chars() {
        if let Some(d) = ch.to_digit(10) {
            num_buf = num_buf.checked_mul(10)?.checked_add(u64::from(d))?;
            has_digit = true;
        } else {
            if !has_digit {
                return None;
            }
            match ch {
                'H' => hours = num_buf,
                'M' => mins = num_buf,
                'S' => secs = num_buf,
                _ => return None,
            }
            num_buf = 0;
            has_digit = false;
        }
    }
    if has_digit {
        return None;
    }
    let total_secs = hours
        .checked_mul(3600)?
        .checked_add(mins.checked_mul(60)?)?
        .checked_add(secs)?;
    total_secs.checked_mul(1_000)
}

fn validate_api_base_url(raw: &str, allow_loopback: bool) -> Result<String, ProviderApiError> {
    let parsed = Url::parse(raw)
        .map_err(|e| ProviderApiError::InvalidInput(format!("invalid YouTube base URL: {e}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderApiError::InvalidInput(
            "YouTube base URL must not contain embedded credentials".to_string(),
        ));
    }
    match parsed.scheme() {
        "https" => {
            let is_official = matches!(
                parsed.host(),
                Some(Host::Domain(d)) if d.trim_end_matches('.').eq_ignore_ascii_case("www.googleapis.com")
            );
            if !is_official && !allow_loopback {
                return Err(ProviderApiError::InvalidInput(
                    "production YouTube base URL must target https://www.googleapis.com".to_string(),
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
                "unsupported YouTube base URL scheme '{other}'"
            )));
        }
    }
    Ok(raw.trim_end_matches('/').to_string())
}

/// Transfer-ONLY YouTube Data API v3 adapter.
pub struct YouTubeTransferAdapter {
    client: Client,
    api_base_url: String,
    daily_quota_units: u64,
    /// Access token held strictly in zeroized memory; never serialized or logged.
    access_token: RwLock<Zeroizing<String>>,
    refresher: Option<Arc<dyn YouTubeTokenRefresher>>,
}

impl fmt::Debug for YouTubeTransferAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("YouTubeTransferAdapter")
            .field("api_base_url", &self.api_base_url)
            .field("daily_quota_units", &self.daily_quota_units)
            .field("access_token", &"<REDACTED>")
            .finish()
    }
}

impl YouTubeTransferAdapter {
    pub fn new(
        config: YouTubeTransferConfig,
        access_token: impl Into<String>,
        refresher: Option<Arc<dyn YouTubeTokenRefresher>>,
    ) -> Result<Self, ProviderApiError> {
        let base = validate_api_base_url(&config.api_base_url, config.allow_loopback_http)?;
        let token = access_token.into();
        if token.trim().is_empty() {
            return Err(ProviderApiError::InvalidInput(
                "YouTube OAuth access token must not be empty".to_string(),
            ));
        }
        let client = Client::builder()
            .timeout(config.request_timeout)
            .user_agent(concat!("zerolog-transfer-youtube/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| ProviderApiError::Network(format!("HTTP client init failed: {e}")))?;

        Ok(Self {
            client,
            api_base_url: base,
            daily_quota_units: config.daily_quota_units,
            access_token: RwLock::new(Zeroizing::new(token)),
            refresher,
        })
    }

    /// Hydrates up to 50 YouTube video IDs per request via `videos.list` (1 quota unit/call),
    /// useful for enriching bare Video IDs imported from Google Takeout CSVs.
    pub async fn hydrate_video_metadata(
        &self,
        video_ids: &[String],
    ) -> Result<Vec<TransferTrack>, ProviderApiError> {
        if video_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut results = Vec::with_capacity(video_ids.len());
        for chunk in video_ids.chunks(YOUTUBE_MAX_RESULTS) {
            let mut validated = Vec::with_capacity(chunk.len());
            for id in chunk {
                validated.push(validate_youtube_video_id(id)?);
            }
            let joined = validated.join(",");
            let mut url = Url::parse(&format!("{}/videos", self.api_base_url))
                .map_err(|e| ProviderApiError::InvalidInput(e.to_string()))?;
            url.query_pairs_mut()
                .append_pair("part", "snippet,contentDetails")
                .append_pair("id", &joined);

            let resp: YtListResponse<YtVideoResource> = self
                .send_json_request(Method::GET, url.as_str(), None)
                .await?;
            for item in resp.items {
                let idx = results.len();
                let duration_ms = item
                    .content_details
                    .as_ref()
                    .and_then(|c| c.duration.as_deref())
                    .and_then(parse_iso8601_duration_ms);
                let artist = item
                    .snippet
                    .channel_title
                    .as_deref()
                    .map(clean_youtube_artist)
                    .filter(|s| !s.is_empty())
                    .map(|a| vec![a])
                    .unwrap_or_default();
                let mut track = TransferTrack::new(item.snippet.title, artist)
                    .with_occurrence_index(idx)
                    .with_provider_ref(
                        ProviderTrackRef::new(ProviderKind::YouTubeMusic, &item.id)
                            .with_canonical_url(format!(
                                "{YOUTUBE_MUSIC_WEB_BASE_URL}/watch?v={}",
                                item.id
                            )),
                    );
                track.duration_ms = duration_ms;
                results.push(track);
            }
        }
        Ok(results)
    }

    /// Direct YouTube Music Liked Songs write is unconditionally **BLOCKED** (no official API).
    /// ZeroLog Music NEVER silently creates a fake playlist pretending to be Liked Songs.
    pub async fn write_liked_songs_direct(
        &self,
        _video_ids: &[String],
    ) -> Result<(), ProviderApiError> {
        Err(ProviderApiError::Blocked {
            reason: "Direct writes to YouTube Music Liked Songs are BLOCKED: Google provides no \
                official public API for writing YouTube Music Liked Songs. Use \
                create_labelled_liked_fallback_playlist() ONLY with explicit user confirmation."
                .to_string(),
            policy_ref: "YouTube Data API v3 Platform Limits".to_string(),
        })
    }

    /// Direct YouTube Music Saved Albums write is unconditionally **BLOCKED** (no official API).
    pub async fn write_saved_albums_direct(
        &self,
        _album_ids: &[String],
    ) -> Result<(), ProviderApiError> {
        Err(ProviderApiError::Blocked {
            reason: "Direct writes to YouTube Music Saved Albums are BLOCKED: Google provides no \
                official public API for saving albums to a user's YouTube Music library."
                .to_string(),
            policy_ref: "YouTube Data API v3 Platform Limits".to_string(),
        })
    }

    /// Direct Google Data Portability API calls are **BLOCKED** pending Google OAuth
    /// Verification & regional eligibility checks (use local Google Takeout import instead).
    pub async fn request_data_portability_export(&self) -> Result<(), ProviderApiError> {
        Err(ProviderApiError::Blocked {
            reason: "Direct Google Data Portability API requires Google OAuth restricted-scope \
                verification and regional eligibility checks (EEA/supported regions). Import your \
                Google Takeout archive locally using transfer-formats::takeout."
                .to_string(),
            policy_ref: "Google Data Portability API Verification & Regional Eligibility"
                .to_string(),
        })
    }

    /// Explicit opt-in fallback that creates a **transparently labelled private playlist**
    /// ONLY when `opt_in.user_confirmed == true`.
    pub async fn create_labelled_liked_fallback_playlist(
        &self,
        opt_in: &LikedFallbackOptIn,
    ) -> Result<CreatedPlaylist, ProviderApiError> {
        let (title, description) = opt_in.build_labelled_playlist_meta()?;
        self.create_playlist(CreatePlaylistRequest {
            name: title,
            description: Some(description),
            is_public: false,
        })
        .await
    }

    async fn send_json_request<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        url: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<T, ProviderApiError> {
        let token = self.access_token.read().clone();
        let mut req = self.client.request(method, url).bearer_auth(&*token);
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let resp = req.send().await.map_err(|e| {
            if e.is_timeout() {
                ProviderApiError::Timeout(format!("YouTube Data API request timed out: {e}"))
            } else {
                ProviderApiError::Network(format!("YouTube Data API network error: {e}"))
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
                ProviderApiError::InvalidResponse(format!("YouTube JSON decode error: {e}"))
            });
        }

        let err_body = resp.text().await.unwrap_or_default();
        let (reason_code, message) = extract_youtube_error(&err_body);
        let detail = message.unwrap_or_else(|| {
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
            StatusCode::FORBIDDEN => {
                // Distinguish quota exhaustion from permanent permission revocation!
                let is_quota = reason_code.as_deref().is_some_and(|r| {
                    matches!(
                        r,
                        "quotaExceeded"
                            | "dailyLimitExceeded"
                            | "userRateLimitExceeded"
                            | "rateLimitExceeded"
                    )
                });
                if is_quota {
                    // Explicitly leave reset_at = None — NEVER fabricate an unknown reset time!
                    Err(ProviderApiError::QuotaExhausted {
                        reset_at: None,
                        message: detail,
                    })
                } else {
                    Err(ProviderApiError::Forbidden(detail))
                }
            }
            StatusCode::NOT_FOUND => Err(ProviderApiError::NotFound(detail)),
            StatusCode::GATEWAY_TIMEOUT | StatusCode::REQUEST_TIMEOUT => {
                Err(ProviderApiError::Timeout(detail))
            }
            s if s.is_server_error() => Err(ProviderApiError::InvalidResponse(format!(
                "YouTube Data API HTTP {}: {detail}",
                s.as_u16()
            ))),
            s => Err(ProviderApiError::InvalidInput(format!(
                "YouTube Data API HTTP {}: {detail}",
                s.as_u16()
            ))),
        }
    }
}

#[async_trait]
impl TransferProvider for YouTubeTransferAdapter {
    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::YouTubeMusic
    }

    fn capabilities(&self) -> TransferCapabilityManifest {
        youtube_capability_manifest(Some(self.daily_quota_units))
    }

    async fn read_playlists(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferPlaylist>, ProviderApiError> {
        let limit = cursor
            .as_ref()
            .map(|c| c.limit)
            .unwrap_or(YOUTUBE_MAX_RESULTS)
            .clamp(1, YOUTUBE_MAX_RESULTS);
        let mut url = Url::parse(&format!("{}/playlists", self.api_base_url))
            .map_err(|e| ProviderApiError::InvalidInput(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("part", "snippet,status,contentDetails")
                .append_pair("mine", "true")
                .append_pair("maxResults", &limit.to_string());
            if let Some(tok) = cursor.as_ref().and_then(|c| c.token.as_deref()) {
                pairs.append_pair("pageToken", tok);
            }
        }

        let resp: YtListResponse<YtPlaylistResource> = self
            .send_json_request(Method::GET, url.as_str(), None)
            .await?;

        let items = resp
            .items
            .into_iter()
            .map(|p| {
                let mut pl = TransferPlaylist::new(p.snippet.title);
                pl.id = Some(p.id.clone());
                pl.description = p.snippet.description.filter(|d| !d.trim().is_empty());
                pl.is_public = p
                    .status
                    .and_then(|s| s.privacy_status)
                    .map(|v| v.eq_ignore_ascii_case("public"));
                pl.provider_ref = Some(
                    ProviderTrackRef::new(ProviderKind::YouTubeMusic, &p.id)
                        .with_canonical_url(format!(
                            "{YOUTUBE_MUSIC_WEB_BASE_URL}/playlist?list={}",
                            p.id
                        )),
                );
                pl
            })
            .collect();

        let next_cursor = resp
            .next_page_token
            .map(|tok| PageCursor::with_token(tok, limit));
        let total = resp.page_info.and_then(|p| p.total_results);
        Ok(TransferPage {
            items,
            next_cursor,
            total,
        })
    }

    async fn read_playlist_items(
        &self,
        playlist_id: &str,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        let valid_pl = validate_youtube_playlist_id(playlist_id)?;
        let limit = cursor
            .as_ref()
            .map(|c| c.limit)
            .unwrap_or(YOUTUBE_MAX_RESULTS)
            .clamp(1, YOUTUBE_MAX_RESULTS);
        let base_offset = cursor.as_ref().map(|c| c.offset).unwrap_or(0);

        let mut url = Url::parse(&format!("{}/playlistItems", self.api_base_url))
            .map_err(|e| ProviderApiError::InvalidInput(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("part", "snippet,contentDetails")
                .append_pair("playlistId", valid_pl)
                .append_pair("maxResults", &limit.to_string());
            if let Some(tok) = cursor.as_ref().and_then(|c| c.token.as_deref()) {
                pairs.append_pair("pageToken", tok);
            }
        }

        let resp: YtListResponse<YtPlaylistItemResource> = self
            .send_json_request(Method::GET, url.as_str(), None)
            .await?;

        let mut items = Vec::with_capacity(resp.items.len());
        for (i, item) in resp.items.into_iter().enumerate() {
            let video_id = item
                .content_details
                .and_then(|c| c.video_id)
                .or_else(|| item.snippet.resource_id.and_then(|r| r.video_id));
            let Some(vid) = video_id.filter(|s| !s.is_empty()) else {
                continue;
            };
            let artist_str = item
                .snippet
                .video_owner_channel_title
                .or(item.snippet.channel_title)
                .map(|s| clean_youtube_artist(&s))
                .filter(|s| !s.is_empty());
            let artists = artist_str.map(|a| vec![a]).unwrap_or_default();
            let pos = item.snippet.position.unwrap_or(base_offset + i);
            items.push(
                TransferTrack::new(item.snippet.title, artists)
                    .with_occurrence_index(pos)
                    .with_provider_ref(
                        ProviderTrackRef::new(ProviderKind::YouTubeMusic, &vid)
                            .with_canonical_url(format!(
                                "{YOUTUBE_MUSIC_WEB_BASE_URL}/watch?v={vid}"
                            )),
                    ),
            );
        }

        let next_cursor = resp.next_page_token.map(|tok| PageCursor {
            offset: base_offset + items.len(),
            token: Some(tok),
            limit,
        });
        let total = resp.page_info.and_then(|p| p.total_results);
        Ok(TransferPage {
            items,
            next_cursor,
            total,
        })
    }

    async fn read_liked_tracks(
        &self,
        cursor: Option<PageCursor>,
    ) -> Result<TransferPage<TransferTrack>, ProviderApiError> {
        // Official YouTube Data API v3 exposes liked videos under the special 'LL' playlist ID.
        self.read_playlist_items("LL", cursor).await
    }

    async fn search_candidates(
        &self,
        track: &TransferTrack,
        limit: usize,
    ) -> Result<Vec<TransferTrack>, ProviderApiError> {
        let cap = limit.clamp(1, 25);
        let q = if let Some(artist) = track.primary_artist() {
            format!("{} {}", artist.trim(), track.title.trim())
        } else {
            track.title.trim().to_string()
        };
        if q.trim().is_empty() {
            return Ok(Vec::new());
        }

        let mut url = Url::parse(&format!("{}/search", self.api_base_url))
            .map_err(|e| ProviderApiError::InvalidInput(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("part", "snippet")
            .append_pair("type", "video")
            .append_pair("videoCategoryId", "10") // Music category
            .append_pair("q", &q)
            .append_pair("maxResults", &cap.to_string());

        let resp: YtListResponse<YtSearchItem> = self
            .send_json_request(Method::GET, url.as_str(), None)
            .await?;

        let mut out = Vec::with_capacity(resp.items.len());
        for (i, item) in resp.items.into_iter().enumerate() {
            let Some(vid) = item.id.video_id.filter(|s| !s.is_empty()) else {
                continue;
            };
            let artists = item
                .snippet
                .channel_title
                .map(|c| clean_youtube_artist(&c))
                .filter(|s| !s.is_empty())
                .map(|a| vec![a])
                .unwrap_or_default();
            out.push(
                TransferTrack::new(item.snippet.title, artists)
                    .with_occurrence_index(i)
                    .with_provider_ref(
                        ProviderTrackRef::new(ProviderKind::YouTubeMusic, &vid)
                            .with_canonical_url(format!(
                                "{YOUTUBE_MUSIC_WEB_BASE_URL}/watch?v={vid}"
                            )),
                    ),
            );
        }
        Ok(out)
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
        let privacy = if req.is_public { "public" } else { "private" };
        let url = format!("{}/playlists?part=snippet,status", self.api_base_url);
        let body = json!({
            "snippet": {
                "title": req.name,
                "description": req.description.unwrap_or_default(),
            },
            "status": {
                "privacyStatus": privacy,
            }
        });
        let dto: YtPlaylistResource = self
            .send_json_request(Method::POST, &url, Some(&body))
            .await?;
        let valid_id = validate_youtube_playlist_id(&dto.id)?.to_string();
        Ok(CreatedPlaylist {
            canonical_url: Some(format!(
                "{YOUTUBE_MUSIC_WEB_BASE_URL}/playlist?list={valid_id}"
            )),
            id: valid_id,
            name: dto.snippet.title,
            snapshot_id: None,
        })
    }

    async fn add_playlist_items(
        &self,
        playlist_id: &str,
        track_ids: &[String],
    ) -> Result<AddItemsResult, ProviderApiError> {
        let valid_pl = validate_youtube_playlist_id(playlist_id)?;
        if track_ids.is_empty() {
            return Ok(AddItemsResult {
                added_count: 0,
                snapshot_id: None,
            });
        }
        // Validate all video IDs before issuing any quota-bearing insert!
        for vid in track_ids {
            validate_youtube_video_id(vid)?;
        }

        // YouTube Data API v3 has no batch insert endpoint: inserts 1 item per POST (50 units each).
        let url = format!("{}/playlistItems?part=snippet", self.api_base_url);
        let mut added = 0usize;
        for vid in track_ids {
            let body = json!({
                "snippet": {
                    "playlistId": valid_pl,
                    "resourceId": {
                        "kind": "youtube#video",
                        "videoId": vid,
                    }
                }
            });
            let _inserted: serde_json::Value = self
                .send_json_request(Method::POST, &url, Some(&body))
                .await?;
            added += 1;
        }

        Ok(AddItemsResult {
            added_count: added,
            snapshot_id: None,
        })
    }

    async fn read_destination_snapshot(
        &self,
        playlist_id: &str,
    ) -> Result<DestinationSnapshot, ProviderApiError> {
        let valid_pl = validate_youtube_playlist_id(playlist_id)?;
        let mut all_ids = Vec::new();
        let mut cursor = Some(PageCursor::first(YOUTUBE_MAX_RESULTS));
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
            None,
            all_ids,
        ))
    }

    async fn refresh_auth(&self) -> Result<(), ProviderApiError> {
        let Some(refresher) = &self.refresher else {
            return Err(ProviderApiError::NotSupported(
                "no YouTubeTokenRefresher configured".to_string(),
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

fn clean_youtube_artist(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_suffix(" - Topic")
        .or_else(|| trimmed.strip_suffix(" - topic"))
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

fn extract_youtube_error(body: &str) -> (Option<String>, Option<String>) {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(body) else {
        return (None, None);
    };
    let err = val.get("error");
    let message = err
        .and_then(|e| e.get("message"))
        .and_then(|m| m.as_str())
        .map(ToString::to_string);
    let reason = err
        .and_then(|e| e.get("errors"))
        .and_then(|arr| arr.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("reason"))
        .and_then(|r| r.as_str())
        .map(ToString::to_string);
    (reason, message)
}

// ============================================================================
// Minimal YouTube Data API v3 DTOs (metadata ONLY — zero stream/media fields)
// ============================================================================

#[derive(Debug, Deserialize)]
struct YtListResponse<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(rename = "pageInfo")]
    page_info: Option<YtPageInfo>,
}

#[derive(Debug, Deserialize)]
struct YtPageInfo {
    #[serde(rename = "totalResults")]
    total_results: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistResource {
    id: String,
    snippet: YtPlaylistSnippet,
    status: Option<YtPlaylistStatus>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistSnippet {
    #[serde(default)]
    title: String,
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistStatus {
    #[serde(rename = "privacyStatus")]
    privacy_status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistItemResource {
    snippet: YtPlaylistItemSnippet,
    #[serde(rename = "contentDetails")]
    content_details: Option<YtPlaylistItemContentDetails>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistItemSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "channelTitle")]
    channel_title: Option<String>,
    #[serde(rename = "videoOwnerChannelTitle")]
    video_owner_channel_title: Option<String>,
    position: Option<usize>,
    #[serde(rename = "resourceId")]
    resource_id: Option<YtResourceId>,
}

#[derive(Debug, Deserialize)]
struct YtPlaylistItemContentDetails {
    #[serde(rename = "videoId")]
    video_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtResourceId {
    #[serde(rename = "videoId")]
    video_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtSearchItem {
    id: YtSearchId,
    snippet: YtSearchSnippet,
}

#[derive(Debug, Deserialize)]
struct YtSearchId {
    #[serde(rename = "videoId")]
    video_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtSearchSnippet {
    #[serde(default)]
    title: String,
    #[serde(rename = "channelTitle")]
    channel_title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YtVideoResource {
    id: String,
    snippet: YtSearchSnippet,
    #[serde(rename = "contentDetails")]
    content_details: Option<YtVideoContentDetails>,
}

#[derive(Debug, Deserialize)]
struct YtVideoContentDetails {
    duration: Option<String>,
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
    use crate::portability::LIKED_FALLBACK_LABEL_PREFIX;

    struct MockHttpResp {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    }

    async fn spawn_mock_yt<F>(handler: F) -> String
    where
        F: Fn(&str, &str, &str, &str) -> MockHttpResp + Send + Sync + 'static,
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
        format!("http://{addr}/youtube/v3")
    }

    #[test]
    fn validates_ids_iso8601_duration_and_honest_manifest_separation() {
        assert!(validate_youtube_video_id("dQw4w9WgXcQ").is_ok());
        assert!(validate_youtube_video_id("short").is_err());
        assert!(validate_youtube_video_id("../evil1234").is_err());
        assert_eq!(parse_iso8601_duration_ms("PT3M45S"), Some(225_000));
        assert_eq!(parse_iso8601_duration_ms("PT1H2M3S"), Some(3_723_000));
        assert_eq!(parse_iso8601_duration_ms("PT50S"), Some(50_000));

        let m = youtube_capability_manifest(None);
        assert_eq!(m.max_write_batch_size, 1);
        assert_eq!(m.daily_quota_units, Some(10_000));
        // Direct Liked Songs & Saved Albums writes are BLOCKED!
        assert_eq!(
            m.status_for(TransferDirection::Write, TransferDataType::LikedTracks),
            CapabilityStatus::Blocked
        );
        assert_eq!(
            m.status_for(TransferDirection::Write, TransferDataType::SavedAlbums),
            CapabilityStatus::Blocked
        );
        // Direct Data Portability API is BLOCKED; local Takeout is PASS!
        assert_eq!(
            m.status_for(TransferDirection::Read, TransferDataType::DataPortabilityApi),
            CapabilityStatus::Blocked
        );
        assert_eq!(
            m.status_for(TransferDirection::Read, TransferDataType::TakeoutArchive),
            CapabilityStatus::Pass
        );
    }

    #[tokio::test]
    async fn direct_liked_write_and_portability_blocked_and_fallback_requires_confirmation() {
        let created_title: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let title_srv = Arc::clone(&created_title);

        let base = spawn_mock_yt(move |method, path, _auth, body| {
            if method == "POST" && path.starts_with("/youtube/v3/playlists") {
                let v: Value = serde_json::from_str(body).unwrap();
                let t = v["snippet"]["title"].as_str().unwrap().to_string();
                let privacy = v["status"]["privacyStatus"].as_str().unwrap();
                assert_eq!(privacy, "private");
                *title_srv.lock() = Some(t.clone());
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({
                        "id": "PLfallback123456",
                        "snippet": { "title": t },
                        "status": { "privacyStatus": "private" }
                    })
                    .to_string(),
                };
            }
            MockHttpResp {
                status: 404,
                headers: vec![],
                body: "{}".to_string(),
            }
        })
        .await;

        let adapter = YouTubeTransferAdapter::new(
            YouTubeTransferConfig::for_loopback_test(base),
            "yt-token",
            None,
        )
        .unwrap();

        assert!(matches!(
            adapter.write_liked_songs_direct(&["dQw4w9WgXcQ".into()]).await,
            Err(ProviderApiError::Blocked { .. })
        ));
        assert!(matches!(
            adapter.write_saved_albums_direct(&["MPREb_123".into()]).await,
            Err(ProviderApiError::Blocked { .. })
        ));
        assert!(matches!(
            adapter.request_data_portability_export().await,
            Err(ProviderApiError::Blocked { .. })
        ));

        // Unconfirmed fallback opt-in MUST be rejected!
        let unconfirmed = LikedFallbackOptIn {
            user_confirmed: false,
            base_playlist_name: "My Likes".into(),
            extra_description: None,
        };
        assert!(matches!(
            adapter
                .create_labelled_liked_fallback_playlist(&unconfirmed)
                .await,
            Err(ProviderApiError::Blocked { .. })
        ));

        // Confirmed fallback creates transparently labelled PRIVATE playlist!
        let confirmed = LikedFallbackOptIn {
            user_confirmed: true,
            base_playlist_name: "My Likes".into(),
            extra_description: None,
        };
        let created = adapter
            .create_labelled_liked_fallback_playlist(&confirmed)
            .await
            .unwrap();
        assert!(created.name.starts_with(LIKED_FALLBACK_LABEL_PREFIX));
        assert!(created_title
            .lock()
            .as_deref()
            .unwrap()
            .contains(LIKED_FALLBACK_LABEL_PREFIX));
    }

    #[tokio::test]
    async fn mock_http_pagination_search_hydration_and_quota_exhaustion_pause() {
        let inserted_videos: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let ins_srv = Arc::clone(&inserted_videos);
        let insert_calls = Arc::new(AtomicUsize::new(0));
        let calls_srv = Arc::clone(&insert_calls);

        let base = spawn_mock_yt(move |method, path, _auth, body| {
            // Paginated playlistItems.list
            if method == "GET" && path.starts_with("/youtube/v3/playlistItems") {
                if path.contains("playlistId=PLpaged12345") {
                    if !path.contains("pageToken=") {
                        return MockHttpResp {
                            status: 200,
                            headers: vec![],
                            body: json!({
                                "items": [{
                                    "snippet": {
                                        "title": "Song 1",
                                        "videoOwnerChannelTitle": "Kavinsky - Topic",
                                        "position": 0,
                                        "resourceId": {"videoId": "vid00000001"}
                                    },
                                    "contentDetails": {"videoId": "vid00000001"}
                                }],
                                "nextPageToken": "PAGE_2",
                                "pageInfo": {"totalResults": 2}
                            })
                            .to_string(),
                        };
                    } else {
                        return MockHttpResp {
                            status: 200,
                            headers: vec![],
                            body: json!({
                                "items": [{
                                    "snippet": {
                                        "title": "Song 2",
                                        "videoOwnerChannelTitle": "Daft Punk - Topic",
                                        "position": 1,
                                        "resourceId": {"videoId": "vid00000002"}
                                    },
                                    "contentDetails": {"videoId": "vid00000002"}
                                }],
                                "pageInfo": {"totalResults": 2}
                            })
                            .to_string(),
                        };
                    }
                }
                // Snapshot read for created playlist
                let items: Vec<Value> = ins_srv
                    .lock()
                    .iter()
                    .enumerate()
                    .map(|(idx, vid)| {
                        json!({
                            "snippet": {
                                "title": format!("Item {idx}"),
                                "position": idx,
                                "resourceId": {"videoId": vid}
                            },
                            "contentDetails": {"videoId": vid}
                        })
                    })
                    .collect();
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({"items": items}).to_string(),
                };
            }
            // videos.list hydration
            if method == "GET" && path.starts_with("/youtube/v3/videos") {
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({
                        "items": [{
                            "id": "dQw4w9WgXcQ",
                            "snippet": {
                                "title": "Never Gonna Give You Up",
                                "channelTitle": "Rick Astley - Topic"
                            },
                            "contentDetails": {"duration": "PT3M33S"}
                        }]
                    })
                    .to_string(),
                };
            }
            // search.list
            if method == "GET" && path.starts_with("/youtube/v3/search") {
                assert!(path.contains("videoCategoryId=10"));
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({
                        "items": [{
                            "id": {"videoId": "dQw4w9WgXcQ"},
                            "snippet": {
                                "title": "Never Gonna Give You Up",
                                "channelTitle": "Rick Astley - Topic"
                            }
                        }]
                    })
                    .to_string(),
                };
            }
            // playlists.insert
            if method == "POST" && path.starts_with("/youtube/v3/playlists") {
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({
                        "id": "PLquotaTest123",
                        "snippet": {"title": "MultiDay"},
                        "status": {"privacyStatus": "private"}
                    })
                    .to_string(),
                };
            }
            // playlistItems.insert: succeeds on 1st item, returns 403 quotaExceeded on 2nd item, then succeeds after resume!
            if method == "POST" && path.starts_with("/youtube/v3/playlistItems") {
                let n = calls_srv.fetch_add(1, Ordering::SeqCst);
                if n == 1 {
                    return MockHttpResp {
                        status: 403,
                        headers: vec![],
                        body: json!({
                            "error": {
                                "code": 403,
                                "message": "The request cannot be completed because you have exceeded your quota.",
                                "errors": [{"reason": "quotaExceeded", "domain": "youtube.quota"}]
                            }
                        })
                        .to_string(),
                    };
                }
                let v: Value = serde_json::from_str(body).unwrap();
                let vid = v["snippet"]["resourceId"]["videoId"]
                    .as_str()
                    .unwrap()
                    .to_string();
                ins_srv.lock().push(vid);
                return MockHttpResp {
                    status: 200,
                    headers: vec![],
                    body: json!({"id": format!("pi_{n}")}).to_string(),
                };
            }
            // Permanent non-quota 403 check
            if method == "GET" && path.starts_with("/youtube/v3/playlists") {
                return MockHttpResp {
                    status: 403,
                    headers: vec![],
                    body: json!({
                        "error": {
                            "code": 403,
                            "message": "Insufficient Permission",
                            "errors": [{"reason": "insufficientPermissions"}]
                        }
                    })
                    .to_string(),
                };
            }
            MockHttpResp {
                status: 404,
                headers: vec![],
                body: "{}".to_string(),
            }
        })
        .await;

        let adapter = YouTubeTransferAdapter::new(
            YouTubeTransferConfig::for_loopback_test(base),
            "yt-token",
            None,
        )
        .unwrap();

        // 1. Paginated read via pageToken + "- Topic" cleanup
        let p1 = adapter
            .read_playlist_items("PLpaged12345", None)
            .await
            .unwrap();
        assert_eq!(p1.items.len(), 1);
        assert_eq!(p1.items[0].artists, vec!["Kavinsky"]);
        let p2 = adapter
            .read_playlist_items("PLpaged12345", p1.next_cursor)
            .await
            .unwrap();
        assert_eq!(p2.items.len(), 1);
        assert_eq!(p2.items[0].artists, vec!["Daft Punk"]);

        // 2. Hydration + search
        let hydrated = adapter
            .hydrate_video_metadata(&["dQw4w9WgXcQ".into()])
            .await
            .unwrap();
        assert_eq!(hydrated[0].duration_ms, Some(213_000));
        let searched = adapter.search_candidates(&hydrated[0], 5).await.unwrap();
        assert_eq!(searched.len(), 1);

        // 3. Permanent non-quota 403 maps to Forbidden (NOT QuotaExhausted!)
        assert!(matches!(
            adapter.read_playlists(None).await,
            Err(ProviderApiError::Forbidden(_))
        ));

        // 4. End-to-end TransferRunner pauses cleanly in AwaitingQuota on 403 quotaExceeded,
        //    preserves quota_reset_hint = None, and completes cleanly on resume!
        let tracks = vec![
            TransferTrack::new("Track 1", vec!["Artist".into()])
                .with_provider_ref(ProviderTrackRef::new(
                    ProviderKind::YouTubeMusic,
                    "vid00000001",
                )),
            TransferTrack::new("Track 2", vec!["Artist".into()])
                .with_provider_ref(ProviderTrackRef::new(
                    ProviderKind::YouTubeMusic,
                    "vid00000002",
                )),
        ];
        let index = CandidateIndex::build(tracks.clone(), Some(ProviderKind::YouTubeMusic));
        let dir = tempdir().unwrap();
        let journal = TransferJournal::new(dir.path().join("yt-quota-job.json"));
        let mut job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTubeMusic,
            "MultiDay",
            TransferOptions {
                batch_size: 1,
                ..Default::default()
            },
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
        assert_eq!(job.phase, JobPhase::AwaitingQuota);
        assert_eq!(job.quota_reset_hint, None);
        assert_eq!(inserted_videos.lock().len(), 1);

        // Resume next day -> inserts remaining 2nd item only, zero duplicates!
        let mut resumed = journal.load().unwrap();
        resumed.resume().unwrap();
        runner
            .run_with_index(&mut resumed, &tracks, &index)
            .await
            .unwrap();
        assert_eq!(resumed.phase, JobPhase::Completed);
        assert_eq!(
            *inserted_videos.lock(),
            vec!["vid00000001".to_string(), "vid00000002".to_string()]
        );
    }
}
