//! Symphonia-based audio decoder supporting FLAC, MP3, AAC/MP4, Ogg/Vorbis, and WAV/PCM.

use crate::AudioError;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Cursor;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    CodecType, DecoderOptions, CODEC_TYPE_AAC, CODEC_TYPE_FLAC, CODEC_TYPE_MP3, CODEC_TYPE_NULL,
    CODEC_TYPE_PCM_F32BE, CODEC_TYPE_PCM_F32LE, CODEC_TYPE_PCM_F64BE, CODEC_TYPE_PCM_F64LE,
    CODEC_TYPE_PCM_S16BE, CODEC_TYPE_PCM_S16LE, CODEC_TYPE_PCM_S24BE, CODEC_TYPE_PCM_S24LE,
    CODEC_TYPE_PCM_S32BE, CODEC_TYPE_PCM_S32LE, CODEC_TYPE_PCM_S8, CODEC_TYPE_PCM_U16BE,
    CODEC_TYPE_PCM_U16LE, CODEC_TYPE_PCM_U8, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey};
use symphonia::core::probe::Hint;

/// Supported human-readable codec families compiled into `nmp-audio`.
const SUPPORTED_CODECS: &[&str] = &["FLAC", "MP3", "AAC", "Vorbis/Ogg", "WAV/PCM"];

/// PCM stream format descriptor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AudioFormat {
    pub sample_rate_hz: u32,
    pub channels: u16,
}

impl Default for AudioFormat {
    fn default() -> Self {
        Self {
            sample_rate_hz: 44_100,
            channels: 2,
        }
    }
}

impl AudioFormat {
    /// Creates a validated [`AudioFormat`], returning [`AudioError::InvalidFormat`]
    /// if either sample rate or channel count is zero.
    pub fn new(sample_rate_hz: u32, channels: u16) -> Result<Self, AudioError> {
        if sample_rate_hz == 0 || channels == 0 {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz,
                channels,
            });
        }
        Ok(Self {
            sample_rate_hz,
            channels,
        })
    }

    /// Returns `true` if both `sample_rate_hz` and `channels` are non-zero.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.sample_rate_hz > 0 && self.channels > 0
    }
}

/// Metadata extracted during audio decoding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodedMetadata {
    pub duration_ms: u64,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub codec: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

impl DecodedMetadata {
    /// Returns the [`AudioFormat`] associated with this decoded track.
    #[must_use]
    pub fn format(&self) -> AudioFormat {
        AudioFormat {
            sample_rate_hz: self.sample_rate_hz,
            channels: self.channels,
        }
    }
}

/// Namespace facade for Symphonia-backed audio decoding.
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioDecoder;

impl AudioDecoder {
    /// Decodes an audio file from disk into metadata and interleaved `f32` PCM samples.
    pub fn decode_file(path: &Path) -> Result<(DecodedMetadata, Vec<f32>), AudioError> {
        decode_file(path)
    }

    /// Decodes audio bytes from memory into metadata and interleaved `f32` PCM samples.
    pub fn decode_bytes(
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
    ) -> Result<(DecodedMetadata, Vec<f32>), AudioError> {
        decode_bytes(bytes, hint_ext)
    }

    /// Probes header and tag metadata from disk without decoding PCM audio packets into RAM.
    pub fn probe_file_metadata(path: &Path) -> Result<DecodedMetadata, AudioError> {
        probe_file_metadata(path)
    }

    /// Probes header and tag metadata from in-memory bytes without decoding PCM audio packets.
    pub fn probe_bytes_metadata(
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
    ) -> Result<DecodedMetadata, AudioError> {
        probe_bytes_metadata(bytes, hint_ext)
    }

    /// Returns the list of codec families supported by this decoder.
    #[must_use]
    pub fn supported_codecs() -> &'static [&'static str] {
        supported_codecs()
    }
}

/// Returns the list of codec families supported by the Symphonia decoder.
#[must_use]
pub fn supported_codecs() -> &'static [&'static str] {
    SUPPORTED_CODECS
}

/// Probes container headers and metadata tags of an audio file at `path` WITHOUT
/// decoding PCM audio packets into RAM.
///
/// Designed for scanning 100k+ track libraries in O(1) memory per file.
pub fn probe_file_metadata(path: &Path) -> Result<DecodedMetadata, AudioError> {
    let file = File::open(path)?;
    let hint_ext = path.extension().and_then(|ext| ext.to_str());
    probe_media_source(Box::new(file), hint_ext)
}

