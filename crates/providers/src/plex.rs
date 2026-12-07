//! Optional self-hosted Plex Media Server adapter (`PlexProvider`).
//!
//! Authenticates against a user-hosted Plex Media Server via the `X-Plex-Token`
//! header, storing the token strictly inside [`nmp_auth::SecretString`] so it is
//! zeroized on drop and never logged.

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
use reqwest::header::{HeaderValue, ACCEPT, RETRY_AFTER};
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use url::Url;

use crate::traits::{
    parse_retry_after_header, MusicProvider, Page, PageRequest, ProviderError, SearchResult,
};

const PLEX_PRODUCT: &str = "ZeroLog Native Music Player";
const PLEX_VERSION: &str = "0.1.0";
const PLEX_CLIENT_IDENTIFIER: &str = "zerolog-native-music-player";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PAGE_LIMIT: u32 = 200;
const MAX_CACHED_PART_KEYS: usize = 10_000;

/// Connection configuration for a user-hosted Plex Media Server.
///
/// `token` is wrapped inside [`SecretString`] so `Debug` output always emits `[REDACTED]`.
#[derive(Clone, Debug)]
pub struct PlexServerConfig {
    pub base_url: String,
    pub token: SecretString,
    pub section_id: String,
}

impl PlexServerConfig {
    /// Validates and constructs a new [`PlexServerConfig`].
    pub fn new(
        base_url: impl Into<String>,
        token: SecretString,
        section_id: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let (normalized_base_url, _host) = normalize_server_base_url(&base_url.into())?;
        let section_id = validate_path_segment("section_id", &section_id.into())?;
        validate_header_token("token", token.expose_secret())?;

        Ok(Self {
            base_url: normalized_base_url,
            token,
            section_id,
        })
    }

    fn token_header_value(&self) -> Result<HeaderValue, ProviderError> {
        HeaderValue::from_str(self.token.expose_secret()).map_err(|_| {
            ProviderError::InvalidInput("plex token contains invalid HTTP header bytes".to_string())
        })
    }
}

#[derive(Clone)]
struct PlexSession {
    config: PlexServerConfig,
    account_id: AccountId,
    display_name: String,
}

#[derive(Default)]
struct PlexState {
    session: Option<PlexSession>,
    status: AccountStatus,
    /// Maps Plex `ratingKey` -> direct-play part path (e.g. `/library/parts/42/1234/file.flac`).
    part_keys: HashMap<String, (String, Option<String>)>,
}

/// Optional self-hosted Plex Media Server [`MusicProvider`] implementation.
///
/// Starts in [`AccountStatus::Disconnected`] via [`PlexProvider::new_default`]
/// until the user configures their own Plex server.
pub struct PlexProvider {
    client: Client,
    state: RwLock<PlexState>,
}

impl fmt::Debug for PlexProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.state.read();
        f.debug_struct("PlexProvider")
            .field("configured", &guard.session.is_some())
            .field("status", &guard.status)
            .finish()
    }
}

impl PlexProvider {
    /// Creates a new [`PlexProvider`] in [`AccountStatus::Disconnected`] state.
    pub fn new_default() -> Self {
        Self {
            client: build_http_client(),
            state: RwLock::new(PlexState {
                session: None,
                status: AccountStatus::Disconnected,
                part_keys: HashMap::new(),
            }),
        }
    }

    /// Creates a new [`PlexProvider`] pre-configured with a validated server config.
    pub fn with_config(config: PlexServerConfig) -> Result<Self, ProviderError> {
        let provider = Self::new_default();
        provider.configure(config)?;
        Ok(provider)
    }

    /// Configures or replaces the active Plex server credentials and marks the
    /// account [`AccountStatus::Connected`].
    pub fn configure(&self, config: PlexServerConfig) -> Result<(), ProviderError> {
        let validated = PlexServerConfig::new(config.base_url, config.token, config.section_id)?;
        let (_base, host) = normalize_server_base_url(&validated.base_url)?;
        let display_name = format!("Plex@{host} (section {})", validated.section_id);
        let account_id = AccountId::new(format!("plex:{host}:{}", validated.section_id));

        let mut guard = self.state.write();
        guard.part_keys.clear();
        guard.status = AccountStatus::Connected {
            display_name: display_name.clone(),
        };
        guard.session = Some(PlexSession {
            config: validated,
            account_id,
            display_name,
        });
        Ok(())
    }

