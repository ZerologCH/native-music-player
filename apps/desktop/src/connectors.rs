//! Pure-Rust HTTPS connectors for mobile YouTube Music (public playlist XML feeds,
//! official YouTube Data API v3, and user-configured BYO Piped API servers) and
//! official Spotify Web API v1 (playlists, liked songs, search, Spotify Connect remote control).
//!
//! Zero DRM bypass, zero shell execution, zero hidden scraping.

use nmp_core::{AccountId, ArtworkRef, Playlist, ProviderId, Track, TrackRef};
use serde_json::Value;
use url::Url;

const USER_AGENT: &str = "ZeroLogNativeMusicPlayer/0.1.4";

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(18))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

/// Extracts a YouTube/YouTube Music playlist ID (`PL...`, `OLAK5uy_...`, `RD...`, `UU...`, `LL...`)
/// from either a full URL or a bare playlist ID.
pub fn extract_youtube_playlist_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = Url::parse(trimmed) {
        for (k, v) in parsed.query_pairs() {
            if k == "list" && is_safe_yt_id(&v) {
                return Some(v.into_owned());
            }
        }
    }
    if is_safe_yt_id(trimmed) && trimmed.len() >= 10 {
        return Some(trimmed.to_string());
    }
    None
}

fn is_safe_yt_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

fn extract_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

/// Parses an official public YouTube Atom XML playlist feed
/// (`https://www.youtube.com/feeds/videos.xml?playlist_id=...`) into a [`Playlist`].
pub fn parse_youtube_atom_playlist(playlist_id: &str, xml: &str) -> Playlist {
    let header = xml.split("<entry>").next().unwrap_or(xml);
    let playlist_name = extract_tag(header, "title")
        .map(|s| unescape_xml(s.trim()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("YouTube Playlist ({playlist_id})"));
    let owner = extract_tag(header, "name").map(|s| unescape_xml(s.trim()));

    let mut tracks = Vec::new();
    for entry in xml.split("<entry>").skip(1) {
        let Some(video_id) = extract_tag(entry, "yt:videoId")
            .map(str::trim)
            .filter(|id| is_safe_yt_id(id))
        else {
            continue;
        };
        let title = extract_tag(entry, "title")
            .map(|s| unescape_xml(s.trim()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("YouTube Track {video_id}"));
        let artist = extract_tag(entry, "name")
            .map(|s| unescape_xml(s.trim()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "YouTube Music".to_string());

        tracks.push(Track {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("yt-public"),
                video_id.to_string(),
            ),
            title,
            artist,
            album: playlist_name.clone(),
            album_artist: None,
            track_number: Some((tracks.len() + 1) as u32),
            disc_number: None,
            duration_ms: 0,
            year: None,
            genre: None,
            artwork: ArtworkRef::RemoteHttps(format!(
                "https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"
            )),
            codec: Some("YouTube Music".to_string()),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(format!("https://music.youtube.com/watch?v={video_id}")),
            attribution: Some("YouTube Music".to_string()),
            replay_gain_db: None,
        });
    }

    Playlist {
        id: TrackRef::new(
            ProviderId::YouTubeMusic,
            AccountId::new("yt-public"),
            playlist_id.to_string(),
        ),
        name: playlist_name,
        description: Some("Public YouTube / YouTube Music playlist feed".to_string()),
        owner,
        track_count: tracks.len() as u32,
        tracks,
        editable: false,
    }
}

/// Fetches a public/unlisted YouTube or YouTube Music playlist over HTTPS (zero API key needed).
pub async fn fetch_youtube_public_playlist(playlist_id: &str) -> Result<Playlist, String> {
    if !is_safe_yt_id(playlist_id) {
        return Err("Invalid YouTube playlist ID.".to_string());
    }
    let client = build_client()?;
    let url = format!("https://www.youtube.com/feeds/videos.xml?playlist_id={playlist_id}");
    let resp = client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("YouTube feed request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "YouTube feed HTTP {} (playlist may be private — use OAuth token or make playlist Unlisted/Public)",
            resp.status()
        ));
    }
    let xml = resp
        .text()
        .await
        .map_err(|e| format!("Failed reading YouTube feed: {e}"))?;
    let pl = parse_youtube_atom_playlist(playlist_id, &xml);
    if pl.tracks.is_empty() {
        return Err("Playlist feed returned 0 entries (playlist may be empty or private).".to_string());
    }
    Ok(pl)
}

