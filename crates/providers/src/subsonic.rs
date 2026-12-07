//! OpenSubsonic / Navidrome REST client provider (`SubsonicProvider`).
//!
//! Connects exclusively to a user-configured Subsonic/OpenSubsonic/Navidrome server
//! using salted MD5 token authentication (`t = md5(password + salt)`). All secret
//! material is stored inside [`nmp_auth::SecretString`] and is never logged or
//! formatted into error messages.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use md5::{Digest, Md5};
use nmp_auth::SecretString;
use nmp_core::{
    AccountId, AccountStatus, Album, Artist, ArtworkRef, CapabilitySet, PlaybackBackend,
    PlaybackSource, Playlist, PolicyGate, ProviderId, Track, TrackRef,
};
use parking_lot::RwLock;
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use url::Url;

use crate::traits::{
    parse_retry_after_header, MusicProvider, Page, PageRequest, ProviderError, SearchResult,
};

/// Default OpenSubsonic REST API protocol version advertised to servers.
pub const DEFAULT_SUBSONIC_API_VERSION: &str = "1.16.1";

const SUBSONIC_CLIENT_NAME: &str = "ZeroLogMusicPlayer";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PAGE_LIMIT: u32 = 200;
const SALT_ENTROPY_BYTES: usize = 16;

/// Encodes raw bytes as a lowercase hexadecimal string without external dependencies.
fn encode_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Generates a cryptographically random 32-character lowercase hexadecimal salt for
/// OpenSubsonic token derivation.
pub fn generate_salt() -> String {
    let mut raw = [0u8; SALT_ENTROPY_BYTES];
    OsRng.fill_bytes(&mut raw);
    encode_hex_lower(&raw)
}

/// Derives the OpenSubsonic salted MD5 authentication token `md5(password + salt)`
/// and wraps it immediately inside a zeroizing, redacted [`SecretString`].
pub fn derive_subsonic_token(password: &SecretString, salt: &str) -> SecretString {
    let mut hasher = Md5::new();
    hasher.update(password.expose_secret().as_bytes());
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    SecretString::new(encode_hex_lower(&digest))
}

/// Connection configuration for a user-hosted Subsonic / OpenSubsonic / Navidrome server.
///
/// The derived authentication `token` is stored inside [`SecretString`] so `Debug`
/// formatting always redacts credential material.
#[derive(Clone, Debug)]
pub struct SubsonicServerConfig {
    pub base_url: String,
    pub username: String,
    pub token_salt: String,
    pub token: SecretString,
    pub api_version: String,
}

impl SubsonicServerConfig {
    /// Creates a validated configuration from a user password by generating a fresh
    /// random salt and deriving `md5(password + salt)` inside [`SecretString`].
    pub fn from_password(
        base_url: impl Into<String>,
        username: impl Into<String>,
        password: &SecretString,
    ) -> Result<Self, ProviderError> {
        let salt = generate_salt();
        Self::from_password_with_salt(
            base_url,
            username,
            password,
            salt,
            DEFAULT_SUBSONIC_API_VERSION,
        )
    }

    /// Creates a validated configuration from a user password with an explicit salt and
    /// OpenSubsonic API version.
    pub fn from_password_with_salt(
        base_url: impl Into<String>,
        username: impl Into<String>,
        password: &SecretString,
        token_salt: impl Into<String>,
        api_version: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        if password.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic password must not be empty".to_string(),
            ));
        }
        let salt = token_salt.into();
        let token = derive_subsonic_token(password, &salt);
        Self::with_token(base_url, username, token, salt, api_version)
    }

    /// Creates a validated configuration from an already-derived salted MD5 token.
    pub fn with_token(
        base_url: impl Into<String>,
        username: impl Into<String>,
        token: SecretString,
        token_salt: impl Into<String>,
        api_version: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let (normalized_base_url, _host) = normalize_server_base_url(&base_url.into())?;
        let username = username.into().trim().to_string();
        let token_salt = token_salt.into().trim().to_string();
        let api_version = api_version.into().trim().to_string();

        if username.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic username must not be empty".to_string(),
            ));
        }
        if token_salt.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic token_salt must not be empty".to_string(),
            ));
        }
        if token.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic derived token must not be empty".to_string(),
            ));
        }
        if api_version.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic api_version must not be empty".to_string(),
            ));
        }

        Ok(Self {
            base_url: normalized_base_url,
            username,
            token_salt,
            token,
            api_version,
        })
    }
}