    /// Returns `true` if Plex server credentials are currently configured in memory.
    pub fn is_configured(&self) -> bool {
        self.state.read().session.is_some()
    }

    /// Calls `GET /library/sections/{section_id}` to verify Plex reachability and token validity.
    pub async fn ping(&self) -> Result<(), ProviderError> {
        let session = self.require_session()?;
        let path = format!("/library/sections/{}", session.config.section_id);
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
                        reason: "Plex server rejected X-Plex-Token".to_string(),
                    };
                }
                Err(ProviderError::Unauthorized)
            }
            Err(err) => Err(err),
        }
    }

    fn require_session(&self) -> Result<PlexSession, ProviderError> {
        self.state
            .read()
            .session
            .clone()
            .ok_or(ProviderError::Unauthorized)
    }

    fn cache_part_keys(&self, entries: Vec<(String, String, Option<String>)>) {
        if entries.is_empty() {
            return;
        }
        let mut guard = self.state.write();
        for (rating_key, part_key, container) in entries {
            if !is_safe_plex_part_key(&part_key) {
                continue;
            }
            if guard.part_keys.len() >= MAX_CACHED_PART_KEYS
                && !guard.part_keys.contains_key(&rating_key)
            {
                break;
            }
            guard.part_keys.insert(rating_key, (part_key, container));
        }
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        config: &PlexServerConfig,
        path: &str,
        query_params: &[(&str, String)],
    ) -> Result<T, ProviderError> {
        let mut url = Url::parse(&format!("{}{path}", config.base_url)).map_err(|_| {
            ProviderError::InvalidInput("failed to construct Plex endpoint URL".to_string())
        })?;
        if !query_params.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in query_params {
                pairs.append_pair(key, value);
            }
        }

        let token_header = config.token_header_value()?;

        tracing::debug!(endpoint = path, "sending Plex REST request");

        let response = self
            .client
            .get(url)
            .header("X-Plex-Token", token_header)
            .header(ACCEPT, "application/json")
            .header("X-Plex-Product", PLEX_PRODUCT)
            .header("X-Plex-Version", PLEX_VERSION)
            .header("X-Plex-Client-Identifier", PLEX_CLIENT_IDENTIFIER)
            .send()
            .await
            .map_err(|err| sanitize_reqwest_error(path, &err))?;

        check_http_status(path, &response)?;

        let bytes = response
            .bytes()
            .await
            .map_err(|err| sanitize_reqwest_error(path, &err))?;

        serde_json::from_slice::<T>(&bytes).map_err(|err| {
            ProviderError::Upstream(502, format!("plex {path}: invalid JSON response: {err}"))
        })
    }
}

