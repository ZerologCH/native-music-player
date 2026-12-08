//! Streaming M3U / M3U8 (`#EXTM3U` / `#EXTINF`) playlist reader and writer.
//!
//! # Security & Compliance Guardrails
//! - Permits official provider canonical web URLs (`https://open.spotify.com/...`,
//!   `https://music.youtube.com/...`, `https://www.youtube.com/watch?v=...`, etc.)
//!   and safe user-owned local filesystem paths.
//! - **Strictly rejects** protected/signed audio/video stream URLs (`googlevideo.com`,
//!   `audio-ak`, `audio4-ak`, etc.), dangerous URI schemes (`javascript:`, `data:`, `vbscript:`,
//!   `blob:`), and path-traversal attempts (`..`, `%2e%2e`, `file://` traversal).
//! - Always surfaces an explicit **lossiness warning** because M3U/M3U8 cannot preserve
//!   ISRC codes, album metadata, multi-artist structure, or full provider transfer metadata.

use std::io::{BufReader, BufWriter, Read, Write};

use transfer_core::{
    ExportSource, LibraryExport, ProviderKind, ProviderTrackRef, TransferPlaylist, TransferTrack,
};
use url::{Host, Url};

use crate::csv_fmt::read_bounded_line;
use crate::error::FormatError;

/// Explicit user-facing warning emitted whenever reading or writing M3U/M3U8 files.
pub const M3U_LOSSINESS_WARNING: &str = "M3U/M3U8 is a lossy playlist format: album names, ISRC \
    identifiers, structured multi-artist credits, playlist descriptions, and saved albums cannot \
    be losslessly preserved. Prefer canonical ZeroLog JSON (.json) for lossless backups.";

/// Official HTTPS hosts permitted inside M3U/M3U8 playlist references.
const ALLOWED_PROVIDER_HOSTS: &[&str] = &[
    "open.spotify.com",
    "music.youtube.com",
    "www.youtube.com",
    "youtube.com",
    "youtu.be",
    "music.apple.com",
    "tidal.com",
    "listen.tidal.com",
    "www.deezer.com",
    "deezer.com",
];

/// Forbidden protected/signed streaming CDN patterns strictly rejected in M3U entries.
const FORBIDDEN_STREAM_PATTERNS: &[&str] = &[
    "googlevideo.com",
    "audio-ak",
    "audio4-ak",
    "audio-fa",
    "manifest.googlevideo",
    "akamaized.net/audio",
    "scdn.co/mp3-preview",
];

/// Safety bounds for streaming M3U/M3U8 parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct M3uLimits {
    pub max_line_bytes: usize,
    pub max_entries: usize,
}

impl Default for M3uLimits {
    fn default() -> Self {
        Self {
            max_line_bytes: 16 * 1024,
            max_entries: 500_000,
        }
    }
}

/// Summary returned by [`write_m3u`], always flagging lossiness explicitly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M3uExportReport {
    pub tracks_written: usize,
    pub skipped_without_location: usize,
    pub lossy: bool,
    pub warnings: Vec<String>,
}

/// Result returned by [`read_m3u`], including lossiness warnings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct M3uImportReport {
    pub export: LibraryExport,
    pub lossy: bool,
    pub warnings: Vec<String>,
}