#[derive(Clone)]
struct SubsonicSession {
    config: SubsonicServerConfig,
    account_id: AccountId,
    display_name: String,
}

#[derive(Default)]
struct SubsonicState {
    session: Option<SubsonicSession>,
    status: AccountStatus,
}

/// Self-hosted OpenSubsonic / Navidrome [`MusicProvider`] implementation.
///
/// Starts in [`AccountStatus::Disconnected`] via [`SubsonicProvider::new_default`]
/// until the user explicitly configures their own server.
pub struct SubsonicProvider {
    client: Client,
    state: RwLock<SubsonicState>,
}

impl fmt::Debug for SubsonicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let guard = self.state.read();
        f.debug_struct("SubsonicProvider")
            .field("configured", &guard.session.is_some())
            .field("status", &guard.status)
            .finish()
    }
}

impl SubsonicProvider {
    /// Creates a new [`SubsonicProvider`] in [`AccountStatus::Disconnected`] state.
    pub fn new_default() -> Self {
        Self {
            client: build_http_client(),
            state: RwLock::new(SubsonicState {
                session: None,
                status: AccountStatus::Disconnected,
            }),
        }
    }

    /// Creates a new [`SubsonicProvider`] pre-configured with a validated server config.
    pub fn with_config(config: SubsonicServerConfig) -> Result<Self, ProviderError> {
        let provider = Self::new_default();
        provider.configure(config)?;
        Ok(provider)
    }

    /// Configures or replaces the active Subsonic server credentials and transitions
    /// status to [`AccountStatus::Connected`].
    pub fn configure(&self, config: SubsonicServerConfig) -> Result<(), ProviderError> {
        let validated = SubsonicServerConfig::with_token(
            config.base_url,
            config.username,
            config.token,
            config.token_salt,
            config.api_version,
        )?;
        let (_base, host) = normalize_server_base_url(&validated.base_url)?;
        let display_name = format!("{}@{}", validated.username, host);
        let account_id = AccountId::new(format!("subsonic:{display_name}"));

        let mut guard = self.state.write();
        guard.status = AccountStatus::Connected {
            display_name: display_name.clone(),
        };
        guard.session = Some(SubsonicSession {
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

    /// Calls `/rest/ping.view?f=json` to verify server reachability and authentication.
    pub async fn ping(&self) -> Result<(), ProviderError> {
        let session = self.require_session()?;
        match self.get_rest(&session.config, "ping.view", &[]).await {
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
                        reason: "Subsonic server rejected credentials".to_string(),
                    };
                }
                Err(ProviderError::Unauthorized)
            }
            Err(err) => Err(err),
        }
    }

    fn require_session(&self) -> Result<SubsonicSession, ProviderError> {
        self.state
            .read()
            .session
            .clone()
            .ok_or(ProviderError::Unauthorized)
    }

