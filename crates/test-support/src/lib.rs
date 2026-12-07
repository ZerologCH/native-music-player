//! Shared test infrastructure for ZeroLog Native Music Player (`nmp-test-support`).
//!
//! Provides:
//! - Deterministic MIT-clean track & playlist fixture generation ([`fixtures`])
//! - Pure-math 16-bit PCM RIFF/WAVE audio file generation ([`wav_gen`])
//! - Async Tokio fault-injection HTTP/1.1 mock server ([`mock_http`])

pub mod fixtures;
pub mod mock_http;
pub mod wav_gen;

pub use fixtures::{generate_deterministic_playlists, generate_deterministic_tracks};
pub use mock_http::{MockHttpServer, RecordedRequest, ScriptedResponse};
pub use wav_gen::{
    generate_sine_wav_bytes, write_fixture_library, FIXTURE_PLAYLIST_FILENAME, WAV_HEADER_SIZE,
};

/// Error type for test-support helper operations.
#[derive(Debug, thiserror::Error)]
pub enum TestSupportError {
    #[error("I/O error in test support: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error in test support: {0}")]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::time::{Instant, SystemTime, UNIX_EPOCH};

    use nmp_core::{AccountId, ProviderId};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    use super::*;

    struct TempDirGuard(PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn unique_temp_dir(label: &str) -> TempDirGuard {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nmp-test-support-{label}-{}-{nanos}",
            std::process::id()
        ));
        TempDirGuard(dir)
    }

    fn le_u16(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn le_u32(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    async fn raw_http_get(addr: SocketAddr, path: &str) -> Vec<u8> {
        let mut stream = TcpStream::connect(addr)
            .await
            .expect("connect to mock server");
        let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream
            .write_all(req.as_bytes())
            .await
            .expect("write HTTP request");
        stream.flush().await.expect("flush HTTP request");

        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .expect("read HTTP response");
        response
    }

    fn split_http_response(raw: &[u8]) -> (String, &[u8]) {
        let pos = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .expect("response must contain header/body delimiter");
        let headers = String::from_utf8_lossy(&raw[..pos]).into_owned();
        let body = &raw[pos + 4..];
        (headers, body)
    }

    #[test]
    fn wav_header_and_pcm_payload_are_valid() {
        let sample_rate: u32 = 44_100;
        let channels: u16 = 2;
        let duration_ms: u32 = 100;
        let wav = generate_sine_wav_bytes(440.0, sample_rate, channels, duration_ms);

        let expected_frames = (sample_rate as usize * duration_ms as usize) / 1_000;
        let expected_block_align = channels * 2;
        let expected_data_size = (expected_frames * usize::from(expected_block_align)) as u32;

        assert_eq!(wav.len(), WAV_HEADER_SIZE + expected_data_size as usize);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(le_u32(&wav, 4), 36 + expected_data_size);
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(le_u32(&wav, 16), 16); // PCM fmt chunk size
        assert_eq!(le_u16(&wav, 20), 1); // AudioFormat = 1 (PCM)
        assert_eq!(le_u16(&wav, 22), channels);
        assert_eq!(le_u32(&wav, 24), sample_rate);
        assert_eq!(
            le_u32(&wav, 28),
            sample_rate * u32::from(expected_block_align)
        );
        assert_eq!(le_u16(&wav, 32), expected_block_align);
        assert_eq!(le_u16(&wav, 34), 16); // BitsPerSample
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(le_u32(&wav, 40), expected_data_size);

        // Verify audible non-zero samples and identical L/R stereo channels.
        let mut max_abs: i32 = 0;
        for frame in wav[WAV_HEADER_SIZE..].chunks_exact(4) {
            let left = i16::from_le_bytes([frame[0], frame[1]]);
            let right = i16::from_le_bytes([frame[2], frame[3]]);
            assert_eq!(left, right);
            max_abs = max_abs.max(i32::from(left).abs());
        }
        assert!(max_abs > 10_000, "sine wave should have audible amplitude");

        // Zero-duration edge case should produce a valid 44-byte header.
        let empty_wav = generate_sine_wav_bytes(440.0, 48_000, 1, 0);
        assert_eq!(empty_wav.len(), WAV_HEADER_SIZE);
        assert_eq!(le_u32(&empty_wav, 4), 36);
        assert_eq!(le_u32(&empty_wav, 40), 0);
    }

    #[test]
    fn write_fixture_library_creates_wavs_and_m3u8() {
        let tmp = unique_temp_dir("wav-lib");
        let paths = write_fixture_library(&tmp.0, 4).expect("write fixture library");
        assert_eq!(paths.len(), 4);

        for path in &paths {
            let bytes = std::fs::read(path).expect("read generated wav");
            assert!(bytes.len() > WAV_HEADER_SIZE);
            assert_eq!(&bytes[0..4], b"RIFF");
            assert_eq!(&bytes[8..12], b"WAVE");
        }

        let playlist_path = tmp.0.join(FIXTURE_PLAYLIST_FILENAME);
        let playlist_text = std::fs::read_to_string(playlist_path).expect("read playlist.m3u8");
        assert!(playlist_text.starts_with("#EXTM3U\n"));
        assert!(playlist_text.contains("track_0001.wav"));
        assert!(playlist_text.contains("track_0004.wav"));
    }

    #[test]
    fn ten_thousand_track_fixture_is_deterministic_and_varied() {
        let account = AccountId::local_default();
        let tracks_a = generate_deterministic_tracks(ProviderId::Local, &account, 10_000);
        let tracks_b = generate_deterministic_tracks(ProviderId::Local, &account, 10_000);

        assert_eq!(tracks_a.len(), 10_000);
        assert_eq!(tracks_a, tracks_b);

        let mut codecs = HashSet::new();
        let mut sample_rates = HashSet::new();
        let mut opaque_ids = HashSet::with_capacity(tracks_a.len());
        for track in &tracks_a {
            assert_eq!(track.id.provider, ProviderId::Local);
            assert_eq!(track.id.account_scope, account);
            assert!(opaque_ids.insert(track.id.opaque_id.as_str()));
            if let Some(codec) = track.codec.as_deref() {
                codecs.insert(codec);
            }
            if let Some(sr) = track.sample_rate_hz {
                sample_rates.insert(sr);
            }
        }
        assert_eq!(opaque_ids.len(), 10_000);
        assert!(codecs.contains("FLAC"));
        assert!(codecs.contains("MP3"));
        assert!(codecs.contains("Opus"));
        assert!(codecs.contains("WAV"));
        assert!(sample_rates.contains(&44_100));
        assert!(sample_rates.contains(&48_000));
        assert!(sample_rates.contains(&96_000));

        // Different provider scopes produce distinct track sets.
        let subsonic_tracks =
            generate_deterministic_tracks(ProviderId::Subsonic, &AccountId("u1".into()), 16);
        assert_ne!(tracks_a[0].id, subsonic_tracks[0].id);
        assert!(subsonic_tracks[0].external_url.is_some());

        // Playlists derived from tracks are deterministic and consistent.
        let playlists_a = generate_deterministic_playlists(ProviderId::Local, &account, &tracks_a);
        let playlists_b = generate_deterministic_playlists(ProviderId::Local, &account, &tracks_a);
        assert!(!playlists_a.is_empty());
        assert_eq!(playlists_a, playlists_b);
        for pl in &playlists_a {
            assert_eq!(pl.track_count as usize, pl.tracks.len());
            assert!(!pl.tracks.is_empty());
        }
    }

    #[tokio::test]
    async fn mock_http_server_handles_fault_injection_and_tracks_requests() {
        let wav_payload = generate_sine_wav_bytes(440.0, 44_100, 1, 20);
        let server = MockHttpServer::start_with_responses([
            ScriptedResponse::TooManyRequests {
                retry_after_secs: 7,
            },
            ScriptedResponse::Unauthorized,
            ScriptedResponse::InternalServerError,
            ScriptedResponse::OkJson(r#"{"status":"ok","items":[1,2,3]}"#.to_string()),
            ScriptedResponse::Forbidden,
            ScriptedResponse::ServiceUnavailable,
            ScriptedResponse::MalformedJson,
            ScriptedResponse::ok_audio_wav(wav_payload.clone()),
            ScriptedResponse::SlowResponse { delay_ms: 25 },
            ScriptedResponse::DropConnectionMidBody,
        ])
        .await
        .expect("start mock http server");

        let addr = server.addr();

        // 1. 429 Too Many Requests with Retry-After
        let raw_429 = raw_http_get(addr, "/api/rate-limit").await;
        let (h_429, _) = split_http_response(&raw_429);
        assert!(h_429.starts_with("HTTP/1.1 429 Too Many Requests"));
        assert!(h_429.contains("Retry-After: 7"));

        // 2. 401 Unauthorized
        let raw_401 = raw_http_get(addr, "/api/auth").await;
        let (h_401, _) = split_http_response(&raw_401);
        assert!(h_401.starts_with("HTTP/1.1 401 Unauthorized"));

        // 3. 500 Internal Server Error
        let raw_500 = raw_http_get(addr, "/api/boom").await;
        let (h_500, _) = split_http_response(&raw_500);
        assert!(h_500.starts_with("HTTP/1.1 500 Internal Server Error"));

        // 4. 200 OK JSON
        let raw_200 = raw_http_get(addr, "/api/tracks?limit=3").await;
        let (h_200, b_200) = split_http_response(&raw_200);
        assert!(h_200.starts_with("HTTP/1.1 200 OK"));
        let parsed: serde_json::Value =
            serde_json::from_slice(b_200).expect("valid JSON from 200 OK");
        assert_eq!(parsed["status"], "ok");

        // 5. 403 Forbidden
        let raw_403 = raw_http_get(addr, "/api/forbidden").await;
        let (h_403, _) = split_http_response(&raw_403);
        assert!(h_403.starts_with("HTTP/1.1 403 Forbidden"));

        // 6. 503 Service Unavailable
        let raw_503 = raw_http_get(addr, "/api/unavailable").await;
        let (h_503, _) = split_http_response(&raw_503);
        assert!(h_503.starts_with("HTTP/1.1 503 Service Unavailable"));

        // 7. MalformedJson
        let raw_bad = raw_http_get(addr, "/api/malformed").await;
        let (h_bad, b_bad) = split_http_response(&raw_bad);
        assert!(h_bad.starts_with("HTTP/1.1 200 OK"));
        assert!(serde_json::from_slice::<serde_json::Value>(b_bad).is_err());

        // 8. 200 OK audio bytes
        let raw_wav = raw_http_get(addr, "/stream/tone.wav").await;
        let (h_wav, b_wav) = split_http_response(&raw_wav);
        assert!(h_wav.starts_with("HTTP/1.1 200 OK"));
        assert!(h_wav.contains("Content-Type: audio/wav"));
        assert_eq!(b_wav, wav_payload.as_slice());

        // 9. SlowResponse
        let started = Instant::now();
        let raw_slow = raw_http_get(addr, "/api/slow").await;
        let elapsed = started.elapsed();
        let (h_slow, _) = split_http_response(&raw_slow);
        assert!(h_slow.starts_with("HTTP/1.1 200 OK"));
        assert!(elapsed.as_millis() >= 20);

        // 10. DropConnectionMidBody
        let raw_drop = raw_http_get(addr, "/stream/drop").await;
        let (h_drop, b_drop) = split_http_response(&raw_drop);
        assert!(h_drop.starts_with("HTTP/1.1 200 OK"));
        assert!(b_drop.len() < 4096);

        assert_eq!(server.request_count(), 10);
        assert_eq!(
            server.recorded_paths(),
            vec![
                "/api/rate-limit",
                "/api/auth",
                "/api/boom",
                "/api/tracks?limit=3",
                "/api/forbidden",
                "/api/unavailable",
                "/api/malformed",
                "/stream/tone.wav",
                "/api/slow",
                "/stream/drop",
            ]
        );
    }
}
