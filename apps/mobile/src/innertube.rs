//! Pure-Rust YouTube Music InnerTube Client (`WEB_REMIX` + `SAPISIDHASH`).
//!
//! Uses the user's own on-device Google sign-in session (captured cleanly from the 1-click
//! Android WebView login modal) to load the full personalized YouTube Music Home feed
//! (Quick Picks, Speed Dial / Listen Again, Mood Chips), User Playlists, Liked Songs,
//! Playlist Tracks, and Search — all natively in Rust at 144 Hz with zero WebView lag.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nmp_core::{AccountId, ArtworkRef, Playlist, ProviderId, Track, TrackRef};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const YTM_ORIGIN: &str = "https://music.youtube.com";
const YTM_CLIENT_VERSION: &str = "1.20261201.01.00";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct YtmSession {
    pub cookie: String,
    pub sapisid: String,
    #[serde(default = "default_auth_user")]
    pub auth_user: String,
    #[serde(default)]
    pub ts: u64,
}

fn default_auth_user() -> String {
    "0".to_string()
}

/// Rich home-feed payload returned from `FEmusic_home`.
#[derive(Clone, Debug, Default)]
pub struct YtmHomeFeed {
    pub mood_chips: Vec<(String, Option<String>)>,
    pub quick_picks: Vec<Track>,
    pub speed_dial: Vec<Track>,
    pub shelves: Vec<YtmShelf>,
}

#[derive(Clone, Debug)]
pub struct YtmShelf {
    pub title: String,
    pub subtitle: Option<String>,
    pub items: Vec<YtmShelfItem>,
}

#[derive(Clone, Debug)]
pub struct YtmShelfItem {
    pub title: String,
    pub subtitle: String,
    pub video_id: Option<String>,
    pub browse_id: Option<String>,
    pub cover_url: Option<String>,
}

/// Pure-Rust RFC 3174 SHA-1 (zero external crates, deterministic, unit-tested).
pub fn sha1_hex(input: &[u8]) -> String {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (input.len() as u64).wrapping_mul(8);
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

/// Computes `SAPISIDHASH <ts>_<sha1(ts + " " + sapisid + " https://music.youtube.com")>`.
pub fn build_sapisidhash(sapisid: &str, unix_ts: u64) -> String {
    let payload = format!("{unix_ts} {sapisid} {YTM_ORIGIN}");
    let digest = sha1_hex(payload.as_bytes());
    format!("SAPISIDHASH {unix_ts}_{digest}")
}

fn build_innertube_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 (Linux; Android 16) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

async fn post_innertube(
    session: &YtmSession,
    endpoint: &str,
    mut body: Value,
) -> Result<Value, String> {
    let client = build_innertube_client()?;
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let auth = build_sapisidhash(&session.sapisid, ts);

    if let Some(obj) = body.as_object_mut() {
        obj.insert(
            "context".to_string(),
            json!({
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": YTM_CLIENT_VERSION,
                    "hl": "de",
                    "gl": "CH"
                }
            }),
        );
    }

    let url = format!("{YTM_ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false");
    let resp = client
        .post(&url)
        .header("Authorization", auth)
        .header("Cookie", &session.cookie)
        .header("Origin", YTM_ORIGIN)
        .header("X-Origin", YTM_ORIGIN)
        .header("Referer", format!("{YTM_ORIGIN}/"))
        .header("X-Goog-AuthUser", &session.auth_user)
        .header("X-Youtube-Client-Name", "67")
        .header("X-Youtube-Client-Version", YTM_CLIENT_VERSION)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("YouTube Music Netzwerkfehler: {e}"))?;

    let status = resp.status();
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err("YouTube Music Sitzung abgelaufen — bitte neu anmelden.".to_string());
    }
    if !status.is_success() {
        return Err(format!("YouTube Music HTTP {status}"));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("YouTube Music JSON Fehler: {e}"))
}

/// Fetches the user's personalized YouTube Music Home screen (`FEmusic_home`).
pub async fn fetch_ytm_home(session: &YtmSession, params: Option<&str>) -> Result<YtmHomeFeed, String> {
    let mut body = json!({ "browseId": "FEmusic_home" });
    if let Some(p) = params {
        if !p.is_empty() {
            body["params"] = Value::String(p.to_string());
        }
    }
    let json = post_innertube(session, "browse", body).await?;
    Ok(parse_ytm_home_json(&json))
}

/// Fetches all user playlists (`FEmusic_liked_playlists`) plus their cover art URLs.
pub async fn fetch_ytm_playlists(session: &YtmSession) -> Result<(Vec<Playlist>, Vec<(String, String)>), String> {
    let json = post_innertube(session, "browse", json!({ "browseId": "FEmusic_liked_playlists" })).await?;
    Ok(parse_ytm_playlists_json(&json))
}

