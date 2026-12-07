//! Self-hosted Jellyfin REST client provider (`JellyfinProvider`).
//!
//! Authenticates against a user-configured Jellyfin server using the standard
//! `Authorization: MediaBrowser ...` header while keeping `access_token` strictly
//! inside [`nmp_auth::SecretString`] (zeroized on drop and never logged).

use std::collections::HashMap;
use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use nmp_auth::SecretString;
use nmp_core::{
    AccountId, AccountStatus, ArtworkRef, CapabilitySet, PlaybackBackend, PlaybackSource, Playlist,
    PolicyGate, ProviderId, Track, TrackRef,
};
use parking_lot::RwLock;
use reqwest::header::{HeaderValue, AUTHORIZATION, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use url::Url;

use crate::traits::{
    parse_retry_after_header, MusicProvider, Page, PageRequest, ProviderError, SearchResult,
};

const JELLYFIN_CLIENT_NAME: &str = "ZeroLog Native Music Player";
const JELLYFIN_DEVICE_NAME: &str = "Desktop";
const JELLYFIN_CLIENT_VERSION: &str = "0.1.0";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PAGE_LIMIT: u32 = 200;
/// Jellyfin `RunTimeTicks` uses 100-nanosecond intervals (10,000 ticks per millisecond).
const TICKS_PER_MS: u64 = 10_000;

/// Connection configuration for a user-hosted Jellyfin server.
///
/// `access_token` is wrapped in [`SecretString`] so `Debug` output always emits `[REDACTED]`.
#[derive(Clone, Debug)]
pub struct JellyfinServerConfig {
    pub base_url: String,
    pub user_id: String,
    pub access_token: SecretString,
    pub device_id: String,
}

impl JellyfinServerConfig {
    /// Validates and constructs a new [`JellyfinServerConfig`].
    pub fn new(
        base_url: impl Into<String>,
        user_id: impl Into<String>,
        access_token: SecretString,
        device_id: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let (normalized_base_url, _host) = normalize_server_base_url(&base_url.into())?;
        let user_id = validate_path_segment("user_id", &user_id.into())?;
        let device_id = validate_header_token("device_id", &device_id.into())?;
        let _ = validate_header_token("access_token", access_token.expose_secret())?;

        Ok(Self {
            base_url: normalized_base_url,
            user_id,
            access_token,
            device_id,
        })
    }

    /// Formats the `Authorization: MediaBrowser ...` header value for Jellyfin API calls.
    fn authorization_header_value(&self) -> Result<HeaderValue, ProviderError> {
        let raw = format!(
            "MediaBrowser Client=\"{JELLYFIN_CLIENT_NAME}\", Device=\"{JELLYFIN_DEVICE_NAME}\", DeviceId=\"{}\", Version=\"{JELLYFIN_CLIENT_VERSION}\", Token=\"{}\"",
            self.device_id,
            self.access_token.expose_secret(),
        );
        HeaderValue::from_str(&raw).map_err(|_| {
            ProviderError::InvalidInput(
                "invalid characters in Jellyfin authorization header".into(),
            )
        })
    }
}

#[derive(Clone)]
struct JellyfinSession {
    config: JellyfinServerConfig,
    account_id: AccountId,
    display_name: String,
}

#[derive(Default)]
struct JellyfinState {
    session: Option<JellyfinSession>,
    status: AccountStatus,
}

/// Self-hosted Jellyfin [`MusicProvider`] implementation.
///
/// Starts in [`AccountStatus::Disconnected`] via [`JellyfinProvider::new_default`]
/// until the user configures their own Jellyfin server.
pub struct JellyfinProvider {
    client: Client,
    state: RwLock<JellyfinState>,
}

impl fmt::Debug for JellyfinProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.state.read();
        f.debug_struct("JellyfinProvider")
            .field("configured", &guard.session.is_some())
            .field("status", &guard.status)
            .finish()
    }
}

impl JellyfinProvider {
    /// Creates a new [`JellyfinProvider`] in [`AccountStatus::Disconnected`] state.
    pub fn new_default() -> Self {
        Self {
            client: build_http_client(),
            state: RwLock::new(JellyfinState {
                session: None,
                status: AccountStatus::Disconnected,
            }),
        }
    }

