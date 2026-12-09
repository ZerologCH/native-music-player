//! Compliance-Hardened Official Provider Connectors with Compile-Time Edition Isolation.
//!
//! - `edition-core`: ZERO commercial provider code or strings compiled.
//! - `edition-youtube-proposal`: Official YouTube Data API v3 ONLY (ZERO Spotify code/strings).
//! - `spotify-standalone` (`edition-spotify-proposal`): Official Spotify Web API v1 + Connect ONLY
//!   (ZERO YouTube code/strings).
//! - `multi-service`: YouTube Data API v3 + gated Spotify handoff (Spotify live API/Connect requires
//!   explicit `spotify-approved-combined` feature attestation per Spotify Policy III.5).
//! - Zero third-party stream extractors.
//! - Enforces backend playback domain capability isolation (`PlaybackDomain`).
//! - Validates OAuth `state` BEFORE `?error=` and BEFORE consuming pending login state; enforces 5-minute TTL.

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::collections::HashSet;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::fmt;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::sync::OnceLock;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::time::Duration;

use nmp_core::ProviderId;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_core::{AccountId, ArtworkRef, Playlist, Track, TrackRef};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use reqwest::header::RETRY_AFTER;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use serde_json::Value;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use url::Url;

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub const MOBILE_OAUTH_REDIRECT_URI: &str = "zerologmusic://callback";
#[cfg(feature = "provider-youtube")]
pub const YOUTUBE_METADATA_MAX_TTL_SECS: u64 = 30 * 24 * 60 * 60;
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
pub const SPOTIFY_METADATA_MAX_TTL_SECS: u64 = 24 * 60 * 60;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub const OAUTH_PENDING_TTL: Duration = Duration::from_secs(5 * 60);
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
const MAX_CONSUMED_STATES: usize = 256;

/// Compile-time Spotify Policy III.5 / III.11 gate matching `nmp-providers`.
/// False in default `multi-service` builds; true only when `provider-spotify-live` is enabled.
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
pub const SPOTIFY_LIVE_API_ENABLED: bool = cfg!(feature = "provider-spotify-live");

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
const CONNECTOR_USER_AGENT: &str = concat!(
    "ZeroLogMusic/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ZerologCH/native-music-player)"
);

/// Structured provider connector error distinguishing HTTP 401 session expiry.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectorError {
    Unauthorized(String),
    Unavailable(String),
    Message(String),
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
impl ConnectorError {
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Unauthorized(_))
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Unauthorized(m) | Self::Unavailable(m) | Self::Message(m) => m.as_str(),
        }
    }
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
impl fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

/// Validates a Spotify base62 resource ID (`playlist_id`, `track_id`) before URL interpolation.
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
pub fn is_valid_spotify_base62_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Explicit backend-enforced playback capability domains (Compliance Plan §4).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PlaybackDomain {
    /// User-owned local files and public non-DRM radio streams -> native Rust Symphonia + EQ.
    Local,
    /// Official Spotify Connect / external official Spotify app -> zero local audio extraction or DSP.
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    Spotify,
    /// Official visible YouTube IFrame Player (`>=220x220`) or official service handoff -> zero DSP/background hide.
    #[cfg(feature = "provider-youtube")]
    YouTube,
}

impl PlaybackDomain {
    pub fn from_provider(provider: ProviderId) -> Self {
        match provider {
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ProviderId::Spotify => Self::Spotify,
            #[cfg(feature = "provider-youtube")]
            ProviderId::YouTubeMusic => Self::YouTube,
            _ => Self::Local,
        }
    }

    pub fn allows_local_dsp(self) -> bool {
        matches!(self, Self::Local)
    }

    pub fn allows_offline_audio_cache(self) -> bool {
        matches!(self, Self::Local)
    }

    pub fn allows_background_audio(self) -> bool {
        matches!(self, Self::Local)
    }
}

/// Active isolated workspace namespace (prevents mixing commercial provider catalogues/queues).
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum ActiveWorkspace {
    #[default]
    LocalAndRadio,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    Spotify,
    #[cfg(feature = "provider-youtube")]
    YouTube,
}

impl ActiveWorkspace {
    pub fn provider_id(self) -> ProviderId {
        match self {
            Self::LocalAndRadio => ProviderId::Local,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            Self::Spotify => ProviderId::Spotify,
            #[cfg(feature = "provider-youtube")]
            Self::YouTube => ProviderId::YouTubeMusic,
        }
    }
}

/// Explicit OAuth connection lifecycle state shown honestly in UI.
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum ConnectionState {
    #[default]
    Disconnected,
    Connected,
    Cancelled,
    Denied(String),
    Expired,
    Unavailable(String),
}

/// Outcome of validating an OAuth 2.0 PKCE callback URL.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthCallbackResult {
    Authorized { code: String },
    Cancelled,
    Denied(String),
    Rejected(String),
}