    fn build_rest_url(
        config: &SubsonicServerConfig,
        endpoint: &str,
        extra_params: &[(&str, String)],
    ) -> Result<Url, ProviderError> {
        let mut url = Url::parse(&format!("{}/rest/{endpoint}", config.base_url))
            .map_err(|_| ProviderError::InvalidInput("failed to construct subsonic URL".into()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("u", &config.username);
            pairs.append_pair("t", config.token.expose_secret());
            pairs.append_pair("s", &config.token_salt);
            pairs.append_pair("v", &config.api_version);
            pairs.append_pair("c", SUBSONIC_CLIENT_NAME);
            pairs.append_pair("f", "json");
            for (key, value) in extra_params {
                pairs.append_pair(key, value);
            }
        }
        Ok(url)
    }

    async fn get_rest(
        &self,
        config: &SubsonicServerConfig,
        endpoint: &str,
        extra_params: &[(&str, String)],
    ) -> Result<SubsonicResponse, ProviderError> {
        let url = Self::build_rest_url(config, endpoint, extra_params)?;

        tracing::debug!(endpoint, "sending OpenSubsonic REST request");

        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|err| sanitize_reqwest_error(endpoint, &err))?;

        check_http_status(endpoint, &response)?;

        let body = response
            .bytes()
            .await
            .map_err(|err| sanitize_reqwest_error(endpoint, &err))?;

        let envelope: SubsonicEnvelope = serde_json::from_slice(&body).map_err(|err| {
            ProviderError::Upstream(
                502,
                format!("subsonic /rest/{endpoint}: invalid JSON response: {err}"),
            )
        })?;

        let sub = envelope.subsonic_response;
        if !sub.status.eq_ignore_ascii_case("ok") {
            let api_err = sub.error.unwrap_or(SubsonicApiError {
                code: 0,
                message: "unknown subsonic error".to_string(),
            });
            return Err(map_subsonic_api_error(api_err));
        }

        Ok(sub)
    }
}

#[async_trait]
impl MusicProvider for SubsonicProvider {
    fn id(&self) -> ProviderId {
        ProviderId::Subsonic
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
        PolicyGate::default_for(ProviderId::Subsonic)
    }

    fn account_status(&self) -> AccountStatus {
        self.state.read().status.clone()
    }

    async fn search(&self, query: &str, page: PageRequest) -> Result<SearchResult, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let offset = parse_offset_cursor(page.cursor.as_deref())?;
        let side_limit = limit.min(20);

        let sub = self
            .get_rest(
                &session.config,
                "search3.view",
                &[
                    ("query", query.trim().to_string()),
                    ("songCount", limit.to_string()),
                    ("songOffset", offset.to_string()),
                    ("albumCount", side_limit.to_string()),
                    ("artistCount", side_limit.to_string()),
                ],
            )
            .await?;

        let Some(sr3) = sub.search_result3 else {
            return Ok(SearchResult::empty());
        };

        let tracks: Vec<Track> = sr3
            .song
            .into_iter()
            .map(|song| map_song(song, &session.account_id))
            .collect();

        let next_cursor = if (tracks.len() as u32) >= limit {
            Some((offset.saturating_add(tracks.len() as u32)).to_string())
        } else {
            None
        };

        let albums = sr3
            .album
            .into_iter()
            .map(|album| Album {
                id: TrackRef::new(ProviderId::Subsonic, session.account_id.clone(), album.id),
                title: album.name.or(album.title).unwrap_or_default(),
                artist: album.artist.unwrap_or_default(),
                year: album.year,
                track_count: album.song_count.unwrap_or(0),
                artwork: ArtworkRef::None,
            })
            .collect();

        let artists = sr3
            .artist
            .into_iter()
            .map(|artist| Artist {
                id: TrackRef::new(ProviderId::Subsonic, session.account_id.clone(), artist.id),
                name: artist.name,
                album_count: artist.album_count,
            })
            .collect();