    /// Creates a new [`JellyfinProvider`] pre-configured with a validated server config.
    pub fn with_config(config: JellyfinServerConfig) -> Result<Self, ProviderError> {
        let provider = Self::new_default();
        provider.configure(config)?;
        Ok(provider)
    }

    /// Configures or replaces the active Jellyfin server credentials and marks the
    /// account [`AccountStatus::Connected`].
    pub fn configure(&self, config: JellyfinServerConfig) -> Result<(), ProviderError> {
        let validated = JellyfinServerConfig::new(
            config.base_url,
            config.user_id,
            config.access_token,
            config.device_id,
        )?;
        let (_base, host) = normalize_server_base_url(&validated.base_url)?;
        let display_name = format!("{}@{}", validated.user_id, host);
        let account_id = AccountId::new(format!("jellyfin:{display_name}"));

        let mut guard = self.state.write();
        guard.status = AccountStatus::Connected {
            display_name: display_name.clone(),
        };
        guard.session = Some(JellyfinSession {
            config: validated,
            account_id,
            display_name,
        });
        Ok(())
    }

    /// Returns `true` if server credentials are currently configured in memory.
    pub fn is_configured(&self) -> bool {
        self.state.read().session.is_some()
    }

    /// Calls `GET /Users/{userId}` to verify server reachability and token validity.
    pub async fn ping(&self) -> Result<(), ProviderError> {
        let session = self.require_session()?;
        let path = format!("/Users/{}", session.config.user_id);
        match self
            .get_json::<serde_json::Value>(&session.config, &path, &[])
            .await
        {
            Ok(_) => {
                let mut guard = self.state.write();
                if let Some(active) = &guard.session {
                    guard.status = AccountStatus::Connected {
                        display_name: active.display_name.clone(),
                    };
                }
                Ok(())
            }
            Err(ProviderError::Unauthorized) => {
                let mut guard = self.state.write();
                if guard.session.is_some() {
                    guard.status = AccountStatus::NeedsRefresh {
                        reason: "Jellyfin server rejected access token".to_string(),
                    };
                }
                Err(ProviderError::Unauthorized)
            }
            Err(err) => Err(err),
        }
    }

    fn require_session(&self) -> Result<JellyfinSession, ProviderError> {
        self.state
            .read()
            .session
            .clone()
            .ok_or(ProviderError::Unauthorized)
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        config: &JellyfinServerConfig,
        path: &str,
        query_params: &[(&str, String)],
    ) -> Result<T, ProviderError> {
        let mut url = Url::parse(&format!("{}{path}", config.base_url)).map_err(|_| {
            ProviderError::InvalidInput("failed to construct Jellyfin endpoint URL".into())
        })?;
        if !query_params.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query_params {
                pairs.append_pair(key, value);
            }
        }

        let auth_header = config.authorization_header_value()?;

        tracing::debug!(endpoint = path, "sending Jellyfin REST request");

        let response = self
            .client
            .get(url)
            .header(AUTHORIZATION, auth_header)
            .send()
            .await
            .map_err(|err| sanitize_reqwest_error(path, &err))?;

        check_http_status(path, &response)?;

        let bytes = response
            .bytes()
            .await
            .map_err(|err| sanitize_reqwest_error(path, &err))?;

        serde_json::from_slice::<T>(&bytes).map_err(|err| {
            ProviderError::Upstream(
                502,
                format!("jellyfin {path}: invalid JSON response: {err}"),
            )
        })
    }
}

