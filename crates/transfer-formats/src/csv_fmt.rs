//! Streaming RFC 4180 UTF-8 CSV reader and writer for [`LibraryExport`].
//!
//! # Column Schema
//! `playlist,order,title,artists,album,duration_ms,isrc,provider,provider_id`
//!
//! # Spreadsheet Formula Injection Sanitization
//! By default (`CsvExportOptions::sanitize_formulas = true`), any text cell beginning with
//! `=`, `+`, `-`, `@`, `\t`, `\r`, `\n`, or Unicode full-width formula triggers
//! (`＝` U+FF1D, `＋` U+FF0B, `－` U+FF0D, `＠` U+FF20) is prefixed with a single
//! apostrophe (`'`) before RFC 4180 quoting so spreadsheet applications (Excel, LibreOffice Calc,
//! Google Sheets) never interpret untrusted track/playlist metadata as executable formulas.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};

use transfer_core::{
    ExportSource, LibraryExport, ProviderKind, ProviderTrackRef, TransferPlaylist, TransferTrack,
};

use crate::error::FormatError;

/// Exact CSV header columns emitted and expected by this module.
pub const CSV_HEADER: &str =
    "playlist,order,title,artists,album,duration_ms,isrc,provider,provider_id";

/// Safety bounds for streaming CSV parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvLimits {
    /// Maximum length in bytes of a single logical CSV record (default 64 KiB).
    pub max_line_bytes: usize,
    /// Maximum number of data rows permitted (default 1,000,000).
    pub max_rows: usize,
}

impl Default for CsvLimits {
    fn default() -> Self {
        Self {
            max_line_bytes: 64 * 1024,
            max_rows: 1_000_000,
        }
    }
}

/// Options for CSV export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CsvExportOptions {
    /// Prefix cells starting with `=`, `+`, `-`, `@`, `\t`, `\r`, `\n`, or full-width
    /// `＝`/`＋`/`－`/`＠` with `'` (default `true`).
    pub sanitize_formulas: bool,
    /// Use CRLF (`\r\n`) per RFC 4180 (default `false` -> LF `\n` for Unix/cross-platform clarity).
    pub use_crlf: bool,
}

impl Default for CsvExportOptions {
    fn default() -> Self {
        Self {
            sanitize_formulas: true,
            use_crlf: false,
        }
    }
}

/// Sanitizes a text cell against spreadsheet formula injection (CSV Injection / DDE).
///
/// Any string whose first character is `=`, `+`, `-`, `@`, `\t`, `\r`, `\n`, or a Unicode
/// full-width formula trigger (`＝` U+FF1D, `＋` U+FF0B, `－` U+FF0D, `＠` U+FF20) is prefixed
/// with `'`.
pub fn sanitize_csv_cell(value: &str) -> Cow<'_, str> {
    if let Some(first) = value.chars().next() {
        if matches!(
            first,
            '=' | '+'
                | '-'
                | '@'
                | '\t'
                | '\r'
                | '\n'
                | '\u{FF1D}' // ＝ FULLWIDTH EQUALS SIGN
                | '\u{FF0B}' // ＋ FULLWIDTH PLUS SIGN
                | '\u{FF0D}' // － FULLWIDTH HYPHEN-MINUS
                | '\u{FF20}' // ＠ FULLWIDTH COMMERCIAL AT
        ) {
            let mut sanitized = String::with_capacity(value.len() + 1);
            sanitized.push('\'');
            sanitized.push_str(value);
            return Cow::Owned(sanitized);
        }
    }
    Cow::Borrowed(value)
}

