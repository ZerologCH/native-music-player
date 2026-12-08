//! Compliance-Hardened Official Provider Connectors with Compile-Time Edition Isolation.
//!
//! - `edition-core`: ZERO commercial provider code or strings compiled.
//! - `edition-youtube-proposal`: Official YouTube Data API v3 ONLY (ZERO Spotify code/strings).
//! - `edition-spotify-proposal`: Official Spotify Web API v1 + Connect ONLY (ZERO YouTube code/strings).
//! - `edition-multi-gated`: YouTube Data API v3 + gated Spotify handoff (Spotify live API/Connect
//!   requires explicit `spotify-approved-combined` feature attestation per Spotify Policy III.5).
//! - Strict OAuth 2.0 PKCE callback validation: verifies constant-time `state` BEFORE honoring
//!   `?error=` and BEFORE consuming `pending_oauth`.
//! - Structured `ConnectorError::Unauthorized` on HTTP `401` for immediate token wipe & re-auth.

use std::collections::HashSet;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::sync::OnceLock;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

use nmp_auth::constant_time_eq;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_auth::SecretString;
use nmp_core::ProviderId;
use url::Url;

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_core::{AccountId, ArtworkRef, Playlist, Track, TrackRef};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use reqwest::header::RETRY_AFTER;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use serde_json::Value;

/// Explicit backend-enforced playback capability domains.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PlaybackDomain {
    /// User-owned local files and public non-DRM radio streams -> native Rust Symphonia + EQ.
    Local,
    /// Official Spotify Connect / external official Spotify app -> zero local audio extraction or DSP.
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    Spotify,
    /// Official visible YouTube IFrame Player (`>=220x220`) or official handoff -> zero DSP/background hide.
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

    #[allow(dead_code)]
    pub fn allows_offline_audio_cache(self) -> bool {
        matches!(self, Self::Local)
    }

    #[allow(dead_code)]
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

/// Explicit OAuth connection lifecycle state shown honestly in UI.
#[allow(dead_code)]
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

/// Structured connector error distinguishing HTTP `401 Unauthorized` so callers immediately
/// wipe credentials, purge provider metadata, and transition to `ConnectionState::Expired`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ConnectorError {
    Unauthorized(String),
    Forbidden(String),
    RateLimited(String),
    InvalidInput(String),
    Network(String),
    Other(String),
}

#[allow(dead_code)]
impl ConnectorError {
    pub fn message(&self) -> &str {
        match self {
            Self::Unauthorized(m)
            | Self::Forbidden(m)
            | Self::RateLimited(m)
            | Self::InvalidInput(m)
            | Self::Network(m)
            | Self::Other(m) => m,
        }
    }

    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Unauthorized(_))
    }
}

impl std::fmt::Display for ConnectorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// Parsed OAuth 2.0 PKCE token response including refresh token and expiry timestamp.
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
#[derive(Clone, Debug)]
pub struct OAuthTokenResponse {
    pub access_token: SecretString,
    pub refresh_token: Option<SecretString>,
    pub expires_at_epoch_s: i64,
    pub scopes: Vec<String>,
}

/// Outcome of validating an OAuth 2.0 PKCE callback URL.
#[cfg_attr(
    not(any(test, feature = "provider-youtube", feature = "provider-spotify-live")),
    allow(dead_code)
)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthCallbackResult {
    Authorized { code: String },
    Cancelled,
    Denied(String),
    /// State missing or mismatched: caller MUST NOT consume `pending_oauth`!
    StateMismatch(String),
    Rejected(String),
}

