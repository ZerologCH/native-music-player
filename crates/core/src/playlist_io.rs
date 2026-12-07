use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

use crate::error::CoreError;

/// A single entry parsed from an M3U/M3U8 or PLS playlist file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistEntry {
    /// Raw file path or stream URL as listed in the playlist.
    pub location: String,
    /// Optional display title (`#EXTINF` or `TitleN=`).
    pub title: Option<String>,
    /// Optional duration in seconds (live/unknown durations such as `-1` map to `None`).
    pub duration_secs: Option<u64>,
}

/// Parses an M3U or Extended M3U8 playlist into [`PlaylistEntry`] items.
pub fn parse_m3u(content: &str) -> Result<Vec<PlaylistEntry>, CoreError> {
    if content.contains('\0') {
        return Err(CoreError::PlaylistParse(
            "M3U playlist contains null byte".to_string(),
        ));
    }

    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut entries = Vec::new();
    let mut pending_meta: Option<(Option<u64>, Option<String>)> = None;

    for raw_line in stripped.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(extinf) = line.strip_prefix("#EXTINF:") {
            let (dur_segment, title_segment) = match extinf.split_once(',') {
                Some((d, t)) => (d.trim(), Some(t.trim())),
                None => (extinf.trim(), None),
            };

            let dur_token = dur_segment.split_whitespace().next().unwrap_or("");
            let duration_secs = parse_duration_secs(dur_token);
            let title = title_segment
                .filter(|t| !t.is_empty())
                .map(ToString::to_string);

            pending_meta = Some((duration_secs, title));
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        let (duration_secs, title) = pending_meta.take().unwrap_or((None, None));
        entries.push(PlaylistEntry {
            location: line.to_string(),
            title,
            duration_secs,
        });
    }

    Ok(entries)
}

#[derive(Default)]
struct PartialPlsEntry {
    location: Option<String>,
    title: Option<String>,
    duration_secs: Option<u64>,
}

/// Parses a PLS (INI-style `[playlist]`) file into [`PlaylistEntry`] items sorted by entry number.
pub fn parse_pls(content: &str) -> Result<Vec<PlaylistEntry>, CoreError> {
    if content.contains('\0') {
        return Err(CoreError::PlaylistParse(
            "PLS playlist contains null byte".to_string(),
        ));
    }

    let stripped = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut saw_playlist_header = false;
    let mut in_playlist_section = false;
    let mut indexed: BTreeMap<u32, PartialPlsEntry> = BTreeMap::new();

    for raw_line in stripped.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }

        if line.starts_with('[') && line.ends_with(']') {
            if line.eq_ignore_ascii_case("[playlist]") {
                saw_playlist_header = true;
                in_playlist_section = true;
            } else {
                in_playlist_section = false;
            }
            continue;
        }

        if !in_playlist_section {
            continue;
        }

        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        let val = raw_val.trim();

        if let Some(num) = key.strip_prefix("file").and_then(|s| s.parse::<u32>().ok()) {
            if !val.is_empty() {
                indexed.entry(num).or_default().location = Some(val.to_string());
            }
        } else if let Some(num) = key
            .strip_prefix("title")
            .and_then(|s| s.parse::<u32>().ok())
        {
            if !val.is_empty() {
                indexed.entry(num).or_default().title = Some(val.to_string());
            }
        } else if let Some(num) = key
            .strip_prefix("length")
            .and_then(|s| s.parse::<u32>().ok())
        {
            indexed.entry(num).or_default().duration_secs = parse_duration_secs(val);
        }
    }

    if !saw_playlist_header {
        return Err(CoreError::PlaylistParse(
            "missing [playlist] section header".to_string(),
        ));
    }

    let entries = indexed
        .into_values()
        .filter_map(|partial| {
            partial.location.map(|location| PlaylistEntry {
                location,
                title: partial.title,
                duration_secs: partial.duration_secs,
            })
        })
        .collect();

    Ok(entries)
}