/// Validates that an M3U location line is either an official allowed provider HTTPS URL
/// or a safe user-owned local path without traversal or protected stream URLs.
pub fn validate_m3u_location(location: &str) -> Result<Option<ProviderTrackRef>, FormatError> {
    let trimmed = location.trim();
    if trimmed.is_empty() {
        return Err(FormatError::InvalidProtectedUrl(
            "M3U location line must not be empty".to_string(),
        ));
    }
    if trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(FormatError::InvalidProtectedUrl(
            "M3U location contains ASCII control characters".to_string(),
        ));
    }

    let lower = trimmed.to_ascii_lowercase();

    // Reject dangerous executable/inline schemes unconditionally
    for scheme in ["javascript:", "data:", "vbscript:", "blob:", "about:"] {
        if lower.starts_with(scheme) {
            return Err(FormatError::InvalidProtectedUrl(format!(
                "disallowed URI scheme '{scheme}' in M3U entry"
            )));
        }
    }

    // Reject protected/signed stream CDN URLs unconditionally
    for forbidden in FORBIDDEN_STREAM_PATTERNS {
        if lower.contains(forbidden) {
            return Err(FormatError::InvalidProtectedUrl(format!(
                "protected/signed stream host pattern '{forbidden}' is forbidden in M3U exports"
            )));
        }
    }

    // Handle file:// URIs strictly (reject traversal, encoded traversal, and control chars)
    if lower.starts_with("file:") {
        if contains_path_traversal(&lower) {
            return Err(FormatError::PathTraversal(format!(
                "file:// URI contains path traversal: '{trimmed}'"
            )));
        }
        let parsed = Url::parse(trimmed).map_err(|_| {
            FormatError::InvalidProtectedUrl(format!("malformed file:// URI '{trimmed}'"))
        })?;
        if let Some(host) = parsed.host_str() {
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return Err(FormatError::InvalidProtectedUrl(format!(
                    "remote file:// host '{host}' is not allowed"
                )));
            }
        }
        return Ok(None);
    }

    // Handle HTTP/HTTPS URLs: require HTTPS + official provider allowlist + zero embedded creds
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let parsed = Url::parse(trimmed).map_err(|_| {
            FormatError::InvalidProtectedUrl(format!("malformed URL '{trimmed}'"))
        })?;
        if parsed.scheme() != "https" {
            return Err(FormatError::InvalidProtectedUrl(format!(
                "remote M3U provider URLs must use https:// (got '{trimmed}')"
            )));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(FormatError::InvalidProtectedUrl(
                "M3U URLs must not contain embedded credentials".to_string(),
            ));
        }
        let host = match parsed.host() {
            Some(Host::Domain(d)) => d.trim_end_matches('.').to_ascii_lowercase(),
            _ => {
                return Err(FormatError::InvalidProtectedUrl(
                    "M3U remote URLs must use an official provider domain, not a raw IP".to_string(),
                ));
            }
        };
        if !ALLOWED_PROVIDER_HOSTS.contains(&host.as_str()) {
            return Err(FormatError::InvalidProtectedUrl(format!(
                "host '{host}' is not an allowed official provider domain"
            )));
        }
        return Ok(extract_provider_ref_from_url(&parsed, &host));
    }

    // Reject any other unknown URI scheme (e.g., rtsp://, rtmp://, smb://, ftp://)
    if let Some(colon_pos) = trimmed.find(':') {
        let prefix = &trimmed[..colon_pos];
        let is_windows_drive = prefix.len() == 1
            && prefix.as_bytes()[0].is_ascii_alphabetic()
            && trimmed
                .as_bytes()
                .get(colon_pos + 1)
                .is_some_and(|&b| b == b'\\' || b == b'/');
        if !is_windows_drive && prefix.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
            return Err(FormatError::InvalidProtectedUrl(format!(
                "unsupported URI scheme '{prefix}:' in M3U location"
            )));
        }
    }

    // User-owned local filesystem path: reject traversal segments
    if contains_path_traversal(&lower) {
        return Err(FormatError::PathTraversal(format!(
            "local path contains traversal segment: '{trimmed}'"
        )));
    }

    Ok(None)
}