/// Validates exact redirect URI base, rejects duplicate parameters, validates constant-time
/// `state` BEFORE honoring `?error=`, and blocks single-use callback replay.
///
/// Crucially, if `state` is missing or mismatched, returns [`OAuthCallbackResult::StateMismatch`]
/// without mutating `consumed_states`, allowing the caller to preserve `pending_oauth` against
/// unauthenticated callback-abort DoS attacks.
#[cfg_attr(
    not(any(test, feature = "provider-youtube", feature = "provider-spotify-live")),
    allow(dead_code)
)]
pub fn validate_oauth_callback_strict(
    callback_url: &str,
    expected_redirect_uri: &str,
    expected_state: &str,
    consumed_states: &mut HashSet<String>,
) -> OAuthCallbackResult {
    if expected_state.is_empty() {
        return OAuthCallbackResult::StateMismatch("Kein aktiver OAuth-State vorhanden.".to_string());
    }
    let Ok(parsed) = Url::parse(callback_url.trim()) else {
        return OAuthCallbackResult::Rejected("Ungültige OAuth-Callback-URL.".to_string());
    };
    let Ok(expected) = Url::parse(expected_redirect_uri.trim()) else {
        return OAuthCallbackResult::Rejected("Ungültige Redirect-URI-Konfiguration.".to_string());
    };

    if parsed.scheme() != expected.scheme()
        || parsed.host_str() != expected.host_str()
        || parsed.port() != expected.port()
        || parsed.path() != expected.path()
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
            "code" => {
                if code.is_some() {
                    return OAuthCallbackResult::Rejected(
                        "Doppelter code-Parameter im Callback.".to_string(),
                    );
                }
                code = Some(v.into_owned());
            }
            "state" => {
                if state.is_some() {
                    return OAuthCallbackResult::StateMismatch(
                        "Doppelter state-Parameter im Callback.".to_string(),
                    );
                }
                state = Some(v.into_owned());
            }
            "error" => {
                if error.is_some() {
                    return OAuthCallbackResult::Rejected(
                        "Doppelter error-Parameter im Callback.".to_string(),
                    );
                }
                error = Some(v.into_owned());
            }
            _ => {}
        }
    }

    // 1. Validate `state` in constant time BEFORE honoring `?error=` or consuming `pending_oauth`!
    let Some(st) = state else {
        return OAuthCallbackResult::StateMismatch("Fehlender OAuth-State-Parameter.".to_string());
    };
    if !constant_time_eq(st.as_bytes(), expected_state.as_bytes()) {
        return OAuthCallbackResult::StateMismatch(
            "OAuth-State stimmt nicht überein (CSRF-Schutz).".to_string(),
        );
    }

    // 2. Single-use replay check (state matched expected_state).
    if !consumed_states.insert(st) {
        return OAuthCallbackResult::Rejected(
            "OAuth-Callback wurde bereits verwendet (Replay-Schutz).".to_string(),
        );
    }

    // 3. Honor provider cancellation / error ONLY after state verification succeeded.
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
#[allow(dead_code)]
pub fn compute_backoff_ms(attempt: u32, retry_after_secs: Option<u64>) -> u64 {
    if let Some(ra) = retry_after_secs {
        return (ra.min(30) * 1000).max(500);
    }
    let base = 500u64.saturating_mul(1u64 << attempt.min(4));
    let jitter = ((attempt as u64).wrapping_mul(173) % 250) + 50;
    (base + jitter).min(10_000)
}

#[allow(dead_code)]
pub fn now_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
static SHARED_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
fn shared_client() -> Result<&'static reqwest::Client, ConnectorError> {
    SHARED_HTTP_CLIENT
        .get_or_init(|| {
            let ua = format!(
                "ZeroLogMusic/{} (+https://github.com/ZerologCH/native-music-player)",
                env!("CARGO_PKG_VERSION")
            );
            reqwest::Client::builder()
                .timeout(Duration::from_secs(15))
                .connect_timeout(Duration::from_secs(5))
                .pool_idle_timeout(Duration::from_secs(90))
                .tcp_nodelay(true)
                .user_agent(ua)
                .build()
                .map_err(|e| format!("HTTP Client Fehler: {e}"))
        })
        .as_ref()
        .map_err(|e| ConnectorError::Network(e.clone()))
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
async fn send_with_backoff<F>(make_req: F) -> Result<reqwest::Response, ConnectorError>
where
    F: Fn() -> reqwest::RequestBuilder,
{
    let mut last_err = ConnectorError::Network("Netzwerkfehler".to_string());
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
                    return Err(ConnectorError::RateLimited(format!(
                        "Dienst-Limit erreicht (HTTP {}) — bitte kurz warten.",
                        status.as_u16()
                    )));
                }
                return Ok(resp);
            }
            Err(e) => {
                last_err = ConnectorError::Network(format!("Netzwerkfehler: {e}"));
                if attempt < 2 {
                    let wait = compute_backoff_ms(attempt, None);
                    tokio::time::sleep(Duration::from_millis(wait)).await;
                }
            }
        }
    }
    Err(last_err)
}