/// Validates a remote audio stream URL against SSRF and unsafe scheme/credential vectors.
///
/// Rules enforced:
/// - Scheme MUST be `http` or `https` (rejects `file://`, `ftp://`, `gopher://`, etc.).
/// - Embedded username or password credentials are forbidden.
/// - Host MUST be a public domain or public IP: rejects loopback, RFC1918 private,
///   link-local (including cloud metadata `169.254.169.254`), CGNAT (`100.64.0.0/10`),
///   unspecified (`0.0.0.0`, `::`), multicast, broadcast, IPv6 ULA (`fc00::/7`),
///   IPv6 link-local (`fe80::/10`), IPv4-mapped private/loopback IPv6 addresses,
///   and local hostnames (`localhost`, `*.localhost`, `*.local`, `*.internal`).
pub fn validate_remote_audio_url(raw: &str) -> Result<Url, CoreError> {
    if raw.contains('\0') {
        return Err(CoreError::InvalidUrl("URL contains null byte".to_string()));
    }

    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidUrl("URL is empty".to_string()));
    }

    let url = Url::parse(trimmed).map_err(|e| CoreError::InvalidUrl(e.to_string()))?;

    match url.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(CoreError::InvalidUrl(format!(
                "unsupported URL scheme '{scheme}': only http and https are allowed"
            )));
        }
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(CoreError::InvalidUrl(
            "embedded credentials in audio stream URL are forbidden".to_string(),
        ));
    }

    let Some(host) = url.host() else {
        return Err(CoreError::InvalidUrl("URL is missing a host".to_string()));
    };

    match host {
        Host::Ipv4(ip) => {
            if is_disallowed_ipv4(ip) {
                return Err(CoreError::InvalidUrl(format!(
                    "disallowed non-public IPv4 address: {ip}"
                )));
            }
        }
        Host::Ipv6(ip) => {
            if is_disallowed_ipv6(ip) {
                return Err(CoreError::InvalidUrl(format!(
                    "disallowed non-public IPv6 address: {ip}"
                )));
            }
        }
        Host::Domain(domain) => {
            let normalized = domain.trim_end_matches('.').to_ascii_lowercase();
            if normalized.is_empty() {
                return Err(CoreError::InvalidUrl("empty URL host".to_string()));
            }
            if is_disallowed_hostname(&normalized) {
                return Err(CoreError::InvalidUrl(format!(
                    "disallowed local or internal hostname: {domain}"
                )));
            }
            if let Ok(ip) = normalized.parse::<IpAddr>() {
                let disallowed = match ip {
                    IpAddr::V4(v4) => is_disallowed_ipv4(v4),
                    IpAddr::V6(v6) => is_disallowed_ipv6(v6),
                };
                if disallowed {
                    return Err(CoreError::InvalidUrl(format!(
                        "disallowed non-public IP address: {ip}"
                    )));
                }
            }
        }
    }

    Ok(url)
}

/// Validates that a local playlist path contains no null bytes and stays strictly
/// within `allowed_root` without `..` path traversal or symlink escape.
pub fn validate_local_playlist_path(
    allowed_root: &Path,
    candidate: &Path,
) -> Result<PathBuf, CoreError> {
    if contains_nul(allowed_root) || contains_nul(candidate) {
        return Err(CoreError::InvalidPlaylistPath(
            "path contains null byte".to_string(),
        ));
    }
    if allowed_root.as_os_str().is_empty() {
        return Err(CoreError::InvalidPlaylistPath(
            "allowed root directory is empty".to_string(),
        ));
    }
    if candidate.as_os_str().is_empty() {
        return Err(CoreError::InvalidPlaylistPath(
            "candidate playlist path is empty".to_string(),
        ));
    }

    let root_norm = normalize_lexical(allowed_root)?;

    let resolved = if candidate.is_absolute() {
        let norm_cand = normalize_lexical(candidate)?;
        if !norm_cand.starts_with(&root_norm) {
            return Err(CoreError::InvalidPlaylistPath(
                "absolute playlist path escapes allowed root".to_string(),
            ));
        }
        norm_cand
    } else {
        let mut buf = root_norm.clone();
        let mut depth: usize = 0;
        for comp in candidate.components() {
            match comp {
                Component::CurDir => {}
                Component::Normal(seg) => {
                    buf.push(seg);
                    depth += 1;
                }
                Component::ParentDir => {
                    if depth == 0 || !buf.pop() {
                        return Err(CoreError::InvalidPlaylistPath(
                            "path traversal '..' escapes allowed root".to_string(),
                        ));
                    }
                    depth -= 1;
                }
                Component::RootDir | Component::Prefix(_) => {
                    return Err(CoreError::InvalidPlaylistPath(
                        "unexpected root component in relative playlist path".to_string(),
                    ));
                }
            }
        }
        if !buf.starts_with(&root_norm) {
            return Err(CoreError::InvalidPlaylistPath(
                "resolved playlist path escapes allowed root".to_string(),
            ));
        }
        buf
    };

    // If both root and resolved target exist on disk, verify canonical paths too
    // so symlinks cannot escape `allowed_root`.
    if allowed_root.exists() && resolved.exists() {
        let canon_root = std::fs::canonicalize(allowed_root).map_err(|e| {
            CoreError::InvalidPlaylistPath(format!("failed to canonicalize allowed root: {e}"))
        })?;
        let canon_target = std::fs::canonicalize(&resolved).map_err(|e| {
            CoreError::InvalidPlaylistPath(format!("failed to canonicalize playlist path: {e}"))
        })?;
        if !canon_target.starts_with(&canon_root) {
            return Err(CoreError::InvalidPlaylistPath(
                "canonicalized playlist path escapes allowed root".to_string(),
            ));
        }
        return Ok(canon_target);
    }

    Ok(resolved)
}