        Ok(SearchResult {
            tracks: Page {
                items: tracks,
                next_cursor,
                total: None,
            },
            albums,
            artists,
            playlists: Vec::new(),
        })
    }

    async fn library_tracks(&self, page: PageRequest) -> Result<Page<Track>, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT);
        let album_offset = parse_offset_cursor(page.cursor.as_deref())?;
        // Fetch a bounded batch of albums and expand each album's songs.
        let album_batch_size = limit.clamp(1, 25);

        let sub = self
            .get_rest(
                &session.config,
                "getAlbumList2.view",
                &[
                    ("type", "alphabeticalByName".to_string()),
                    ("size", album_batch_size.to_string()),
                    ("offset", album_offset.to_string()),
                ],
            )
            .await?;

        let albums = sub.album_list2.map(|list| list.album).unwrap_or_default();
        if albums.is_empty() {
            return Ok(Page::empty());
        }

        let albums_fetched = albums.len() as u32;
        let mut tracks = Vec::new();
        let mut albums_consumed: u32 = 0;

        for album in albums {
            albums_consumed = albums_consumed.saturating_add(1);
            if !album.song.is_empty() {
                for song in album.song {
                    tracks.push(map_song(song, &session.account_id));
                    if tracks.len() >= limit as usize {
                        break;
                    }
                }
            } else {
                let album_resp = self
                    .get_rest(&session.config, "getAlbum.view", &[("id", album.id)])
                    .await?;
                if let Some(detail) = album_resp.album {
                    for song in detail.song {
                        tracks.push(map_song(song, &session.account_id));
                        if tracks.len() >= limit as usize {
                            break;
                        }
                    }
                }
            }

            if tracks.len() >= limit as usize {
                break;
            }
        }

        let next_cursor = if albums_consumed < albums_fetched || albums_fetched >= album_batch_size
        {
            Some((album_offset.saturating_add(albums_consumed)).to_string())
        } else {
            None
        };

        Ok(Page {
            items: tracks,
            next_cursor,
            total: None,
        })
    }

    async fn playlists(&self, page: PageRequest) -> Result<Page<Playlist>, ProviderError> {
        let session = self.require_session()?;
        let limit = page.effective_limit(MAX_PAGE_LIMIT) as usize;
        let offset = parse_offset_cursor(page.cursor.as_deref())? as usize;

        let sub = self
            .get_rest(&session.config, "getPlaylists.view", &[])
            .await?;

        let raw_playlists = sub.playlists.map(|p| p.playlist).unwrap_or_default();
        let total = raw_playlists.len() as u64;

        let items: Vec<Playlist> = raw_playlists
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|pl| {
                let tracks: Vec<Track> = pl
                    .entry
                    .into_iter()
                    .map(|song| map_song(song, &session.account_id))
                    .collect();
                let track_count = pl.song_count.unwrap_or(tracks.len() as u32);
                Playlist {
                    id: TrackRef::new(ProviderId::Subsonic, session.account_id.clone(), pl.id),
                    name: pl.name,
                    description: pl.comment,
                    owner: pl.owner,
                    track_count,
                    tracks,
                    editable: false,
                }
            })
            .collect();

        let next_offset = offset.saturating_add(items.len());
        let next_cursor = if (next_offset as u64) < total && !items.is_empty() {
            Some(next_offset.to_string())
        } else {
            None
        };

        Ok(Page {
            items,
            next_cursor,
            total: Some(total),
        })
    }

    async fn resolve_playback(&self, track: &TrackRef) -> Result<PlaybackSource, ProviderError> {
        if track.provider != ProviderId::Subsonic {
            return Err(ProviderError::InvalidInput(format!(
                "track belongs to provider {}, expected subsonic",
                track.provider
            )));
        }
        let opaque_id = track.opaque_id.trim();
        if opaque_id.is_empty() {
            return Err(ProviderError::InvalidInput(
                "subsonic track opaque_id must not be empty".to_string(),
            ));
        }

        let session = self.require_session()?;

        let mut url = Url::parse(&format!("{}/rest/stream.view", session.config.base_url))
            .map_err(|_| ProviderError::InvalidInput("failed to build stream URL".to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("id", opaque_id);
            pairs.append_pair("u", &session.config.username);
            pairs.append_pair("t", session.config.token.expose_secret());
            pairs.append_pair("s", &session.config.token_salt);
            pairs.append_pair("v", &session.config.api_version);
            pairs.append_pair("c", SUBSONIC_CLIENT_NAME);
        }

        // Security invariant: never log the stream URL, token, salt, or password.
        tracing::debug!(track_id = %opaque_id, "resolved authorized OpenSubsonic playback stream");

        Ok(PlaybackSource::AuthorizedHttpStream {
            url: url.into(),
            content_type: None,
            is_live: false,
        })
    }

    async fn disconnect(&self) -> Result<(), ProviderError> {
        let mut guard = self.state.write();
        // Dropping `SubsonicSession` drops and zeroizes `SecretString`.
        guard.session = None;
        guard.status = AccountStatus::Disconnected;
        tracing::info!("disconnected Subsonic provider and wiped in-memory credentials");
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
        ProviderError::InvalidInput("subsonic base_url must be a valid http(s) URL".to_string())
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(ProviderError::InvalidInput(
            "subsonic base_url scheme must be http or https".to_string(),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(ProviderError::InvalidInput(
            "subsonic base_url must not embed credentials".to_string(),
        ));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(ProviderError::InvalidInput(
            "subsonic base_url must not contain query or fragment".to_string(),
        ));
    }
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| ProviderError::InvalidInput("subsonic base_url missing host".to_string()))?
        .to_string();
    let normalized = parsed.as_str().trim_end_matches('/').to_string();
    Ok((normalized, host))
}

fn parse_offset_cursor(cursor: Option<&str>) -> Result<u32, ProviderError> {
    match cursor {
        None => Ok(0),
        Some(raw) if raw.trim().is_empty() => Ok(0),
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            ProviderError::InvalidInput(
                "subsonic pagination cursor must be an integer offset".into(),
            )
        }),
    }
}