/// Streams a [`LibraryExport`] (playlists + optional liked tracks) into extended M3U8 (`#EXTM3U`).
///
/// Always flags `report.lossy = true` and includes [`M3U_LOSSINESS_WARNING`].
pub fn write_m3u<W: Write>(
    writer: W,
    export: &LibraryExport,
) -> Result<M3uExportReport, FormatError> {
    export.validate()?;
    let mut out = BufWriter::with_capacity(64 * 1024, writer);
    writeln!(out, "#EXTM3U")?;

    let mut tracks_written = 0usize;
    let mut skipped_without_location = 0usize;
    let mut warnings = vec![M3U_LOSSINESS_WARNING.to_string()];

    if !export.albums.is_empty() {
        warnings.push(format!(
            "{} saved album(s) omitted because M3U/M3U8 represents track playlists only.",
            export.albums.len()
        ));
    }

    for playlist in &export.playlists {
        let safe_name = sanitize_m3u_header_value(&playlist.name);
        writeln!(out, "#PLAYLIST:{safe_name}")?;
        for track in &playlist.tracks {
            if let Some(loc) = resolve_export_location(track)? {
                validate_m3u_location(&loc)?;
                write_extinf_entry(&mut out, track, &loc)?;
                tracks_written += 1;
            } else {
                skipped_without_location += 1;
            }
        }
    }

    if !export.liked_tracks.is_empty() {
        writeln!(out, "#PLAYLIST:Liked Tracks")?;
        for track in &export.liked_tracks {
            if let Some(loc) = resolve_export_location(track)? {
                validate_m3u_location(&loc)?;
                write_extinf_entry(&mut out, track, &loc)?;
                tracks_written += 1;
            } else {
                skipped_without_location += 1;
            }
        }
    }

    if skipped_without_location > 0 {
        warnings.push(format!(
            "{skipped_without_location} track(s) had no official provider URL or local path and were omitted."
        ));
    }

    out.flush()?;
    Ok(M3uExportReport {
        tracks_written,
        skipped_without_location,
        lossy: true,
        warnings,
    })
}

/// Streams and parses an M3U/M3U8 file into a [`LibraryExport`], strictly rejecting
/// protected stream URLs, dangerous schemes, and path traversal.
pub fn read_m3u<R: Read>(
    reader: R,
    default_playlist_name: &str,
    limits: &M3uLimits,
) -> Result<M3uImportReport, FormatError> {
    let mut buf_reader = BufReader::with_capacity(64 * 1024, reader);
    let mut line = String::with_capacity(256);
    let mut line_no = 0usize;

    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::M3uFile,
        "m3u_import",
    ));
    let mut current_playlist = TransferPlaylist::new(default_playlist_name);
    let mut pending_extinf: Option<(Option<u64>, Vec<String>, String)> = None;
    let mut total_entries = 0usize;
    let mut saw_playlist_directive = false;

    loop {
        line.clear();
        let n = read_bounded_line(
            &mut buf_reader,
            &mut line,
            limits.max_line_bytes,
            line_no + 1,
            limits.max_line_bytes,
        )?;
        if n == 0 {
            break;
        }
        line_no += 1;

        let trimmed = line
            .trim()
            .trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with("#EXTM3U") {
            continue;
        }
        if let Some(pl_name) = trimmed.strip_prefix("#PLAYLIST:") {
            let name = pl_name.trim();
            if !name.is_empty() {
                if saw_playlist_directive && !current_playlist.tracks.is_empty() {
                    export.playlists.push(current_playlist);
                    current_playlist = TransferPlaylist::new(name);
                } else {
                    current_playlist.name = name.to_string();
                }
                saw_playlist_directive = true;
            }
            continue;
        }
        if let Some(extinf_body) = trimmed.strip_prefix("#EXTINF:") {
            pending_extinf = Some(parse_extinf(extinf_body));
            continue;
        }
        if trimmed.starts_with('#') {
            // Other harmless comment or directive
            continue;
        }

        total_entries += 1;
        if total_entries > limits.max_entries {
            return Err(FormatError::EntryLimitExceeded {
                max_entries: limits.max_entries,
            });
        }

        let parsed_ref = validate_m3u_location(trimmed)?;
        let (duration_ms, artists, title) = pending_extinf.take().unwrap_or_else(|| {
            let fallback_title = trimmed
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(trimmed)
                .to_string();
            (None, Vec::new(), fallback_title)
        });

        let provider_ref = parsed_ref.or_else(|| {
            Some(
                ProviderTrackRef::new(ProviderKind::Local, trimmed)
                    .with_canonical_url(trimmed),
            )
        });

        let occurrence_index = current_playlist.tracks.len();
        current_playlist.tracks.push(TransferTrack {
            title,
            artists,
            album: None,
            duration_ms,
            isrc: None,
            provider_ref,
            occurrence_index,
        });
    }

    if !current_playlist.tracks.is_empty() || saw_playlist_directive {
        export.playlists.push(current_playlist);
    }

    export.validate()?;
    Ok(M3uImportReport {
        export,
        lossy: true,
        warnings: vec![M3U_LOSSINESS_WARNING.to_string()],
    })
}