#[async_trait]
impl MusicProvider for JellyfinProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Jellyfin
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: true,
            library: true,
            playlists: true,
            likes: true,
            playlist_mutations: false,
            seek: true,
            background_playback: true,
            quality_selection: true,
            offline_cache: true,
            dsp_allowed: true,
            playback_backend: PlaybackBackend::NativeAuthorized,
        }
    }

    fn policy_gate(&self) -> PolicyGate {
        PolicyGate::default_for(ProviderId::Jellyfin)
    }

    fn account_status(&self) -> AccountStatus {
        self.state.read().status.clone()
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let start_index = parse_offset_cursor(page.cursor.as_deref())?;
        let path = format!("/Users/{}/Items", session.config.user_id);

        let resp: JellyfinItemsResponse = self
            .get_json(
                &session.config,
                &path,
                &[
                    ("IncludeItemTypes", "Audio".to_string()),
                    ("Recursive", "true".to_string()),
                    ("SearchTerm", query.trim().to_string()),
                    ("StartIndex", start_index.to_string()),
                    ("Limit", limit.to_string()),
                    ("Fields", "MediaSources,Genres,Overview".to_string()),
                ],
            )
            .await?;

        let total = resp.total_record_count;
        let tracks: Vec<Track> = resp
            .items
            .into_iter()
            .map(|item| map_audio_item(item, &session.account_id, &session.config.base_url))
            .collect();

        let next_cursor = compute_next_cursor(start_index, tracks.len(), total);

        Ok(SearchResult {
            tracks: Page {
                items: tracks,
                next_cursor,
                total,
            },
            albums: Vec::new(),
            artists: Vec::new(),
            playlists: Vec::new(),
        })
    }

    async fn library_tracks(&self, page: PageRequest) -> Result<Page<Track>, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let start_index = parse_offset_cursor(page.cursor.as_deref())?;
        let path = format!("/Users/{}/Items", session.config.user_id);

        let resp: JellyfinItemsResponse = self
            .get_json(
                &session.config,
                &path,
                &[
                    ("IncludeItemTypes", "Audio".to_string()),
                    ("Recursive", "true".to_string()),
                    ("SortBy", "SortName".to_string()),
                    ("SortOrder", "Ascending".to_string()),
                    ("StartIndex", start_index.to_string()),
                    ("Limit", limit.to_string()),
                    ("Fields", "MediaSources,Genres".to_string()),
                ],
            )
            .await?;

        let total = resp.total_record_count;
        let items: Vec<Track> = resp
            .items
            .into_iter()
            .map(|item| map_audio_item(item, &session.account_id, &session.config.base_url))
            .collect();
        let next_cursor = compute_next_cursor(start_index, items.len(), total);

        Ok(Page {
            items,
            next_cursor,
            total,
        })
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let start_index = parse_offset_cursor(page.cursor.as_deref())?;
        let path = format!("/Users/{}/Items", session.config.user_id);

        let resp: JellyfinItemsResponse = self
            .get_json(
                &session.config,
                &path,
                &[
                    ("IncludeItemTypes", "Playlist".to_string()),
                    ("Recursive", "true".to_string()),
                    ("StartIndex", start_index.to_string()),
                    ("Limit", limit.to_string()),
                    ("Fields", "ChildCount,Overview".to_string()),
                ],
            )
            .await?;

        let total = resp.total_record_count;
        let items: Vec<Playlist> = resp
            .items
            .into_iter()
            .map(|item| Playlist {
                id: TrackRef::new(ProviderId::Jellyfin, session.account_id.clone(), item.id),
                name: item.name,
                description: item.overview,
                owner: Some(session.config.user_id.clone()),
                track_count: item.child_count.unwrap_or(0),
                tracks: Vec::new(),
                editable: false,
            })
            .collect();
        let next_cursor = compute_next_cursor(start_index, items.len(), total);

        Ok(Page {
            items,
            next_cursor,
            total,
        })
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Jellyfin {
            return Err(ProviderError::InvalidInput(format!(
                "track belongs to provider {}, expected jellyfin",
                track.provider
            )));
        }
        let item_id = validate_path_segment("track_id", &track.opaque_id)?;
        let session = self.require_session()?;

        let mut url = Url::parse(&format!(
            "{}/Audio/{item_id}/universal",
            session.config.base_url
        ))
        .map_err(|_| ProviderError::InvalidInput("failed to build Jellyfin stream URL".into()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("UserId", &session.config.user_id);
            pairs.append_pair("DeviceId", &session.config.device_id);
            pairs.append_pair("api_key", session.config.access_token.expose_secret());
            pairs.append_pair("Container", "opus,mp3,aac,m4a,flac,wav,ogg");
            pairs.append_pair("AudioCodec", "aac");
        }

        // Security invariant: never log the stream URL or access token.
        tracing::debug!(track_id = %item_id, "resolved authorized Jellyfin universal audio stream");

        Ok(PlaybackSource::AuthorizedHttpStream {
            url: url.into(),
            content_type: None,
            is_live: false,
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        let mut guard = self.state.write();
        // Dropping `JellyfinSession` drops and zeroizes `SecretString`.
        guard.session = None;
        guard.status = AccountStatus::Disconnected;
        tracing::info!("disconnected Jellyfin provider and wiped in-memory credentials");
        Ok(())
    }
}

fn build_http_client() -> Client {
    // TLS verification is strictly enabled by default via rustls-tls; never disabled.
    Client::builder()
        .timeout(HTTP_TIMEOUT)
        .connect_timeout(HTTP_TIMEOUT)
        .user_agent("ZeroLog-Native-Music-Player/0.1.0")
        .build()
        .expect("failed to construct strict-TLS reqwest HTTP client")
}

fn normalize_server_base_url(raw: &str) -> Result<(String, String), ProviderError> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| {
        ProviderError::InvalidInput("jellyfin base_url must be a valid http(s) URL".to_string())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ProviderError::InvalidInput(
            "jellyfin base_url scheme must be http or https".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "jellyfin base_url must not embed credentials".to_string(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ProviderError::InvalidInput(
            "jellyfin base_url must not contain query or fragment".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ProviderError::InvalidInput("jellyfin base_url missing host".to_string()))?
        .to_string();
    let normalized = parsed.as_str().trim_end_matches('/').to_string();
    Ok((normalized, host))
}

fn validate_path_segment(field: &str, value: &str) -> Result<String, ProviderError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains("..")
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err(ProviderError::InvalidInput(format!(
            "jellyfin {field} contains invalid characters or is empty"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_header_token(field: &str, value: &str) -> Result<String, ProviderError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.contains('"')
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(ProviderError::InvalidInput(format!(
            "jellyfin {field} contains unsafe header characters or is empty"
        )));
    }
    Ok(trimmed.to_string())
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<u32, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) if raw.trim().is_empty() => Ok(0),
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            ProviderError::InvalidInput(
                "jellyfin pagination cursor must be an integer offset".into(),
            )
        }),
    }
}