/// Fetches the user's Liked Songs (`FEmusic_liked_videos` / `VLLM`).
pub async fn fetch_ytm_liked_songs(session: &YtmSession) -> Result<Vec<Track>, String> {
    let json = post_innertube(session, "browse", json!({ "browseId": "FEmusic_liked_videos" })).await?;
    let mut tracks = Vec::new();
    collect_responsive_tracks(&json, &mut tracks, 120);
    if tracks.is_empty() {
        let json2 = post_innertube(session, "browse", json!({ "browseId": "VLLM" })).await?;
        collect_responsive_tracks(&json2, &mut tracks, 120);
    }
    Ok(tracks)
}

/// Fetches tracks for any YouTube Music playlist/album browseId (`VL...` or `MPREb_...`).
pub async fn fetch_ytm_browse_tracks(session: &YtmSession, browse_id: &str) -> Result<Vec<Track>, String> {
    let normalized = if browse_id.starts_with("PL")
        || browse_id.starts_with("RD")
        || browse_id.starts_with("LM")
    {
        format!("VL{browse_id}")
    } else {
        browse_id.to_string()
    };
    let json = post_innertube(session, "browse", json!({ "browseId": normalized })).await?;
    let mut tracks = Vec::new();
    collect_responsive_tracks(&json, &mut tracks, 150);
    Ok(tracks)
}

/// Searches YouTube Music natively (`POST /youtubei/v1/search`).
pub async fn fetch_ytm_search(session: &YtmSession, query: &str) -> Result<Vec<Track>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    // params "EgWKAQIIAWoKEAMQBBAJEAoQBQ%3D%3D" filters to Songs, or omit for mixed top results + songs
    let json = post_innertube(session, "search", json!({ "query": q })).await?;
    let mut tracks = Vec::new();
    collect_responsive_tracks(&json, &mut tracks, 40);
    Ok(tracks)
}

// ============================================================================
// Defensive Recursive InnerTube JSON Parsers (Zero panics on layout shifts)
// ============================================================================

fn extract_runs_text(val: &Value) -> String {
    if let Some(s) = val.get("simpleText").and_then(|v| v.as_str()) {
        return s.trim().to_string();
    }
    if let Some(runs) = val.get("runs").and_then(|v| v.as_array()) {
        let mut out = String::new();
        for r in runs {
            if let Some(t) = r.get("text").and_then(|v| v.as_str()) {
                out.push_str(t);
            }
        }
        return out.trim().to_string();
    }
    String::new()
}