#[async_trait]
impl MusicProvider for PlexProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Plex
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet {
            search: true,
            library: true,
            playlists: true,
            likes: false,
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
        PolicyGate::default_for(ProviderId::Plex)
    }

    fn account_status(&self) -> AccountStatus {
        self.state.read().status.clone()
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let path = format!("/library/sections/{}/all", session.config.section_id);

        let envelope: PlexMediaContainerEnvelope = self
            .get_json(
                &session.config,
                &path,
                &[
                    ("type", "10".to_string()),
                    ("title", query.trim().to_string()),
                    ("X-Plex-Container-Start", offset.to_string()),
                    ("X-Plex-Container-Size", limit.to_string()),
                ],
            )
            .await?;

        let container = envelope.media_container;
        let total = container.total_size;
        let (tracks, part_entries) = map_plex_tracks(container.metadata, &session.account_id);
        self.cache_part_keys(part_entries);
        let next_cursor = compute_next_cursor(offset, tracks.len(), total, limit);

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
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let path = format!("/library/sections/{}/all", session.config.section_id);

        let envelope: PlexMediaContainerEnvelope = self
            .get_json(
                &session.config,
                &path,
                &[
                    ("type", "10".to_string()),
                    ("X-Plex-Container-Start", offset.to_string()),
                    ("X-Plex-Container-Size", limit.to_string()),
                ],
            )
            .await?;

        let container = envelope.media_container;
        let total = container.total_size;
        let (items, part_entries) = map_plex_tracks(container.metadata, &session.account_id);
        self.cache_part_keys(part_entries);
        let next_cursor = compute_next_cursor(offset, items.len(), total, limit);

        Ok(Page {
            items,
            next_cursor,
            total,
        })
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;

        let envelope: PlexMediaContainerEnvelope = self
            .get_json(
                &session.config,
                "/playlists",
                &[
                    ("playlistType", "audio".to_string()),
                    ("X-Plex-Container-Start", offset.to_string()),
                    ("X-Plex-Container-Size", limit.to_string()),
                ],
            )
            .await?;

        let container = envelope.media_container;
        let total = container.total_size;
        let items: Vec<Playlist> = container
            .metadata
            .into_iter()
            .map(|pl| Playlist {
                id: TrackRef::new(ProviderId::Plex, session.account_id.clone(), pl.rating_key),
                name: pl.title,
                description: pl.summary.filter(|s| !s.is_empty()),
                owner: None,
                track_count: pl.leaf_count.unwrap_or(0),
                tracks: Vec::new(),
                editable: false,
            })
            .collect();
        let next_cursor = compute_next_cursor(offset, items.len(), total, limit);

        Ok(Page {
            items,
            next_cursor,
            total,
        })
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Plex {
            return Err(ProviderError::InvalidInput(format!(
                "track belongs to provider {}, expected plex",
                track.provider
            )));
        }
        let rating_key = validate_path_segment("rating_key", &track.opaque_id)?;

        let (session, cached_part) = {
            let guard = self.state.read();
            let session = guard.session.clone().ok_or(ProviderError::Unauthorized)?;
            let part = guard.part_keys.get(&rating_key).cloned();
            (session, part)
        };

        let (mut url, content_type) = if let Some((part_key, container)) = cached_part {
            let url =
                Url::parse(&format!("{}{part_key}", session.config.base_url)).map_err(|_| {
                    ProviderError::InvalidInput("failed to build Plex direct-play URL".into())
                })?;
            let mime = container.as_deref().and_then(container_to_mime);
            (url, mime)
        } else {
            let mut url = Url::parse(&format!(
                "{}/music/:/transcode/universal/start.mp3",
                session.config.base_url
            ))
            .map_err(|_| ProviderError::InvalidInput("failed to build Plex stream URL".into()))?;
            url.query_pairs_mut()
                .append_pair("path", &format!("/library/metadata/{rating_key}"))
                .append_pair("protocol", "http")
                .append_pair("directPlay", "0")
                .append_pair("directStream", "1");
            (url, Some("audio/mpeg".to_string()))
        };

        url.query_pairs_mut()
            .append_pair("X-Plex-Token", session.config.token.expose_secret());

        // Security invariant: never log the stream URL or X-Plex-Token.
        tracing::debug!(track_id = %rating_key, "resolved authorized Plex playback stream");

        Ok(PlaybackSource::AuthorizedHttpStream {
            url: url.into(),
            content_type,
            is_live: false,
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        let mut guard = self.state.write();
        // Dropping `PlexSession` drops and zeroizes `SecretString`.
        guard.session = None;
        guard.part_keys.clear();
        guard.status = AccountStatus::Disconnected;
        tracing::info!("disconnected Plex provider and wiped in-memory credentials");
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
        ProviderError::InvalidInput("plex base_url must be a valid http(s) URL".to_string())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ProviderError::InvalidInput(
            "plex base_url scheme must be http or https".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "plex base_url must not embed credentials".to_string(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ProviderError::InvalidInput(
            "plex base_url must not contain query or fragment".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ProviderError::InvalidInput("plex base_url missing host".to_string()))?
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
            "plex {field} contains invalid characters or is empty"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_header_token(field: &str, value: &str) -> Result<(), ProviderError> {
    if value.trim().is_empty()
        || value.contains('\r')
        || value.contains('\n')
        || value.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(ProviderError::InvalidInput(format!(
            "plex {field} contains unsafe header characters or is empty"
        )));
    }
    Ok(())
}

fn is_safe_plex_part_key(part_key: &str) -> bool {
    part_key.starts_with('/')
        && !part_key.starts_with("//")
        && !part_key.contains("://")
        && !part_key.contains("..")
        && !part_key.chars().any(char::is_whitespace)
}

fn container_to_mime(container: &str) -> Option<String> {
    match container.to_ascii_lowercase().as_str() {
        "flac" => Some("audio/flac".to_string()),
        "mp3" => Some("audio/mpeg".to_string()),
        "ogg" | "opus" => Some("audio/ogg".to_string()),
        "wav" => Some("audio/wav".to_string()),
        "m4a" | "mp4" | "aac" => Some("audio/mp4".to_string()),
        _ => None,
    }
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<u32, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) if raw.trim().is_empty() => Ok(0),
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            ProviderError::InvalidInput("plex pagination cursor must be an integer offset".into())
        }),
    }
}