fn sanitize_reqwest_error(endpoint: &str, err: &reqwest::Error) -> ProviderError {
    // Deliberately never format `err` directly because reqwest errors include the full URL
    // containing OpenSubsonic auth query parameters (`t`, `s`).
    let reason = if err.is_timeout() {
        "request timed out"
    } else if err.is_connect() {
        "connection failed"
    } else if err.is_decode() {
        "response decode failed"
    } else {
        "transport error"
    };
    ProviderError::Network(format!("subsonic /rest/{endpoint}: {reason}"))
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
            format!("subsonic /rest/{endpoint} returned HTTP {}", other.as_u16()),
        )),
    }
}

fn map_subsonic_api_error(err: SubsonicApiError) -> ProviderError {
    match err.code {
        40..=44 => ProviderError::Unauthorized,
        50 => ProviderError::Forbidden,
        70 => ProviderError::Upstream(404, err.message),
        code => ProviderError::Upstream(502, format!("subsonic error {code}: {}", err.message)),
    }
}

fn map_song(song: SubsonicSong, account: &AccountId) -> Track {
    let codec = song
        .suffix
        .or(song.content_type)
        .map(|s| s.to_ascii_uppercase());
    Track {
        id: TrackRef::new(ProviderId::Subsonic, account.clone(), song.id),
        title: song.title,
        artist: song.artist.unwrap_or_else(|| "Unknown Artist".to_string()),
        album: song.album.unwrap_or_else(|| "Unknown Album".to_string()),
        album_artist: song.album_artist,
        track_number: song.track,
        disc_number: song.disc_number,
        duration_ms: song.duration.unwrap_or(0).saturating_mul(1_000),
        year: song.year,
        genre: song.genre,
        artwork: ArtworkRef::None,
        codec,
        sample_rate_hz: song.sampling_rate,
        bitrate_kbps: song.bit_rate,
        external_url: None,
        attribution: None,
        replay_gain_db: None,
    }
}

#[derive(Debug, Deserialize)]
struct SubsonicEnvelope {
    #[serde(rename = "subsonic-response")]
    subsonic_response: SubsonicResponse,
}