fn write_extinf_entry<W: Write>(
    out: &mut W,
    track: &TransferTrack,
    location: &str,
) -> Result<(), FormatError> {
    let secs: i64 = track
        .duration_ms
        .map(|ms| (ms / 1_000) as i64)
        .unwrap_or(-1);
    let safe_title = sanitize_m3u_header_value(&track.title);
    if track.artists.is_empty() {
        writeln!(out, "#EXTINF:{secs},{safe_title}")?;
    } else {
        let joined = sanitize_m3u_header_value(&track.artists.join(", "));
        writeln!(out, "#EXTINF:{secs},{joined} - {safe_title}")?;
    }
    writeln!(out, "{location}")?;
    Ok(())
}

fn resolve_export_location(track: &TransferTrack) -> Result<Option<String>, FormatError> {
    let Some(pref) = &track.provider_ref else {
        return Ok(None);
    };
    if let Some(url) = &pref.canonical_url {
        if !url.trim().is_empty() {
            return Ok(Some(url.trim().to_string()));
        }
    }
    match pref.provider {
        ProviderKind::Spotify => Ok(Some(format!(
            "https://open.spotify.com/track/{}",
            pref.id
        ))),
        ProviderKind::YouTubeMusic => Ok(Some(format!(
            "https://music.youtube.com/watch?v={}",
            pref.id
        ))),
        ProviderKind::YouTube => Ok(Some(format!(
            "https://www.youtube.com/watch?v={}",
            pref.id
        ))),
        ProviderKind::Local => Ok(Some(pref.id.clone())),
        _ => Ok(None),
    }
}