/// Probes container headers and metadata tags of in-memory audio `bytes` WITHOUT
/// decoding PCM audio packets into RAM.
pub fn probe_bytes_metadata(
    bytes: Vec<u8>,
    hint_ext: Option<&str>,
) -> Result<DecodedMetadata, AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio input".to_string()));
    }
    let cursor = Cursor::new(bytes);
    probe_media_source(Box::new(cursor), hint_ext)
}

fn probe_media_source(
    source: Box<dyn MediaSource>,
    hint_ext: Option<&str>,
) -> Result<DecodedMetadata, AudioError> {
    let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());

    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        let trimmed = ext.trim().trim_start_matches('.');
        if !trimmed.is_empty() {
            hint.with_extension(trimmed);
        }
    }

    let mut probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut title = None;
    let mut artist = None;
    let mut album = None;

    if let Some(probed_meta) = probed.metadata.get() {
        if let Some(rev) = probed_meta.current() {
            extract_tags(rev, &mut title, &mut artist, &mut album);
        }
    }
    {
        let format_meta = probed.format.metadata();
        if let Some(rev) = format_meta.current() {
            extract_tags(rev, &mut title, &mut artist, &mut album);
        }
    }

    let track = probed
        .format
        .default_track()
        .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .or_else(|| {
            probed
                .format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        })
        .ok_or_else(|| {
            AudioError::UnsupportedFormat("no supported audio track found".to_string())
        })?;

    let codec_params = &track.codec_params;
    let codec_name = codec_display_name(codec_params.codec);
    let sample_rate_hz = codec_params.sample_rate.unwrap_or(0);
    let channels = codec_params.channels.map(|c| c.count() as u16).unwrap_or(0);

    if sample_rate_hz == 0 || channels == 0 {
        return Err(AudioError::InvalidFormat {
            sample_rate_hz,
            channels,
        });
    }

    let duration_ms = codec_params
        .n_frames
        .map(|frames| frames.saturating_mul(1_000) / u64::from(sample_rate_hz))
        .unwrap_or(0);

    Ok(DecodedMetadata {
        duration_ms,
        sample_rate_hz,
        channels,
        codec: codec_name,
        title,
        artist,
        album,
    })
}

/// Decodes an audio file at `path` into [`DecodedMetadata`] and interleaved `f32` PCM samples.
pub fn decode_file(path: &Path) -> Result<(DecodedMetadata, Vec<f32>), AudioError> {
    let file = File::open(path)?;
    let hint_ext = path.extension().and_then(|ext| ext.to_str());
    decode_media_source(Box::new(file), hint_ext)
}

/// Decodes in-memory audio `bytes` with an optional file extension hint (e.g. `"flac"`, `"mp3"`, `"wav"`).
pub fn decode_bytes(
    bytes: Vec<u8>,
    hint_ext: Option<&str>,
) -> Result<(DecodedMetadata, Vec<f32>), AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio input".to_string()));
    }
    let cursor = Cursor::new(bytes);
    decode_media_source(Box::new(cursor), hint_ext)
}