/// Searches YouTube Music via official YouTube Data API v3 (`key` or OAuth `Bearer` token).
pub async fn fetch_youtube_api_search(query: &str, key_or_token: &str) -> Result<Vec<Track>, String> {
    let q = query.trim();
    let cred = key_or_token.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    if cred.is_empty() {
        return Err("Enter a YouTube Data API v3 Key, OAuth Token, or BYO Piped Server URL first.".to_string());
    }
    let client = build_client()?;
    let is_oauth = cred.starts_with("ya29.") || cred.len() > 60;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/search")
        .map_err(|e| format!("URL error: {e}"))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("part", "snippet");
        pairs.append_pair("type", "video");
        pairs.append_pair("videoCategoryId", "10");
        pairs.append_pair("maxResults", "25");
        pairs.append_pair("q", q);
        if !is_oauth {
            pairs.append_pair("key", cred);
        }
    }
    let mut req = client.get(url);
    if is_oauth {
        req = req.bearer_auth(cred);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("YouTube API search failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("YouTube Data API HTTP {status}: {}", body.chars().take(160).collect::<String>()));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid YouTube JSON: {e}"))?;
    Ok(parse_youtube_search_json(&json))
}

pub fn parse_youtube_search_json(json: &Value) -> Vec<Track> {
    let mut tracks = Vec::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return tracks;
    };
    for item in items {
        let Some(video_id) = item
            .pointer("/id/videoId")
            .and_then(Value::as_str)
            .filter(|id| is_safe_yt_id(id))
        else {
            continue;
        };
        let title = item
            .pointer("/snippet/title")
            .and_then(Value::as_str)
            .map(unescape_xml)
            .unwrap_or_else(|| video_id.to_string());
        let artist = item
            .pointer("/snippet/channelTitle")
            .and_then(Value::as_str)
            .map(unescape_xml)
            .unwrap_or_else(|| "YouTube Music".to_string());
        let thumb = item
            .pointer("/snippet/thumbnails/high/url")
            .or_else(|| item.pointer("/snippet/thumbnails/default/url"))
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(|u| ArtworkRef::RemoteHttps(u.to_string()))
            .unwrap_or(ArtworkRef::None);

        tracks.push(Track {
            id: TrackRef::new(
                ProviderId::YouTubeMusic,
                AccountId::new("yt-api"),
                video_id.to_string(),
            ),
            title,
            artist,
            album: "YouTube Music Search".to_string(),
            album_artist: None,
            track_number: Some((tracks.len() + 1) as u32),
            disc_number: None,
            duration_ms: 0,
            year: None,
            genre: None,
            artwork: thumb,
            codec: Some("YouTube Music".to_string()),
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: Some(format!("https://music.youtube.com/watch?v={video_id}")),
            attribution: Some("YouTube Data API v3".to_string()),
            replay_gain_db: None,
        });
    }
    tracks
}

/// Fetches the signed-in user's YouTube Music playlists via official YouTube Data API v3 OAuth token.
pub async fn fetch_youtube_my_playlists(oauth_token: &str) -> Result<Vec<Playlist>, String> {
    let token = oauth_token.trim();
    if token.is_empty() {
        return Err("Paste a Google OAuth Access Token (youtube.readonly scope) to load private playlists.".to_string());
    }
    let client = build_client()?;
    let resp = client
        .get("https://www.googleapis.com/youtube/v3/playlists?part=snippet,contentDetails&mine=true&maxResults=25")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("YouTube playlists request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("YouTube playlists HTTP {} (requires Google OAuth token with youtube.readonly)", resp.status()));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid YouTube playlists JSON: {e}"))?;
    let mut playlists = Vec::new();
    if let Some(items) = json.get("items").and_then(Value::as_array) {
        for item in items {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = item
                .pointer("/snippet/title")
                .and_then(Value::as_str)
                .unwrap_or("Untitled Playlist")
                .to_string();
            let desc = item
                .pointer("/snippet/description")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            let owner = item
                .pointer("/snippet/channelTitle")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let count = item
                .pointer("/contentDetails/itemCount")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            playlists.push(Playlist {
                id: TrackRef::new(ProviderId::YouTubeMusic, AccountId::new("yt-oauth"), id.to_string()),
                name,
                description: desc,
                owner,
                track_count: count,
                tracks: Vec::new(),
                editable: false,
            });
        }
    }
    Ok(playlists)
}