fn parse_extinf(body: &str) -> (Option<u64>, Vec<String>, String) {
    let (dur_part, label_part) = match body.split_once(',') {
        Some((d, l)) => (d.trim(), l.trim()),
        None => (body.trim(), ""),
    };
    let dur_token = dur_part.split_whitespace().next().unwrap_or("");
    let duration_ms = dur_token
        .parse::<i64>()
        .ok()
        .filter(|&s| s >= 0)
        .map(|s| (s as u64).saturating_mul(1_000));

    if let Some((artist_part, title_part)) = label_part.split_once(" - ") {
        let artists: Vec<String> = artist_part
            .split([',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        (duration_ms, artists, title_part.trim().to_string())
    } else {
        (duration_ms, Vec::new(), label_part.to_string())
    }
}

fn extract_provider_ref_from_url(parsed: &Url, host: &str) -> Option<ProviderTrackRef> {
    match host {
        "open.spotify.com" => {
            let mut segs = parsed.path_segments()?;
            let kind = segs.next()?;
            let id = segs.next()?;
            if kind == "track" && !id.is_empty() {
                Some(
                    ProviderTrackRef::new(ProviderKind::Spotify, id)
                        .with_uri(format!("spotify:track:{id}"))
                        .with_canonical_url(parsed.as_str()),
                )
            } else {
                None
            }
        }
        "music.youtube.com" | "www.youtube.com" | "youtube.com" => {
            let video_id = parsed
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())?;
            if video_id.is_empty() {
                return None;
            }
            let provider = if host == "music.youtube.com" {
                ProviderKind::YouTubeMusic
            } else {
                ProviderKind::YouTube
            };
            Some(
                ProviderTrackRef::new(provider, video_id)
                    .with_canonical_url(parsed.as_str()),
            )
        }
        "youtu.be" => {
            let video_id = parsed.path_segments()?.next()?;
            if video_id.is_empty() {
                return None;
            }
            Some(
                ProviderTrackRef::new(ProviderKind::YouTube, video_id)
                    .with_canonical_url(parsed.as_str()),
            )
        }
        _ => None,
    }
}

fn contains_path_traversal(lower: &str) -> bool {
    if lower.contains("%2e%2e")
        || lower.contains("..%2f")
        || lower.contains("..%5c")
        || lower.contains("%2f..")
        || lower.contains("%5c..")
        || lower.contains('\0')
    {
        return true;
    }
    lower
        .split(['/', '\\'])
        .any(|seg| seg == "..")
}

fn sanitize_m3u_header_value(raw: &str) -> String {
    raw.replace(['\r', '\n'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_official_provider_urls_and_local_paths_with_lossiness_warning() {
        let mut export = LibraryExport::new(ExportSource::new(ProviderKind::Spotify, "api"));
        let mut pl = TransferPlaylist::new("Commute");
        pl.tracks.push(
            TransferTrack::new("Track One", vec!["Artist A".into()])
                .with_duration_ms(201_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::Spotify, "4uLU6hMCjMI75M1A2tKUQC")
                        .with_canonical_url("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
                ),
        );
        pl.tracks.push(
            TransferTrack::new("Track Two", vec!["Artist B".into()])
                .with_duration_ms(180_000)
                .with_provider_ref(
                    ProviderTrackRef::new(ProviderKind::YouTubeMusic, "dQw4w9WgXcQ")
                        .with_canonical_url("https://music.youtube.com/watch?v=dQw4w9WgXcQ"),
                ),
        );
        pl.tracks.push(
            TransferTrack::new("Local Song", vec!["Indie".into()])
                .with_duration_ms(240_000)
                .with_provider_ref(ProviderTrackRef::new(
                    ProviderKind::Local,
                    "music/indie/song.flac",
                )),
        );
        export.playlists.push(pl);

        let mut buf = Vec::new();
        let report = write_m3u(&mut buf, &export).unwrap();
        assert_eq!(report.tracks_written, 3);
        assert!(report.lossy);
        assert!(report.warnings.iter().any(|w| w.contains("lossy")));

        let imported = read_m3u(buf.as_slice(), "Fallback", &M3uLimits::default()).unwrap();
        assert!(imported.lossy);
        assert_eq!(imported.export.playlists.len(), 1);
        assert_eq!(imported.export.playlists[0].name, "Commute");
        assert_eq!(imported.export.playlists[0].tracks.len(), 3);
        assert_eq!(
            imported.export.playlists[0].tracks[0]
                .provider_ref
                .as_ref()
                .unwrap()
                .provider,
            ProviderKind::Spotify
        );
        assert_eq!(
            imported.export.playlists[0].tracks[1]
                .provider_ref
                .as_ref()
                .unwrap()
                .provider,
            ProviderKind::YouTubeMusic
        );
    }

    #[test]
    fn strictly_rejects_protected_stream_urls_javascript_and_traversal() {
        let forbidden = [
            "https://rr1---sn-4g5e6nzz.googlevideo.com/videoplayback?expire=123",
            "https://audio-ak-spotify-com.akamaized.net/audio/abc123",
            "javascript:alert(1)",
            "file:///home/user/../../etc/passwd",
            "file:///home/user/%2e%2e/secret",
            "../../etc/shadow",
            "http://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC",
        ];
        for bad in forbidden {
            let m3u = format!("#EXTM3U\n#EXTINF:120,Artist - Song\n{bad}\n");
            let res = read_m3u(m3u.as_bytes(), "Test", &M3uLimits::default());
            assert!(
                res.is_err(),
                "expected forbidden M3U location '{bad}' to be rejected, got {res:?}"
            );
        }
    }
}