/// Streams a [`LibraryExport`] as RFC 4180 UTF-8 CSV with formula-injection sanitization.
pub fn write_csv<W: Write>(
    writer: W,
    export: &LibraryExport,
    options: &CsvExportOptions,
) -> Result<usize, FormatError> {
    export.validate()?;
    let mut out = BufWriter::with_capacity(64 * 1024, writer);
    let nl = if options.use_crlf { "\r\n" } else { "\n" };

    out.write_all(CSV_HEADER.as_bytes())?;
    out.write_all(nl.as_bytes())?;

    let mut rows_written = 0usize;
    let mut artists_buf = String::with_capacity(128);
    let mut num_buf = String::with_capacity(24);

    for playlist in &export.playlists {
        for (idx, track) in playlist.tracks.iter().enumerate() {
            let order = if track.occurrence_index == 0 {
                idx
            } else {
                track.occurrence_index
            };
            write_track_row(
                &mut out,
                &playlist.name,
                order,
                track,
                options,
                nl,
                &mut artists_buf,
                &mut num_buf,
            )?;
            rows_written += 1;
        }
    }

    for (idx, track) in export.liked_tracks.iter().enumerate() {
        let order = if track.occurrence_index == 0 {
            idx
        } else {
            track.occurrence_index
        };
        write_track_row(
            &mut out,
            "",
            order,
            track,
            options,
            nl,
            &mut artists_buf,
            &mut num_buf,
        )?;
        rows_written += 1;
    }

    out.flush()?;
    Ok(rows_written)
}

#[allow(clippy::too_many_arguments)]
fn write_track_row<W: Write>(
    out: &mut W,
    playlist_name: &str,
    order: usize,
    track: &TransferTrack,
    options: &CsvExportOptions,
    nl: &str,
    artists_buf: &mut String,
    num_buf: &mut String,
) -> Result<(), FormatError> {
    write_csv_field(out, playlist_name, options.sanitize_formulas)?;
    out.write_all(b",")?;

    num_buf.clear();
    use std::fmt::Write as _;
    let _ = write!(num_buf, "{order}");
    out.write_all(num_buf.as_bytes())?;
    out.write_all(b",")?;

    write_csv_field(out, &track.title, options.sanitize_formulas)?;
    out.write_all(b",")?;

    artists_buf.clear();
    for (i, artist) in track.artists.iter().enumerate() {
        if i > 0 {
            artists_buf.push_str("; ");
        }
        artists_buf.push_str(artist);
    }
    write_csv_field(out, artists_buf, options.sanitize_formulas)?;
    out.write_all(b",")?;

    write_csv_field(
        out,
        track.album.as_deref().unwrap_or(""),
        options.sanitize_formulas,
    )?;
    out.write_all(b",")?;

    if let Some(dur) = track.duration_ms {
        num_buf.clear();
        let _ = write!(num_buf, "{dur}");
        out.write_all(num_buf.as_bytes())?;
    }
    out.write_all(b",")?;

    write_csv_field(
        out,
        track.isrc.as_deref().unwrap_or(""),
        options.sanitize_formulas,
    )?;
    out.write_all(b",")?;

    if let Some(pref) = &track.provider_ref {
        write_csv_field(out, pref.provider.as_str(), options.sanitize_formulas)?;
        out.write_all(b",")?;
        write_csv_field(out, &pref.id, options.sanitize_formulas)?;
    } else {
        out.write_all(b",")?;
    }

    out.write_all(nl.as_bytes())?;
    Ok(())
}

fn write_csv_field<W: Write>(
    out: &mut W,
    raw: &str,
    sanitize: bool,
) -> Result<(), FormatError> {
    let val = if sanitize {
        sanitize_csv_cell(raw)
    } else {
        Cow::Borrowed(raw)
    };
    let needs_quotes = val
        .bytes()
        .any(|b| matches!(b, b',' | b'"' | b'\n' | b'\r'));
    if !needs_quotes {
        out.write_all(val.as_bytes())?;
        return Ok(());
    }

    out.write_all(b"\"")?;
    for chunk in val.split('"') {
        out.write_all(chunk.as_bytes())?;
        // Write doubled quote after every split except handled below
        if chunk.as_ptr() as usize + chunk.len() < val.as_ptr() as usize + val.len() {
            out.write_all(b"\"\"")?;
        }
    }
    out.write_all(b"\"")?;
    Ok(())
}