#[derive(Debug, Deserialize)]
struct SubsonicResponse {
    status: String,
    #[serde(default)]
    error: Option<SubsonicApiError>,
    #[serde(rename = "searchResult3", default)]
    search_result3: Option<SubsonicSearchResult3>,
    #[serde(rename = "albumList2", default)]
    album_list2: Option<SubsonicAlbumList2>,
    #[serde(default)]
    album: Option<SubsonicAlbumWithSongs>,
    #[serde(default)]
    playlists: Option<SubsonicPlaylistsWrapper>,
}

#[derive(Debug, Deserialize)]
struct SubsonicApiError {
    #[serde(default)]
    code: i32,
    #[serde(default)]
    message: String,
}

#[derive(Debug, Default, Deserialize)]
struct SubsonicSearchResult3 {
    #[serde(default)]
    song: Vec<SubsonicSong>,
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
    #[serde(default)]
    artist: Vec<SubsonicArtist>,
}

#[derive(Debug, Default, Deserialize)]
struct SubsonicAlbumList2 {
    #[serde(default)]
    album: Vec<SubsonicAlbum>,
}

#[derive(Debug, Default, Deserialize)]
struct SubsonicAlbumWithSongs {
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Default, Deserialize)]
struct SubsonicPlaylistsWrapper {
    #[serde(default)]
    playlist: Vec<SubsonicPlaylist>,
}

#[derive(Debug, Deserialize)]
struct SubsonicSong {
    id: String,
    title: String,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    album: Option<String>,
    #[serde(rename = "albumArtist", default)]
    album_artist: Option<String>,
    #[serde(default)]
    track: Option<u32>,
    #[serde(rename = "discNumber", default)]
    disc_number: Option<u32>,
    #[serde(default)]
    duration: Option<u64>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(default)]
    genre: Option<String>,
    #[serde(default)]
    suffix: Option<String>,
    #[serde(rename = "contentType", default)]
    content_type: Option<String>,
    #[serde(rename = "bitRate", default)]
    bit_rate: Option<u32>,
    #[serde(rename = "samplingRate", default)]
    sampling_rate: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct SubsonicAlbum {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    artist: Option<String>,
    #[serde(default)]
    year: Option<u32>,
    #[serde(rename = "songCount", default)]
    song_count: Option<u32>,
    #[serde(default)]
    song: Vec<SubsonicSong>,
}

#[derive(Debug, Deserialize)]
struct SubsonicArtist {
    id: String,
    name: String,
    #[serde(rename = "albumCount", default)]
    album_count: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct SubsonicPlaylist {
    id: String,
    name: String,
    #[serde(default)]
    comment: Option<String>,
    #[serde(default)]
    owner: Option<String>,
    #[serde(rename = "songCount", default)]
    song_count: Option<u32>,
    #[serde(default)]
    entry: Vec<SubsonicSong>,
}

#[cfg(test)]
mod tests {
    use nmp_core::PolicyStatus;
    use nmp_test_support::{MockHttpServer, ScriptedResponse};

    use super::*;