/// Fetches tracks in a YouTube playlist using official YouTube Data API v3 (`playlistItems`).
pub async fn fetch_youtube_api_playlist_tracks(playlist_id: &str, key_or_token: &str) -> Result<Vec<Track>, String> {
    let cred = key_or_token.trim();
    if cred.is_empty() {
        return fetch_youtube_public_playlist(playlist_id).await.map(|p| p.tracks);
    }
    let client = build_client()?;
    let is_oauth = cred.starts_with("ya29.") || cred.len() > 60;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/playlistItems")
        .map_err(|e| format!("URL error: {e}"))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("part", "snippet,contentDetails");
        pairs.append_pair("maxResults", "50");
        pairs.append_pair("playlistId", playlist_id);
        if !is_oauth {
            pairs.append_pair("key", cred);
        }
    }
    let mut req = client.get(url);
    if is_oauth {
        req = req.bearer_auth(cred);
    }
    let resp = req.send().await.map_err(|e| format!("playlistItems failed: {e}"))?;
    if !resp.status().is_success() {
        return fetch_youtube_public_playlist(playlist_id).await.map(|p| p.tracks);
    }
    let json: Value = resp.json().await.map_err(|e| format!("Invalid JSON: {e}"))?;
    let mut tracks = Vec::new();
    if let Some(items) = json.get("items").and_then(Value::as_array) {
        for item in items {
            let Some(video_id) = item
                .pointer("/contentDetails/videoId")
                .or_else(|| item.pointer("/snippet/resourceId/videoId"))
                .and_then(Value::as_str)
                .filter(|id| is_safe_yt_id(id))
            else {
                continue;
            };
            let title = item
                .pointer("/snippet/title")
                .and_then(Value::as_str)
                .unwrap_or(video_id)
                .to_string();
            let artist = item
                .pointer("/snippet/videoOwnerChannelTitle")
                .or_else(|| item.pointer("/snippet/channelTitle"))
                .and_then(Value::as_str)
                .unwrap_or("YouTube Music")
                .to_string();
            tracks.push(Track {
                id: TrackRef::new(ProviderId::YouTubeMusic, AccountId::new("yt-api"), video_id.to_string()),
                title,
                artist,
                album: "YouTube Music Playlist".to_string(),
                album_artist: None,
                track_number: Some((tracks.len() + 1) as u32),
                disc_number: None,
                duration_ms: 0,
                year: None,
                genre: None,
                artwork: ArtworkRef::RemoteHttps(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")),
                codec: Some("YouTube Music".to_string()),
                sample_rate_hz: None,
                bitrate_kbps: None,
                external_url: Some(format!("https://music.youtube.com/watch?v={video_id}")),
                attribution: Some("YouTube Data API v3".to_string()),
                replay_gain_db: None,
            });
        }
    }
    Ok(tracks)
}

