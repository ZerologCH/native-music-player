//! `transfer-formats`: streaming JSON, RFC 4180 CSV, M3U/M3U8, hardened Google Takeout
//! archive/directory parser, atomic file writer, and vetted AES-256-GCM export encryption.

pub mod atomic;
pub mod csv_fmt;
pub mod error;
pub mod json_fmt;
pub mod m3u_fmt;
pub mod takeout;

pub use atomic::{
    atomic_write_file, atomic_write_with, decrypt_export_bytes, encrypt_export_bytes,
    encrypt_export_bytes_with_iterations, AtomicWriteOptions, EncryptedExportEnvelope,
    DEFAULT_PBKDF2_ITERATIONS, ENCRYPTED_EXPORT_FORMAT_V1, MIN_PBKDF2_ITERATIONS,
};
pub use csv_fmt::{
    read_csv, sanitize_csv_cell, write_csv, CsvExportOptions, CsvLimits, CSV_HEADER,
};
pub use error::FormatError;
pub use json_fmt::{read_json, verify_json_nesting_depth, write_json, JsonFormatLimits};
pub use m3u_fmt::{
    read_m3u, validate_m3u_location, write_m3u, M3uExportReport, M3uImportReport, M3uLimits,
    M3U_LOSSINESS_WARNING,
};
pub use takeout::{
    parse_takeout_directory, parse_takeout_json, parse_takeout_playlist_csv,
    parse_takeout_playlists_index_csv, parse_takeout_zip, validate_archive_entry_path,
    TakeoutLimits, TakeoutPlaylistMeta, TakeoutReport,
};

#[cfg(test)]
mod perf_tests {
    use std::time::Instant;

    use transfer_core::{
        ExportSource, LibraryExport, ProviderKind, ProviderTrackRef, TransferPlaylist,
        TransferTrack,
    };

    use crate::{
        read_csv, read_json, read_m3u, write_csv, write_json, write_m3u, CsvExportOptions,
        CsvLimits, JsonFormatLimits, M3uLimits,
    };

    fn build_100k_export() -> LibraryExport {
        const COUNT: usize = 100_000;
        let mut export = LibraryExport::new(ExportSource::new(
            ProviderKind::Spotify,
            "synthetic_100k",
        ));
        let mut tracks = Vec::with_capacity(COUNT);
        for i in 0..COUNT {
            tracks.push(TransferTrack {
                title: format!("Synthetic Track {i}"),
                artists: vec![format!("Artist {}", i % 5_000)],
                album: Some(format!("Album {}", i % 2_000)),
                duration_ms: Some(180_000 + (i as u64 % 180) * 1_000),
                isrc: Some(format!("USZ{:09}", i)),
                provider_ref: Some(
                    ProviderTrackRef::new(ProviderKind::Spotify, format!("4uLU6hMCjMI75M{:08}", i))
                        .with_canonical_url(format!(
                            "https://open.spotify.com/track/4uLU6hMCjMI75M{:08}",
                            i
                        )),
                ),
                occurrence_index: i,
            });
        }
        let mut pl = TransferPlaylist::new("Mega Playlist 100k");
        pl.tracks = tracks;
        export.playlists.push(pl);
        export
    }

    #[test]
    fn streaming_100k_csv_export_and_parse_under_2_seconds() {
        let export = build_100k_export();

        let t0 = Instant::now();
        let mut csv_bytes = Vec::with_capacity(12 * 1024 * 1024);
        let rows = write_csv(&mut csv_bytes, &export, &CsvExportOptions::default()).unwrap();
        let export_elapsed = t0.elapsed();
        assert_eq!(rows, 100_000);

        let t1 = Instant::now();
        let parsed = read_csv(csv_bytes.as_slice(), &CsvLimits::default()).unwrap();
        let parse_elapsed = t1.elapsed();
        assert_eq!(parsed.total_track_count(), 100_000);

        let budget_s = if cfg!(debug_assertions) { 10.0 } else { 2.0 };
        assert!(
            export_elapsed.as_secs_f64() < budget_s,
            "100k CSV export took {:.3}s (budget < {budget_s:.1}s)",
            export_elapsed.as_secs_f64()
        );
        assert!(
            parse_elapsed.as_secs_f64() < budget_s,
            "100k CSV parse took {:.3}s (budget < {budget_s:.1}s)",
            parse_elapsed.as_secs_f64()
        );
    }

    #[test]
    fn streaming_100k_json_and_m3u_export_and_parse_under_2_seconds() {
        let export = build_100k_export();

        // JSON 100k
        let t0 = Instant::now();
        let mut json_bytes = Vec::with_capacity(28 * 1024 * 1024);
        write_json(&mut json_bytes, &export, false).unwrap();
        let json_write = t0.elapsed();

        let t1 = Instant::now();
        let decoded = read_json(json_bytes.as_slice(), &JsonFormatLimits::default()).unwrap();
        let json_read = t1.elapsed();
        assert_eq!(decoded.total_track_count(), 100_000);

        let budget_s = if cfg!(debug_assertions) { 10.0 } else { 2.0 };
        assert!(
            json_write.as_secs_f64() < budget_s,
            "100k JSON export took {:.3}s (budget < {budget_s:.1}s)",
            json_write.as_secs_f64()
        );
        assert!(
            json_read.as_secs_f64() < budget_s,
            "100k JSON parse took {:.3}s (budget < {budget_s:.1}s)",
            json_read.as_secs_f64()
        );

        // M3U 100k
        let t2 = Instant::now();
        let mut m3u_bytes = Vec::with_capacity(12 * 1024 * 1024);
        let report = write_m3u(&mut m3u_bytes, &export).unwrap();
        let m3u_write = t2.elapsed();
        assert_eq!(report.tracks_written, 100_000);

        let t3 = Instant::now();
        let m3u_parsed = read_m3u(m3u_bytes.as_slice(), "Mega", &M3uLimits::default()).unwrap();
        let m3u_read = t3.elapsed();
        assert_eq!(m3u_parsed.export.total_track_count(), 100_000);

        assert!(
            m3u_write.as_secs_f64() < budget_s,
            "100k M3U export took {:.3}s (budget < {budget_s:.1}s)",
            m3u_write.as_secs_f64()
        );
        assert!(
            m3u_read.as_secs_f64() < budget_s,
            "100k M3U parse took {:.3}s (budget < {budget_s:.1}s)",
            m3u_read.as_secs_f64()
        );
    }
}