fn compute_next_cursor(
    offset: u32,
    returned_len: usize,
    total: Option<u64>,
    limit: u32,
) -> Option<String> {
    if returned_len == 0 {
        return None;
    }
    let next = u64::from(offset).saturating_add(returned_len as u64);
    match total {
        Some(total_count) => {
            if next < total_count {
                Some(next.to_string())
            } else {
                None
            }
        }
        None => {
            if (returned_len as u32) >= limit {
                Some(next.to_string())
            } else {
                None
            }
        }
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
    ProviderError::Network(format!("plex {endpoint}: {reason}"))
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
            format!("plex {endpoint} returned HTTP {}", other.as_u16()),
        )),
    }
}

type PlexPartEntry = (String, String, Option<String>);

fn map_plex_tracks(
    metadata: Vec<PlexMetadataItem>,
    account: &AccountId,
) -> (Vec<Track>, Vec<PlexPartEntry>) {
    let mut tracks = Vec::with_capacity(metadata.len());
    let mut part_entries = Vec::new();

    for item in metadata {
        let mut codec = None;
        let mut bitrate_kbps = None;

        if let Some(media) = item.media.first() {
            codec = media
                .audio_codec
                .as_ref()
                .or(media.container.as_ref())
                .map(|c| c.to_ascii_uppercase());
            bitrate_kbps = media.bitrate;
            if let Some(part) = media.part.first() {
                part_entries.push((
                    item.rating_key.clone(),
                    part.key.clone(),
                    part.container.clone().or_else(|| media.container.clone()),
                ));
            }
        }

        let artist = item
            .original_title
            .clone()
            .or_else(|| item.grandparent_title.clone())
            .unwrap_or_else(|| "Unknown Artist".to_string());

        tracks.push(Track {
            id: TrackRef::new(ProviderId::Plex, account.clone(), item.rating_key),
            title: item.title,
            artist,
            album: item
                .parent_title
                .unwrap_or_else(|| "Unknown Album".to_string()),
            album_artist: item.grandparent_title,
            track_number: item.index,
            disc_number: item.parent_index,
            duration_ms: item.duration.unwrap_or(0),
            year: item.year,
            genre: None,
            artwork: ArtworkRef::None,
            codec,
            sample_rate_hz: None,
            bitrate_kbps,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        });
    }

    (tracks, part_entries)
}

#[derive(Debug, Deserialize)]
struct PlexMediaContainerEnvelope {
    #[serde(rename = "MediaContainer")]
    media_container: PlexMediaContainer,
}

#[derive(Debug, Default, Deserialize)]
struct PlexMediaContainer {
    #[serde(rename = "totalSize", default)]
    total_size: Option<u64>,
    #[serde(rename = "Metadata", default)]
    metadata: Vec<PlexMetadataItem>,
}

