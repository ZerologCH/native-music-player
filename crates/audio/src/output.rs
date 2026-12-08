//! Audio output backend trait and implementations:
//! - [`NullAudioOutput`] (discards audio, tracks frame counters)
//! - [`CaptureAudioOutput`] (captures PCM samples for deterministic testing)
//! - [`CpalAudioOutput`] (optional `cpal-output` feature for real WASAPI/ALSA/CoreAudio output)

use crate::decoder::AudioFormat;
use crate::AudioError;
use serde::{Deserialize, Serialize};

/// Metadata describing an available audio output device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Abstract audio output sink used by [`crate::AudioEngine`].
pub trait AudioOutputBackend {
    /// Human-readable backend name (e.g., `"null"`, `"capture"`, `"cpal"`).
    fn name(&self) -> &str;

    /// Lists available output devices for this backend.
    fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError>;

    /// Writes interleaved `f32` PCM samples to the output backend.
    /// Returns the number of samples accepted.
    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError>;

    /// Returns the active output [`AudioFormat`].
    fn current_format(&self) -> AudioFormat;

    /// Reconfigures the output backend for a new [`AudioFormat`].
    fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError>;

    /// Flushes any queued audio samples (e.g., on seek, stop, or format change).
    fn flush(&mut self) -> Result<(), AudioError>;

    /// Returns the number of `f32` samples that can currently be accepted without
    /// dropping or blocking. Unbounded sinks default to [`usize::MAX`].
    fn available_space(&self) -> usize {
        usize::MAX
    }
}

/// Null audio sink that discards written samples while tracking played frame counts.
#[derive(Clone, Debug)]
pub struct NullAudioOutput {
    format: AudioFormat,
    frames_played: u64,
    samples_written: u64,
    flush_count: u64,
}

impl Default for NullAudioOutput {
    fn default() -> Self {
        Self::new(AudioFormat::default())
    }
}

impl NullAudioOutput {
    /// Creates a new [`NullAudioOutput`] initialized with `format`.
    #[must_use]
    pub fn new(format: AudioFormat) -> Self {
        let valid = if format.is_valid() {
            format
        } else {
            AudioFormat::default()
        };
        Self {
            format: valid,
            frames_played: 0,
            samples_written: 0,
            flush_count: 0,
        }
    }

    /// Total number of multi-channel audio frames written so far.
    #[must_use]
    pub fn frames_played(&self) -> u64 {
        self.frames_played
    }

    /// Total number of individual `f32` samples written so far.
    #[must_use]
    pub fn samples_written(&self) -> u64 {
        self.samples_written
    }

    /// Number of times [`AudioOutputBackend::flush`] has been invoked.
    #[must_use]
    pub fn flush_count(&self) -> u64 {
        self.flush_count
    }
}

impl AudioOutputBackend for NullAudioOutput {
    fn name(&self) -> &str {
        "null"
    }

    fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        Ok(vec![AudioDeviceInfo {
            id: "null-default".to_string(),
            name: "Null Audio Output".to_string(),
            is_default: true,
        }])
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError> {
        let ch = usize::from(self.format.channels.max(1));
        self.samples_written = self.samples_written.saturating_add(samples.len() as u64);
        self.frames_played = self
            .frames_played
            .saturating_add((samples.len() / ch) as u64);
        Ok(samples.len())
    }

    fn current_format(&self) -> AudioFormat {
        self.format
    }

    fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError> {
        if !format.is_valid() {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz: format.sample_rate_hz,
                channels: format.channels,
            });
        }
        self.format = format;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), AudioError> {
        self.flush_count = self.flush_count.saturating_add(1);
        Ok(())
    }
}

/// Deterministic in-memory audio capture sink for testing DSP, gapless playback,
/// and policy enforcement without requiring host audio hardware.
#[derive(Clone, Debug)]
pub struct CaptureAudioOutput {
    format: AudioFormat,
    captured: Vec<f32>,
    frames_played: u64,
    flush_count: u64,
    format_history: Vec<AudioFormat>,
}