/// Streams and parses an RFC 4180 UTF-8 CSV file into a [`LibraryExport`].
///
/// Supports arbitrary quoted newlines, escaped quotes (`""`), UTF-8 BOM, and enforces
/// strict [`CsvLimits`] (`max_line_bytes`, `max_rows`) without loading the full stream into RAM.
pub fn read_csv<R: Read>(reader: R, limits: &CsvLimits) -> Result<LibraryExport, FormatError> {
    let mut parser = StreamingCsvReader::new(BufReader::with_capacity(64 * 1024, reader), *limits);

    let Some(header) = parser.next_record()? else {
        return Ok(LibraryExport::new(ExportSource::new(
            ProviderKind::CsvFile,
            "csv_import",
        )));
    };

    // Map column positions flexibly by header name (case-insensitive) while supporting canonical order.
    let col_map = map_header_columns(&header, parser.line_number())?;

    let mut export = LibraryExport::new(ExportSource::new(
        ProviderKind::CsvFile,
        "csv_import",
    ));
    let mut playlist_indices: HashMap<String, usize> = HashMap::new();
    let mut rows_read = 0usize;

    while let Some(fields) = parser.next_record()? {
        if fields.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        rows_read += 1;
        if rows_read > limits.max_rows {
            return Err(FormatError::EntryLimitExceeded {
                max_entries: limits.max_rows,
            });
        }

        let playlist_name = get_col(&fields, col_map.playlist).trim().to_string();
        let order = get_col(&fields, col_map.order)
            .trim()
            .parse::<usize>()
            .unwrap_or(0);
        let title = get_col(&fields, col_map.title).to_string();
        let artists_raw = get_col(&fields, col_map.artists);
        let artists: Vec<String> = artists_raw
            .split(';')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
        let album = non_empty(get_col(&fields, col_map.album));
        let duration_ms = match get_col(&fields, col_map.duration_ms).trim() {
            "" => None,
            raw => Some(raw.parse::<u64>().map_err(|_| FormatError::Csv {
                line: parser.line_number(),
                message: format!("invalid duration_ms value '{raw}'"),
            })?),
        };
        let isrc = non_empty(get_col(&fields, col_map.isrc));
        let provider_raw = get_col(&fields, col_map.provider).trim();
        let provider_id = get_col(&fields, col_map.provider_id).trim();

        let provider_ref = if !provider_id.is_empty() {
            let kind = if provider_raw.is_empty() {
                ProviderKind::CsvFile
            } else {
                ProviderKind::from_slug(provider_raw)
            };
            Some(ProviderTrackRef::new(kind, provider_id))
        } else {
            None
        };

        let mut track = TransferTrack {
            title,
            artists,
            album,
            duration_ms,
            isrc,
            provider_ref,
            occurrence_index: order,
        };

        if playlist_name.is_empty() {
            if track.occurrence_index == 0 && !export.liked_tracks.is_empty() {
                track.occurrence_index = export.liked_tracks.len();
            }
            export.liked_tracks.push(track);
        } else {
            let pl_idx = if let Some(&idx) = playlist_indices.get(&playlist_name) {
                idx
            } else {
                let idx = export.playlists.len();
                export
                    .playlists
                    .push(TransferPlaylist::new(playlist_name.clone()));
                playlist_indices.insert(playlist_name, idx);
                idx
            };
            export.playlists[pl_idx].tracks.push(track);
        }
    }

    export.validate()?;
    Ok(export)
}

#[derive(Debug, Clone, Copy)]
struct ColumnMap {
    playlist: Option<usize>,
    order: Option<usize>,
    title: Option<usize>,
    artists: Option<usize>,
    album: Option<usize>,
    duration_ms: Option<usize>,
    isrc: Option<usize>,
    provider: Option<usize>,
    provider_id: Option<usize>,
}