fn compute_next_cursor(
    start_index: u32,
    returned_len: usize,
    total: Option<u64>,
) -> Option<String> {
    if returned_len == 0 {
        return None;
    }
    let next = u64::from(start_index).saturating_add(returned_len as u64);
    match total {
        Some(total_count) if next < total_count => Some(next.to_string()),
        _ => None,
    }
}

fn sanitize_reqwest_error(endpoint: &str, err: &reqwest::Error) -> ProviderError {
    let reason = if err.is_timeout() {
        "request timed out"
    } else if err.is_connect() {
        "connection failed"
    } else if err.is_decode() {
        "response decode failed"
    } else {
        "transport error"
    };
    ProviderError::Network(format!("jellyfin {endpoint}: {reason}"))
}

fn check_http_status(endpoint: &str, response: &Response) -> Result<(), ProviderError> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    match status {
        StatusCode::UNAUTHORIZED => Err(ProviderError::Unauthorized),
        StatusCode::FORBIDDEN => Err(ProviderError::Forbidden),
        StatusCode::TOO_MANY_REQUESTS => {
            let retry_after_secs = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(parse_retry_after_header);
            Err(ProviderError::RateLimited { retry_after_secs })
        }
        other => Err(ProviderError::Upstream(
            other.as_u16(),
            format!("jellyfin {endpoint} returned HTTP {}", other.as_u16()),
        )),
    }
}