/// Validates exact redirect URI base, verifies `state` FIRST (before `?error=` and before replay
/// recording), and blocks single-use callback replay.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub fn validate_oauth_callback_strict(
    callback_url: &str,
    expected_redirect_uri: &str,
    expected_state: &str,
    consumed_states: &mut HashSet<String>,
) -> OAuthCallbackResult {
    let Ok(parsed) = Url::parse(callback_url.trim()) else {
        return OAuthCallbackResult::Rejected("Ungültige OAuth-Callback-URL.".to_string());
    };
    let Ok(expected) = Url::parse(expected_redirect_uri.trim()) else {
        return OAuthCallbackResult::Rejected("Ungültige Redirect-URI-Konfiguration.".to_string());
    };

    fn norm_path(p: &str) -> &str {
        if p == "/" {
            ""
        } else {
            p
        }
    }
    if parsed.scheme() != expected.scheme()
        || parsed.host_str() != expected.host_str()
        || parsed.port() != expected.port()
        || norm_path(parsed.path()) != norm_path(expected.path())
    {
        return OAuthCallbackResult::Rejected(
            "Redirect-URI stimmt nicht exakt überein (Callback abgewiesen).".to_string(),
        );
    }

    let mut code: Option<String> = None;
    let mut state: Option<String> = None;
    let mut error: Option<String> = None;
    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => error = Some(v.into_owned()),
            _ => {}
        }
    }

    // Security: MUST validate `state` BEFORE inspecting `?error=` so forged callbacks cannot
    // spoof cancellation or denial against an in-flight OAuth flow.
    let Some(st) = state else {
        return OAuthCallbackResult::Rejected("Fehlender OAuth-State-Parameter.".to_string());
    };
    if expected_state.is_empty() || st != expected_state {
        return OAuthCallbackResult::Rejected(
            "OAuth-State stimmt nicht überein (CSRF-Schutz).".to_string(),
        );
    }
    if consumed_states.contains(&st) {
        return OAuthCallbackResult::Rejected(
            "OAuth-Callback wurde bereits verwendet (Replay-Schutz).".to_string(),
        );
    }
    if consumed_states.len() >= MAX_CONSUMED_STATES {
        consumed_states.clear();
    }
    consumed_states.insert(st);

    if let Some(err) = error {
        if err == "access_denied" {
            return OAuthCallbackResult::Cancelled;
        }
        return OAuthCallbackResult::Denied(err);
    }

    match code.filter(|c| !c.trim().is_empty()) {
        Some(c) => OAuthCallbackResult::Authorized { code: c },
        None => OAuthCallbackResult::Rejected(
            "Kein Autorisierungscode im Callback enthalten.".to_string(),
        ),
    }
}

/// Computes bounded backoff duration honoring `Retry-After` (seconds) plus deterministic jitter.
pub fn compute_backoff_ms(attempt: u32, retry_after_secs: Option<u64>) -> u64 {
    if let Some(ra) = retry_after_secs {
        return (ra.min(30) * 1000).max(500);
    }
    let base = 500u64.saturating_mul(1u64 << attempt.min(4));
    let jitter = ((attempt as u64).wrapping_mul(173) % 250) + 50;
    (base + jitter).min(10_000)
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
static SHARED_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
fn shared_client() -> Result<&'static reqwest::Client, ConnectorError> {
    SHARED_HTTP_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .connect_timeout(Duration::from_secs(5))
                .pool_idle_timeout(Duration::from_secs(90))
                .tcp_nodelay(true)
                .user_agent(CONNECTOR_USER_AGENT)
                .build()
                .map_err(|e| format!("HTTP Client Fehler: {e}"))
        })
        .as_ref()
        .map_err(|e| ConnectorError::Message(e.clone()))
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
async fn send_with_backoff<F>(make_req: F) -> Result<reqwest::Response, ConnectorError>
where
    F: Fn() -> reqwest::RequestBuilder,
{
    let mut last_err = String::new();
    for attempt in 0..3u32 {
        match make_req().send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.as_u16() == 429 || status.is_server_error() {
                    let retry_after = resp
                        .headers()
                        .get(RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok());
                    if attempt < 2 {
                        let wait = compute_backoff_ms(attempt, retry_after);
                        tokio::time::sleep(Duration::from_millis(wait)).await;
                        continue;
                    }
                    return Err(ConnectorError::Message(format!(
                        "Dienst-Limit erreicht (HTTP {}) — bitte kurz warten.",
                        status.as_u16()
                    )));
                }
                return Ok(resp);
            }
            Err(e) => {
                last_err = format!("Netzwerkfehler: {e}");
                if attempt < 2 {
                    let wait = compute_backoff_ms(attempt, None);
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                }
            }
        }
    }
    Err(ConnectorError::Message(last_err))
}

// ============================================================================
// Official YouTube Data API v3 Connector (Google OAuth 2.0 PKCE, youtube.readonly)
// ============================================================================

