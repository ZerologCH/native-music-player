//! Google Takeout YouTube & YouTube Music playlist/library parser.
//!
//! # Supported Documented Takeout Formats
//! - Per-playlist CSV: `Video Id,Playlist Video Creation Timestamp` (or `Video ID,Time Added`)
//! - Playlist index metadata: `playlists.csv` (`Playlist Id`, `Playlist Title (Original)`,
//!   `Playlist Description (Original)`, `Playlist Visibility`, etc.)
//! - YouTube Music library CSV: `music-library-songs.csv` (`Video Id`, `Song Title`,
//!   `Album Title`, `Artist Name 1`, ...)
//! - Takeout JSON playlist/library metadata exports (`*.json`)
//! - Takeout `.zip` archives via a hardened, streaming pure-Rust ZIP reader backed by
//!   `flate2::read::DeflateDecoder`.
//!
//! # Hardened Security Controls
//! - **Metadata-only allowlist**: strictly NEVER extracts or decompresses audio/video/image/binary
//!   files (`.mp3`, `.m4a`, `.mp4`, `.webm`, `.opus`, `.jpg`, etc.).
//! - **Path traversal rejection**: rejects `..`, absolute paths, Windows drive letters, NUL bytes.
//! - **Symlink rejection**: rejects Unix symlink mode bits (`0o120000`) inside ZIP central
//!   directories AND filesystem symlinks during directory imports.
//! - **Zip-bomb & expansion-ratio guard**: enforces `max_entries`, `max_entry_uncompressed_bytes`,
//!   `max_total_uncompressed_bytes`, and `max_expansion_ratio` BOTH on archive headers AND
//!   dynamically during decompression via a bounded counting reader (forged headers cannot bypass).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use flate2::read::DeflateDecoder;
use serde_json::Value;
use transfer_core::{
    ExportSource, LibraryExport, ProviderKind, ProviderTrackRef, TransferPlaylist, TransferTrack,
};

use crate::csv_fmt::{CsvLimits, StreamingCsvReader};
use crate::error::FormatError;

/// Safety limits enforced on Google Takeout archives and directories.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TakeoutLimits {
    /// Maximum number of archive/directory entries inspected (default 10,000).
    pub max_entries: usize,
    /// Maximum uncompressed bytes per metadata file (default 32 MiB).
    pub max_entry_uncompressed_bytes: u64,
    /// Maximum cumulative uncompressed metadata bytes across the entire archive (default 128 MiB).
    pub max_total_uncompressed_bytes: u64,
    /// Maximum allowed decompressed/compressed ratio once entry exceeds `min_ratio_check_bytes`.
    pub max_expansion_ratio: f64,
    /// Threshold below which high deflate ratios on tiny CSV files are ignored (default 64 KiB).
    pub min_ratio_check_bytes: u64,
    /// Row/line bounds forwarded to CSV reader.
    pub csv_limits: CsvLimits,
}

impl Default for TakeoutLimits {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_entry_uncompressed_bytes: 32 * 1024 * 1024,
            max_total_uncompressed_bytes: 128 * 1024 * 1024,
            max_expansion_ratio: 100.0,
            min_ratio_check_bytes: 64 * 1024,
            csv_limits: CsvLimits::default(),
        }
    }
}

/// Output of parsing a Google Takeout archive, directory, or file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoutReport {
    pub export: LibraryExport,
    pub metadata_files_parsed: usize,
    /// Non-metadata entries (audio, video, images, binaries) safely skipped without extraction.
    pub skipped_non_metadata_entries: usize,
    pub warnings: Vec<String>,
}

/// Metadata parsed from a Google Takeout `playlists.csv` index file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoutPlaylistMeta {
    pub playlist_id: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub is_public: Option<bool>,
}