fn decode_media_source(
    source: Box<dyn MediaSource>,
    hint_ext: Option<&str>,
) -> Result<(DecodedMetadata, Vec<f32>), AudioError> {
    let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());

    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        let trimmed = ext.trim().trim_start_matches('.');
        if !trimmed.is_empty() {
            hint.with_extension(trimmed);
        }
    }

    let mut probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut title = None;
    let mut artist = None;
    let mut album = None;

    if let Some(probed_meta) = probed.metadata.get() {
        if let Some(rev) = probed_meta.current() {
            extract_tags(rev, &mut title, &mut artist, &mut album);
        }
    }
    {
        let format_meta = probed.format.metadata();
        if let Some(rev) = format_meta.current() {
            extract_tags(rev, &mut title, &mut artist, &mut album);
        }
    }

    let track = probed
        .format
        .default_track()
        .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .or_else(|| {
            probed
                .format
                .tracks()
                .iter()
                .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        })
        .ok_or_else(|| {
            AudioError::UnsupportedFormat("no supported audio track found".to_string())
        })?;

    let track_id = track.id;
    let codec_params = track.codec_params.clone();
    let codec_name = codec_display_name(codec_params.codec);
    let mut sample_rate_hz = codec_params.sample_rate.unwrap_or(0);
    let mut channels = codec_params.channels.map(|c| c.count() as u16).unwrap_or(0);
    let n_frames_hint = codec_params.n_frames;

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let initial_sample_cap = n_frames_hint
        .and_then(|f| usize::try_from(f).ok())
        .and_then(|f| f.checked_mul(usize::from(channels.max(1))))
        .map(|n| n.min(8 * 1024 * 1024))
        .unwrap_or(0);

    let mut pcm_samples = Vec::with_capacity(initial_sample_cap);
    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut sample_buf_spec: Option<(u32, usize)> = None;
    let mut total_frames: u64 = 0;

    loop {
        let packet = match probed.format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        if packet.track_id() != track_id {
            continue;
        }

        match decoder.decode(&packet) {
            Ok(audio_buf) => {
                let spec = *audio_buf.spec();
                let frame_count = audio_buf.frames();
                if frame_count == 0 {
                    continue;
                }

                let ch_count = spec.channels.count();
                sample_rate_hz = spec.rate;
                channels = ch_count as u16;
                total_frames = total_frames.saturating_add(frame_count as u64);

                let required_samples = frame_count.saturating_mul(ch_count);
                let buf_capacity_frames = (audio_buf.capacity().max(frame_count)) as u64;
                let needs_new_buf = match (&sample_buf, sample_buf_spec) {
                    (Some(buf), Some((rate, ch))) => {
                        rate != spec.rate || ch != ch_count || buf.capacity() < required_samples
                    }
                    _ => true,
                };

                if needs_new_buf {
                    sample_buf = Some(SampleBuffer::<f32>::new(buf_capacity_frames, spec));
                    sample_buf_spec = Some((spec.rate, ch_count));
                }

                if let Some(buf) = &mut sample_buf {
                    buf.copy_interleaved_ref(audio_buf);
                    pcm_samples.extend_from_slice(buf.samples());
                }
            }
            Err(SymphoniaError::DecodeError(msg)) => {
                tracing::warn!(error = msg, "skipping corrupt audio packet during decode");
                continue;
            }
            Err(SymphoniaError::IoError(ref err))
                if err.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        }
    }

    if sample_rate_hz == 0 || channels == 0 {
        return Err(AudioError::InvalidFormat {
            sample_rate_hz,
            channels,
        });
    }

    let effective_frames = if total_frames > 0 {
        total_frames
    } else {
        n_frames_hint.unwrap_or(0)
    };
    let duration_ms = effective_frames.saturating_mul(1000) / u64::from(sample_rate_hz);

    let metadata = DecodedMetadata {
        duration_ms,
        sample_rate_hz,
        channels,
        codec: codec_name,
        title,
        artist,
        album,
    };

    Ok((metadata, pcm_samples))
}

fn extract_tags(
    rev: &MetadataRevision,
    title: &mut Option<String>,
    artist: &mut Option<String>,
    album: &mut Option<String>,
) {
    for tag in rev.tags() {
        match tag.std_key {
            Some(StandardTagKey::TrackTitle) if title.is_none() => {
                let value = tag.value.to_string();
                if !value.trim().is_empty() {
                    *title = Some(value);
                }
            }
            Some(StandardTagKey::Artist) if artist.is_none() => {
                let value = tag.value.to_string();
                if !value.trim().is_empty() {
                    *artist = Some(value);
                }
            }
            Some(StandardTagKey::Album) if album.is_none() => {
                let value = tag.value.to_string();
                if !value.trim().is_empty() {
                    *album = Some(value);
                }
            }
            _ => {}
        }
    }
}