fn extract_best_thumbnail(val: &Value) -> Option<String> {
    let thumbs = val
        .pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails")
        .or_else(|| val.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"))
        .or_else(|| val.pointer("/thumbnail/thumbnails"))
        .and_then(|v| v.as_array())?;

    let mut best_url: Option<String> = None;
    let mut best_w: u64 = 0;
    for t in thumbs {
        let Some(u) = t.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        if !u.starts_with("https://") {
            continue;
        }
        let w = t.get("width").and_then(|v| v.as_u64()).unwrap_or(120);
        // Prefer crisp cover art up to 544px without wasting RAM on huge 1600px images
        if best_url.is_none() || (w > best_w && w <= 600) {
            best_w = w;
            best_url = Some(u.to_string());
        }
    }
    best_url
}

fn find_first_str_by_key<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    match val {
        Value::Object(map) => {
            if let Some(v) = map.get(key).and_then(|v| v.as_str()) {
                if !v.is_empty() {
                    return Some(v);
                }
            }
            for child in map.values() {
                if let Some(found) = find_first_str_by_key(child, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for child in arr {
                if let Some(found) = find_first_str_by_key(child, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn parse_duration_text(text: &str) -> u64 {
    for part in text.split(['•', '·', ' ']) {
        let p = part.trim();
        let segs: Vec<&str> = p.split(':').collect();
        if segs.len() == 2 {
            if let (Ok(m), Ok(s)) = (segs[0].parse::<u64>(), segs[1].parse::<u64>()) {
                return (m * 60 + s) * 1000;
            }
        } else if segs.len() == 3 {
            if let (Ok(h), Ok(m), Ok(s)) = (
                segs[0].parse::<u64>(),
                segs[1].parse::<u64>(),
                segs[2].parse::<u64>(),
            ) {
                return (h * 3600 + m * 60 + s) * 1000;
            }
        }
    }
    0
}

fn parse_responsive_track(item: &Value, index: usize) -> Option<Track> {
    let video_id = item
        .pointer("/playlistItemData/videoId")
        .and_then(|v| v.as_str())
        .or_else(|| find_first_str_by_key(item, "videoId"))?;

    let cols = item.get("flexColumns").and_then(|v| v.as_array())?;
    let title = cols
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(extract_runs_text)
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }

    let subtitle = cols
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(extract_runs_text)
        .unwrap_or_default();

    let fixed_dur = item
        .get("fixedColumns")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|c| c.pointer("/musicResponsiveListItemFixedColumnRenderer/text"))
        .map(extract_runs_text)
        .unwrap_or_default();

    let duration_ms = parse_duration_text(&fixed_dur).max(parse_duration_text(&subtitle));
    let mut sub_parts = subtitle.split('•').map(|s| s.trim()).filter(|s| !s.is_empty());
    let first_part = sub_parts.next().unwrap_or("YouTube Music");
    // Skip type prefixes like "Song", "Video", "Titel"
    let artist = if matches!(
        first_part.to_ascii_lowercase().as_str(),
        "song" | "video" | "titel" | "single"
    ) {
        sub_parts.next().unwrap_or("YouTube Music")
    } else {
        first_part
    };
    let album = sub_parts.next().unwrap_or("YouTube Music");
    let cover_url = extract_best_thumbnail(item);

    let artwork = cover_url
        .map(ArtworkRef::RemoteHttps)
        .unwrap_or(ArtworkRef::None);

    Some(Track {
        id: TrackRef::new(
            ProviderId::YouTubeMusic,
            AccountId::new("youtube-music"),
            video_id.to_string(),
        ),
        title,
        artist: artist.to_string(),
        album: album.to_string(),
        album_artist: None,
        track_number: Some((index + 1) as u32),
        disc_number: Some(1),
        duration_ms,
        year: None,
        genre: None,
        artwork,
        codec: Some("YouTube Music".to_string()),
        sample_rate_hz: Some(48_000),
        bitrate_kbps: Some(256),
        external_url: Some(format!("https://music.youtube.com/watch?v={video_id}")),
        attribution: Some("YouTube Music".to_string()),
        replay_gain_db: None,
    })
}

fn collect_responsive_tracks(val: &Value, out: &mut Vec<Track>, limit: usize) {
    if out.len() >= limit {
        return;
    }
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                if let Some(t) = parse_responsive_track(item, out.len()) {
                    if !out.iter().any(|e| e.id.opaque_id == t.id.opaque_id) {
                        out.push(t);
                    }
                }
                return;
            }
            for child in map.values() {
                collect_responsive_tracks(child, out, limit);
                if out.len() >= limit {
                    return;
                }
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_responsive_tracks(child, out, limit);
                if out.len() >= limit {
                    return;
                }
            }
        }
        _ => {}
    }
}

fn parse_two_row_item(item: &Value) -> Option<YtmShelfItem> {
    let title = item.get("title").map(extract_runs_text).unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let subtitle = item.get("subtitle").map(extract_runs_text).unwrap_or_default();
    let video_id = item
        .pointer("/navigationEndpoint/watchEndpoint/videoId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let browse_id = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let cover_url = extract_best_thumbnail(item);
    Some(YtmShelfItem {
        title,
        subtitle,
        video_id,
        browse_id,
        cover_url,
    })
}

pub fn parse_ytm_home_json(json: &Value) -> YtmHomeFeed {
    let mut feed = YtmHomeFeed::default();
    collect_mood_chips(json, &mut feed.mood_chips);
    collect_shelves(json, &mut feed);
    feed
}

fn collect_mood_chips(val: &Value, out: &mut Vec<(String, Option<String>)>) {
    if out.len() >= 10 {
        return;
    }
    match val {
        Value::Object(map) => {
            if let Some(chip) = map.get("chipCloudChipRenderer") {
                let text = chip.get("text").map(extract_runs_text).unwrap_or_default();
                let params = chip
                    .pointer("/navigationEndpoint/browseEndpoint/params")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                if !text.is_empty() && !out.iter().any(|(t, _)| t == &text) {
                    out.push((text, params));
                }
                return;
            }
            for child in map.values() {
                collect_mood_chips(child, out);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_mood_chips(child, out);
            }
        }
        _ => {}
    }
}

fn collect_shelves(val: &Value, feed: &mut YtmHomeFeed) {
    match val {
        Value::Object(map) => {
            if let Some(shelf) = map.get("musicCarouselShelfRenderer") {
                let header = shelf
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/title")
                    .map(extract_runs_text)
                    .unwrap_or_default();
                let strapline = shelf
                    .pointer("/header/musicCarouselShelfBasicHeaderRenderer/strapline")
                    .map(extract_runs_text)
                    .filter(|s| !s.is_empty());

                if let Some(contents) = shelf.get("contents").and_then(|v| v.as_array()) {
                    let mut responsive_tracks = Vec::new();
                    let mut two_row_items = Vec::new();
                    for c in contents {
                        if let Some(r) = c.get("musicResponsiveListItemRenderer") {
                            if let Some(t) = parse_responsive_track(r, responsive_tracks.len()) {
                                responsive_tracks.push(t);
                            }
                        } else if let Some(two) = c.get("musicTwoRowItemRenderer") {
                            if let Some(it) = parse_two_row_item(two) {
                                two_row_items.push(it);
                            }
                        }
                    }

                    if !responsive_tracks.is_empty() && feed.quick_picks.is_empty() {
                        feed.quick_picks = responsive_tracks;
                    } else if !responsive_tracks.is_empty() {
                        for t in responsive_tracks {
                            if feed.quick_picks.len() < 24
                                && !feed
                                    .quick_picks
                                    .iter()
                                    .any(|e| e.id.opaque_id == t.id.opaque_id)
                            {
                                feed.quick_picks.push(t);
                            }
                        }
                    }

                    if !two_row_items.is_empty() {
                        // Also seed Speed Dial with playable two-row items
                        for it in &two_row_items {
                            if let Some(vid) = &it.video_id {
                                if feed.speed_dial.len() < 9
                                    && !feed.speed_dial.iter().any(|e| e.id.opaque_id == *vid)
                                {
                                    feed.speed_dial.push(Track {
                                        id: TrackRef::new(
                                            ProviderId::YouTubeMusic,
                                            AccountId::new("youtube-music"),
                                            vid.clone(),
                                        ),
                                        title: it.title.clone(),
                                        artist: if it.subtitle.is_empty() {
                                            "YouTube Music".to_string()
                                        } else {
                                            it.subtitle.clone()
                                        },
                                        album: header.clone(),
                                        album_artist: None,
                                        track_number: None,
                                        disc_number: None,
                                        duration_ms: 0,
                                        year: None,
                                        genre: None,
                                        artwork: it
                                            .cover_url
                                            .clone()
                                            .map(ArtworkRef::RemoteHttps)
                                            .unwrap_or(ArtworkRef::None),
                                        codec: Some("YouTube Music".to_string()),
                                        sample_rate_hz: Some(48_000),
                                        bitrate_kbps: Some(256),
                                        external_url: Some(format!(
                                            "https://music.youtube.com/watch?v={vid}"
                                        )),
                                        attribution: Some("YouTube Music".to_string()),
                                        replay_gain_db: None,
                                    });
                                }
                            }
                        }

                        if !header.is_empty() && feed.shelves.len() < 8 {
                            feed.shelves.push(YtmShelf {
                                title: header,
                                subtitle: strapline,
                                items: two_row_items,
                            });
                        }
                    }
                }
                return;
            }
            for child in map.values() {
                collect_shelves(child, feed);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_shelves(child, feed);
            }
        }
        _ => {}
    }
}

pub fn parse_ytm_playlists_json(json: &Value) -> (Vec<Playlist>, Vec<(String, String)>) {
    let mut playlists = Vec::new();
    let mut covers = Vec::new();
    collect_playlists_two_row(json, &mut playlists, &mut covers);
    (playlists, covers)
}

fn collect_playlists_two_row(
    val: &Value,
    out: &mut Vec<Playlist>,
    covers: &mut Vec<(String, String)>,
) {
    if out.len() >= 60 {
        return;
    }
    match val {
        Value::Object(map) => {
            if let Some(two) = map.get("musicTwoRowItemRenderer") {
                if let Some(item) = parse_two_row_item(two) {
                    if let Some(bid) = item.browse_id {
                        if !bid.is_empty()
                            && bid != "FEmusic_liked_playlists"
                            && !out.iter().any(|p| p.id.opaque_id == bid)
                        {
                            if let Some(c) = item.cover_url {
                                covers.push((bid.clone(), c));
                            }
                            out.push(Playlist {
                                id: TrackRef::new(
                                    ProviderId::YouTubeMusic,
                                    AccountId::new("youtube-music"),
                                    bid,
                                ),
                                name: item.title,
                                description: Some(item.subtitle),
                                owner: Some("YouTube Music".to_string()),
                                track_count: 0,
                                tracks: Vec::new(),
                                editable: false,
                            });
                        }
                    }
                }
                return;
            }
            for child in map.values() {
                collect_playlists_two_row(child, out, covers);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_playlists_two_row(child, out, covers);
            }
        }
        _ => {}
    }
}
