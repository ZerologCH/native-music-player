//! Lossless, versioned, streaming JSON reader and writer for [`LibraryExport`]
//! with strict size limits, nesting depth guards, zero-secret checks, and
//! forward-compatible unknown-field tolerance.

use std::fmt::Write as _;
use std::io::{BufWriter, Read, Write};

use transfer_core::{LibraryExport, ProviderTrackRef, TransferAlbum, TransferPlaylist, TransferTrack};

use crate::error::FormatError;

/// Safety limits enforced while reading JSON transfer exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonFormatLimits {
    /// Maximum raw JSON byte size allowed (default 128 MiB).
    pub max_bytes: u64,
    /// Maximum `{`/`[` JSON nesting depth allowed (default 32).
    pub max_nesting_depth: usize,
}

impl Default for JsonFormatLimits {
    fn default() -> Self {
        Self {
            max_bytes: 128 * 1024 * 1024,
            max_nesting_depth: 32,
        }
    }
}

/// Validates and streams a [`LibraryExport`] as canonical UTF-8 JSON.
pub fn write_json<W: Write>(
    writer: W,
    export: &LibraryExport,
    pretty: bool,
) -> Result<(), FormatError> {
    export.validate()?;
    let mut buf = BufWriter::with_capacity(64 * 1024, writer);
    if pretty {
        serde_json::to_writer_pretty(&mut buf, export)?;
    } else {
        stream_compact_export(&mut buf, export)?;
    }
    buf.flush()?;
    Ok(())
}

fn stream_compact_export<W: Write>(out: &mut W, export: &LibraryExport) -> Result<(), FormatError> {
    let mut num = String::with_capacity(24);
    out.write_all(b"{\"schema_version\":")?;
    write_json_str(out, &export.schema_version)?;
    out.write_all(b",\"exported_at\":")?;
    write_json_str(out, &export.exported_at)?;
    out.write_all(b",\"source\":")?;
    serde_json::to_writer(&mut *out, &export.source)?;

    out.write_all(b",\"playlists\":[")?;
    for (i, pl) in export.playlists.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_playlist_json(out, pl, &mut num)?;
    }

    out.write_all(b"],\"liked_tracks\":[")?;
    for (i, tr) in export.liked_tracks.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_track_json(out, tr, &mut num)?;
    }

    out.write_all(b"],\"albums\":[")?;
    for (i, al) in export.albums.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_album_json(out, al, &mut num)?;
    }

    out.write_all(b"]}")?;
    Ok(())
}

fn write_playlist_json<W: Write>(
    out: &mut W,
    pl: &TransferPlaylist,
    num: &mut String,
) -> Result<(), FormatError> {
    out.write_all(b"{")?;
    let mut first = true;
    if let Some(id) = &pl.id {
        out.write_all(b"\"id\":")?;
        write_json_str(out, id)?;
        first = false;
    }
    if !first {
        out.write_all(b",")?;
    }
    out.write_all(b"\"name\":")?;
    write_json_str(out, &pl.name)?;
    if let Some(desc) = &pl.description {
        out.write_all(b",\"description\":")?;
        write_json_str(out, desc)?;
    }
    if let Some(is_pub) = pl.is_public {
        out.write_all(if is_pub {
            b",\"is_public\":true"
        } else {
            b",\"is_public\":false"
        })?;
    }
    if let Some(pref) = &pl.provider_ref {
        out.write_all(b",\"provider_ref\":")?;
        write_provider_ref_json(out, pref)?;
    }
    out.write_all(b",\"tracks\":[")?;
    for (i, tr) in pl.tracks.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_track_json(out, tr, num)?;
    }
    out.write_all(b"]}")?;
    Ok(())
}

fn write_track_json<W: Write>(
    out: &mut W,
    tr: &TransferTrack,
    num: &mut String,
) -> Result<(), FormatError> {
    out.write_all(b"{\"title\":")?;
    write_json_str(out, &tr.title)?;
    out.write_all(b",\"artists\":[")?;
    for (i, a) in tr.artists.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_json_str(out, a)?;
    }
    out.write_all(b"]")?;
    if let Some(album) = &tr.album {
        out.write_all(b",\"album\":")?;
        write_json_str(out, album)?;
    }
    if let Some(dur) = tr.duration_ms {
        out.write_all(b",\"duration_ms\":")?;
        num.clear();
        let _ = write!(num, "{dur}");
        out.write_all(num.as_bytes())?;
    }
    if let Some(isrc) = &tr.isrc {
        out.write_all(b",\"isrc\":")?;
        write_json_str(out, isrc)?;
    }
    if let Some(pref) = &tr.provider_ref {
        out.write_all(b",\"provider_ref\":")?;
        write_provider_ref_json(out, pref)?;
    }
    out.write_all(b",\"occurrence_index\":")?;
    num.clear();
    let _ = write!(num, "{}", tr.occurrence_index);
    out.write_all(num.as_bytes())?;
    out.write_all(b"}")?;
    Ok(())
}

fn write_album_json<W: Write>(
    out: &mut W,
    al: &TransferAlbum,
    num: &mut String,
) -> Result<(), FormatError> {
    out.write_all(b"{\"title\":")?;
    write_json_str(out, &al.title)?;
    out.write_all(b",\"artists\":[")?;
    for (i, a) in al.artists.iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        write_json_str(out, a)?;
    }
    out.write_all(b"]")?;
    if let Some(year) = al.release_year {
        out.write_all(b",\"release_year\":")?;
        num.clear();
        let _ = write!(num, "{year}");
        out.write_all(num.as_bytes())?;
    }
    if let Some(upc) = &al.upc {
        out.write_all(b",\"upc\":")?;
        write_json_str(out, upc)?;
    }
    if let Some(pref) = &al.provider_ref {
        out.write_all(b",\"provider_ref\":")?;
        write_provider_ref_json(out, pref)?;
    }
    out.write_all(b"}")?;
    Ok(())
}