/// Searches a user-configured BYO Piped API server (`https://.../search?q=...&filter=music_songs`).
pub async fn fetch_piped_search(server_url: &str, query: &str) -> Result<Vec<Track>, String> {
    let base = server_url.trim().trim_end_matches('/');
    if !base.starts_with("https://") {
        return Err("BYO Piped API server URL must start with https://".to_string());
    }
    let client = build_client()?;
    let mut url = Url::parse(&format!("{base}/search")).map_err(|e| format!("Invalid Piped URL: {e}"))?;
    url.query_pairs_mut()
        .append_pair("q", query.trim())
        .append_pair("filter", "music_songs");
    let resp = client.get(url).send().await.map_err(|e| format!("Piped search failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Piped search HTTP {}", resp.status()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("Invalid Piped JSON: {e}"))?;
    let mut tracks = Vec::new();
    if let Some(items) = json.get("items").and_then(Value::as_array) {
        for item in items {
            let raw_url = item.get("url").and_then(Value::as_str).unwrap_or_default();
            let video_id = raw_url
                .split("v=")
                .nth(1)
                .map(|s| s.split('&').next().unwrap_or(s))
                .unwrap_or_default();
            if !is_safe_yt_id(video_id) {
                continue;
            }
            let title = item.get("title").and_then(Value::as_str).unwrap_or(video_id).to_string();
            let artist = item.get("uploaderName").and_then(Value::as_str).unwrap_or("YouTube Music").to_string();
            let duration_ms = item.get("duration").and_then(Value::as_i64).filter(|&d| d > 0).map(|d| d as u64 * 1000).unwrap_or(0);
            tracks.push(Track {
                id: TrackRef::new(ProviderId::YouTubeMusic, AccountId::new("yt-piped"), video_id.to_string()),
                title,
                artist,
                album: "YouTube Music (BYO Piped)".to_string(),
                album_artist: None,
                track_number: Some((tracks.len() + 1) as u32),
                disc_number: None,
                duration_ms,
                year: None,
                genre: None,
                artwork: ArtworkRef::RemoteHttps(format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg")),
                codec: Some("Opus / M4A (BYO Piped)".to_string()),
                sample_rate_hz: None,
                bitrate_kbps: None,
                external_url: Some(format!("https://music.youtube.com/watch?v={video_id}")),
                attribution: Some("YouTube Music (BYO Piped)".to_string()),
                replay_gain_db: None,
            });
        }
    }
    Ok(tracks)
}

/// Resolves a direct audio stream URL from the user's BYO Piped API server (`GET /streams/{id}`).
pub async fn resolve_piped_audio_stream(server_url: &str, video_id: &str) -> Result<String, String> {
    let base = server_url.trim().trim_end_matches('/');
    if !base.starts_with("https://") || !is_safe_yt_id(video_id) {
        return Err("Invalid BYO Piped server URL or video ID.".to_string());
    }
    let client = build_client()?;
    let resp = client
        .get(format!("{base}/streams/{video_id}"))
        .send()
        .await
        .map_err(|e| format!("Piped stream lookup failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Piped stream HTTP {}", resp.status()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("Invalid Piped stream JSON: {e}"))?;
    let streams = json
        .get("audioStreams")
        .and_then(Value::as_array)
        .ok_or_else(|| "No audioStreams returned by BYO Piped server.".to_string())?;
    // Prefer M4A/MP4/MP3 (Symphonia native AAC/MP3) with highest bitrate
    let best = streams
        .iter()
        .filter_map(|s| {
            let url = s.get("url").and_then(Value::as_str)?;
            if !url.starts_with("https://") {
                return None;
            }
            let mime = s.get("mimeType").and_then(Value::as_str).unwrap_or("");
            let bitrate = s.get("bitrate").and_then(Value::as_u64).unwrap_or(0);
            let bonus = if mime.contains("mp4") || mime.contains("m4a") || mime.contains("mpeg") {
                1_000_000
            } else {
                0
            };
            Some((bonus + bitrate, url.to_string()))
        })
        .max_by_key(|(score, _)| *score)
        .map(|(_, u)| u)
        .ok_or_else(|| "No HTTPS audio stream URL found.".to_string())?;
    Ok(best)
}

// ============================================================================
// Official Spotify Web API v1 + Spotify Connect Connector
// ============================================================================

/// Parses Spotify Web API `/me/playlists` JSON into [`Playlist`] items.
pub fn parse_spotify_playlists_json(json: &Value) -> Vec<Playlist> {
    let mut out = Vec::new();
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        let Some(id) = item.get("id").and_then(Value::as_str) else {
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
            .pointer("/tracks/total")
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        out.push(Playlist {
            id: TrackRef::new(ProviderId::Spotify, AccountId::new("spotify-api"), id.to_string()),
            name,
            description,
            owner,
            track_count,
            tracks: Vec::new(),
            editable: false,
        });
    }
    out
}

fn parse_spotify_track_obj(t: &Value, index: usize) -> Option<Track> {
    let id = t.get("id").and_then(Value::as_str)?;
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
        id: TrackRef::new(ProviderId::Spotify, AccountId::new("spotify-api"), id.to_string()),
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
        attribution: Some("Spotify Web API".to_string()),
        replay_gain_db: None,
    })
}

/// Parses Spotify Web API `/me/tracks` or `/playlists/{id}/tracks` JSON.
pub fn parse_spotify_wrapped_tracks_json(json: &Value) -> Vec<Track> {
    let Some(items) = json.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let track_obj = item.get("track").unwrap_or(item);
            parse_spotify_track_obj(track_obj, i)
        })
        .collect()
}