#[cfg(feature = "provider-youtube")]
mod youtube_api {
    use super::*;

    /// Fetches authenticated user's playlists via official YouTube Data API v3 (`mine=true`).
    pub async fn fetch_youtube_my_playlists(
    oauth_token: &str,
) -> Result<(Vec<Playlist>, Vec<(String, String)>), ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let url = "https://www.googleapis.com/youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25";
    let resp = send_with_backoff(|| client.get(url).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "YouTube Data API HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges YouTube JSON: {e}")))?;
    Ok(parse_youtube_playlists_json(&json))
}

pub fn parse_youtube_playlists_json(json: &Value) -> (Vec<Playlist>, Vec<(String, String)>) {
    let mut playlists = Vec::new();
    let mut covers = Vec::new();
    let mut seen_ids = HashSet::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return (playlists, covers);
    };
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
        else {
            continue;
        };
        if !seen_ids.insert(id.to_string()) {
            continue;
        }
        let title = item
            .pointer("/snippet/title")
            .and_then(Value::as_str)
            .unwrap_or("YouTube Playlist")
            .to_string();
        let owner = item
            .pointer("/snippet/channelTitle")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let count = item
            .pointer("/contentDetails/itemCount")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        if let Some(thumb) = item
            .pointer("/snippet/thumbnails/high/url")
            .or_else(|| item.pointer("/snippet/thumbnails/medium/url"))
            .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
        {
            covers.push((id.to_string(), thumb.to_string()));
        }
        playlists.push(Playlist {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("youtube-oauth"),
                id.to_string(),
            ),
            name: title,
            description: Some("YouTube Data API v3".to_string()),
            owner,
            track_count: count,
            tracks: Vec::new(),
            editable: false,
        });
    }
    (playlists, covers)
}

const YOUTUBE_LIKED_MAX_PAGES: usize = 3;
const YOUTUBE_LIKED_MUSIC_TARGET: usize = 30;

/// Parses an ISO 8601 duration string (e.g. `PT3M42S`, `PT1H2M3S`, `P1DT2H`) into milliseconds.
pub fn parse_iso8601_duration_ms(raw: &str) -> u64 {
    let s = raw.trim();
    let Some(rest) = s.strip_prefix('P') else {
        return 0;
    };
    if rest.is_empty() {
        return 0;
    }
    let mut in_time = false;
    let mut total_secs: u64 = 0;
    let mut num_buf: u64 = 0;
    let mut has_digits = false;
    let mut in_fraction = false;
    for ch in rest.chars() {
        if ch == 'T' {
            in_time = true;
            num_buf = 0;
            has_digits = false;
            in_fraction = false;
            continue;
        }
        if ch.is_ascii_digit() {
            if !in_fraction {
                num_buf = num_buf
                    .saturating_mul(10)
                    .saturating_add((ch as u8 - b'0') as u64);
                has_digits = true;
            }
            continue;
        }
        if ch == '.' || ch == ',' {
            in_fraction = true;
            continue;
        }
        if !has_digits {
            return 0;
        }
        let mult = match (in_time, ch) {
            (false, 'D') => 86_400u64,
            (true, 'H') => 3_600u64,
            (true, 'M') => 60u64,
            (true, 'S') => 1u64,
            _ => return 0,
        };
        total_secs = total_secs.saturating_add(num_buf.saturating_mul(mult));
        num_buf = 0;
        has_digits = false;
        in_fraction = false;
    }
    if has_digits {
        return 0;
    }
    total_secs.saturating_mul(1000)
}

fn is_youtube_music_item(item: &Value) -> bool {
    if item
        .pointer("/snippet/categoryId")
        .and_then(Value::as_str)
        .is_some_and(|c| c.trim() == "10")
    {
        return true;
    }
    if let Some(channel) = item.pointer("/snippet/channelTitle").and_then(Value::as_str) {
        let lower = channel.trim().to_ascii_lowercase();
        if lower.ends_with(" - topic") || lower.ends_with("vevo") {
            return true;
        }
    }
    false
}

fn collect_youtube_liked_page_into(
    json: &Value,
    seen_ids: &mut HashSet<String>,
    music_tracks: &mut Vec<Track>,
    fallback_tracks: &mut Vec<Track>,
) {
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return;
    };
    for item in items {
        let Some(vid) = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
        else {
            continue;
        };
        if !seen_ids.insert(vid.to_string()) {
            continue;
        }
        let title = item
            .pointer("/snippet/title")
            .and_then(Value::as_str)
            .unwrap_or("YouTube Video")
            .to_string();
        let channel = item
            .pointer("/snippet/channelTitle")
            .and_then(Value::as_str)
            .unwrap_or("YouTube")
            .to_string();
        let duration_ms = item
            .pointer("/contentDetails/duration")
            .and_then(Value::as_str)
            .map(parse_iso8601_duration_ms)
            .unwrap_or(0);
        let artwork = item
            .pointer("/snippet/thumbnails/high/url")
            .or_else(|| item.pointer("/snippet/thumbnails/medium/url"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
            .unwrap_or(ArtworkRef::None);
        let track = Track {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("youtube-oauth"),
                vid.to_string(),
            ),
            title,
            artist: channel,
            album: "YouTube".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms,
            year: None,
            genre: None,
            artwork,
            codec: Some("YouTube".to_string()),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(format!("https://www.youtube.com/watch?v={vid}")),
            attribution: Some("YouTube".to_string()),
            replay_gain_db: None,
        };
        if is_youtube_music_item(item) {
            music_tracks.push(track);
        } else {
            fallback_tracks.push(track);
        }
    }
}