fn write_provider_ref_json<W: Write>(out: &mut W, pref: &ProviderTrackRef) -> Result<(), FormatError> {
    out.write_all(b"{\"provider\":")?;
    match &pref.provider {
        transfer_core::ProviderKind::Custom(name) => {
            out.write_all(b"{\"custom\":")?;
            write_json_str(out, name)?;
            out.write_all(b"}")?;
        }
        built_in => {
            write_json_str(out, built_in.as_str())?;
        }
    }
    out.write_all(b",\"id\":")?;
    write_json_str(out, &pref.id)?;
    if let Some(uri) = &pref.uri {
        out.write_all(b",\"uri\":")?;
        write_json_str(out, uri)?;
    }
    if let Some(url) = &pref.canonical_url {
        out.write_all(b",\"canonical_url\":")?;
        write_json_str(out, url)?;
    }
    out.write_all(b"}")?;
    Ok(())
}

fn write_json_str<W: Write>(out: &mut W, s: &str) -> Result<(), FormatError> {
    out.write_all(b"\"")?;
    let bytes = s.as_bytes();
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        let esc: Option<&[u8]> = match b {
            b'"' => Some(b"\\\""),
            b'\\' => Some(b"\\\\"),
            b'\n' => Some(b"\\n"),
            b'\r' => Some(b"\\r"),
            b'\t' => Some(b"\\t"),
            0x08 => Some(b"\\b"),
            0x0c => Some(b"\\f"),
            0x00..=0x1f => None,
            _ => continue,
        };
        if start < i {
            out.write_all(&bytes[start..i])?;
        }
        if let Some(seq) = esc {
            out.write_all(seq)?;
        } else {
            let mut hex = [b'\\', b'u', b'0', b'0', 0, 0];
            const HEX: &[u8; 16] = b"0123456789abcdef";
            hex[4] = HEX[(b >> 4) as usize];
            hex[5] = HEX[(b & 0x0f) as usize];
            out.write_all(&hex)?;
        }
        start = i + 1;
    }
    if start < bytes.len() {
        out.write_all(&bytes[start..])?;
    }
    out.write_all(b"\"")?;
    Ok(())
}

/// Reads and validates a [`LibraryExport`] from a stream, enforcing byte size and
/// JSON nesting depth guards while remaining forward-compatible with unknown fields.
pub fn read_json<R: Read>(
    reader: R,
    limits: &JsonFormatLimits,
) -> Result<LibraryExport, FormatError> {
    let mut limited = reader.take(limits.max_bytes.saturating_add(1));
    let mut raw = Vec::new();
    limited.read_to_end(&mut raw)?;

    if (raw.len() as u64) > limits.max_bytes {
        return Err(FormatError::SizeLimitExceeded {
            max_bytes: limits.max_bytes,
        });
    }

    verify_json_nesting_depth(&raw, limits.max_nesting_depth)?;

    let export: LibraryExport = serde_json::from_slice(&raw)?;
    export.validate()?;
    Ok(export)
}

/// Single-pass byte-level JSON nesting depth guard that correctly ignores `{`, `}`, `[`, `]`
/// inside quoted string literals and escaped sequences.
pub fn verify_json_nesting_depth(bytes: &[u8], max_depth: usize) -> Result<(), FormatError> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    return Err(FormatError::NestingLimitExceeded { max_depth });
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use transfer_core::{ExportSource, ProviderKind, TransferPlaylist, TransferTrack};

    #[test]
    fn lossless_roundtrip_and_forward_compatibility() {
        let mut export = LibraryExport::new(ExportSource::new(ProviderKind::Spotify, "api"));
        let mut pl = TransferPlaylist::new("Chill");
        pl.tracks.push(
            TransferTrack::new("Nightcall", vec!["Kavinsky".into()])
                .with_album("OutRun")
                .with_duration_ms(258_000)
                .with_isrc("FR8R91000010")
                .with_occurrence_index(0),
        );
        export.playlists.push(pl);

        let mut buf = Vec::new();
        write_json(&mut buf, &export, false).unwrap();
        let decoded = read_json(buf.as_slice(), &JsonFormatLimits::default()).unwrap();
        assert_eq!(decoded, export);

        // Forward-compatible extra fields in minor schema version 1.5
        let future_json = br#"{
            "schema_version": "1.5",
            "exported_at": "2026-03-01T00:00:00Z",
            "source": { "provider": "spotify", "export_method": "api", "extra_meta": 123 },
            "playlists": [],
            "liked_tracks": [],
            "albums": [],
            "new_extension_block": ["a", "b"]
        }"#;
        let parsed = read_json(&future_json[..], &JsonFormatLimits::default()).unwrap();
        assert_eq!(parsed.schema_version, "1.5");
    }

    #[test]
    fn enforces_size_and_nesting_guards() {
        let deep = format!("{}{}", "[".repeat(40), "]".repeat(40));
        let err = read_json(
            deep.as_bytes(),
            &JsonFormatLimits {
                max_bytes: 1024,
                max_nesting_depth: 16,
            },
        )
        .unwrap_err();
        assert!(matches!(
            err,
            FormatError::NestingLimitExceeded { max_depth: 16 }
        ));

        let big = " ".repeat(2048);
        let err2 = read_json(
            big.as_bytes(),
            &JsonFormatLimits {
                max_bytes: 512,
                max_nesting_depth: 16,
            },
        )
        .unwrap_err();
        assert!(matches!(
            err2,
            FormatError::SizeLimitExceeded { max_bytes: 512 }
        ));
    }
}