fn map_header_columns(header: &[String], line: usize) -> Result<ColumnMap, FormatError> {
    let mut map = ColumnMap {
        playlist: None,
        order: None,
        title: None,
        artists: None,
        album: None,
        duration_ms: None,
        isrc: None,
        provider: None,
        provider_id: None,
    };

    for (idx, raw) in header.iter().enumerate() {
        let name = raw
            .trim()
            .trim_start_matches('\u{feff}')
            .to_ascii_lowercase();
        match name.as_str() {
            "playlist" | "playlist_name" => map.playlist = Some(idx),
            "order" | "position" | "index" | "occurrence_index" => map.order = Some(idx),
            "title" | "track" | "track_name" | "song" | "song title" => map.title = Some(idx),
            "artists" | "artist" | "artist_name" => map.artists = Some(idx),
            "album" | "album_name" | "album title" => map.album = Some(idx),
            "duration_ms" | "duration" => map.duration_ms = Some(idx),
            "isrc" => map.isrc = Some(idx),
            "provider" | "service" => map.provider = Some(idx),
            "provider_id" | "id" | "track_id" | "video_id" => map.provider_id = Some(idx),
            _ => {}
        }
    }

    if map.title.is_none() && map.provider_id.is_none() {
        return Err(FormatError::Csv {
            line,
            message: format!(
                "CSV header must include at least 'title' or 'provider_id' (found: {header:?})"
            ),
        });
    }
    Ok(map)
}