/// Parses one or more YouTube Data API v3 `videos?myRating=like` pages, prioritizing official Music
/// items (`categoryId == "10"` or `" - Topic"` / `"VEVO"` channels) with graceful fallback when an
/// account has zero music-categorized likes.
pub fn parse_youtube_liked_videos_pages(pages: &[Value]) -> Vec<Track> {
    let mut seen_ids = HashSet::new();
    let mut music_tracks = Vec::new();
    let mut fallback_tracks = Vec::new();
    for page in pages {
        collect_youtube_liked_page_into(page, &mut seen_ids, &mut music_tracks, &mut fallback_tracks);
    }
    let mut out = if !music_tracks.is_empty() {
        music_tracks
    } else {
        fallback_tracks
    };
    for (idx, track) in out.iter_mut().enumerate() {
        track.track_number = Some((idx + 1) as u32);
    }
    out
}

/// Fetches the authenticated user's liked Music videos via official YouTube Data API v3 (`myRating=like`).
/// Paginates up to 3 pages (stopping early once >= 30 Music tracks are found), parses ISO 8601 durations,
/// and falls back gracefully if zero liked videos match Music.
pub async fn fetch_youtube_my_liked_videos(
    oauth_token: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut seen_ids = HashSet::new();
    let mut music_tracks = Vec::new();
    let mut fallback_tracks = Vec::new();
    let mut page_token: Option<String> = None;

    for _page in 0..YOUTUBE_LIKED_MAX_PAGES {
        let mut url = Url::parse("https://www.googleapis.com/youtube/v3/videos")
            .map_err(|e| ConnectorError::Message(format!("URL Fehler: {e}")))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("part", "snippet,contentDetails")
                .append_pair("myRating", "like")
                .append_pair("maxResults", "50");
            if let Some(ref pt) = page_token {
                pairs.append_pair("pageToken", pt);
            }
        }
        let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
        if resp.status().as_u16() == 401 {
            return Err(ConnectorError::Unauthorized(
                "YouTube-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(ConnectorError::Message(format!(
                "YouTube Liked Videos HTTP {}",
                resp.status()
            )));
        }
        let json: Value = resp
            .json()
            .await
            .map_err(|e| ConnectorError::Message(format!("Ungültiges YouTube JSON: {e}")))?;
        collect_youtube_liked_page_into(
            &json,
            &mut seen_ids,
            &mut music_tracks,
            &mut fallback_tracks,
        );
        let next_token = json
            .get("nextPageToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        if music_tracks.len() >= YOUTUBE_LIKED_MUSIC_TARGET || next_token.is_none() {
            break;
        }
        page_token = next_token;
    }

    let mut out = if !music_tracks.is_empty() {
        music_tracks
    } else {
        fallback_tracks
    };
    for (idx, track) in out.iter_mut().enumerate() {
        track.track_number = Some((idx + 1) as u32);
    }
    Ok(out)
}

/// Fetches tracks inside a playlist via official YouTube Data API v3 (`playlistItems`).
pub async fn fetch_youtube_api_playlist_tracks(
    playlist_id: &str,
    oauth_token: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/playlistItems")
        .map_err(|e| ConnectorError::Message(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("part", "snippet")
        .append_pair("maxResults", "50")
        .append_pair("playlistId", playlist_id);
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "YouTube Playlist HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges YouTube JSON: {e}")))?;
    let mut tracks = Vec::new();
    if let Some(items) = json.get("items").and_then(Value::as_array) {
        for (idx, item) in items.iter().enumerate() {
            let Some(vid) = item
                .pointer("/snippet/resourceId/videoId")
                .and_then(Value::as_str)
            else {
                continue;
            };
            let title = item
                .pointer("/snippet/title")
                .and_then(Value::as_str)
                .unwrap_or("YouTube Video")
                .to_string();
            let artist = item
                .pointer("/snippet/videoOwnerChannelTitle")
                .or_else(|| item.pointer("/snippet/channelTitle"))
                .and_then(Value::as_str)
                .unwrap_or("YouTube")
                .to_string();
            let artwork = item
                .pointer("/snippet/thumbnails/high/url")
                .or_else(|| item.pointer("/snippet/thumbnails/medium/url"))
                .and_then(Value::as_str)
                .filter(|u| u.starts_with("https://"))
                .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
                .unwrap_or(ArtworkRef::None);
            tracks.push(Track {
                id: TrackRef::new(
                    ProviderId::YouTubeMusic,
                    AccountId::new("youtube-oauth"),
                    vid.to_string(),
                ),
                title,
                artist,
                album: "YouTube".to_string(),
                album_artist: None,
                track_number: Some((idx + 1) as u32),
                disc_number: None,
                duration_ms: 0,
                year: None,
                genre: None,
                artwork,
                codec: Some("YouTube".to_string()),
                sample_rate_hz: None,
                bitrate_kbps: None,
                external_url: Some(format!("https://www.youtube.com/watch?v={vid}")),
                attribution: Some("YouTube".to_string()),
                replay_gain_db: None,
            });
        }
    }
    Ok(tracks)
}