fn map_audio_item(item: JellyfinItem, account: &AccountId, base_url: &str) -> Track {
    let artist = item
        .artists
        .first()
        .cloned()
        .or_else(|| item.album_artist.clone())
        .unwrap_or_else(|| "Unknown Artist".to_string());
    let duration_ms = item.run_time_ticks.unwrap_or(0) / TICKS_PER_MS;

    let mut codec = None;
    let mut sample_rate_hz = None;
    let mut bitrate_kbps = None;

    if let Some(source) = item.media_sources.first() {
        if let Some(bps) = source.bitrate {
            bitrate_kbps = Some(bps / 1_000);
        }
        if let Some(audio_stream) = source
            .media_streams
            .iter()
            .find(|s| s.stream_type.as_deref() == Some("Audio"))
        {
            codec = audio_stream.codec.as_ref().map(|c| c.to_ascii_uppercase());
            sample_rate_hz = audio_stream.sample_rate;
            if bitrate_kbps.is_none() {
                bitrate_kbps = audio_stream.bit_rate.map(|bps| bps / 1_000);
            }
        } else if let Some(container) = &source.container {
            codec = Some(container.to_ascii_uppercase());
        }
    }

    // Only emit RemoteHttps artwork when the server itself is HTTPS (no secret in image URL).
    let artwork = if base_url.starts_with("https://") && item.image_tags.contains_key("Primary") {
        ArtworkRef::RemoteHttps(format!("{base_url}/Items/{}/Images/Primary", item.id))
    } else {
        ArtworkRef::None
    };

    Track {
        id: TrackRef::new(ProviderId::Jellyfin, account.clone(), item.id),
        title: item.name,
        artist,
        album: item.album.unwrap_or_else(|| "Unknown Album".to_string()),
        album_artist: item.album_artist,
        track_number: item.index_number,
        disc_number: item.parent_index_number,
        duration_ms,
        year: item.production_year,
        genre: item.genres.into_iter().next(),
        artwork,
        codec,
        sample_rate_hz,
        bitrate_kbps,
        external_url: None,
        attribution: None,
        replay_gain_db: None,
    }
}

#[derive(Debug, Default, Deserialize)]
struct JellyfinItemsResponse {
    #[serde(rename = "Items", default)]
    items: Vec<JellyfinItem>,
    #[serde(rename = "TotalRecordCount", default)]
    total_record_count: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct JellyfinItem {
    #[serde(rename = "Id")]
    id: String,
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "Artists", default)]
    artists: Vec<String>,
    #[serde(rename = "AlbumArtist", default)]
    album_artist: Option<String>,
    #[serde(rename = "Album", default)]
    album: Option<String>,
    #[serde(rename = "IndexNumber", default)]
    index_number: Option<u32>,
    #[serde(rename = "ParentIndexNumber", default)]
    parent_index_number: Option<u32>,
    #[serde(rename = "RunTimeTicks", default)]
    run_time_ticks: Option<u64>,
    #[serde(rename = "ProductionYear", default)]
    production_year: Option<u32>,
    #[serde(rename = "Genres", default)]
    genres: Vec<String>,
    #[serde(rename = "Overview", default)]
    overview: Option<String>,
    #[serde(rename = "ChildCount", default)]
    child_count: Option<u32>,
    #[serde(rename = "ImageTags", default)]
    image_tags: HashMap<String, String>,
    #[serde(rename = "MediaSources", default)]
    media_sources: Vec<JellyfinMediaSource>,
}

#[derive(Debug, Default, Deserialize)]
struct JellyfinMediaSource {
    #[serde(rename = "Container", default)]
    container: Option<String>,
    #[serde(rename = "Bitrate", default)]
    bitrate: Option<u32>,
    #[serde(rename = "MediaStreams", default)]
    media_streams: Vec<JellyfinMediaStream>,
}

#[derive(Debug, Default, Deserialize)]
struct JellyfinMediaStream {
    #[serde(rename = "Type", default)]
    stream_type: Option<String>,
    #[serde(rename = "Codec", default)]
    codec: Option<String>,
    #[serde(rename = "SampleRate", default)]
    sample_rate: Option<u32>,
    #[serde(rename = "BitRate", default)]
    bit_rate: Option<u32>,
}

#[cfg(test)]
mod tests {
    use nmp_core::PolicyStatus;
    use nmp_test_support::{MockHttpServer, ScriptedResponse};

    use super::*;

