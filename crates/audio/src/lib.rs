//! `nmp-audio`: Native audio decoding, lock-free SPSC ring buffer, 10-band peaking EQ,
//! ReplayGain + soft-clip DSP, hardened HTTP audio streaming, and output backends for
//! ZeroLog Native Music Player (MIT licensed).

pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod http_stream;
pub mod output;
pub mod ringbuf;

use nmp_core::{PlaybackBackend, ProviderId};
use thiserror::Error;

/// Unified error type for `nmp-audio`.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("audio decode error: {0}")]
    Decode(String),

    #[error("unsupported audio format: {0}")]
    UnsupportedFormat(String),

    #[error("invalid audio format: sample_rate_hz={sample_rate_hz}, channels={channels}")]
    InvalidFormat { sample_rate_hz: u32, channels: u16 },

    #[error("audio output error: {0}")]
    Output(String),

    #[error("invalid remote audio URL: {0}")]
    InvalidUrl(String),

    #[error("HTTP audio stream error: {0}")]
    HttpStream(String),

    #[error("HTTP response exceeded maximum allowed size of {max_bytes} bytes")]
    ResponseTooLarge { max_bytes: usize },

    #[error(
        "DSP pipeline is disallowed by policy for provider {provider:?} on backend {backend:?}"
    )]
    DspDisallowedByPolicy {
        provider: ProviderId,
        backend: PlaybackBackend,
    },

    #[error("seek position {position_ms}ms is out of bounds (duration {duration_ms}ms)")]
    SeekOutOfBounds { position_ms: u64, duration_ms: u64 },

    #[error("no active track loaded in audio engine")]
    NoTrackLoaded,
}

pub use decoder::{
    decode_bytes, decode_file, probe_bytes_metadata, probe_file_metadata, supported_codecs,
    AudioDecoder, AudioFormat, DecodedMetadata,
};
pub use dsp::{
    soft_clip_buffer, soft_clip_sample, ReplayGainConfig, TenBandEq,
    DEFAULT_PREALLOCATED_EQ_CHANNELS, EQ_BAND_COUNT, EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB,
    EQ_MIN_GAIN_DB, SOFT_CLIP_CEILING,
};
pub use engine::{AudioEngine, LoadedTrack, PlaybackPolicyContext, DEFAULT_ENGINE_RINGBUF_SAMPLES};
pub use http_stream::{
    AuthorizedHttpAudioStream, BoundedAudioResponse, HttpAudioChunkReader, HttpStreamConfig,
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_MAX_CHUNK_BYTES, DEFAULT_MAX_REDIRECT_HOPS,
    DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_READ_TIMEOUT,
};
#[cfg(feature = "cpal-output")]
pub use output::CpalAudioOutput;
pub use output::{AudioDeviceInfo, AudioOutputBackend, CaptureAudioOutput, NullAudioOutput};
pub use ringbuf::{AudioConsumer, AudioProducer, SpscRingBuffer};