/// Official YouTube Data API v3 search (`type=video&videoCategoryId=10` for Music).
pub async fn fetch_youtube_api_search(
    query: &str,
    oauth_token: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/search")
        .map_err(|e| ConnectorError::Message(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("part", "snippet")
        .append_pair("type", "video")
        .append_pair("videoCategoryId", "10")
        .append_pair("maxResults", "25")
        .append_pair("q", query.trim());
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "YouTube Suche HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges YouTube JSON: {e}")))?;
    Ok(parse_youtube_search_json(&json))
}

pub fn parse_youtube_search_json(json: &Value) -> Vec<Track> {
    let mut out = Vec::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return out;
    };
    for (i, item) in items.iter().enumerate() {
        let Some(vid) = item.pointer("/id/videoId").and_then(Value::as_str) else {
            continue;
        };
        let title = item
            .pointer("/snippet/title")
            .and_then(Value::as_str)
            .unwrap_or("YouTube Video")
            .to_string();
        let channel = item
            .pointer("/snippet/channelTitle")
            .and_then(Value::as_str)
            .unwrap_or("YouTube")
            .to_string();
        let artwork = item
            .pointer("/snippet/thumbnails/high/url")
            .or_else(|| item.pointer("/snippet/thumbnails/medium/url"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
            .unwrap_or(ArtworkRef::None);
        out.push(Track {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("youtube-oauth"),
                vid.to_string(),
            ),
            title,
            artist: channel,
            album: "YouTube".to_string(),
            album_artist: None,
            track_number: Some((i + 1) as u32),
            disc_number: None,
            duration_ms: 0,
            year: None,
            genre: None,
            artwork,
            codec: Some("YouTube".to_string()),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(format!("https://www.youtube.com/watch?v={vid}")),
            attribution: Some("YouTube".to_string()),
            replay_gain_db: None,
        });
    }
    out
}
}

#[cfg(feature = "provider-youtube")]
pub use youtube_api::*;

// ============================================================================
// Official Spotify Web API v1 + Spotify Connect Connector
// (Strictly compile-time gated by `provider-spotify-live`)
// ============================================================================

#[cfg(feature = "provider-spotify-live")]
mod spotify_api {
    use super::*;

    pub fn parse_spotify_playlists_with_covers(json: &Value) -> (Vec<Playlist>, Vec<(String, String)>) {
    let mut out = Vec::new();
    let mut covers = Vec::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return (out, covers);
    };
    for item in items {
        let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| is_valid_spotify_base62_id(id))
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Spotify Playlist")
            .to_string();
        let owner = item
            .pointer("/owner/display_name")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let description = item
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let track_count = item
            .pointer("/items/total")
            .or_else(|| item.pointer("/tracks/total"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        if let Some(img) = item
            .pointer("/images/0/url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
        {
            covers.push((id.to_string(), img.to_string()));
        }
        out.push(Playlist {
            id: TrackRef::new(
                ProviderId::Spotify,
                AccountId::new("spotify-api"),
                id.to_string(),
            ),
            name,
            description,
            owner,
            track_count,
            tracks: Vec::new(),
            editable: false,
        });
    }
    (out, covers)
}

pub fn parse_spotify_playlists_json(json: &Value) -> Vec<Playlist> {
    parse_spotify_playlists_with_covers(json).0
}

fn parse_spotify_track_obj(t: &Value, index: usize) -> Option<Track> {
    let id = t
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_valid_spotify_base62_id(id))?;
    let title = t.get("name").and_then(Value::as_str)?.to_string();
    let artist = t
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Spotify".to_string());
    let album = t
        .pointer("/album/name")
        .and_then(Value::as_str)
        .unwrap_or("Spotify")
        .to_string();
    let duration_ms = t.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
    let artwork = t
        .pointer("/album/images/0/url")
        .and_then(Value::as_str)
        .filter(|u| u.starts_with("https://"))
        .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
        .unwrap_or(ArtworkRef::None);

    Some(Track {
        id: TrackRef::new(
            ProviderId::Spotify,
            AccountId::new("spotify-api"),
            id.to_string(),
        ),
        title,
        artist,
        album,
        album_artist: None,
        track_number: Some((index + 1) as u32),
        disc_number: None,
        duration_ms,
        year: None,
        genre: None,
        artwork,
        codec: Some("Spotify Connect".to_string()),
        sample_rate_hz: None,
        bitrate_kbps: None,
        external_url: Some(format!("https://open.spotify.com/track/{id}")),
        attribution: Some("Spotify".to_string()),
        replay_gain_db: None,
    })
}

pub fn parse_spotify_wrapped_tracks_json(json: &Value) -> Vec<Track> {
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            // Spotify Feb 2026 `/playlists/{id}/items` wraps tracks in `"item"`,
            // while `/me/tracks` and legacy responses wrap tracks in `"track"`.
            let track_obj = item
                .get("item")
                .filter(|v| !v.is_null())
                .or_else(|| item.get("track").filter(|v| !v.is_null()))
                .unwrap_or(item);
            parse_spotify_track_obj(track_obj, i)
        })
        .collect()
}