/// Exchanges an OAuth 2.0 PKCE authorization code for an access/refresh token bundle
/// (public desktop client, zero `client_secret`).
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
pub async fn exchange_oauth_pkce_token(
    token_url: &str,
    client_id: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<OAuthTokenResponse, ConnectorError> {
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
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "OAuth Token-Austausch abgelehnt (401).".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "OAuth Token-Austausch HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges Token-JSON: {e}")))?;

    let access_token = json
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| SecretString::new(s.to_string()))
        .ok_or_else(|| {
            ConnectorError::Other("OAuth-Antwort enthielt kein access_token.".to_string())
        })?;
    let refresh_token = json
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| SecretString::new(s.to_string()));
    let expires_in = json
        .get("expires_in")
        .and_then(Value::as_i64)
        .unwrap_or(3600)
        .clamp(60, 86_400 * 30);
    let expires_at_epoch_s = now_epoch_secs().saturating_add(expires_in);
    let scopes = json
        .get("scope")
        .and_then(Value::as_str)
        .map(|s| {
            s.split_whitespace()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Ok(OAuthTokenResponse {
        access_token,
        refresh_token,
        expires_at_epoch_s,
        scopes,
    })
}

// ============================================================================
// Official YouTube Data API v3 Connector (ONLY compiled under `provider-youtube`)
// ============================================================================

#[cfg(feature = "provider-youtube")]
pub fn is_valid_youtube_playlist_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(feature = "provider-youtube")]
pub async fn fetch_youtube_my_playlists(
    oauth_token: &str,
) -> Result<(Vec<Playlist>, Vec<(String, String)>), ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let url = "https://www.googleapis.com/youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25";
    let resp = send_with_backoff(|| client.get(url).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "YouTube Data API HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges YouTube JSON: {e}")))?;
    Ok(parse_youtube_playlists_json(&json))
}

#[cfg(feature = "provider-youtube")]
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
            .filter(|id| is_valid_youtube_playlist_id(id))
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

#[cfg(feature = "provider-youtube")]
const YOUTUBE_LIKED_MAX_PAGES: usize = 3;
#[cfg(feature = "provider-youtube")]
const YOUTUBE_LIKED_MUSIC_TARGET: usize = 30;

/// Parses an ISO 8601 duration string (e.g. `PT3M42S`, `PT1H2M3S`, `P1DT2H`) into milliseconds.
#[cfg(feature = "provider-youtube")]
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

#[cfg(feature = "provider-youtube")]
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

#[cfg(feature = "provider-youtube")]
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
            .filter(|v| crate::local_bridge::is_valid_youtube_video_id(v))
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

#[cfg(feature = "provider-youtube")]
#[allow(dead_code)]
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

#[cfg(feature = "provider-youtube")]
pub async fn fetch_youtube_my_liked_videos(oauth_token: &str) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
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
            .map_err(|e| ConnectorError::Other(format!("URL Fehler: {e}")))?;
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
                "YouTube-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
            ));
        }
        if !resp.status().is_success() {
            return Err(ConnectorError::Other(format!(
                "YouTube Liked Videos HTTP {}",
                resp.status()
            )));
        }
        let json: Value = resp
            .json()
            .await
            .map_err(|e| ConnectorError::Other(format!("Ungültiges YouTube JSON: {e}")))?;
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