    #[tokio::test]
    async fn new_default_starts_disconnected_and_enforces_auth() {
        let provider = JellyfinProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Jellyfin);
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert!(!provider.is_configured());
        assert_eq!(
            provider.policy_gate().status,
            PolicyStatus::UserAuthorizedServer
        );
        assert_eq!(
            provider.capabilities().playback_backend,
            PlaybackBackend::NativeAuthorized
        );

        assert_eq!(
            provider.search("jazz", PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            provider.library_tracks(PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            provider.playlists(PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
    }

    #[test]
    fn config_debug_redacts_token_and_rejects_injection() {
        let raw_token = "jf_super_secret_token_999";
        let cfg = JellyfinServerConfig::new(
            "https://jellyfin.example.org/",
            "user-42",
            SecretString::new(raw_token),
            "dev-linux-01",
        )
        .expect("valid config");
        assert_eq!(cfg.base_url, "https://jellyfin.example.org");

        let debug_str = format!("{cfg:?}");
        assert!(debug_str.contains("[REDACTED]"));
        assert!(!debug_str.contains(raw_token));

        // Reject path injection in user_id and header injection in device_id.
        assert!(matches!(
            JellyfinServerConfig::new(
                "https://jellyfin.example.org",
                "../admin",
                SecretString::new("tok"),
                "dev-1"
            ),
            Err(ProviderError::InvalidInput(_))
        ));
        assert!(matches!(
            JellyfinServerConfig::new(
                "https://jellyfin.example.org",
                "user-1",
                SecretString::new("tok"),
                "dev\"\r\nX-Evil: 1"
            ),
            Err(ProviderError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn search_library_playlists_and_resolve_against_mock_server() {
        let server = MockHttpServer::start().await.expect("start mock server");

        let audio_items_json = r#"{
            "Items": [{
                "Id": "jf-item-77",
                "Name": "Copper Horizon",
                "Artists": ["Boreal Quartet"],
                "AlbumArtist": "Boreal Quartet",
                "Album": "Thermal Studies",
                "IndexNumber": 3,
                "ParentIndexNumber": 1,
                "RunTimeTicks": 2400000000,
                "ProductionYear": 2023,
                "Genres": ["Electronic"],
                "MediaSources": [{
                    "Container": "flac",
                    "Bitrate": 1024000,
                    "MediaStreams": [{
                        "Type": "Audio",
                        "Codec": "flac",
                        "SampleRate": 48000,
                        "BitRate": 1024000
                    }]
                }]
            }],
            "TotalRecordCount": 5
        }"#;
        let playlists_json = r#"{
            "Items": [{
                "Id": "jf-pl-9",
                "Name": "Evening Acoustic",
                "Overview": "Curated personal server mix",
                "ChildCount": 14
            }],
            "TotalRecordCount": 1
        }"#;

        server.enqueue_many([
            ScriptedResponse::OkJson(audio_items_json.to_string()),
            ScriptedResponse::OkJson(audio_items_json.to_string()),
            ScriptedResponse::OkJson(playlists_json.to_string()),
        ]);

        let cfg = JellyfinServerConfig::new(
            server.base_url(),
            "user-99",
            SecretString::new("jf-live-token-abc"),
            "nmp-device-1",
        )
        .expect("config");
        let provider = JellyfinProvider::with_config(cfg).expect("provider");

        let search_res = provider
            .search("Copper", PageRequest::new(1))
            .await
            .expect("search should succeed");
        assert_eq!(search_res.tracks.len(), 1);
        assert_eq!(search_res.tracks.next_cursor.as_deref(), Some("1"));
        assert_eq!(search_res.tracks.total, Some(5));
        let track = &search_res.tracks.items[0];
        assert_eq!(track.title, "Copper Horizon");
        assert_eq!(track.artist, "Boreal Quartet");
        assert_eq!(track.duration_ms, 240_000);
        assert_eq!(track.codec.as_deref(), Some("FLAC"));
        assert_eq!(track.sample_rate_hz, Some(48_000));
        assert_eq!(track.bitrate_kbps, Some(1_024));

        let lib_page = provider
            .library_tracks(PageRequest::with_cursor("1", 1))
            .await
            .expect("library_tracks should succeed");
        assert_eq!(lib_page.items.len(), 1);
        assert_eq!(lib_page.next_cursor.as_deref(), Some("2"));

        let pl_page = provider
            .playlists(PageRequest::default())
            .await
            .expect("playlists should succeed");
        assert_eq!(pl_page.items.len(), 1);
        assert_eq!(pl_page.items[0].name, "Evening Acoustic");
        assert_eq!(pl_page.items[0].track_count, 14);
        assert_eq!(pl_page.next_cursor, None);

        let playback = provider
            .resolve_playback(&track.id)
            .await
            .expect("resolve_playback should succeed");
        match playback {
            PlaybackSource::AuthorizedHttpStream { url, is_live, .. } => {
                assert!(!is_live);
                assert!(url.contains("/Audio/jf-item-77/universal?"));
                assert!(url.contains("UserId=user-99"));
                assert!(url.contains("DeviceId=nmp-device-1"));
                assert!(url.contains("api_key=jf-live-token-abc"));
            }
            other => panic!("expected AuthorizedHttpStream, got {other:?}"),
        }

        // Verify Authorization: MediaBrowser header and query parameters on recorded requests.
        let recorded = server.recorded_requests();
        assert_eq!(recorded.len(), 3);
        assert!(recorded[0].path.starts_with("/Users/user-99/Items?"));
        assert!(recorded[0].path.contains("IncludeItemTypes=Audio"));
        assert!(recorded[0].path.contains("SearchTerm=Copper"));
        assert!(recorded[0].path.contains("StartIndex=0"));
        assert!(recorded[0].path.contains("Limit=1"));
        let auth_hdr = recorded[0]
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
            .map(|(_, v)| v.as_str())
            .expect("Authorization header must be sent");
        assert!(auth_hdr.starts_with("MediaBrowser "));
        assert!(auth_hdr.contains("DeviceId=\"nmp-device-1\""));
        assert!(auth_hdr.contains("Token=\"jf-live-token-abc\""));

        assert!(recorded[2].path.contains("IncludeItemTypes=Playlist"));
    }

    #[tokio::test]
    async fn handles_http_401_403_429_500_and_malformed_json() {
        let server = MockHttpServer::start_with_responses([
            ScriptedResponse::Unauthorized,
            ScriptedResponse::Forbidden,
            ScriptedResponse::TooManyRequests {
                retry_after_secs: 15,
            },
            ScriptedResponse::InternalServerError,
            ScriptedResponse::MalformedJson,
        ])
        .await
        .expect("start mock server");

        let cfg = JellyfinServerConfig::new(
            server.base_url(),
            "user-1",
            SecretString::new("tok-1"),
            "dev-1",
        )
        .expect("config");
        let provider = JellyfinProvider::with_config(cfg).expect("provider");

        assert_eq!(
            provider.search("a", PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            provider.search("b", PageRequest::default()).await,
            Err(ProviderError::Forbidden)
        );
        assert_eq!(
            provider.search("c", PageRequest::default()).await,
            Err(ProviderError::RateLimited {
                retry_after_secs: Some(15)
            })
        );
        assert!(matches!(
            provider.search("d", PageRequest::default()).await,
            Err(ProviderError::Upstream(500, _))
        ));
        assert!(matches!(
            provider.search("e", PageRequest::default()).await,
            Err(ProviderError::Upstream(502, _))
        ));
    }

    #[tokio::test]
    async fn disconnect_clears_token_and_config() {
        let cfg = JellyfinServerConfig::new(
            "https://jf.example.org",
            "user-1",
            SecretString::new("secret-jf-token"),
            "dev-1",
        )
        .expect("config");
        let provider = JellyfinProvider::with_config(cfg).expect("provider");
        assert!(provider.is_configured());

        provider.disconnect().await.expect("disconnect");

        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert!(!provider.is_configured());
        let track_ref = TrackRef::new(ProviderId::Jellyfin, AccountId::new("a"), "item-1");
        assert_eq!(
            provider.resolve_playback(&track_ref).await,
            Err(ProviderError::Unauthorized)
        );
    }
}