/// Fetches the user's Spotify playlists (with cover URLs) and Liked Songs via official Web API v1.
pub async fn fetch_spotify_library(
    access_token: &str,
) -> Result<(Vec<Playlist>, Vec<(String, String)>, Vec<Track>), ConnectorError> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let (pl_res, tr_res) = tokio::join!(
        send_with_backoff(|| {
            client
                .get("https://api.spotify.com/v1/me/playlists?limit=25")
                .bearer_auth(token)
        }),
        send_with_backoff(|| {
            client
                .get("https://api.spotify.com/v1/me/tracks?limit=50")
                .bearer_auth(token)
        })
    );
    let pl_resp = pl_res?;
    if pl_resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if pl_resp.status().as_u16() == 403 {
        return Err(ConnectorError::Message(
            "Spotify Dev-Mode-Beschränkung (403): Konto muss in der Spotify-App freigeschaltet sein."
                .to_string(),
        ));
    }
    if !pl_resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "Spotify Web API HTTP {}",
            pl_resp.status()
        )));
    }
    let pl_json: Value = pl_resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges Spotify JSON: {e}")))?;
    let (playlists, covers) = parse_spotify_playlists_with_covers(&pl_json);

    let mut tracks = Vec::new();
    if let Ok(tr_resp) = tr_res {
        if tr_resp.status().as_u16() == 401 {
            return Err(ConnectorError::Unauthorized(
                "Spotify-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
            ));
        }
        if tr_resp.status().is_success() {
            if let Ok(tr_json) = tr_resp.json::<Value>().await {
                tracks = parse_spotify_wrapped_tracks_json(&tr_json);
            }
        }
    }
    Ok((playlists, covers, tracks))
}

pub async fn fetch_spotify_playlist_tracks(
    access_token: &str,
    playlist_id: &str,
) -> Result<Vec<Track>, ConnectorError> {
    if !is_valid_spotify_base62_id(playlist_id) {
        return Err(ConnectorError::Message(
            "Ungültige Spotify Playlist-ID (Base62 erforderlich).".to_string(),
        ));
    }
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    // Spotify Feb 2026 Web API replaced `/playlists/{id}/tracks` with `/playlists/{id}/items`.
    let url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/items?limit=50");
    let resp = send_with_backoff(|| client.get(&url).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if resp.status().as_u16() == 403 {
        return Err(ConnectorError::Message(
            "Spotify Dev Mode (403): Nur eigene oder kollaborative Playlists sind im Dev Mode abrufbar."
                .to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "Spotify Playlist HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges JSON: {e}")))?;
    Ok(parse_spotify_wrapped_tracks_json(&json))
}

pub async fn fetch_spotify_search(
    access_token: &str,
    query: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://api.spotify.com/v1/search")
        .map_err(|e| ConnectorError::Message(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("type", "track")
        .append_pair("limit", "10")
        .append_pair("q", query.trim());
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "Spotify Suche HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges JSON: {e}")))?;
    let Some(items) = json.pointer("/tracks/items").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| parse_spotify_track_obj(item, i))
        .collect())
}

pub async fn spotify_connect_play(
    access_token: &str,
    track_id: &str,
) -> Result<(), ConnectorError> {
    if !is_valid_spotify_base62_id(track_id) {
        return Err(ConnectorError::Message(
            "Ungültige Spotify Track-ID (Base62 erforderlich).".to_string(),
        ));
    }
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Message(
            "Kein Spotify-Token vorhanden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let body = serde_json::json!({
        "uris": [format!("spotify:track:{track_id}")]
    });
    let resp = send_with_backoff(|| {
        client
            .put("https://api.spotify.com/v1/me/player/play")
            .bearer_auth(token)
            .json(&body)
    })
    .await?;
    if resp.status().is_success() {
        Ok(())
    } else if resp.status().as_u16() == 401 {
        Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen — bitte neu anmelden.".to_string(),
        ))
    } else if resp.status().as_u16() == 404 {
        Err(ConnectorError::Message(
            "Kein aktives Spotify-Connect-Gerät gefunden — öffne Track in Spotify.".to_string(),
        ))
    } else if resp.status().as_u16() == 403 {
        Err(ConnectorError::Message(
            "Spotify Connect benötigt Spotify Premium — öffne Track in Spotify.".to_string(),
        ))
    } else {
        Err(ConnectorError::Message(format!(
            "Spotify Connect HTTP {}",
            resp.status()
        )))
    }
}
}