impl Default for CaptureAudioOutput {
    fn default() -> Self {
        Self::new(AudioFormat::default())
    }
}

impl CaptureAudioOutput {
    /// Creates a new [`CaptureAudioOutput`] initialized with `format`.
    #[must_use]
    pub fn new(format: AudioFormat) -> Self {
        let valid = if format.is_valid() {
            format
        } else {
            AudioFormat::default()
        };
        Self {
            format: valid,
            captured: Vec::new(),
            frames_played: 0,
            flush_count: 0,
            format_history: vec![valid],
        }
    }

    /// Returns a slice of all interleaved `f32` samples captured so far.
    #[must_use]
    pub fn captured_samples(&self) -> &[f32] {
        &self.captured
    }

    /// Takes ownership of all captured samples, resetting the capture buffer to empty.
    pub fn take_captured(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.captured)
    }

    /// Clears captured samples without resetting counters.
    pub fn clear(&mut self) {
        self.captured.clear();
    }

    /// Total number of multi-channel frames written so far.
    #[must_use]
    pub fn frames_played(&self) -> u64 {
        self.frames_played
    }

    /// Number of times [`AudioOutputBackend::flush`] has been invoked.
    #[must_use]
    pub fn flush_count(&self) -> u64 {
        self.flush_count
    }

    /// Chronological list of all [`AudioFormat`] values configured on this sink.
    #[must_use]
    pub fn format_history(&self) -> &[AudioFormat] {
        &self.format_history
    }
}

impl AudioOutputBackend for CaptureAudioOutput {
    fn name(&self) -> &str {
        "capture"
    }

    fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        Ok(vec![AudioDeviceInfo {
            id: "capture-default".to_string(),
            name: "Deterministic Capture Output".to_string(),
            is_default: true,
        }])
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError> {
        let ch = usize::from(self.format.channels.max(1));
        self.captured.extend_from_slice(samples);
        self.frames_played = self
            .frames_played
            .saturating_add((samples.len() / ch) as u64);
        Ok(samples.len())
    }

    fn current_format(&self) -> AudioFormat {
        self.format
    }

    fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError> {
        if !format.is_valid() {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz: format.sample_rate_hz,
                channels: format.channels,
            });
        }
        self.format = format;
        self.format_history.push(format);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), AudioError> {
        self.flush_count = self.flush_count.saturating_add(1);
        Ok(())
    }
}

#[cfg(feature = "cpal-output")]
mod cpal_backend {
    use super::{AudioDeviceInfo, AudioFormat, AudioOutputBackend};
    use crate::ringbuf::{AudioProducer, SpscRingBuffer};
    use crate::AudioError;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    /// Real-time OS audio output backend powered by CPAL (WASAPI / ALSA / CoreAudio).
    ///
    /// Samples written via [`AudioOutputBackend::write_samples`] are transferred to the
    /// OS real-time audio callback through a lock-free [`SpscRingBuffer`], guaranteeing
    /// zero mutexes, zero heap allocations, and zero I/O inside the audio callback.
    pub struct CpalAudioOutput {
        format: AudioFormat,
        selected_device_id: Option<String>,
        ringbuf_capacity_samples: usize,
        producer: Option<AudioProducer>,
        stream: Option<cpal::Stream>,
        error_count: Arc<AtomicU64>,
    }

    impl CpalAudioOutput {
        /// Creates a new [`CpalAudioOutput`] for the given format.
        ///
        /// The hardware output stream is opened lazily on first write or explicitly via
        /// [`CpalAudioOutput::start_stream`].
        pub fn new(format: AudioFormat) -> Result<Self, AudioError> {
            if !format.is_valid() {
                return Err(AudioError::InvalidFormat {
                    sample_rate_hz: format.sample_rate_hz,
                    channels: format.channels,
                });
            }
            // Default to ~250ms of lock-free ring buffer headroom.
            let default_cap = ((format.sample_rate_hz as usize / 4).max(1024))
                .saturating_mul(usize::from(format.channels));
            Ok(Self {
                format,
                selected_device_id: None,
                ringbuf_capacity_samples: default_cap,
                producer: None,
                stream: None,
                error_count: Arc::new(AtomicU64::new(0)),
            })
        }