fn codec_display_name(codec: CodecType) -> String {
    match codec {
        CODEC_TYPE_FLAC => "FLAC".to_string(),
        CODEC_TYPE_MP3 => "MP3".to_string(),
        CODEC_TYPE_AAC => "AAC".to_string(),
        CODEC_TYPE_VORBIS => "Vorbis".to_string(),
        CODEC_TYPE_PCM_S8 | CODEC_TYPE_PCM_U8 | CODEC_TYPE_PCM_S16LE | CODEC_TYPE_PCM_S16BE
        | CODEC_TYPE_PCM_U16LE | CODEC_TYPE_PCM_U16BE | CODEC_TYPE_PCM_S24LE
        | CODEC_TYPE_PCM_S24BE | CODEC_TYPE_PCM_S32LE | CODEC_TYPE_PCM_S32BE
        | CODEC_TYPE_PCM_F32LE | CODEC_TYPE_PCM_F32BE | CODEC_TYPE_PCM_F64LE
        | CODEC_TYPE_PCM_F64BE => "PCM".to_string(),
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    /// Builds a valid 16-bit signed PCM RIFF/WAVE file in memory for testing.
    pub fn build_pcm16_wav(sample_rate_hz: u32, channels: u16, interleaved_f32: &[f32]) -> Vec<u8> {
        let bits_per_sample: u16 = 16;
        let block_align = channels * (bits_per_sample / 8);
        let byte_rate = sample_rate_hz * u32::from(block_align);
        let data_size = (interleaved_f32.len() * 2) as u32;
        let riff_chunk_size = 36 + data_size;

        let mut wav = Vec::with_capacity(44 + data_size as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&riff_chunk_size.to_le_bytes());
        wav.extend_from_slice(b"WAVE");

        // fmt subchunk
        wav.extend_from_slice(b"fmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM format
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate_hz.to_le_bytes());
        wav.extend_from_slice(&byte_rate.to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits_per_sample.to_le_bytes());

        // data subchunk
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_size.to_le_bytes());
        for &s in interleaved_f32 {
            let quantized = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            wav.extend_from_slice(&quantized.to_le_bytes());
        }
        wav
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::build_pcm16_wav;
    use super::*;
    use std::io::Write;

    #[test]
    fn supported_codecs_lists_expected_families() {
        assert_eq!(
            supported_codecs(),
            &["FLAC", "MP3", "AAC", "Vorbis/Ogg", "WAV/PCM"]
        );
        assert_eq!(AudioDecoder::supported_codecs(), supported_codecs());
    }

    #[test]
    fn wav_bytes_and_file_symphonia_decode_roundtrip() {
        let sample_rate = 44_100;
        let channels = 2_u16;
        let frames = 4_410; // 100 ms
        let mut input = Vec::with_capacity(frames * usize::from(channels));
        for n in 0..frames {
            let t = n as f32 / sample_rate as f32;
            let left = 0.5 * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
            let right = 0.25 * (2.0 * std::f32::consts::PI * 880.0 * t).sin();
            input.push(left);
            input.push(right);
        }

        let wav_bytes = build_pcm16_wav(sample_rate, channels, &input);

        // 1. Decode from bytes
        let (meta, decoded) =
            decode_bytes(wav_bytes.clone(), Some("wav")).expect("WAV bytes should decode");
        assert_eq!(meta.sample_rate_hz, sample_rate);
        assert_eq!(meta.channels, channels);
        assert_eq!(meta.duration_ms, 100);
        assert_eq!(meta.codec, "PCM");
        assert_eq!(decoded.len(), input.len());
        for (idx, (&orig, &dec)) in input.iter().zip(decoded.iter()).enumerate() {
            assert!(
                (orig - dec).abs() < 1e-3,
                "sample mismatch at {idx}: orig={orig}, dec={dec}"
            );
        }

        // 2. Decode from file on disk
        let mut tmp = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile()
            .expect("create temp wav");
        tmp.write_all(&wav_bytes).expect("write wav bytes");
        tmp.flush().expect("flush temp wav");

        let (file_meta, file_decoded) = decode_file(tmp.path()).expect("WAV file should decode");
        assert_eq!(file_meta, meta);
        assert_eq!(file_decoded, decoded);

        // 3. Header/tag-only probe matches full decode metadata without decoding PCM packets.
        let probed_bytes_meta =
            probe_bytes_metadata(wav_bytes, Some("wav")).expect("WAV bytes should probe");
        assert_eq!(probed_bytes_meta, meta);

        let probed_file_meta =
            probe_file_metadata(tmp.path()).expect("WAV file should probe headers");
        assert_eq!(probed_file_meta, meta);
        assert_eq!(
            AudioDecoder::probe_file_metadata(tmp.path()).expect("facade probe"),
            meta
        );
    }

    #[test]
    fn decode_bytes_rejects_empty_and_corrupt_input() {
        assert!(decode_bytes(Vec::new(), Some("wav")).is_err());
        assert!(decode_bytes(b"not an audio file".to_vec(), Some("mp3")).is_err());
        assert!(probe_bytes_metadata(Vec::new(), Some("wav")).is_err());
        assert!(probe_bytes_metadata(b"not an audio file".to_vec(), Some("mp3")).is_err());
    }
}