fn parse_duration_secs(token: &str) -> Option<u64> {
    if let Ok(val) = token.parse::<i64>() {
        if val >= 0 {
            return Some(val as u64);
        }
        return None;
    }
    if let Ok(val) = token.parse::<f64>() {
        if val.is_finite() && val >= 0.0 {
            return Some(val.round() as u64);
        }
    }
    None
}

fn contains_nul(path: &Path) -> bool {
    path.as_os_str().as_encoded_bytes().contains(&0)
}

fn normalize_lexical(path: &Path) -> Result<PathBuf, CoreError> {
    let mut out = PathBuf::new();
    let mut normal_depth: usize = 0;

    for comp in path.components() {
        match comp {
            Component::Prefix(p) => out.push(p.as_os_str()),
            Component::RootDir => out.push(comp.as_os_str()),
            Component::CurDir => {}
            Component::Normal(seg) => {
                out.push(seg);
                normal_depth += 1;
            }
            Component::ParentDir => {
                if normal_depth == 0 || !out.pop() {
                    return Err(CoreError::InvalidPlaylistPath(
                        "path traversal '..' escapes root".to_string(),
                    ));
                }
                normal_depth -= 1;
            }
        }
    }
    Ok(out)
}

fn is_disallowed_hostname(lower_no_trailing_dot: &str) -> bool {
    lower_no_trailing_dot == "localhost"
        || lower_no_trailing_dot == "ip6-localhost"
        || lower_no_trailing_dot == "ip6-loopback"
        || lower_no_trailing_dot.ends_with(".localhost")
        || lower_no_trailing_dot.ends_with(".local")
        || lower_no_trailing_dot.ends_with(".localdomain")
        || lower_no_trailing_dot.ends_with(".internal")
}

fn is_disallowed_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    let is_this_network = octets[0] == 0;
    let is_cgnat = octets[0] == 100 && (octets[1] & 0b1100_0000) == 64;
    let is_reserved = octets[0] >= 240;

    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || is_this_network
        || is_cgnat
        || is_reserved
}