/// Parses a single Google Takeout playlist CSV (`Video Id,Playlist Video Creation Timestamp`
/// or `Video Id,Song Title,Album Title,Artist Name 1,...`).
pub fn parse_takeout_playlist_csv<R: Read>(
    reader: R,
    playlist_name: &str,
    limits: &CsvLimits,
) -> Result<(TransferPlaylist, bool), FormatError> {
    let mut csv = StreamingCsvReader::new(BufReader::with_capacity(64 * 1024, reader), *limits);
    let Some(header) = csv.next_record()? else {
        return Ok((TransferPlaylist::new(playlist_name), false));
    };

    let mut col_video_id = None;
    let mut col_title = None;
    let mut col_album = None;
    let mut artist_cols = Vec::new();

    for (idx, raw) in header.iter().enumerate() {
        let name = raw
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase();
        match name.as_str() {
            "video id" | "video_id" | "videoid" => col_video_id = Some(idx),
            "song title" | "title" | "track title" => col_title = Some(idx),
            "album title" | "album" => col_album = Some(idx),
            n if n == "artist" || n == "artists" || n.starts_with("artist name") => {
                artist_cols.push(idx);
            }
            _ => {}
        }
    }

    if col_video_id.is_none() && col_title.is_none() {
        return Err(FormatError::Takeout(format!(
            "unrecognized Google Takeout CSV header: {header:?}"
        )));
    }

    let mut playlist = TransferPlaylist::new(playlist_name);
    let mut needs_hydration = false;
    let mut row_count = 0usize;

    while let Some(fields) = csv.next_record()? {
        if fields.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        row_count += 1;
        if row_count > limits.max_rows {
            return Err(FormatError::EntryLimitExceeded {
                max_entries: limits.max_rows,
            });
        }

        let video_id = col_video_id
            .and_then(|i| fields.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty());
        let title = col_title
            .and_then(|i| fields.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let album = col_album
            .and_then(|i| fields.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let mut artists = Vec::new();
        for &ac in &artist_cols {
            if let Some(a) = fields.get(ac).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                artists.push(a.to_string());
            }
        }

        if video_id.is_none() && title.is_empty() {
            continue;
        }

        if title.is_empty() {
            needs_hydration = true;
        }

        let provider_ref = video_id.map(|vid| {
            ProviderTrackRef::new(ProviderKind::YouTubeMusic, vid)
                .with_canonical_url(format!("https://music.youtube.com/watch?v={vid}"))
        });

        let occurrence_index = playlist.tracks.len();
        playlist.tracks.push(TransferTrack {
            title,
            artists,
            album,
            duration_ms: None,
            isrc: None,
            provider_ref,
            occurrence_index,
        });
    }

    playlist.validate()?;
    Ok((playlist, needs_hydration))
}

/// Parses Google Takeout's `playlists.csv` metadata catalog.
pub fn parse_takeout_playlists_index_csv<R: Read>(
    reader: R,
    limits: &CsvLimits,
) -> Result<Vec<TakeoutPlaylistMeta>, FormatError> {
    let mut csv = StreamingCsvReader::new(BufReader::with_capacity(64 * 1024, reader), *limits);
    let Some(header) = csv.next_record()? else {
        return Ok(Vec::new());
    };

    let mut col_id = None;
    let mut col_title = None;
    let mut col_desc = None;
    let mut col_vis = None;

    for (idx, raw) in header.iter().enumerate() {
        let name = raw
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase();
        match name.as_str() {
            "playlist id" | "playlist_id" | "id" => col_id = Some(idx),
            "playlist title (original)" | "playlist title" | "title" => col_title = Some(idx),
            "playlist description (original)" | "playlist description" | "description" => {
                col_desc = Some(idx);
            }
            "playlist visibility" | "visibility" => col_vis = Some(idx),
            _ => {}
        }
    }

    let mut out = Vec::new();
    while let Some(fields) = csv.next_record()? {
        if fields.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        let title = col_title
            .and_then(|i| fields.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let playlist_id = col_id
            .and_then(|i| fields.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let description = col_desc
            .and_then(|i| fields.get(i))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let is_public = col_vis
            .and_then(|i| fields.get(i))
            .map(|s| s.trim().eq_ignore_ascii_case("public"));
        out.push(TakeoutPlaylistMeta {
            playlist_id,
            title,
            description,
            is_public,
        });
    }
    Ok(out)
}

/// Parses Google Takeout playlist/library JSON metadata payloads.
pub fn parse_takeout_json(raw: &[u8], fallback_playlist_name: &str) -> Result<Vec<TransferPlaylist>, FormatError> {
    crate::json_fmt::verify_json_nesting_depth(raw, 32)?;
    let val: Value = serde_json::from_slice(raw)?;
    let mut playlists = Vec::new();

    match val {
        Value::Object(obj) => {
            if let Some(Value::Array(arr)) = obj.get("playlists") {
                for item in arr {
                    if let Some(pl) = json_value_to_playlist(item, fallback_playlist_name) {
                        playlists.push(pl);
                    }
                }
            } else if let Some(pl) = json_value_to_playlist(&Value::Object(obj), fallback_playlist_name) {
                playlists.push(pl);
            }
        }
        Value::Array(arr) => {
            let mut pl = TransferPlaylist::new(fallback_playlist_name);
            for item in &arr {
                if let Some(track) = json_value_to_track(item, pl.tracks.len()) {
                    pl.tracks.push(track);
                }
            }
            if !pl.tracks.is_empty() {
                playlists.push(pl);
            }
        }
        _ => {}
    }
    Ok(playlists)
}

fn json_value_to_playlist(val: &Value, fallback: &str) -> Option<TransferPlaylist> {
    let obj = val.as_object()?;
    let name = obj
        .get("title")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(fallback);
    let mut pl = TransferPlaylist::new(name);
    pl.id = obj.get("id").and_then(Value::as_str).map(ToString::to_string);
    pl.description = obj
        .get("description")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let items = obj
        .get("items")
        .or_else(|| obj.get("tracks"))
        .or_else(|| obj.get("videos"))
        .and_then(Value::as_array)?;
    for item in items {
        if let Some(track) = json_value_to_track(item, pl.tracks.len()) {
            pl.tracks.push(track);
        }
    }
    Some(pl)
}

fn json_value_to_track(val: &Value, occurrence_index: usize) -> Option<TransferTrack> {
    let obj = val.as_object()?;
    let video_id = obj
        .get("videoId")
        .or_else(|| obj.get("video_id"))
        .or_else(|| obj.get("id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let title = obj
        .get("title")
        .or_else(|| obj.get("songTitle"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if video_id.is_none() && title.is_empty() {
        return None;
    }
    let artists = obj
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .or_else(|| {
            obj.get("artist")
                .and_then(Value::as_str)
                .map(|a| vec![a.trim().to_string()])
        })
        .unwrap_or_default();
    let album = obj
        .get("album")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let provider_ref = video_id.map(|vid| {
        ProviderTrackRef::new(ProviderKind::YouTubeMusic, vid)
            .with_canonical_url(format!("https://music.youtube.com/watch?v={vid}"))
    });
    Some(TransferTrack {
        title,
        artists,
        album,
        duration_ms: obj.get("duration_ms").and_then(Value::as_u64),
        isrc: obj
            .get("isrc")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        provider_ref,
        occurrence_index,
    })
}

/// Parses a Google Takeout `.zip` archive in-memory/streaming with strict security guards:
/// path traversal rejection, symlink rejection, zip-bomb & expansion-ratio enforcement,
/// and strict metadata-only extraction (never extracts audio/video/image files).
pub fn parse_takeout_zip<R: Read + Seek>(
    mut reader: R,
    limits: &TakeoutLimits,
) -> Result<TakeoutReport, FormatError> {
    let entries = read_zip_central_directory(&mut reader, limits)?;

    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::GoogleTakeout,
        "google_takeout_zip",
    ));
    let mut playlist_meta_by_name: HashMap<String, TakeoutPlaylistMeta> = HashMap::new();
    let mut parsed_playlists: Vec<TransferPlaylist> = Vec::new();
    let mut total_uncompressed_read = 0u64;
    let mut metadata_files_parsed = 0usize;
    let mut skipped_non_metadata_entries = 0usize;
    let mut needs_hydration = false;

    for entry in &entries {
        validate_archive_entry_path(&entry.name)?;
        if entry.is_symlink {
            return Err(FormatError::SymlinkRejected(entry.name.clone()));
        }
        if entry.is_directory {
            continue;
        }
        if !is_allowed_takeout_metadata_path(&entry.name) {
            skipped_non_metadata_entries += 1;
            continue;
        }

        // Pre-check header declared bounds (also re-enforced dynamically during streaming read!)
        if entry.uncompressed_size > limits.max_entry_uncompressed_bytes {
            return Err(FormatError::ZipBombDetected(format!(
                "entry '{}' declares uncompressed size {} exceeding max {}",
                entry.name, entry.uncompressed_size, limits.max_entry_uncompressed_bytes
            )));
        }
        if entry.uncompressed_size > limits.min_ratio_check_bytes {
            let ratio = entry.uncompressed_size as f64 / entry.compressed_size.max(1) as f64;
            if ratio > limits.max_expansion_ratio {
                return Err(FormatError::ZipBombDetected(format!(
                    "entry '{}' expansion ratio {ratio:.1}x exceeds max {:.1}x",
                    entry.name, limits.max_expansion_ratio
                )));
            }
        }

        let remaining_total = limits
            .max_total_uncompressed_bytes
            .saturating_sub(total_uncompressed_read);
        let data = extract_zip_entry_bounded(
            &mut reader,
            entry,
            limits.max_entry_uncompressed_bytes.min(remaining_total),
            limits.max_expansion_ratio,
            limits.min_ratio_check_bytes,
        )?;
        total_uncompressed_read = total_uncompressed_read.saturating_add(data.len() as u64);
        metadata_files_parsed += 1;

        ingest_takeout_file(
            &entry.name,
            &data,
            &limits.csv_limits,
            &mut playlist_meta_by_name,
            &mut parsed_playlists,
            &mut export.liked_tracks,
            &mut needs_hydration,
        )?;
    }

    attach_playlist_metadata(&mut parsed_playlists, &playlist_meta_by_name);
    export.playlists = parsed_playlists;
    export.reindex_occurrences();
    export.validate()?;

    let mut warnings = Vec::new();
    if needs_hydration {
        warnings.push(
            "Some Google Takeout CSV rows contain only Video IDs without titles; hydrate metadata \
             via official YouTube Data API v3 videos.list (1 quota unit per 50 IDs) before matching."
                .to_string(),
        );
    }
    if skipped_non_metadata_entries > 0 {
        warnings.push(format!(
            "Skipped {skipped_non_metadata_entries} non-metadata archive entry/entries (metadata-only extraction)."
        ));
    }

    Ok(TakeoutReport {
        export,
        metadata_files_parsed,
        skipped_non_metadata_entries,
        warnings,
    })
}

/// Parses an already-extracted local Google Takeout directory with symlink rejection,
/// path-traversal checks, bounded reads, and metadata-only filtering.
pub fn parse_takeout_directory(
    dir: &Path,
    limits: &TakeoutLimits,
) -> Result<TakeoutReport, FormatError> {
    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::GoogleTakeout,
        "google_takeout_dir",
    ));
    let mut playlist_meta_by_name: HashMap<String, TakeoutPlaylistMeta> = HashMap::new();
    let mut parsed_playlists: Vec<TransferPlaylist> = Vec::new();
    let mut total_read = 0u64;
    let mut metadata_files_parsed = 0usize;
    let mut skipped_non_metadata_entries = 0usize;
    let mut inspected = 0usize;
    let mut needs_hydration = false;

    let mut stack = vec![dir.to_path_buf()];
    while let Some(curr) = stack.pop() {
        let mut entries: Vec<_> = fs::read_dir(&curr)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|e| e.file_name());

        for dirent in entries {
            inspected += 1;
            if inspected > limits.max_entries {
                return Err(FormatError::EntryLimitExceeded {
                    max_entries: limits.max_entries,
                });
            }
            let path = dirent.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink() {
                return Err(FormatError::SymlinkRejected(path.display().to_string()));
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            validate_archive_entry_path(&rel)?;

            if !is_allowed_takeout_metadata_path(&rel) {
                skipped_non_metadata_entries += 1;
                continue;
            }

            let file = File::open(&path)?;
            let remaining = limits
                .max_total_uncompressed_bytes
                .saturating_sub(total_read);
            let cap = limits.max_entry_uncompressed_bytes.min(remaining);
            let mut limited = file.take(cap.saturating_add(1));
            let mut data = Vec::new();
            limited.read_to_end(&mut data)?;
            if (data.len() as u64) > cap {
                return Err(FormatError::SizeLimitExceeded { max_bytes: cap });
            }
            total_read = total_read.saturating_add(data.len() as u64);
            metadata_files_parsed += 1;

            ingest_takeout_file(
                &rel,
                &data,
                &limits.csv_limits,
                &mut playlist_meta_by_name,
                &mut parsed_playlists,
                &mut export.liked_tracks,
                &mut needs_hydration,
            )?;
        }
    }

    attach_playlist_metadata(&mut parsed_playlists, &playlist_meta_by_name);
    export.playlists = parsed_playlists;
    export.reindex_occurrences();
    export.validate()?;

    let mut warnings = Vec::new();
    if needs_hydration {
        warnings.push(
            "Some Google Takeout CSV rows contain only Video IDs without titles; hydrate metadata \
             via official YouTube Data API v3 videos.list before cross-service matching."
                .to_string(),
        );
    }

    Ok(TakeoutReport {
        export,
        metadata_files_parsed,
        skipped_non_metadata_entries,
        warnings,
    })
}

fn ingest_takeout_file(
    rel_path: &str,
    data: &[u8],
    csv_limits: &CsvLimits,
    playlist_meta_by_name: &mut HashMap<String, TakeoutPlaylistMeta>,
    parsed_playlists: &mut Vec<TransferPlaylist>,
    liked_tracks: &mut Vec<TransferTrack>,
    needs_hydration: &mut bool,
) -> Result<(), FormatError> {
    let file_name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    let lower_name = file_name.to_ascii_lowercase();

    if lower_name == "playlists.csv" {
        let metas = parse_takeout_playlists_index_csv(Cursor::new(data), csv_limits)?;
        for m in metas {
            playlist_meta_by_name.insert(m.title.to_ascii_lowercase(), m);
        }
        return Ok(());
    }

    if lower_name.ends_with(".json") {
        let stem = file_name.trim_end_matches(".json");
        let pls = parse_takeout_json(data, stem)?;
        parsed_playlists.extend(pls);
        return Ok(());
    }

    if lower_name.ends_with(".csv") {
        let stem = file_name
            .strip_suffix(".csv")
            .or_else(|| file_name.strip_suffix(".CSV"))
            .unwrap_or(file_name);
        let (pl, hydr) = parse_takeout_playlist_csv(Cursor::new(data), stem, csv_limits)?;
        if hydr {
            *needs_hydration = true;
        }
        if lower_name == "music-library-songs.csv"
            || lower_name == "liked-videos.csv"
            || lower_name == "liked videos.csv"
        {
            liked_tracks.extend(pl.tracks);
        } else {
            parsed_playlists.push(pl);
        }
    }

    Ok(())
}

fn attach_playlist_metadata(
    playlists: &mut [TransferPlaylist],
    meta_by_name: &HashMap<String, TakeoutPlaylistMeta>,
) {
    for pl in playlists {
        let key = pl.name.to_ascii_lowercase();
        if let Some(meta) = meta_by_name.get(&key) {
            pl.name = meta.title.clone();
            pl.id = meta.playlist_id.clone();
            pl.description = meta.description.clone();
            pl.is_public = meta.is_public;
            if let Some(pid) = &meta.playlist_id {
                pl.provider_ref = Some(
                    ProviderTrackRef::new(ProviderKind::YouTubeMusic, pid)
                        .with_canonical_url(format!("https://music.youtube.com/playlist?list={pid}")),
                );
            }
        }
    }
}

/// Validates an archive entry path against traversal, absolute paths, Windows drives, and NULs.
pub fn validate_archive_entry_path(raw: &str) -> Result<(), FormatError> {
    if raw.is_empty() || raw.contains('\0') || raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(FormatError::PathTraversal(format!(
            "invalid control or empty archive path: '{raw}'"
        )));
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(FormatError::PathTraversal(format!(
            "absolute path rejected in archive: '{raw}'"
        )));
    }
    if raw.len() >= 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':' {
        return Err(FormatError::PathTraversal(format!(
            "Windows drive-letter path rejected in archive: '{raw}'"
        )));
    }
    for segment in raw.split(['/', '\\']) {
        if segment == ".." {
            return Err(FormatError::PathTraversal(format!(
                "path traversal '..' rejected in archive: '{raw}'"
            )));
        }
    }
    Ok(())
}

/// Metadata-only allowlist: permits ONLY `.csv` and `.json` files (strictly excludes audio/video/images).
fn is_allowed_takeout_metadata_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("__macosx/") || lower.contains("/__macosx/") {
        return false;
    }
    lower.ends_with(".csv") || lower.ends_with(".json")
}

// ============================================================================
// Hardened pure-Rust ZIP Central Directory + Bounded Streaming Reader
// ============================================================================

const SIG_EOCD: u32 = 0x0605_4b50;
const SIG_CENTRAL_DIR: u32 = 0x0201_4b50;
const SIG_LOCAL_HEADER: u32 = 0x0403_4b50;

#[derive(Debug, Clone)]
struct ZipEntry {
    name: String,
    compression_method: u16,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
    is_directory: bool,
    is_symlink: bool,
}

fn read_zip_central_directory<R: Read + Seek>(
    reader: &mut R,
    limits: &TakeoutLimits,
) -> Result<Vec<ZipEntry>, FormatError> {
    let file_len = reader.seek(SeekFrom::End(0))?;
    if file_len < 22 {
        return Err(FormatError::Takeout(
            "archive too small to be a valid ZIP file".to_string(),
        ));
    }

    // EOCD sits in the last (22 + 65535) bytes of the archive.
    let search_len = file_len.min(22 + 65_535) as usize;
    reader.seek(SeekFrom::End(-(search_len as i64)))?;
    let mut tail = vec![0u8; search_len];
    reader.read_exact(&mut tail)?;

    let eocd_pos = (0..=search_len - 22)
        .rev()
        .find(|&i| read_u32_le(&tail[i..i + 4]) == SIG_EOCD)
        .ok_or_else(|| FormatError::Takeout("ZIP End-of-Central-Directory not found".to_string()))?;

    let eocd = &tail[eocd_pos..];
    let total_entries = read_u16_le(&eocd[10..12]) as usize;
    let cd_size = read_u32_le(&eocd[12..16]) as u64;
    let cd_offset = read_u32_le(&eocd[16..20]) as u64;

    if total_entries > limits.max_entries {
        return Err(FormatError::EntryLimitExceeded {
            max_entries: limits.max_entries,
        });
    }
    if cd_offset.saturating_add(cd_size) > file_len {
        return Err(FormatError::Takeout(
            "ZIP central directory extends past end of file".to_string(),
        ));
    }
    if cd_size > 32 * 1024 * 1024 {
        return Err(FormatError::ZipBombDetected(
            "ZIP central directory exceeds 32 MiB safety ceiling".to_string(),
        ));
    }

    reader.seek(SeekFrom::Start(cd_offset))?;
    let mut cd_buf = vec![0u8; cd_size as usize];
    reader.read_exact(&mut cd_buf)?;

    let mut entries = Vec::with_capacity(total_entries);
    let mut pos = 0usize;
    while pos < cd_buf.len() && entries.len() < total_entries {
        if pos + 46 > cd_buf.len() || read_u32_le(&cd_buf[pos..pos + 4]) != SIG_CENTRAL_DIR {
            return Err(FormatError::Takeout(
                "corrupt ZIP central directory entry header".to_string(),
            ));
        }
        let version_made_by = read_u16_le(&cd_buf[pos + 4..pos + 6]);
        let method = read_u16_le(&cd_buf[pos + 10..pos + 12]);
        let comp_size = read_u32_le(&cd_buf[pos + 20..pos + 24]) as u64;
        let uncomp_size = read_u32_le(&cd_buf[pos + 24..pos + 28]) as u64;
        let name_len = read_u16_le(&cd_buf[pos + 28..pos + 30]) as usize;
        let extra_len = read_u16_le(&cd_buf[pos + 30..pos + 32]) as usize;
        let comment_len = read_u16_le(&cd_buf[pos + 32..pos + 34]) as usize;
        let external_attrs = read_u32_le(&cd_buf[pos + 38..pos + 42]);
        let local_offset = read_u32_le(&cd_buf[pos + 42..pos + 46]) as u64;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let next_pos = name_end + extra_len + comment_len;
        if next_pos > cd_buf.len() {
            return Err(FormatError::Takeout(
                "truncated ZIP central directory entry".to_string(),
            ));
        }

        let name = String::from_utf8(cd_buf[name_start..name_end].to_vec()).map_err(|_| {
            FormatError::Takeout("ZIP entry filename is not valid UTF-8".to_string())
        })?;

        let unix_mode = (external_attrs >> 16) & 0o170000;
        let is_unix_made = (version_made_by >> 8) == 3;
        let is_symlink = is_unix_made && unix_mode == 0o120000;
        let is_directory = name.ends_with('/') || (is_unix_made && unix_mode == 0o040000);

        entries.push(ZipEntry {
            name,
            compression_method: method,
            compressed_size: comp_size,
            uncompressed_size: uncomp_size,
            local_header_offset: local_offset,
            is_directory,
            is_symlink,
        });
        pos = next_pos;
    }

    Ok(entries)
}

fn extract_zip_entry_bounded<R: Read + Seek>(
    reader: &mut R,
    entry: &ZipEntry,
    max_uncompressed: u64,
    max_ratio: f64,
    min_ratio_check_bytes: u64,
) -> Result<Vec<u8>, FormatError> {
    reader.seek(SeekFrom::Start(entry.local_header_offset))?;
    let mut lh = [0u8; 30];
    reader.read_exact(&mut lh)?;
    if read_u32_le(&lh[0..4]) != SIG_LOCAL_HEADER {
        return Err(FormatError::Takeout(format!(
            "invalid ZIP local file header for '{}'",
            entry.name
        )));
    }
    let name_len = read_u16_le(&lh[26..28]) as u64;
    let extra_len = read_u16_le(&lh[28..30]) as u64;
    let data_offset = entry
        .local_header_offset
        .checked_add(30 + name_len + extra_len)
        .ok_or_else(|| FormatError::Takeout("ZIP local header offset overflow".to_string()))?;
    reader.seek(SeekFrom::Start(data_offset))?;

    let mut comp_reader = reader.take(entry.compressed_size);
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    let comp_denom = entry.compressed_size.max(1) as f64;

    match entry.compression_method {
        0 => {
            // Stored (uncompressed)
            loop {
                let n = comp_reader.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                if (out.len() as u64).saturating_add(n as u64) > max_uncompressed {
                    return Err(FormatError::ZipBombDetected(format!(
                        "stored entry '{}' exceeded max uncompressed limit ({max_uncompressed} bytes)",
                        entry.name
                    )));
                }
                out.extend_from_slice(&chunk[..n]);
            }
        }
        8 => {
            // Deflate — enforce dynamic decompressed byte & expansion-ratio bounds on EVERY chunk!
            let mut decoder = DeflateDecoder::new(comp_reader);
            loop {
                let n = decoder.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                let next_len = (out.len() as u64).saturating_add(n as u64);
                if next_len > max_uncompressed {
                    return Err(FormatError::ZipBombDetected(format!(
                        "deflated entry '{}' exceeded max uncompressed limit ({max_uncompressed} bytes)",
                        entry.name
                    )));
                }
                if next_len > min_ratio_check_bytes {
                    let ratio = next_len as f64 / comp_denom;
                    if ratio > max_ratio {
                        return Err(FormatError::ZipBombDetected(format!(
                            "deflated entry '{}' dynamic expansion ratio {ratio:.1}x exceeds max {max_ratio:.1}x",
                            entry.name
                        )));
                    }
                }
                out.extend_from_slice(&chunk[..n]);
            }
        }
        other => {
            return Err(FormatError::Takeout(format!(
                "unsupported ZIP compression method {other} for '{}'",
                entry.name
            )));
        }
    }

    Ok(out)
}

fn read_u16_le(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn read_u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::DeflateEncoder;
    use flate2::Compression;
    use std::io::Write;

    /// Minimal ZIP builder for deterministic security & parser tests.
    fn build_test_zip(files: &[(&str, &[u8], bool, bool)]) -> Vec<u8> {
        // tuple: (name, raw_bytes, compress_deflate, unix_symlink)
        let mut out = Vec::new();
        let mut cd = Vec::new();

        for &(name, data, compress, is_symlink) in files {
            let local_offset = out.len() as u32;
            let (method, payload) = if compress {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::best());
                enc.write_all(data).unwrap();
                (8u16, enc.finish().unwrap())
            } else {
                (0u16, data.to_vec())
            };

            let name_bytes = name.as_bytes();
            let comp_len = payload.len() as u32;
            let uncomp_len = data.len() as u32;

            // Local header
            out.extend_from_slice(&SIG_LOCAL_HEADER.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version needed
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // mod time
            out.extend_from_slice(&0u16.to_le_bytes()); // mod date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32 (unchecked here)
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);

            // Central Directory entry
            let version_made_by: u16 = (3u16 << 8) | 20; // Unix
            let ext_attrs: u32 = if is_symlink {
                0o120777u32 << 16
            } else {
                0o100644u32 << 16
            };
            cd.extend_from_slice(&SIG_CENTRAL_DIR.to_le_bytes());
            cd.extend_from_slice(&version_made_by.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&comp_len.to_le_bytes());
            cd.extend_from_slice(&uncomp_len.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&ext_attrs.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(&SIG_EOCD.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn parses_takeout_zip_metadata_and_skips_audio_video_files() {
        let playlists_index = b"Playlist Id,Channel Id,Playlist Creation Timestamp,Playlist Update Timestamp,Playlist Title (Original),Playlist Description (Original),Playlist Visibility\n\
PL1234567890,UC123,2024-01-01T00:00:00Z,2024-02-01T00:00:00Z,Synthwave,Night drive,Private\n";
        let playlist_csv = b"Video Id,Playlist Video Creation Timestamp\n\
dQw4w9WgXcQ,2024-01-02T10:00:00Z\n\
9bZkp7q19f0,2024-01-03T11:00:00Z\n";
        let music_lib_csv = b"Video Id,Song Title,Album Title,Artist Name 1,Artist Name 2\n\
abcDEF12345,Nightcall,OutRun,Kavinsky,\n";
        let fake_mp4 = b"\x00\x00\x00\x18ftypmp42FAKEVIDEOAUDIOBYTES";

        let zip_bytes = build_test_zip(&[
            ("Takeout/YouTube and YouTube Music/playlists/playlists.csv", playlists_index, true, false),
            ("Takeout/YouTube and YouTube Music/playlists/Synthwave.csv", playlist_csv, true, false),
            ("Takeout/YouTube and YouTube Music/music-library-songs/music-library-songs.csv", music_lib_csv, true, false),
            ("Takeout/YouTube and YouTube Music/videos/private_clip.mp4", fake_mp4, false, false),
            ("Takeout/YouTube and YouTube Music/music/audio.mp3", fake_mp4, false, false),
        ]);

        let report = parse_takeout_zip(Cursor::new(zip_bytes), &TakeoutLimits::default()).unwrap();
        assert_eq!(report.metadata_files_parsed, 3);
        assert_eq!(report.skipped_non_metadata_entries, 2);
        assert_eq!(report.export.playlists.len(), 1);
        assert_eq!(report.export.playlists[0].name, "Synthwave");
        assert_eq!(report.export.playlists[0].id.as_deref(), Some("PL1234567890"));
        assert_eq!(report.export.playlists[0].description.as_deref(), Some("Night drive"));
        assert_eq!(report.export.playlists[0].tracks.len(), 2);
        assert_eq!(report.export.liked_tracks.len(), 1);
        assert_eq!(report.export.liked_tracks[0].title, "Nightcall");
        assert_eq!(report.export.liked_tracks[0].artists, vec!["Kavinsky"]);
    }

    #[test]
    fn rejects_path_traversal_symlinks_and_zip_bombs() {
        // 1. Path traversal
        let traversal_zip = build_test_zip(&[("../../evil.csv", b"Video Id\nabc\n", false, false)]);
        assert!(matches!(
            parse_takeout_zip(Cursor::new(traversal_zip), &TakeoutLimits::default()),
            Err(FormatError::PathTraversal(_))
        ));

        // 2. Symlink rejection
        let symlink_zip = build_test_zip(&[("Takeout/link.csv", b"/etc/passwd", false, true)]);
        assert!(matches!(
            parse_takeout_zip(Cursor::new(symlink_zip), &TakeoutLimits::default()),
            Err(FormatError::SymlinkRejected(_))
        ));

        // 3. Zip bomb (256 KiB of zeros compresses to ~280 bytes -> >900x ratio!)
        let bomb_payload = vec![b'A'; 256 * 1024];
        let bomb_zip = build_test_zip(&[("Takeout/bomb.csv", &bomb_payload, true, false)]);
        let err = parse_takeout_zip(
            Cursor::new(bomb_zip),
            &TakeoutLimits {
                max_expansion_ratio: 50.0,
                min_ratio_check_bytes: 16 * 1024,
                ..Default::default()
            },
        )
        .unwrap_err();
        assert!(matches!(err, FormatError::ZipBombDetected(_)));
    }
}