        /// Returns the number of real-time CPAL stream errors observed since construction
        /// or the last call to [`CpalAudioOutput::reset_error_count`].
        #[must_use]
        pub fn error_count(&self) -> u64 {
            self.error_count.load(Ordering::Relaxed)
        }

        /// Resets the lock-free CPAL stream error counter to zero.
        pub fn reset_error_count(&self) {
            self.error_count.store(0, Ordering::Relaxed);
        }

        /// Selects a specific output device by its [`AudioDeviceInfo::id`] (or `None` for OS default).
        /// Any active stream is stopped and will reopen on the selected device.
        pub fn select_device(&mut self, device_id: Option<String>) {
            self.selected_device_id = device_id;
            self.stop_stream();
        }

        /// Opens and starts the CPAL output stream for the active device and format.
        pub fn start_stream(&mut self) -> Result<(), AudioError> {
            self.stop_stream();

            let host = cpal::default_host();
            let device = self.resolve_device(&host)?;

            let stream_config = cpal::StreamConfig {
                channels: self.format.channels,
                sample_rate: cpal::SampleRate(self.format.sample_rate_hz),
                buffer_size: cpal::BufferSize::Default,
            };

            let (producer, mut consumer) =
                SpscRingBuffer::new(self.ringbuf_capacity_samples).split();
            let error_count = Arc::clone(&self.error_count);

            let stream = device
                .build_output_stream(
                    &stream_config,
                    move |data: &mut [f32], _info: &cpal::OutputCallbackInfo| {
                        // Real-time audio callback: lock-free, allocation-free, I/O-free.
                        consumer.pop_into_or_silence(data);
                    },
                    move |_err| {
                        // Real-time error callback: strictly lock-free, allocation-free, I/O-free.
                        error_count.fetch_add(1, Ordering::Relaxed);
                    },
                    None,
                )
                .map_err(|err| AudioError::Output(err.to_string()))?;

            stream
                .play()
                .map_err(|err| AudioError::Output(err.to_string()))?;

            self.producer = Some(producer);
            self.stream = Some(stream);
            Ok(())
        }

        /// Stops and releases the active CPAL output stream, if running.
        pub fn stop_stream(&mut self) {
            self.stream = None;
            self.producer = None;
        }

        fn resolve_device(&self, host: &cpal::Host) -> Result<cpal::Device, AudioError> {
            if let Some(ref wanted_id) = self.selected_device_id {
                let devices = host
                    .output_devices()
                    .map_err(|err| AudioError::Output(err.to_string()))?;
                for dev in devices {
                    if let Ok(name) = dev.name() {
                        if &name == wanted_id {
                            return Ok(dev);
                        }
                    }
                }
                return Err(AudioError::Output(format!(
                    "selected CPAL output device '{wanted_id}' not found"
                )));
            }

            host.default_output_device().ok_or_else(|| {
                AudioError::Output("no default CPAL audio output device".to_string())
            })
        }
    }

    impl AudioOutputBackend for CpalAudioOutput {
        fn name(&self) -> &str {
            "cpal"
        }

        fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
            let host = cpal::default_host();
            let default_name = host.default_output_device().and_then(|d| d.name().ok());

            let devices = host
                .output_devices()
                .map_err(|err| AudioError::Output(err.to_string()))?;

            let mut out = Vec::new();
            for dev in devices {
                if let Ok(name) = dev.name() {
                    let is_default = default_name.as_deref() == Some(name.as_str());
                    out.push(AudioDeviceInfo {
                        id: name.clone(),
                        name,
                        is_default,
                    });
                }
            }
            Ok(out)
        }

        fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError> {
            if self.stream.is_none() {
                self.start_stream()?;
            }
            let Some(producer) = self.producer.as_mut() else {
                return Err(AudioError::Output(
                    "CPAL stream producer unavailable".to_string(),
                ));
            };
            Ok(producer.push_slice(samples))
        }

        fn current_format(&self) -> AudioFormat {
            self.format
        }

        fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError> {
            if !format.is_valid() {
                return Err(AudioError::InvalidFormat {
                    sample_rate_hz: format.sample_rate_hz,
                    channels: format.channels,
                });
            }
            if format != self.format {
                let was_running = self.stream.is_some();
                self.format = format;
                self.ringbuf_capacity_samples = ((format.sample_rate_hz as usize / 4).max(1024))
                    .saturating_mul(usize::from(format.channels));
                if was_running {
                    self.start_stream()?;
                }
            }
            Ok(())
        }

        fn flush(&mut self) -> Result<(), AudioError> {
            // Atomically signal the real-time audio callback to discard all currently
            // buffered samples without tearing down or recreating the OS audio stream.
            if let Some(producer) = self.producer.as_mut() {
                producer.request_flush();
            }
            Ok(())
        }

        fn available_space(&self) -> usize {
            match &self.producer {
                Some(producer) => producer.available_write(),
                None => self.ringbuf_capacity_samples,
            }
        }
    }
}

#[cfg(feature = "cpal-output")]
pub use cpal_backend::CpalAudioOutput;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_output_tracks_frames_and_validates_format() {
        let mut out = NullAudioOutput::new(AudioFormat {
            sample_rate_hz: 48_000,
            channels: 2,
        });
        assert_eq!(out.name(), "null");
        assert_eq!(out.list_devices().expect("list devices").len(), 1);

        let written = out
            .write_samples(&[0.1, -0.1, 0.2, -0.2, 0.3, -0.3])
            .expect("write");
        assert_eq!(written, 6);
        assert_eq!(out.frames_played(), 3);
        assert_eq!(out.samples_written(), 6);

        out.flush().expect("flush");
        assert_eq!(out.flush_count(), 1);

        assert!(out
            .set_format(AudioFormat {
                sample_rate_hz: 0,
                channels: 2
            })
            .is_err());
    }

    #[test]
    fn capture_output_records_samples_and_format_changes() {
        let mut cap = CaptureAudioOutput::default();
        assert_eq!(cap.name(), "capture");

        cap.write_samples(&[0.5, -0.5, 0.25, -0.25]).expect("write");
        assert_eq!(cap.frames_played(), 2);
        assert_eq!(cap.captured_samples(), &[0.5, -0.5, 0.25, -0.25]);

        let next_fmt = AudioFormat {
            sample_rate_hz: 96_000,
            channels: 2,
        };
        cap.set_format(next_fmt).expect("set format");
        assert_eq!(cap.current_format(), next_fmt);
        assert_eq!(cap.format_history().len(), 2);

        let taken = cap.take_captured();
        assert_eq!(taken, vec![0.5, -0.5, 0.25, -0.25]);
        assert!(cap.captured_samples().is_empty());
        assert_eq!(cap.available_space(), usize::MAX);
    }

    #[cfg(feature = "cpal-output")]
    #[test]
    fn cpal_output_reports_space_error_counter_and_non_destructive_flush() {
        let mut cpal = CpalAudioOutput::new(AudioFormat {
            sample_rate_hz: 48_000,
            channels: 2,
        })
        .expect("construct cpal output");
        assert_eq!(cpal.name(), "cpal");
        assert_eq!(cpal.error_count(), 0);
        assert_eq!(cpal.available_space(), 24_000);
        // Flushing before stream start is a non-destructive no-op.
        cpal.flush().expect("flush should succeed");
        cpal.reset_error_count();
        assert_eq!(cpal.error_count(), 0);
    }
}
