//! Synthetic MIT-licensed 16-bit PCM RIFF/WAVE audio generator and fixture library writer.
//!
//! Produces real, standards-compliant WAV files in memory or on disk using pure
//! trigonometry so decoder, EQ, ReplayGain, gapless playback, and local library
//! scanner tests run against genuine decodable audio without any copyrighted media.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Standard canonical PCM RIFF/WAVE header length in bytes.
pub const WAV_HEADER_SIZE: usize = 44;

/// Filename of the `.m3u8` playlist written by [`write_fixture_library`].
pub const FIXTURE_PLAYLIST_FILENAME: &str = "playlist.m3u8";

/// Musical scale frequencies (Hz) cycled across fixture library tracks.
const SCALE_FREQUENCIES_HZ: &[f32] = &[
    261.63, // C4
    293.66, // D4
    329.63, // E4
    349.23, // F4
    392.00, // G4
    440.00, // A4
    493.88, // B4
    523.25, // C5
];

/// Generates a complete, playable 16-bit signed linear PCM RIFF/WAVE file in memory
/// containing a pure sine wave at `freq_hz`.
///
/// The amplitude is scaled to `-6 dBFS` (`0.5 * i16::MAX`) to leave clean headroom
/// for EQ and ReplayGain processing tests without clipping.
///
/// # Edge cases
/// - If `channels == 0`, defaults to `1` (mono).
/// - If `sample_rate == 0`, defaults to `44_100` Hz.
/// - If `freq_hz` is non-finite, generates silence (`0.0` Hz).
/// - If `duration_ms == 0`, returns a valid 44-byte WAV header with zero sample frames.
pub fn generate_sine_wav_bytes(
    freq_hz: f32,
    sample_rate: u32,
    channels: u16,
    duration_ms: u32,
) -> Vec<u8> {
    const BITS_PER_SAMPLE: u16 = 16;
    const BYTES_PER_SAMPLE: u16 = BITS_PER_SAMPLE / 8;
    const PCM_AUDIO_FORMAT: u16 = 1;
    const FMT_CHUNK_SIZE: u32 = 16;
    // -6 dBFS headroom so downstream DSP/EQ boost tests do not immediately clip.
    let amplitude: f64 = 0.5 * f64::from(i16::MAX);

    let channels = channels.max(1);
    let sample_rate = if sample_rate == 0 {
        44_100
    } else {
        sample_rate
    };
    let freq = if freq_hz.is_finite() {
        f64::from(freq_hz)
    } else {
        0.0
    };

    let block_align: u16 = channels.saturating_mul(BYTES_PER_SAMPLE);
    let byte_rate: u32 = sample_rate.saturating_mul(u32::from(block_align));

    let total_frames_u64 = (u64::from(sample_rate) * u64::from(duration_ms)) / 1_000;
    let max_frames_for_riff = u64::from(u32::MAX - 36) / u64::from(block_align.max(1));
    let total_frames = total_frames_u64.min(max_frames_for_riff) as usize;

    let data_size: u32 = (total_frames as u64 * u64::from(block_align)) as u32;
    let riff_chunk_size: u32 = 36 + data_size;

    let mut out = Vec::with_capacity(WAV_HEADER_SIZE + data_size as usize);

    // RIFF header (12 bytes)
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_chunk_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");

    // fmt sub-chunk (24 bytes)
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&FMT_CHUNK_SIZE.to_le_bytes());
    out.extend_from_slice(&PCM_AUDIO_FORMAT.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());

    // data sub-chunk header (8 bytes)
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());

    // Interleaved 16-bit signed little-endian PCM samples
    let angular_freq = 2.0 * std::f64::consts::PI * freq / f64::from(sample_rate);
    for frame in 0..total_frames {
        let sample_f64 = (angular_freq * frame as f64).sin() * amplitude;
        let sample_i16 = sample_f64
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        let sample_bytes = sample_i16.to_le_bytes();
        for _ in 0..channels {
            out.extend_from_slice(&sample_bytes);
        }
    }

    out
}

/// Writes `track_count` decodable stereo `.wav` files and a valid UTF-8 `.m3u8`
/// playlist ([`FIXTURE_PLAYLIST_FILENAME`]) into `dir`.
///
/// Creates `dir` (including missing parent directories) if it does not already exist.
/// Returns the paths to the written `.wav` files in deterministic order.
pub fn write_fixture_library(dir: &Path, track_count: usize) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(dir)?;

    let mut written_paths = Vec::with_capacity(track_count);
    let mut playlist_contents = String::from("#EXTM3U\n");

    for idx in 0..track_count {
        let filename = format!("track_{:04}.wav", idx + 1);
        let file_path = dir.join(&filename);
        let freq_hz = SCALE_FREQUENCIES_HZ[idx % SCALE_FREQUENCIES_HZ.len()];
        let sample_rate = if idx % 2 == 0 { 44_100 } else { 48_000 };
        let duration_ms = 250;

        let wav_bytes = generate_sine_wav_bytes(freq_hz, sample_rate, 2, duration_ms);
        fs::write(&file_path, wav_bytes)?;

        let _ = writeln!(
            playlist_contents,
            "#EXTINF:1,Synthetic Tone {:04} ({:.0} Hz)\n{}",
            idx + 1,
            freq_hz,
            filename
        );

        written_paths.push(file_path);
    }

    let playlist_path = dir.join(FIXTURE_PLAYLIST_FILENAME);
    fs::write(playlist_path, playlist_contents.as_bytes())?;

    Ok(written_paths)
}