#[derive(Debug, Deserialize)]
struct PlexMetadataItem {
    #[serde(rename = "ratingKey")]
    rating_key: String,
    title: String,
    #[serde(rename = "grandparentTitle", default)]
    grandparent_title: Option<String>,
    #[serde(rename = "parentTitle", default)]
    parent_title: Option<String>,
    #[serde(rename = "originalTitle", default)]
    original_title: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    index: Option<u32>,
    #[serde(rename = "parentIndex", default)]
    parent_index: Option<u32>,
    #[serde(default)]
    duration: Option<u64>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(rename = "leafCount", default)]
    leaf_count: Option<u32>,
    #[serde(rename = "Media", default)]
    media: Vec<PlexMedia>,
}

#[derive(Debug, Default, Deserialize)]
struct PlexMedia {
    #[serde(rename = "audioCodec", default)]
    audio_codec: Option<String>,
    #[serde(default)]
    container: Option<String>,
    #[serde(default)]
    bitrate: Option<u32>,
    #[serde(rename = "Part", default)]
    part: Vec<PlexPart>,
}

#[derive(Debug, Deserialize)]
struct PlexPart {
    key: String,
    #[serde(default)]
    container: Option<String>,
}

#[cfg(test)]
mod tests {
    use nmp_core::PolicyStatus;
    use nmp_test_support::{MockHttpServer, ScriptedResponse};

    use super::*;

    #[tokio::test]
    async fn new_default_starts_disconnected_and_enforces_auth() {
        let provider = PlexProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Plex);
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
            provider.search("ambient", PageRequest::default()).await,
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
    fn config_debug_redacts_token_and_validates_inputs() {
        let raw_token = "plex_secret_token_xyz_123";
        let cfg = PlexServerConfig::new(
            "https://plex.example.org:32400/",
            SecretString::new(raw_token),
            "4",
        )
        .expect("valid config");
        assert_eq!(cfg.base_url, "https://plex.example.org:32400");

        let debug_str = format!("{cfg:?}");
        assert!(debug_str.contains("[REDACTED]"));
        assert!(!debug_str.contains(raw_token));

        assert!(matches!(
            PlexServerConfig::new(
                "https://plex.example.org:32400",
                SecretString::new("tok"),
                "../bad"
            ),
            Err(ProviderError::InvalidInput(_))
        ));
    }