fn get_col(fields: &[String], col: Option<usize>) -> &str {
    col.and_then(|i| fields.get(i))
        .map(String::as_str)
        .unwrap_or("")
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

/// Low-overhead RFC 4180 streaming CSV record reader reused by both `csv_fmt` and `takeout`.
pub(crate) struct StreamingCsvReader<R: BufRead> {
    reader: R,
    limits: CsvLimits,
    line_buf: String,
    line_no: usize,
    first_record: bool,
}

impl<R: BufRead> StreamingCsvReader<R> {
    pub(crate) fn new(reader: R, limits: CsvLimits) -> Self {
        Self {
            reader,
            limits,
            line_buf: String::with_capacity(512),
            line_no: 0,
            first_record: true,
        }
    }

    pub(crate) fn line_number(&self) -> usize {
        self.line_no
    }

    /// Reads the next complete RFC 4180 CSV record (supporting multi-line quoted fields)
    /// while strictly bounding record length to `limits.max_line_bytes`.
    pub(crate) fn next_record(&mut self) -> Result<Option<Vec<String>>, FormatError> {
        let mut fields: Vec<String> = Vec::with_capacity(9);
        let mut field = String::with_capacity(64);
        let mut in_quotes = false;
        let mut record_bytes = 0usize;
        let mut started = false;

        loop {
            self.line_buf.clear();
            let n = read_bounded_line(
                &mut self.reader,
                &mut self.line_buf,
                self.limits.max_line_bytes.saturating_sub(record_bytes),
                self.line_no + 1,
                self.limits.max_line_bytes,
            )?;
            if n == 0 {
                if !started {
                    return Ok(None);
                }
                if in_quotes {
                    return Err(FormatError::Csv {
                        line: self.line_no,
                        message: "unterminated quoted field at EOF".to_string(),
                    });
                }
                fields.push(field);
                return Ok(Some(fields));
            }
            self.line_no += 1;
            record_bytes += n;
            started = true;

            let mut slice = self.line_buf.as_str();
            if self.first_record {
                self.first_record = false;
                slice = slice.strip_prefix('\u{feff}').unwrap_or(slice);
            }
            // Strip trailing line terminator when not inside quotes (preserve inside quotes!)
            let had_crlf = slice.ends_with("\r\n");
            let had_lf = slice.ends_with('\n');
            let body = if had_crlf {
                &slice[..slice.len() - 2]
            } else if had_lf {
                &slice[..slice.len() - 1]
            } else {
                slice
            };

            let bytes = body.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() {
                let b = bytes[i];
                if in_quotes {
                    if b == b'"' {
                        if i + 1 < bytes.len() && bytes[i + 1] == b'"' {
                            field.push('"');
                            i += 2;
                            continue;
                        }
                        in_quotes = false;
                        i += 1;
                    } else {
                        // Fast copy until next quote
                        let start = i;
                        while i < bytes.len() && bytes[i] != b'"' {
                            i += 1;
                        }
                        field.push_str(&body[start..i]);
                    }
                } else {
                    match b {
                        b',' => {
                            fields.push(std::mem::take(&mut field));
                            i += 1;
                        }
                        b'"' if field.is_empty() => {
                            in_quotes = true;
                            i += 1;
                        }
                        _ => {
                            let start = i;
                            while i < bytes.len() && bytes[i] != b',' {
                                i += 1;
                            }
                            field.push_str(&body[start..i]);
                        }
                    }
                }
            }

            if in_quotes {
                // Multi-line quoted field continues on next line
                if had_crlf {
                    field.push_str("\r\n");
                } else if had_lf {
                    field.push('\n');
                }
                continue;
            }

            fields.push(field);
            return Ok(Some(fields));
        }
    }
}

/// Reads a single UTF-8 line from `reader` without allowing an attacker to allocate
/// unbounded bytes on a line missing `\n`.
pub(crate) fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    out: &mut String,
    remaining_budget: usize,
    line_no: usize,
    max_line_bytes: usize,
) -> Result<usize, FormatError> {
    let mut total = 0usize;
    let mut overflow_buf: Option<Vec<u8>> = None;

    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        let (consume, found_nl) = match available.iter().position(|&b| b == b'\n') {
            Some(pos) => (pos + 1, true),
            None => (available.len(), false),
        };
        if total + consume > remaining_budget {
            return Err(FormatError::LineTooLong {
                line: line_no,
                max_bytes: max_line_bytes,
            });
        }

        // Fast zero-allocation path when the entire line fits in a single BufRead chunk!
        if found_nl && overflow_buf.is_none() {
            let chunk = &available[..consume];
            let s = std::str::from_utf8(chunk).map_err(|e| FormatError::Csv {
                line: line_no,
                message: format!("invalid UTF-8: {e}"),
            })?;
            out.push_str(s);
            reader.consume(consume);
            return Ok(consume);
        }

        let buf = overflow_buf.get_or_insert_with(|| Vec::with_capacity(consume * 2));
        buf.extend_from_slice(&available[..consume]);
        total += consume;
        reader.consume(consume);
        if found_nl {
            break;
        }
    }

    if let Some(raw) = overflow_buf {
        let s = std::str::from_utf8(&raw).map_err(|e| FormatError::Csv {
            line: line_no,
            message: format!("invalid UTF-8: {e}"),
        })?;
        out.push_str(s);
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4180_quoting_multiline_and_formula_injection_sanitization() {
        let mut export = LibraryExport::new(ExportSource::new(ProviderKind::Spotify, "test"));
        let mut pl = TransferPlaylist::new("=HYPERLINK(\"http://evil\")");
        pl.tracks.push(
            TransferTrack::new(
                "+CMD|' /C calc'!A0, \"Quoted\"\nLine2",
                vec!["-Artist".into(), "@Feature".into()],
            )
            .with_album("\tTabAlbum")
            .with_duration_ms(195_000)
            .with_isrc("USRC17607839")
            .with_provider_ref(ProviderTrackRef::new(ProviderKind::Spotify, "4uLU6hMCjMI75M1A2tKUQC"))
            .with_occurrence_index(0),
        );
        export.playlists.push(pl);

        let mut buf = Vec::new();
        let rows = write_csv(&mut buf, &export, &CsvExportOptions::default()).unwrap();
        assert_eq!(rows, 1);

        let csv_str = String::from_utf8(buf.clone()).unwrap();
        assert!(csv_str.starts_with(CSV_HEADER));
        // Every formula trigger character MUST be safely prefixed with '\''!
        assert!(csv_str.contains("\"'=HYPERLINK"));
        assert!(csv_str.contains("\"'+CMD"));
        assert!(csv_str.contains("'-Artist; @Feature"));
        assert!(csv_str.contains("'\tTabAlbum"));

        // Verify RFC 4180 streaming parser cleanly handles embedded quotes and newlines
        let parsed = read_csv(buf.as_slice(), &CsvLimits::default()).unwrap();
        assert_eq!(parsed.playlists.len(), 1);
        assert_eq!(parsed.playlists[0].tracks.len(), 1);
        assert!(parsed.playlists[0].tracks[0].title.contains("\"Quoted\"\nLine2"));
        assert_eq!(parsed.playlists[0].tracks[0].duration_ms, Some(195_000));
        assert_eq!(
            parsed.playlists[0].tracks[0]
                .provider_ref
                .as_ref()
                .unwrap()
                .id,
            "4uLU6hMCjMI75M1A2tKUQC"
        );
    }

    #[test]
    fn enforces_csv_line_length_bound() {
        let huge = format!("{CSV_HEADER}\nPl,0,{},Art,,1000,,,\n", "A".repeat(1024));
        let err = read_csv(
            huge.as_bytes(),
            &CsvLimits {
                max_line_bytes: 256,
                max_rows: 100,
            },
        )
        .unwrap_err();
        assert!(matches!(
            err,
            FormatError::LineTooLong {
                line: 2,
                max_bytes: 256
            }
        ));
    }

    #[test]
    fn neutralizes_leading_newline_and_fullwidth_formula_triggers() {
        // Direct cell sanitization checks for leading LF and Unicode full-width formula triggers.
        assert_eq!(sanitize_csv_cell("\n=1+1").as_ref(), "'\n=1+1");
        assert_eq!(
            sanitize_csv_cell("\u{FF1D}HYPERLINK(\"https://evil.example\")").as_ref(),
            "'\u{FF1D}HYPERLINK(\"https://evil.example\")"
        );
        assert_eq!(sanitize_csv_cell("\u{FF0B}1+1").as_ref(), "'\u{FF0B}1+1");
        assert_eq!(sanitize_csv_cell("\u{FF0D}2+3").as_ref(), "'\u{FF0D}2+3");
        assert_eq!(
            sanitize_csv_cell("\u{FF20}SUM(A1:A2)").as_ref(),
            "'\u{FF20}SUM(A1:A2)"
        );

        // Safe non-trigger values stay borrowed and unaltered.
        assert!(matches!(
            sanitize_csv_cell("Alpine Echoes"),
            Cow::Borrowed("Alpine Echoes")
        ));
        assert!(matches!(
            sanitize_csv_cell("日本語トラック"),
            Cow::Borrowed("日本語トラック")
        ));
        assert!(matches!(sanitize_csv_cell(""), Cow::Borrowed("")));

        // Full write_csv -> read_csv verification with leading '\n' and all 4 full-width triggers.
        let mut export = LibraryExport::new(ExportSource::new(ProviderKind::CsvFile, "test"));
        let mut pl = TransferPlaylist::new("\u{FF1D}SUM(1,2)");
        pl.tracks.push(
            TransferTrack::new("\n=CMD|' /C calc'!A0", vec!["\u{FF0B}Artist".into()])
                .with_album("\u{FF0D}Album")
                .with_isrc("\u{FF20}ISRC")
                .with_occurrence_index(0),
        );
        export.playlists.push(pl);

        let mut buf = Vec::new();
        let rows = write_csv(&mut buf, &export, &CsvExportOptions::default()).unwrap();
        assert_eq!(rows, 1);

        let csv_str = String::from_utf8(buf.clone()).unwrap();
        assert!(csv_str.contains("'\u{FF1D}SUM(1,2)"));
        assert!(csv_str.contains("\"'\n=CMD|' /C calc'!A0\""));
        assert!(csv_str.contains("'\u{FF0B}Artist"));
        assert!(csv_str.contains("'\u{FF0D}Album"));
        assert!(csv_str.contains("'\u{FF20}ISRC"));

        let parsed = read_csv(buf.as_slice(), &CsvLimits::default()).unwrap();
        assert_eq!(parsed.playlists.len(), 1);
        assert_eq!(parsed.playlists[0].name, "'\u{FF1D}SUM(1,2)");
        assert_eq!(parsed.playlists[0].tracks[0].title, "'\n=CMD|' /C calc'!A0");
        assert_eq!(
            parsed.playlists[0].tracks[0].artists,
            vec!["'\u{FF0B}Artist"]
        );
        assert_eq!(
            parsed.playlists[0].tracks[0].album.as_deref(),
            Some("'\u{FF0D}Album")
        );
        assert_eq!(
            parsed.playlists[0].tracks[0].isrc.as_deref(),
            Some("'\u{FF20}ISRC")
        );
    }
}