    #[tokio::test]
    async fn new_default_starts_disconnected_and_rejects_requests() {
        let provider = SubsonicProvider::new_default();
        assert_eq!(provider.id(), ProviderId::Subsonic);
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

        assert_eq!(provider.ping().await, Err(ProviderError::Unauthorized));
        assert_eq!(
            provider.search("bach", PageRequest::default()).await,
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
    fn opensubsonic_salted_md5_token_matches_spec_vector_and_is_redacted() {
        // Official Subsonic API specification test vector:
        // password = "sesame", salt = "c19b2d" -> md5("sesamec19b2d") = 26719a1196d2a940705a59634eb18eab
        let password = SecretString::new("sesame");
        let token = derive_subsonic_token(&password, "c19b2d");
        assert_eq!(token.expose_secret(), "26719a1196d2a940705a59634eb18eab");

        let config = SubsonicServerConfig::from_password_with_salt(
            "https://music.example.org/",
            "alice",
            &password,
            "c19b2d",
            DEFAULT_SUBSONIC_API_VERSION,
        )
        .expect("valid config");
        assert_eq!(config.base_url, "https://music.example.org");

        let rendered_debug = format!("{config:?}");
        assert!(rendered_debug.contains("[REDACTED]"));
        assert!(!rendered_debug.contains("sesame"));
        assert!(!rendered_debug.contains("26719a1196d2a940705a59634eb18eab"));

        let generated_a = generate_salt();
        let generated_b = generate_salt();
        assert_eq!(generated_a.len(), 32);
        assert_ne!(generated_a, generated_b);
    }

    #[tokio::test]
    async fn ping_search_library_playlists_and_resolve_against_mock_server() {
        let server = MockHttpServer::start().await.expect("start mock server");

        let ping_json = r#"{"subsonic-response":{"status":"ok","version":"1.16.1"}}"#;
        let search_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "version": "1.16.1",
                "searchResult3": {
                    "artist": [{"id": "ar-1", "name": "Alpine Ensemble", "albumCount": 3}],
                    "album": [{"id": "al-1", "name": "Nordic Sketches", "artist": "Alpine Ensemble", "year": 2024, "songCount": 10}],
                    "song": [{
                        "id": "tr-101",
                        "title": "Fjord Echo",
                        "artist": "Alpine Ensemble",
                        "album": "Nordic Sketches",
                        "track": 1,
                        "discNumber": 1,
                        "duration": 215,
                        "year": 2024,
                        "genre": "Ambient",
                        "suffix": "flac",
                        "bitRate": 980,
                        "samplingRate": 48000
                    }]
                }
            }
        }"#;
        let album_list_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "albumList2": {
                    "album": [{"id": "al-1", "name": "Nordic Sketches", "artist": "Alpine Ensemble"}]
                }
            }
        }"#;
        let album_detail_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "album": {
                    "id": "al-1",
                    "song": [{
                        "id": "tr-101",
                        "title": "Fjord Echo",
                        "artist": "Alpine Ensemble",
                        "album": "Nordic Sketches",
                        "duration": 215,
                        "suffix": "flac"
                    }]
                }
            }
        }"#;
        let playlists_json = r#"{
            "subsonic-response": {
                "status": "ok",
                "playlists": {
                    "playlist": [{
                        "id": "pl-7",
                        "name": "Winter Focus",
                        "comment": "Lossless studio tracks",
                        "owner": "alice",
                        "songCount": 12
                    }]
                }
            }
        }"#;

        server.enqueue_many([
            ScriptedResponse::OkJson(ping_json.to_string()),
            ScriptedResponse::OkJson(search_json.to_string()),
            ScriptedResponse::OkJson(album_list_json.to_string()),
            ScriptedResponse::OkJson(album_detail_json.to_string()),
            ScriptedResponse::OkJson(playlists_json.to_string()),
        ]);

        let password = SecretString::new("sesame");
        let cfg = SubsonicServerConfig::from_password_with_salt(
            server.base_url(),
            "alice",
            &password,
            "c19b2d",
            DEFAULT_SUBSONIC_API_VERSION,
        )
        .expect("valid subsonic config");
        let provider = SubsonicProvider::with_config(cfg).expect("configure provider");

        assert!(matches!(
            provider.account_status(),
            AccountStatus::Connected { .. }
        ));

        provider.ping().await.expect("ping should succeed");

        let results = provider
            .search("Fjord", PageRequest::new(25))
            .await
            .expect("search should succeed");
        assert_eq!(results.tracks.len(), 1);
        assert_eq!(results.tracks.items[0].title, "Fjord Echo");
        assert_eq!(results.tracks.items[0].duration_ms, 215_000);
        assert_eq!(results.tracks.items[0].codec.as_deref(), Some("FLAC"));
        assert_eq!(results.albums.len(), 1);
        assert_eq!(results.artists.len(), 1);

        let library = provider
            .library_tracks(PageRequest::new(10))
            .await
            .expect("library_tracks should succeed");
        assert_eq!(library.items.len(), 1);
        assert_eq!(library.items[0].id.opaque_id, "tr-101");

        let playlists = provider
            .playlists(PageRequest::new(10))
            .await
            .expect("playlists should succeed");
        assert_eq!(playlists.items.len(), 1);
        assert_eq!(playlists.items[0].name, "Winter Focus");
        assert_eq!(playlists.items[0].track_count, 12);

        let playback = provider
            .resolve_playback(&results.tracks.items[0].id)
            .await
            .expect("resolve_playback should succeed");
        match playback {
            PlaybackSource::AuthorizedHttpStream { url, is_live, .. } => {
                assert!(!is_live);
                assert!(url.contains("/rest/stream.view?"));
                assert!(url.contains("id=tr-101"));
                assert!(url.contains("t=26719a1196d2a940705a59634eb18eab"));
                assert!(url.contains("s=c19b2d"));
            }
            other => panic!("expected AuthorizedHttpStream, got {other:?}"),
        }

        let recorded = server.recorded_paths();
        assert!(recorded[0].starts_with("/rest/ping.view?"));
        assert!(recorded[0].contains("t=26719a1196d2a940705a59634eb18eab"));
        assert!(recorded[0].contains("f=json"));
        assert!(recorded[1].starts_with("/rest/search3.view?"));
        assert!(recorded[2].starts_with("/rest/getAlbumList2.view?"));
        assert!(recorded[3].starts_with("/rest/getAlbum.view?"));
        assert!(recorded[4].starts_with("/rest/getPlaylists.view?"));
    }

    #[tokio::test]
    async fn handles_http_401_403_429_500_and_subsonic_error_payloads() {
        let server = MockHttpServer::start_with_responses([
            ScriptedResponse::Unauthorized,
            ScriptedResponse::Forbidden,
            ScriptedResponse::TooManyRequests {
                retry_after_secs: 42,
            },
            ScriptedResponse::InternalServerError,
            ScriptedResponse::OkJson(
                r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong username or password"}}}"#
                    .to_string(),
            ),
            ScriptedResponse::MalformedJson,
        ])
        .await
        .expect("start mock server");

        let cfg = SubsonicServerConfig::from_password(
            server.base_url(),
            "alice",
            &SecretString::new("secret-pw"),
        )
        .expect("config");
        let provider = SubsonicProvider::with_config(cfg).expect("provider");

        assert_eq!(provider.ping().await, Err(ProviderError::Unauthorized));
        assert_eq!(
            provider.search("a", PageRequest::default()).await,
            Err(ProviderError::Forbidden)
        );
        assert_eq!(
            provider.search("b", PageRequest::default()).await,
            Err(ProviderError::RateLimited {
                retry_after_secs: Some(42)
            })
        );
        assert!(matches!(
            provider.search("c", PageRequest::default()).await,
            Err(ProviderError::Upstream(500, _))
        ));
        assert_eq!(
            provider.search("d", PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
        assert!(matches!(
            provider.search("e", PageRequest::default()).await,
            Err(ProviderError::Upstream(502, _))
        ));
    }

    #[tokio::test]
    async fn disconnect_wipes_credentials_and_blocks_subsequent_calls() {
        let cfg = SubsonicServerConfig::from_password(
            "https://navidrome.example.org",
            "alice",
            &SecretString::new("top-secret-password"),
        )
        .expect("config");
        let provider = SubsonicProvider::with_config(cfg).expect("provider");
        assert!(provider.is_configured());

        provider.disconnect().await.expect("disconnect");

        assert_eq!(provider.account_status(), AccountStatus::Disconnected);
        assert!(!provider.is_configured());

        let track_ref = TrackRef::new(ProviderId::Subsonic, AccountId::new("a"), "tr-1");
        assert_eq!(
            provider.resolve_playback(&track_ref).await,
            Err(ProviderError::Unauthorized)
        );
        assert_eq!(
            provider.search("test", PageRequest::default()).await,
            Err(ProviderError::Unauthorized)
        );
    }
}