    #[tokio::test]
    async fn search_library_playlists_and_stream_against_mock_server() {
        let server = MockHttpServer::start().await.expect("start mock server");

        let tracks_json = r#"{
            "MediaContainer": {
                "totalSize": 2,
                "Metadata": [{
                    "ratingKey": "5501",
                    "title": "Lunar Cadence",
                    "grandparentTitle": "Quartz Ensemble",
                    "parentTitle": "Nocturnal Tapes",
                    "index": 2,
                    "parentIndex": 1,
                    "duration": 198000,
                    "year": 2022,
                    "Media": [{
                        "audioCodec": "flac",
                        "container": "flac",
                        "bitrate": 960,
                        "Part": [{
                            "key": "/library/parts/9001/1670000000/file.flac",
                            "container": "flac"
                        }]
                    }]
                }]
            }
        }"#;
        let playlists_json = r#"{
            "MediaContainer": {
                "totalSize": 1,
                "Metadata": [{
                    "ratingKey": "pl-300",
                    "title": "Studio Reference",
                    "summary": "High-res lossless tracks",
                    "leafCount": 8
                }]
            }
        }"#;

        server.enqueue_many([
            ScriptedResponse::OkJson(tracks_json.to_string()),
            ScriptedResponse::OkJson(tracks_json.to_string()),
            ScriptedResponse::OkJson(playlists_json.to_string()),
        ]);

        let cfg = PlexServerConfig::new(
            server.base_url(),
            SecretString::new("plex-live-token-77"),
            "3",
        )
        .expect("config");
        let provider = PlexProvider::with_config(cfg).expect("provider");

        let search = provider
            .search("Lunar", PageRequest::new(1))
            .await
            .expect("search should succeed");
        assert_eq!(search.tracks.len(), 1);
        assert_eq!(search.tracks.next_cursor.as_deref(), Some("1"));
        let track = &search.tracks.items[0];
        assert_eq!(track.title, "Lunar Cadence");
        assert_eq!(track.artist, "Quartz Ensemble");
        assert_eq!(track.album, "Nocturnal Tapes");
        assert_eq!(track.duration_ms, 198_000);
        assert_eq!(track.codec.as_deref(), Some("FLAC"));

        let lib = provider
            .library_tracks(PageRequest::with_cursor("1", 1))
            .await
            .expect("library_tracks should succeed");
        assert_eq!(lib.items.len(), 1);
        assert_eq!(lib.next_cursor, None);

        let playlists = provider
            .playlists(PageRequest::default())
            .await
            .expect("playlists should succeed");
        assert_eq!(playlists.items.len(), 1);
        assert_eq!(playlists.items[0].name, "Studio Reference");
        assert_eq!(playlists.items[0].track_count, 8);

        // Cached track resolves to lossless direct-play part URL.
        let direct = provider
            .resolve_playback(&track.id)
            .await
            .expect("resolve direct play");
        match direct {
            PlaybackSource::AuthorizedHttpStream {
                url,
                content_type,
                is_live,
            } => {
                assert!(!is_live);
                assert_eq!(content_type.as_deref(), Some("audio/flac"));
                assert!(url.contains("/library/parts/9001/1670000000/file.flac"));
                assert!(url.contains("X-Plex-Token=plex-live-token-77"));
            }
            other => panic!("expected AuthorizedHttpStream, got {other:?}"),
        }

        // Uncached track falls back cleanly to Plex universal audio transcode stream.
        let uncached_ref = TrackRef::new(ProviderId::Plex, AccountId::new("plex"), "8888");
        let fallback = provider
            .resolve_playback(&uncached_ref)
            .await
            .expect("resolve fallback stream");
        match fallback {
            PlaybackSource::AuthorizedHttpStream { url, is_live, .. } => {
                assert!(!is_live);
                assert!(url.contains("/music/:/transcode/universal/start.mp3"));
                assert!(url.contains("X-Plex-Token=plex-live-token-77"));
            }
            other => panic!("expected AuthorizedHttpStream, got {other:?}"),
        }

        let recorded = server.recorded_requests();
        assert_eq!(recorded.len(), 3);
        let token_hdr = recorded[0]
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("x-plex-token"))
            .map(|(_, v)| v.as_str());
        assert_eq!(token_hdr, Some("plex-live-token-77"));
        let accept_hdr = recorded[0]
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("accept"))
            .map(|(_, v)| v.as_str());
        assert_eq!(accept_hdr, Some("application/json"));
    }

    #[tokio::test]
    async fn handles_http_401_403_429_500_and_disconnect_wipes_token() {
        let server = MockHttpServer::start_with_responses([
            ScriptedResponse::Unauthorized,
            ScriptedResponse::Forbidden,
            ScriptedResponse::TooManyRequests {
                retry_after_secs: 9,
            },
            ScriptedResponse::InternalServerError,
        ])
        .await
        .expect("start mock server");

        let cfg = PlexServerConfig::new(
            server.base_url(),
            SecretString::new("plex-wipe-me-token"),
            "1",
        )
        .expect("config");
        let provider = PlexProvider::with_config(cfg).expect("provider");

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
                retry_after_secs: Some(9)
            })
        );
        assert!(matches!(
            provider.search("d", PageRequest::default()).await,
            Err(ProviderError::Upstream(500, _))
        ));

        provider.disconnect().await.expect("disconnect");
        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert!(!provider.is_configured());
        assert_eq!(
            provider
                .resolve_playback(&TrackRef::new(
                    ProviderId::Plex,
                    AccountId::new("a"),
                    "5501"
                ))
                .await,
            Err(ProviderError::Unauthorized)
        );
    }
}