/// Fetches the user's Spotify playlists and Liked Songs using their official Spotify Web API token.
pub async fn fetch_spotify_library(access_token: &str) -> Result<(Vec<Playlist>, Vec<Track>), String> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err("Paste a Spotify Web API Bearer token first.".to_string());
    }
    let client = build_client()?;

    let pl_resp = client
        .get("https://api.spotify.com/v1/me/playlists?limit=25")
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Spotify playlists request failed: {e}"))?;
    if !pl_resp.status().is_success() {
        return Err(format!("Spotify Web API HTTP {} (check token / scopes: playlist-read-private, user-library-read)", pl_resp.status()));
    }
    let pl_json: Value = pl_resp.json().await.map_err(|e| format!("Invalid Spotify JSON: {e}"))?;
    let playlists = parse_spotify_playlists_json(&pl_json);

    let mut tracks = Vec::new();
    if let Ok(tr_resp) = client
        .get("https://api.spotify.com/v1/me/tracks?limit=50")
        .bearer_auth(token)
        .send()
        .await
    {
        if tr_resp.status().is_success() {
            if let Ok(tr_json) = tr_resp.json::<Value>().await {
                tracks = parse_spotify_wrapped_tracks_json(&tr_json);
            }
        }
    }
    Ok((playlists, tracks))
}

/// Fetches tracks for a specific Spotify playlist ID via official Spotify Web API v1.
pub async fn fetch_spotify_playlist_tracks(access_token: &str, playlist_id: &str) -> Result<Vec<Track>, String> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    let client = build_client()?;
    let resp = client
        .get(format!("https://api.spotify.com/v1/playlists/{playlist_id}/tracks?limit=50"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Spotify playlist tracks failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Spotify playlist HTTP {}", resp.status()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("Invalid JSON: {e}"))?;
    Ok(parse_spotify_wrapped_tracks_json(&json))
}

/// Searches Spotify tracks via official Spotify Web API v1.
pub async fn fetch_spotify_search(access_token: &str, query: &str) -> Result<Vec<Track>, String> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err("Paste a Spotify Web API Bearer token in Sources -> Spotify to search.".to_string());
    }
    let client = build_client()?;
    let mut url = Url::parse("https://api.spotify.com/v1/search").map_err(|e| format!("URL error: {e}"))?;
    url.query_pairs_mut()
        .append_pair("type", "track")
        .append_pair("limit", "25")
        .append_pair("q", query.trim());
    let resp = client.get(url).bearer_auth(token).send().await.map_err(|e| format!("Spotify search failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Spotify search HTTP {}", resp.status()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("Invalid JSON: {e}"))?;
    let Some(items) = json.pointer("/tracks/items").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| parse_spotify_track_obj(item, i))
        .collect())
}

/// Triggers official Spotify Connect remote playback on the user's active Spotify device.
pub async fn spotify_connect_play(access_token: &str, track_id: &str) -> Result<(), String> {
    let token = access_token.trim().trim_start_matches("Bearer ").trim();
    if token.is_empty() {
        return Err("No Spotify token".to_string());
    }
    let client = build_client()?;
    let resp = client
        .put("https://api.spotify.com/v1/me/player/play")
        .bearer_auth(token)
        .json(&serde_json::json!({ "uris": [format!("spotify:track:{track_id}")] }))
        .send()
        .await
        .map_err(|e| format!("Spotify Connect error: {e}"))?;
    if resp.status().is_success() || resp.status().as_u16() == 204 {
        Ok(())
    } else {
        Err(format!("Spotify Connect HTTP {} (open Spotify app on device or use Open button)", resp.status()))
    }
}


/// Mobile OAuth 2.0 PKCE redirect URI registered in `AndroidManifest.xml`.
pub const MOBILE_OAUTH_REDIRECT_URI: &str = "zerologmusic://callback";

/// Exchanges an OAuth 2.0 PKCE authorization code for an access token (Spotify or Google).
pub async fn exchange_oauth_pkce_token(
    token_url: &str,
    client_id: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<String, String> {
    let client = build_client()?;
    let resp = client
        .post(token_url)
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id.trim()),
            ("code", code.trim()),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier),
        ])
        .send()
        .await
        .map_err(|e| format!("OAuth token exchange failed: {e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!(
            "OAuth token HTTP {status}: {}",
            body.chars().take(180).collect::<String>()
        ));
    }
    let json: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid OAuth token JSON: {e}"))?;
    json.get("access_token")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| "OAuth response missing access_token".to_string())
}