fn is_disallowed_ipv6(ip: Ipv6Addr) -> bool {
    let seg0 = ip.segments()[0];
    let is_ula = (seg0 & 0xfe00) == 0xfc00; // fc00::/7
    let is_link_local = (seg0 & 0xffc0) == 0xfe80; // fe80::/10
    let is_site_local = (seg0 & 0xffc0) == 0xfec0; // fec0::/10

    if ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || is_ula
        || is_link_local
        || is_site_local
    {
        return true;
    }

    if ip.to_ipv4_mapped().is_some_and(is_disallowed_ipv4) {
        return true;
    }
    if ip.to_ipv4().is_some_and(is_disallowed_ipv4) {
        return true;
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_m3u_and_m3u8_extended_entries() {
        let sample = "\u{feff}#EXTM3U\n\
            #EXTINF:-1,SomaFM Groove Salad\n\
            https://ice1.somafm.com/groovesalad-128-mp3\n\
            #EXTINF:245.4 tvg-id=\"jazz\",Night Train\n\
            tracks/night_train.flac\n\
            # Plain comment line\n\
            tracks/bare_entry.ogg\n";

        let entries = parse_m3u(sample).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries[0],
            PlaylistEntry {
                location: "https://ice1.somafm.com/groovesalad-128-mp3".to_string(),
                title: Some("SomaFM Groove Salad".to_string()),
                duration_secs: None,
            }
        );
        assert_eq!(
            entries[1],
            PlaylistEntry {
                location: "tracks/night_train.flac".to_string(),
                title: Some("Night Train".to_string()),
                duration_secs: Some(245),
            }
        );
        assert_eq!(
            entries[2],
            PlaylistEntry {
                location: "tracks/bare_entry.ogg".to_string(),
                title: None,
                duration_secs: None,
            }
        );
    }

    #[test]
    fn parse_pls_entries_in_numeric_order() {
        let sample = "\
[playlist]
NumberOfEntries=2
File2=https://stream.example.org/second.ogg
Title2=Second Stream
Length2=300
File1=https://stream.example.org/first.mp3
Title1=First Live Stream
Length1=-1
Version=2
";
        let entries = parse_pls(sample).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            PlaylistEntry {
                location: "https://stream.example.org/first.mp3".to_string(),
                title: Some("First Live Stream".to_string()),
                duration_secs: None,
            }
        );
        assert_eq!(
            entries[1],
            PlaylistEntry {
                location: "https://stream.example.org/second.ogg".to_string(),
                title: Some("Second Stream".to_string()),
                duration_secs: Some(300),
            }
        );

        assert!(parse_pls("not a pls file").is_err());
    }

    #[test]
    fn validate_remote_audio_url_blocks_ssrf_credentials_and_file_scheme() {
        // Allowed public URLs
        assert!(validate_remote_audio_url("https://ice1.somafm.com/groovesalad-128-mp3").is_ok());
        assert!(validate_remote_audio_url("http://93.184.216.34:8000/stream.ogg").is_ok());
        assert!(
            validate_remote_audio_url("https://[2606:2800:220:1:248:1893:25c8:1946]/live").is_ok()
        );

        // Rejected schemes
        assert!(validate_remote_audio_url("file:///etc/passwd").is_err());
        assert!(validate_remote_audio_url("ftp://example.com/song.mp3").is_err());
        assert!(validate_remote_audio_url("gopher://example.com/1").is_err());

        // Rejected credentials
        assert!(validate_remote_audio_url("https://user:pass@example.com/stream.mp3").is_err());
        assert!(validate_remote_audio_url("https://token@example.com/stream.mp3").is_err());

        // Rejected loopback, RFC1918, link-local, metadata, unspecified, CGNAT
        for bad in [
            "http://127.0.0.1/stream",
            "http://127.0.1.1:8080/stream",
            "http://localhost/stream",
            "http://sub.localhost/stream",
            "http://radio.local/stream",
            "http://service.internal/stream",
            "http://10.0.0.1/stream",
            "http://172.16.0.1/stream",
            "http://192.168.1.10/stream",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/stream",
            "http://0.0.0.0/stream",
            "http://[::1]/stream",
            "http://[::]/stream",
            "http://[fc00::1]/stream",
            "http://[fd12:3456::1]/stream",
            "http://[fe80::1]/stream",
            "http://[::ffff:127.0.0.1]/stream",
            "http://[::ffff:192.168.1.1]/stream",
        ] {
            assert!(
                validate_remote_audio_url(bad).is_err(),
                "expected SSRF URL to be rejected: {bad}"
            );
        }
    }

    #[test]
    fn validate_local_playlist_path_blocks_traversal_and_null_bytes() {
        let root = Path::new("/music/library");

        // Valid relative and absolute paths inside root
        assert_eq!(
            validate_local_playlist_path(root, Path::new("albums/jazz/track01.flac")).unwrap(),
            PathBuf::from("/music/library/albums/jazz/track01.flac")
        );
        assert_eq!(
            validate_local_playlist_path(root, Path::new("albums/sub/../track02.flac")).unwrap(),
            PathBuf::from("/music/library/albums/track02.flac")
        );
        assert_eq!(
            validate_local_playlist_path(root, Path::new("/music/library/rock/song.mp3")).unwrap(),
            PathBuf::from("/music/library/rock/song.mp3")
        );

        // Reject traversal escaping root
        assert!(validate_local_playlist_path(root, Path::new("../etc/passwd")).is_err());
        assert!(validate_local_playlist_path(root, Path::new("albums/../../etc/passwd")).is_err());
        assert!(validate_local_playlist_path(root, Path::new("/etc/passwd")).is_err());
        assert!(
            validate_local_playlist_path(root, Path::new("/music/library_evil/a.mp3")).is_err()
        );
        assert!(
            validate_local_playlist_path(root, Path::new("/music/library/../secret.flac")).is_err()
        );

        // Reject null bytes
        assert!(validate_local_playlist_path(root, Path::new("song\0.flac")).is_err());
        assert!(
            validate_local_playlist_path(Path::new("/music\0/lib"), Path::new("a.mp3")).is_err()
        );
    }
}