#[cfg(feature = "provider-spotify-live")]
pub use spotify_api::*;

/// Exchanges an OAuth 2.0 PKCE authorization code for an access token (public client, zero client_secret).
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub async fn exchange_oauth_pkce_token(
    token_url: &str,
    client_id: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<String, ConnectorError> {
    let client = shared_client()?;
    let resp = send_with_backoff(|| {
        client.post(token_url).form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ])
    })
    .await?;
    if !resp.status().is_success() {
        return Err(ConnectorError::Message(format!(
            "OAuth Token-Austausch HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Message(format!("Ungültiges Token-JSON: {e}")))?;
    json.get("access_token")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| {
            ConnectorError::Message("OAuth-Antwort enthielt kein access_token.".to_string())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn oauth_callback_normalizes_root_slash_and_rejects_evil_subpath() {
        let mut seen = HashSet::new();

        // Android / Chrome Custom Tabs frequently appends trailing `/` to custom-scheme redirect URIs
        let ok_trailing_slash = validate_oauth_callback_strict(
            "zerologmusic://callback/?code=abc&state=st_android_1",
            MOBILE_OAUTH_REDIRECT_URI,
            "st_android_1",
            &mut seen,
        );
        assert_eq!(
            ok_trailing_slash,
            OAuthCallbackResult::Authorized {
                code: "abc".to_string()
            }
        );

        // Non-root subpath MUST still be strictly rejected!
        let evil = validate_oauth_callback_strict(
            "zerologmusic://callback/evil?code=abc&state=st_android_2",
            MOBILE_OAUTH_REDIRECT_URI,
            "st_android_2",
            &mut seen,
        );
        assert!(matches!(evil, OAuthCallbackResult::Rejected(_)));

        // Non-root expected path (Google reverse-client-ID) MUST still match exactly
        #[cfg(feature = "provider-youtube")]
        {
            let google_redirect = "com.googleusercontent.apps.123456-abc:/oauth2redirect";
            let ok_google = validate_oauth_callback_strict(
                "com.googleusercontent.apps.123456-abc:/oauth2redirect?code=g123&state=st_g1",
                google_redirect,
                "st_g1",
                &mut seen,
            );
            assert_eq!(
                ok_google,
                OAuthCallbackResult::Authorized {
                    code: "g123".to_string()
                }
            );

            let bad_google = validate_oauth_callback_strict(
                "com.googleusercontent.apps.123456-abc:/oauth2redirect/evil?code=g123&state=st_g2",
                google_redirect,
                "st_g2",
                &mut seen,
            );
            assert!(matches!(bad_google, OAuthCallbackResult::Rejected(_)));
        }
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn parse_iso8601_duration_ms_handles_standard_and_edge_cases() {
        assert_eq!(parse_iso8601_duration_ms("PT3M42S"), 222_000);
        assert_eq!(parse_iso8601_duration_ms("PT1H2M3S"), 3_723_000);
        assert_eq!(parse_iso8601_duration_ms("PT45S"), 45_000);
        assert_eq!(parse_iso8601_duration_ms("PT5M"), 300_000);
        assert_eq!(parse_iso8601_duration_ms("P1DT2H3M4S"), 93_784_000);
        assert_eq!(parse_iso8601_duration_ms("PT3M42.5S"), 222_000);
        assert_eq!(parse_iso8601_duration_ms("PT0S"), 0);
        assert_eq!(parse_iso8601_duration_ms(""), 0);
        assert_eq!(parse_iso8601_duration_ms("invalid"), 0);
        assert_eq!(parse_iso8601_duration_ms("PT3M42"), 0);
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn youtube_liked_videos_filters_music_only_and_falls_back_when_none_match() {
        let page1 = serde_json::json!({
            "items": [
                {
                    "id": "vid_music_10",
                    "snippet": {
                        "title": "Daft Punk - Instant Crush",
                        "channelTitle": "Daft Punk",
                        "categoryId": "10"
                    },
                    "contentDetails": { "duration": "PT5M37S" }
                },
                {
                    "id": "vid_vlog_22",
                    "snippet": {
                        "title": "Daily Vlog #42",
                        "channelTitle": "SomeVlogger",
                        "categoryId": "22"
                    },
                    "contentDetails": { "duration": "PT12M10S" }
                },
                {
                    "id": "vid_meme_23",
                    "snippet": {
                        "title": "Funny Meme Compilation",
                        "channelTitle": "MemeCentral",
                        "categoryId": "23"
                    },
                    "contentDetails": { "duration": "PT4M05S" }
                },
                {
                    "id": "vid_react_24",
                    "snippet": {
                        "title": "Reaction Video",
                        "channelTitle": "ReactTV",
                        "categoryId": "24"
                    },
                    "contentDetails": { "duration": "PT18M00S" }
                },
                {
                    "id": "vid_topic",
                    "snippet": {
                        "title": "Nightcall",
                        "channelTitle": "Kavinsky - Topic",
                        "categoryId": "24"
                    },
                    "contentDetails": { "duration": "PT4M18S" }
                },
                {
                    "id": "vid_vevo",
                    "snippet": {
                        "title": "Rolling in the Deep",
                        "channelTitle": "AdeleVEVO",
                        "categoryId": "24"
                    },
                    "contentDetails": { "duration": "PT3M48S" }
                }
            ]
        });

        let filtered = parse_youtube_liked_videos_pages(&[page1]);
        assert_eq!(filtered.len(), 3);
        assert_eq!(filtered[0].id.opaque_id, "vid_music_10");
        assert_eq!(filtered[0].duration_ms, 337_000);
        assert_eq!(filtered[0].track_number, Some(1));
        assert_eq!(filtered[1].id.opaque_id, "vid_topic");
        assert_eq!(filtered[1].duration_ms, 258_000);
        assert_eq!(filtered[1].track_number, Some(2));
        assert_eq!(filtered[2].id.opaque_id, "vid_vevo");
        assert_eq!(filtered[2].duration_ms, 228_000);
        assert_eq!(filtered[2].track_number, Some(3));

        // Fallback: if ZERO liked videos match Music across all pages, keep fetched items gracefully
        let non_music_only = serde_json::json!({
            "items": [
                {
                    "id": "vid_only_22",
                    "snippet": {
                        "title": "Acoustic Tutorial",
                        "channelTitle": "GuitarCoach",
                        "categoryId": "22"
                    },
                    "contentDetails": { "duration": "PT6M15S" }
                }
            ]
        });
        let fallback = parse_youtube_liked_videos_pages(&[non_music_only]);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].id.opaque_id, "vid_only_22");
        assert_eq!(fallback[0].duration_ms, 375_000);
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn youtube_playlists_parser_deduplicates_by_playlist_id() {
        let json = serde_json::json!({
            "items": [
                {
                    "id": "PL_ALPHA",
                    "snippet": {
                        "title": "Roadtrip Synthwave",
                        "channelTitle": "Luca",
                        "thumbnails": { "high": { "url": "https://i.ytimg.com/vi/a/hqdefault.jpg" } }
                    },
                    "contentDetails": { "itemCount": 14 }
                },
                {
                    "id": "PL_ALPHA",
                    "snippet": {
                        "title": "Roadtrip Synthwave",
                        "channelTitle": "Luca",
                        "thumbnails": { "high": { "url": "https://i.ytimg.com/vi/a/hqdefault.jpg" } }
                    },
                    "contentDetails": { "itemCount": 14 }
                },
                {
                    "id": "PL_BETA",
                    "snippet": {
                        "title": "Late Night Jazz",
                        "channelTitle": "Luca"
                    },
                    "contentDetails": { "itemCount": 8 }
                }
            ]
        });

        let (playlists, covers) = parse_youtube_playlists_json(&json);
        assert_eq!(playlists.len(), 2);
        assert_eq!(playlists[0].id.opaque_id, "PL_ALPHA");
        assert_eq!(playlists[1].id.opaque_id, "PL_BETA");
        assert_eq!(covers.len(), 1);
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn shared_client_reuses_singleton_http2_pool() {
        let c1 = shared_client().expect("shared client initializes");
        let c2 = shared_client().expect("shared client reuses singleton");
        assert!(std::ptr::eq(c1, c2));
    }

    #[test]
    fn edition_workspace_and_domain_isolation_holds() {
        assert_eq!(ActiveWorkspace::default(), ActiveWorkspace::LocalAndRadio);
        assert_eq!(ActiveWorkspace::LocalAndRadio.provider_id(), ProviderId::Local);
        assert!(PlaybackDomain::Local.allows_local_dsp());
        assert!(PlaybackDomain::Local.allows_offline_audio_cache());
        assert!(PlaybackDomain::Local.allows_background_audio());

        #[cfg(feature = "edition-core")]
        {
            assert_eq!(PlaybackDomain::from_provider(ProviderId::Spotify), PlaybackDomain::Local);
            assert_eq!(
                PlaybackDomain::from_provider(ProviderId::YouTubeMusic),
                PlaybackDomain::Local
            );
        }
    }
}