#[cfg(feature = "provider-youtube")]
pub async fn fetch_youtube_api_playlist_tracks(
    playlist_id: &str,
    oauth_token: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    if !is_valid_youtube_playlist_id(playlist_id) {
        return Err(ConnectorError::InvalidInput(
            "Ungültige YouTube Playlist-ID.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/playlistItems")
        .map_err(|e| ConnectorError::Other(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("part", "snippet")
        .append_pair("maxResults", "50")
        .append_pair("playlistId", playlist_id);
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "YouTube Playlist HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges YouTube JSON: {e}")))?;
    let mut tracks = Vec::new();
    if let Some(items) = json.get("items").and_then(Value::as_array) {
        for (idx, item) in items.iter().enumerate() {
            let Some(vid) = item
                .pointer("/snippet/resourceId/videoId")
                .and_then(Value::as_str)
                .filter(|v| crate::local_bridge::is_valid_youtube_video_id(v))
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

#[cfg(feature = "provider-youtube")]
pub async fn fetch_youtube_api_search(
    query: &str,
    oauth_token: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = oauth_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit YouTube anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/search")
        .map_err(|e| ConnectorError::Other(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("part", "snippet")
        .append_pair("type", "video")
        .append_pair("videoCategoryId", "10")
        .append_pair("maxResults", "25")
        .append_pair("q", query.trim());
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "YouTube-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "YouTube Suche HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges YouTube JSON: {e}")))?;
    Ok(parse_youtube_search_json(&json))
}

#[cfg(feature = "provider-youtube")]
pub fn parse_youtube_search_json(json: &Value) -> Vec<Track> {
    let mut out = Vec::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return out;
    };
    for (i, item) in items.iter().enumerate() {
        let Some(vid) = item
            .pointer("/id/videoId")
            .and_then(Value::as_str)
            .filter(|v| crate::local_bridge::is_valid_youtube_video_id(v))
        else {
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

// ============================================================================
// Official Spotify Web API v1 + Connect (ONLY under `provider-spotify-live`)
// ============================================================================

/// Validates a Spotify base62 resource ID (`[0-9A-Za-z]{1,64}`) before URL interpolation.
#[cfg(feature = "provider-spotify-live")]
pub fn is_valid_spotify_base62_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[cfg(feature = "provider-spotify-live")]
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

#[cfg(feature = "provider-spotify-live")]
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

#[cfg(feature = "provider-spotify-live")]
pub fn parse_spotify_wrapped_tracks_json(json: &Value) -> Vec<Track> {
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let track_obj = item
                .get("item")
                .filter(|v| !v.is_null())
                .or_else(|| item.get("track").filter(|v| !v.is_null()))
                .unwrap_or(item);
            parse_spotify_track_obj(track_obj, i)
        })
        .collect()
}

#[cfg(feature = "provider-spotify-live")]
pub async fn fetch_spotify_library(
    access_token: &str,
) -> Result<(Vec<Playlist>, Vec<(String, String)>, Vec<Track>), ConnectorError> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let pl_resp = send_with_backoff(|| {
        client
            .get("https://api.spotify.com/v1/me/playlists?limit=25")
            .bearer_auth(token)
    })
    .await?;
    if pl_resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if pl_resp.status().as_u16() == 403 {
        return Err(ConnectorError::Forbidden(
            "Spotify Dev-Mode-Beschränkung (403): Konto muss in der Spotify-App freigeschaltet sein."
                .to_string(),
        ));
    }
    if !pl_resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "Spotify Web API HTTP {}",
            pl_resp.status()
        )));
    }
    let pl_json: Value = pl_resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges Spotify JSON: {e}")))?;
    let (playlists, covers) = parse_spotify_playlists_with_covers(&pl_json);

    let mut tracks = Vec::new();
    let tr_resp = send_with_backoff(|| {
        client
            .get("https://api.spotify.com/v1/me/tracks?limit=50")
            .bearer_auth(token)
    })
    .await;
    if let Ok(tr_resp) = tr_resp {
        if tr_resp.status().as_u16() == 401 {
            return Err(ConnectorError::Unauthorized(
                "Spotify-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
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

#[cfg(feature = "provider-spotify-live")]
pub async fn fetch_spotify_playlist_tracks(
    access_token: &str,
    playlist_id: &str,
) -> Result<Vec<Track>, ConnectorError> {
    if !is_valid_spotify_base62_id(playlist_id) {
        return Err(ConnectorError::InvalidInput(
            "Ungültige Spotify Playlist-ID (Base62 erforderlich).".to_string(),
        ));
    }
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    // Spotify Feb 2026 Web API replaced `/playlists/{id}/tracks` with `/playlists/{id}/items`.
    let url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/items?limit=50");
    let resp = send_with_backoff(|| client.get(&url).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if resp.status().as_u16() == 403 {
        return Err(ConnectorError::Other(
            "Spotify Dev Mode (403): Nur eigene oder kollaborative Playlists sind im Dev Mode abrufbar."
                .to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "Spotify Playlist HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges JSON: {e}")))?;
    Ok(parse_spotify_wrapped_tracks_json(&json))
}

#[cfg(feature = "provider-spotify-live")]
pub async fn fetch_spotify_search(
    access_token: &str,
    query: &str,
) -> Result<Vec<Track>, ConnectorError> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
            "Bitte zuerst mit Spotify anmelden.".to_string(),
        ));
    }
    let client = shared_client()?;
    let mut url = Url::parse("https://api.spotify.com/v1/search")
        .map_err(|e| ConnectorError::Other(format!("URL Fehler: {e}")))?;
    url.query_pairs_mut()
        .append_pair("type", "track")
        .append_pair("limit", "10")
        .append_pair("q", query.trim());
    let resp = send_with_backoff(|| client.get(url.clone()).bearer_auth(token)).await?;
    if resp.status().as_u16() == 401 {
        return Err(ConnectorError::Unauthorized(
            "Spotify-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ));
    }
    if !resp.status().is_success() {
        return Err(ConnectorError::Other(format!(
            "Spotify Suche HTTP {}",
            resp.status()
        )));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| ConnectorError::Other(format!("Ungültiges JSON: {e}")))?;
    let Some(items) = json.pointer("/tracks/items").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| parse_spotify_track_obj(item, i))
        .collect())
}

#[cfg(feature = "provider-spotify-live")]
pub async fn spotify_connect_play(access_token: &str, track_id: &str) -> Result<(), ConnectorError> {
    if !is_valid_spotify_base62_id(track_id) {
        return Err(ConnectorError::InvalidInput(
            "Ungültige Spotify Track-ID.".to_string(),
        ));
    }
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err(ConnectorError::Unauthorized(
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
            "Spotify-Sitzung abgelaufen (401) — bitte neu anmelden.".to_string(),
        ))
    } else if resp.status().as_u16() == 404 {
        Err(ConnectorError::Other(
            "Kein aktives Spotify-Connect-Gerät gefunden — öffne Track in Spotify.".to_string(),
        ))
    } else if resp.status().as_u16() == 403 {
        Err(ConnectorError::Forbidden(
            "Spotify Connect benötigt Spotify Premium — öffne Track in Spotify.".to_string(),
        ))
    } else {
        Err(ConnectorError::Other(format!(
            "Spotify Connect HTTP {}",
            resp.status()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_validates_state_before_error_and_prevents_replay() {
        let mut consumed = HashSet::new();
        let redirect = "http://127.0.0.1:43821/callback";
        let state = "expected_state_token_12345";

        // Attacker sending ?error=access_denied WITHOUT valid state MUST yield StateMismatch (not Cancelled!)
        let res_no_state = validate_oauth_callback_strict(
            "http://127.0.0.1:43821/callback?error=access_denied",
            redirect,
            state,
            &mut consumed,
        );
        assert!(matches!(res_no_state, OAuthCallbackResult::StateMismatch(_)));
        assert!(consumed.is_empty());

        // Attacker sending ?error=access_denied with WRONG state MUST yield StateMismatch
        let res_wrong_state = validate_oauth_callback_strict(
            "http://127.0.0.1:43821/callback?error=access_denied&state=wrong",
            redirect,
            state,
            &mut consumed,
        );
        assert!(matches!(
            res_wrong_state,
            OAuthCallbackResult::StateMismatch(_)
        ));
        assert!(consumed.is_empty());

        // Genuine callback with exact state succeeds once, then replay is rejected
        let ok = validate_oauth_callback_strict(
            "http://127.0.0.1:43821/callback?code=authcode99&state=expected_state_token_12345",
            redirect,
            state,
            &mut consumed,
        );
        assert_eq!(
            ok,
            OAuthCallbackResult::Authorized {
                code: "authcode99".to_string()
            }
        );

        let replay = validate_oauth_callback_strict(
            "http://127.0.0.1:43821/callback?code=authcode99&state=expected_state_token_12345",
            redirect,
            state,
            &mut consumed,
        );
        assert!(matches!(replay, OAuthCallbackResult::Rejected(_)));

        // Genuine cancellation WITH matching state returns Cancelled
        let mut consumed2 = HashSet::new();
        let cancel = validate_oauth_callback_strict(
            "http://127.0.0.1:43821/callback?error=access_denied&state=expected_state_token_12345",
            redirect,
            state,
            &mut consumed2,
        );
        assert_eq!(cancel, OAuthCallbackResult::Cancelled);
    }

    #[cfg(feature = "provider-spotify-live")]
    #[test]
    fn spotify_base62_id_rejects_path_traversal() {
        assert!(is_valid_spotify_base62_id("37i9dQZF1DXcBWIGoYBM5M"));
        assert!(!is_valid_spotify_base62_id(""));
        assert!(!is_valid_spotify_base62_id("../me"));
        assert!(!is_valid_spotify_base62_id("abc/def"));
        assert!(!is_valid_spotify_base62_id("abc?limit=1"));
        assert!(!is_valid_spotify_base62_id("abc#frag"));
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn youtube_iso8601_duration_music_filter_and_playlist_dedup() {
        assert_eq!(parse_iso8601_duration_ms("PT3M42S"), 222_000);
        assert_eq!(parse_iso8601_duration_ms("PT1H2M3S"), 3_723_000);
        assert_eq!(parse_iso8601_duration_ms("P1DT2H3M4S"), 93_784_000);
        assert_eq!(parse_iso8601_duration_ms("PT0S"), 0);
        assert_eq!(parse_iso8601_duration_ms("bad"), 0);

        let likes = serde_json::json!({
            "items": [
                {
                    "id": "dQw4w9WgXcQ",
                    "snippet": {
                        "title": "Never Gonna Give You Up",
                        "channelTitle": "Rick Astley",
                        "categoryId": "10"
                    },
                    "contentDetails": { "duration": "PT3M33S" }
                },
                {
                    "id": "abcdef12345",
                    "snippet": {
                        "title": "Random Vlog",
                        "channelTitle": "Vlogger",
                        "categoryId": "22"
                    },
                    "contentDetails": { "duration": "PT10M0S" }
                },
                {
                    "id": "ghijk678901",
                    "snippet": {
                        "title": "Meme Compilation",
                        "channelTitle": "MemesDaily",
                        "categoryId": "23"
                    },
                    "contentDetails": { "duration": "PT5M12S" }
                },
                {
                    "id": "lmnop234567",
                    "snippet": {
                        "title": "Starboy",
                        "channelTitle": "TheWeekndVEVO",
                        "categoryId": "24"
                    },
                    "contentDetails": { "duration": "PT3M50S" }
                }
            ]
        });
        let tracks = parse_youtube_liked_videos_pages(&[likes]);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id.opaque_id, "dQw4w9WgXcQ");
        assert_eq!(tracks[0].duration_ms, 213_000);
        assert_eq!(tracks[1].id.opaque_id, "lmnop234567");
        assert_eq!(tracks[1].duration_ms, 230_000);

        let playlists_json = serde_json::json!({
            "items": [
                {
                    "id": "PL_DUP_1",
                    "snippet": { "title": "Chill Mix", "channelTitle": "User" },
                    "contentDetails": { "itemCount": 12 }
                },
                {
                    "id": "PL_DUP_1",
                    "snippet": { "title": "Chill Mix", "channelTitle": "User" },
                    "contentDetails": { "itemCount": 12 }
                }
            ]
        });
        let (playlists, _) = parse_youtube_playlists_json(&playlists_json);
        assert_eq!(playlists.len(), 1);
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn shared_client_reuses_singleton_http2_pool() {
        let c1 = shared_client().expect("shared client initializes");
        let c2 = shared_client().expect("shared client reuses singleton");
        assert!(std::ptr::eq(c1, c2));
    }
}
