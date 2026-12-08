//! High-level audio playback engine integrating Symphonia decoding, lock-free
//! SPSC ring buffering, 10-band EQ, ReplayGain + soft-clip limiting, gapless
//! next-track preloading, sample-rate transitions, and strict policy enforcement.

use crate::decoder::{
    AudioFormat, DecodedMetadata, StreamingSymphoniaDecoder, STREAMING_MAX_CHUNK_SAMPLES,
};
use crate::dsp::{soft_clip_buffer, ReplayGainConfig, TenBandEq};
use crate::output::{AudioDeviceInfo, AudioOutputBackend};
use crate::ringbuf::{AudioConsumer, AudioProducer, SpscRingBuffer};
use crate::AudioError;
use nmp_core::{MultiServicePolicy, PlaybackBackend, PolicyGate};
use std::path::Path;

/// Default lock-free ring buffer capacity in `f32` samples (~0.5s at 44.1 kHz stereo).
pub const DEFAULT_ENGINE_RINGBUF_SAMPLES: usize = 44_100;

/// Scratch buffer size used when transferring from consumer to output backend.
const IO_SCRATCH_SAMPLES: usize = 4096;

/// Policy context governing whether DSP processing is permitted for a loaded track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaybackPolicyContext {
    pub gate: PolicyGate,
    pub backend: PlaybackBackend,
}

impl PlaybackPolicyContext {
    /// Creates a new [`PlaybackPolicyContext`] for a provider gate and playback backend.
    #[must_use]
    pub fn new(gate: PolicyGate, backend: PlaybackBackend) -> Self {
        Self { gate, backend }
    }

    /// Evaluates [`MultiServicePolicy::can_apply_dsp`] for this playback source.
    #[must_use]
    pub fn dsp_allowed(&self) -> bool {
        MultiServicePolicy::can_apply_dsp(&self.gate, self.backend)
    }
}

/// Sample backing for a [`LoadedTrack`]: either pre-decoded PCM or a bounded-RAM
/// streaming Symphonia decoder.
#[derive(Debug)]
enum TrackSource {
    Pcm { samples: Vec<f32> },
    Streaming(Box<StreamingSymphoniaDecoder>),
}

/// Active or preloaded track resident in the engine ready for playback or gapless handoff.
#[derive(Debug)]
pub struct LoadedTrack {
    pub metadata: DecodedMetadata,
    source: TrackSource,
    pub cursor_sample: usize,
    pub policy: PlaybackPolicyContext,
}

impl LoadedTrack {
    fn from_pcm(
        metadata: DecodedMetadata,
        samples: Vec<f32>,
        policy: PlaybackPolicyContext,
    ) -> Result<Self, AudioError> {
        let format = metadata.format();
        if !format.is_valid() {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz: format.sample_rate_hz,
                channels: format.channels,
            });
        }
        let channels = usize::from(format.channels);
        if samples.len() % channels != 0 {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz: format.sample_rate_hz,
                channels: format.channels,
            });
        }
        Ok(Self {
            metadata,
            source: TrackSource::Pcm { samples },
            cursor_sample: 0,
            policy,
        })
    }

    fn from_streaming(
        decoder: StreamingSymphoniaDecoder,
        policy: PlaybackPolicyContext,
    ) -> Result<Self, AudioError> {
        let metadata = decoder.metadata().clone();
        let format = metadata.format();
        if !format.is_valid() {
            return Err(AudioError::InvalidFormat {
                sample_rate_hz: format.sample_rate_hz,
                channels: format.channels,
            });
        }
        Ok(Self {
            metadata,
            source: TrackSource::Streaming(Box::new(decoder)),
            cursor_sample: 0,
            policy,
        })
    }

    #[inline]
    fn channels(&self) -> usize {
        usize::from(self.metadata.channels)
    }

    #[inline]
    fn is_streaming(&self) -> bool {
        matches!(self.source, TrackSource::Streaming(_))
    }

    #[inline]
    fn is_exhausted(&self) -> bool {
        match &self.source {
            TrackSource::Pcm { samples } => self.cursor_sample >= samples.len(),
            TrackSource::Streaming(dec) => dec.is_eof(),
        }
    }

    #[inline]
    fn working_buffer_bytes(&self) -> usize {
        match &self.source {
            TrackSource::Pcm { samples } => samples.capacity().saturating_mul(std::mem::size_of::<f32>()),
            TrackSource::Streaming(dec) => dec.working_buffer_bytes(),
        }
    }
}

/// Core audio playback engine coordinating decoding, DSP, gapless transitions,
/// lock-free ring buffering, and policy-gated EQ execution.
pub struct AudioEngine<B: AudioOutputBackend> {
    output: B,
    producer: AudioProducer,
    consumer: AudioConsumer,
    eq: TenBandEq,
    replay_gain: ReplayGainConfig,
    volume: f32,
    muted: bool,
    current_track: Option<LoadedTrack>,
    preloaded_next: Option<LoadedTrack>,
    track_ended: bool,
    dsp_scratch: Vec<f32>,
    io_scratch: Vec<f32>,
    /// Unwritten post-DSP tail retained across ticks when an output backend accepts
    /// a partial write or temporarily returns `0` samples.
    pending_out: Vec<f32>,
    pending_out_offset: usize,
    delivered_sample_remainder: usize,
}

impl<B: AudioOutputBackend> AudioEngine<B> {
    /// Creates a new [`AudioEngine`] backed by `output` with the default ring buffer size.
    #[must_use]
    pub fn new(output: B) -> Self {
        Self::with_ringbuf_capacity(output, DEFAULT_ENGINE_RINGBUF_SAMPLES)
    }

    /// Creates a new [`AudioEngine`] with a custom lock-free ring buffer capacity (in `f32` samples).
    #[must_use]
    pub fn with_ringbuf_capacity(output: B, ringbuf_capacity: usize) -> Self {
        let initial_format = output.current_format();
        let (producer, consumer) = SpscRingBuffer::new(ringbuf_capacity.max(64)).split();
        let mut eq = TenBandEq::new(initial_format.sample_rate_hz);
        eq.prepare_channels(usize::from(initial_format.channels.max(1)));
        Self {
            output,
            producer,
            consumer,
            eq,
            replay_gain: ReplayGainConfig::default(),
            volume: 1.0,
            muted: false,
            current_track: None,
            preloaded_next: None,
            track_ended: false,
            dsp_scratch: Vec::with_capacity(IO_SCRATCH_SAMPLES),
            io_scratch: vec![0.0_f32; IO_SCRATCH_SAMPLES],
            pending_out: Vec::with_capacity(IO_SCRATCH_SAMPLES),
            pending_out_offset: 0,
            delivered_sample_remainder: 0,
        }
    }

    /// Returns a shared reference to the underlying audio output backend.
    #[must_use]
    pub fn output(&self) -> &B {
        &self.output
    }

    /// Returns a mutable reference to the underlying audio output backend.
    pub fn output_mut(&mut self) -> &mut B {
        &mut self.output
    }

    /// Lists available audio output devices from the active backend.
    pub fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        self.output.list_devices()
    }

    /// Returns the active output [`AudioFormat`].
    #[must_use]
    pub fn current_format(&self) -> AudioFormat {
        self.output.current_format()
    }

    /// Opens an audio file from disk for bounded-RAM streaming chunked decoding and loads it
    /// as the active track (never decodes the entire track's PCM into RAM).
    pub fn load_file(
        &mut self,
        path: &Path,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let decoder = StreamingSymphoniaDecoder::open_file(path)?;
        let metadata = decoder.metadata().clone();
        let track = LoadedTrack::from_streaming(decoder, policy)?;
        self.install_active_track(track)?;
        Ok(metadata)
    }

    /// Opens in-memory audio bytes for bounded-RAM streaming chunked decoding and loads them
    /// as the active track.
    pub fn load_bytes(
        &mut self,
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let decoder = StreamingSymphoniaDecoder::open_bytes(bytes, hint_ext)?;
        let metadata = decoder.metadata().clone();
        let track = LoadedTrack::from_streaming(decoder, policy)?;
        self.install_active_track(track)?;
        Ok(metadata)
    }

    /// Loads pre-decoded interleaved `f32` PCM samples as the active track.
    ///
    /// Automatically handles sample-rate / channel format transitions and clears
    /// stale ring-buffered audio from any previously loaded track.
    pub fn load_pcm(
        &mut self,
        metadata: DecodedMetadata,
        samples: Vec<f32>,
        policy: PlaybackPolicyContext,
    ) -> Result<(), AudioError> {
        let track = LoadedTrack::from_pcm(metadata, samples, policy)?;
        self.install_active_track(track)
    }

    fn install_active_track(&mut self, track: LoadedTrack) -> Result<(), AudioError> {
        let new_format = track.metadata.format();
        let had_previous = self.current_track.is_some();

        self.consumer.clear();
        self.clear_pending_output();
        if new_format != self.output.current_format() {
            self.apply_format_change(new_format)?;
        } else {
            self.eq
                .prepare(new_format.sample_rate_hz, usize::from(new_format.channels));
            if had_previous {
                self.output.flush()?;
            }
        }

        self.current_track = Some(track);
        self.track_ended = false;
        Ok(())
    }

    /// Preloads the next audio file as a bounded-RAM streaming decoder for gapless transition.
    pub fn preload_next_file(
        &mut self,
        path: &Path,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let decoder = StreamingSymphoniaDecoder::open_file(path)?;
        let metadata = decoder.metadata().clone();
        let track = LoadedTrack::from_streaming(decoder, policy)?;
        self.preloaded_next = Some(track);
        Ok(metadata)
    }

    /// Preloads in-memory audio bytes as a bounded-RAM streaming decoder for gapless transition.
    pub fn preload_next_bytes(
        &mut self,
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let decoder = StreamingSymphoniaDecoder::open_bytes(bytes, hint_ext)?;
        let metadata = decoder.metadata().clone();
        let track = LoadedTrack::from_streaming(decoder, policy)?;
        self.preloaded_next = Some(track);
        Ok(metadata)
    }

    /// Preloads pre-decoded PCM samples for gapless transition when the active track finishes.
    pub fn preload_next_pcm(
        &mut self,
        metadata: DecodedMetadata,
        samples: Vec<f32>,
        policy: PlaybackPolicyContext,
    ) -> Result<(), AudioError> {
        let track = LoadedTrack::from_pcm(metadata, samples, policy)?;
        self.preloaded_next = Some(track);
        Ok(())
    }

    /// Returns the total heap bytes currently reserved by the active track's sample/streaming
    /// buffer plus the engine's DSP/IO scratch buffers (useful for verifying bounded streaming RAM).
    #[must_use]
    pub fn active_working_buffer_bytes(&self) -> usize {
        let track_bytes = self
            .current_track
            .as_ref()
            .map_or(0, LoadedTrack::working_buffer_bytes);
        let engine_scratch = (self.dsp_scratch.capacity()
            + self.io_scratch.capacity()
            + self.pending_out.capacity())
            .saturating_mul(std::mem::size_of::<f32>());
        track_bytes.saturating_add(engine_scratch)
    }

    /// Returns `true` if a preloaded next track is ready for gapless handoff.
    #[must_use]
    pub fn has_preloaded_next(&self) -> bool {
        self.preloaded_next.is_some()
    }

    /// Clears any preloaded next track.
    pub fn clear_preloaded_next(&mut self) {
        self.preloaded_next = None;
    }

    /// Stops and unloads the current and preloaded tracks, flushing the ring buffer and output.
    pub fn unload(&mut self) -> Result<(), AudioError> {
        self.current_track = None;
        self.preloaded_next = None;
        self.track_ended = false;
        self.consumer.clear();
        self.clear_pending_output();
        self.eq.reset_state();
        self.output.flush()?;
        Ok(())
    }

    /// Returns metadata of the currently loaded track, if any.
    #[must_use]
    pub fn current_metadata(&self) -> Option<&DecodedMetadata> {
        self.current_track.as_ref().map(|t| &t.metadata)
    }

    /// Returns the active [`PlaybackPolicyContext`], if a track is loaded.
    #[must_use]
    pub fn current_policy(&self) -> Option<&PlaybackPolicyContext> {
        self.current_track.as_ref().map(|t| &t.policy)
    }

    /// Returns `true` if DSP processing (EQ / ReplayGain) is allowed by policy for the active track.
    #[must_use]
    pub fn is_dsp_allowed(&self) -> bool {
        self.current_track
            .as_ref()
            .is_some_and(|t| t.policy.dsp_allowed())
    }

    /// Returns a shared reference to the 10-band equalizer.
    #[must_use]
    pub fn eq(&self) -> &TenBandEq {
        &self.eq
    }

    /// Returns a mutable reference to the 10-band equalizer.
    pub fn eq_mut(&mut self) -> &mut TenBandEq {
        &mut self.eq
    }

    /// Enables or disables the 10-band EQ with strict policy validation against the active track.
    ///
    /// Returns [`AudioError::DspDisallowedByPolicy`] if `enabled == true` while the active
    /// track's policy forbids DSP processing (e.g., Spotify / OfficialSdk / RemoteControl).
    pub fn set_eq_enabled(&mut self, enabled: bool) -> Result<(), AudioError> {
        if enabled {
            if let Some(track) = &self.current_track {
                if !track.policy.dsp_allowed() {
                    self.eq.enabled = false;
                    return Err(AudioError::DspDisallowedByPolicy {
                        provider: track.policy.gate.provider,
                        backend: track.policy.backend,
                    });
                }
            }
        }
        self.eq.enabled = enabled;
        Ok(())
    }

    /// Returns a shared reference to the ReplayGain configuration.
    #[must_use]
    pub fn replay_gain(&self) -> &ReplayGainConfig {
        &self.replay_gain
    }

    /// Returns a mutable reference to the ReplayGain configuration.
    pub fn replay_gain_mut(&mut self) -> &mut ReplayGainConfig {
        &mut self.replay_gain
    }

    /// Sets linear playback volume, clamped to `0.0..=1.0`.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// Returns current linear volume in `0.0..=1.0`.
    #[must_use]
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets mute state.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Returns `true` if output is currently muted.
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Returns `true` if the active track finished playing and no gapless next track replaced it.
    #[must_use]
    pub fn is_track_ended(&self) -> bool {
        self.track_ended
    }

    /// Returns current playback position in milliseconds.
    #[must_use]
    pub fn position_ms(&self) -> u64 {
        let Some(track) = &self.current_track else {
            return 0;
        };
        let channels = track.channels();
        let pending_samples = self.pending_output_len();
        let played_samples = track.cursor_sample.saturating_sub(pending_samples);
        let played_frames = played_samples / channels;
        let rate = u64::from(track.metadata.sample_rate_hz.max(1));
        (played_frames as u64).saturating_mul(1000) / rate
    }

    /// Returns active track duration in milliseconds, or `0` if no track is loaded.
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        self.current_track
            .as_ref()
            .map_or(0, |t| t.metadata.duration_ms)
    }

    /// Seeks the active track to `position_ms`, clearing ring-buffered samples and filter delay lines.
    pub fn seek_ms(&mut self, position_ms: u64) -> Result<(), AudioError> {
        let Some(track) = self.current_track.as_mut() else {
            return Err(AudioError::NoTrackLoaded);
        };

        let duration_ms = track.metadata.duration_ms;
        if position_ms > duration_ms {
            return Err(AudioError::SeekOutOfBounds {
                position_ms,
                duration_ms,
            });
        }

        let channels = track.channels();
        match &mut track.source {
            TrackSource::Pcm { samples } => {
                let rate = u64::from(track.metadata.sample_rate_hz);
                let target_frame = (position_ms.saturating_mul(rate) / 1000) as usize;
                let total_frames = samples.len() / channels;
                let clamped_frame = target_frame.min(total_frames);
                track.cursor_sample = clamped_frame * channels;
            }
            TrackSource::Streaming(decoder) => {
                let landed_frame = decoder.seek_ms(position_ms)?;
                track.cursor_sample = (landed_frame as usize).saturating_mul(channels);
            }
        }

        self.consumer.clear();
        self.clear_pending_output();
        self.eq.reset_state();
        self.output.flush()?;
        self.track_ended = false;
        Ok(())
    }

    /// Applies the engine's DSP chain (10-band EQ + ReplayGain + soft-clip limiter) to `samples`
    /// ONLY if [`MultiServicePolicy::can_apply_dsp`] permits it for `(gate, backend)`.
    ///
    /// If policy disallows DSP, `samples` is left completely untouched and
    /// [`AudioError::DspDisallowedByPolicy`] is returned.
    pub fn apply_dsp(
        &mut self,
        samples: &mut [f32],
        channels: usize,
        gate: &PolicyGate,
        backend: PlaybackBackend,
    ) -> Result<(), AudioError> {
        if !MultiServicePolicy::can_apply_dsp(gate, backend) {
            tracing::debug!(
                provider = ?gate.provider,
                ?backend,
                "DSP pipeline blocked by MultiServicePolicy"
            );
            return Err(AudioError::DspDisallowedByPolicy {
                provider: gate.provider,
                backend,
            });
        }

        self.eq.process_interleaved(samples, channels);
        self.replay_gain.process_samples(samples);
        if self.eq.enabled || self.replay_gain.enabled {
            soft_clip_buffer(samples);
        }
        Ok(())
    }

    /// Renders up to `max_frames` multi-channel frames from the active track through
    /// policy-checked DSP, volume/mute scaling, the lock-free SPSC ring buffer, and
    /// into the output backend.
    ///
    /// Automatically performs a gapless transition to any preloaded next track when
    /// the current track ends (and cleanly reconfigures sample rate / EQ / output
    /// if the next track uses a different [`AudioFormat`]).
    pub fn render_frames(&mut self, max_frames: usize) -> Result<usize, AudioError> {
        if max_frames == 0 {
            return Ok(0);
        }

        let mut rendered_frames = 0usize;

        while rendered_frames < max_frames {
            let remaining_budget = max_frames - rendered_frames;

            // 1. Drain any pending post-DSP tail retained from an earlier partial write
            //    before decoding/processing new PCM frames or advancing track transitions.
            if self.has_pending_output() {
                let channels = self.current_track.as_ref().map_or_else(
                    || usize::from(self.output.current_format().channels.max(1)),
                    LoadedTrack::channels,
                );
                let max_samples = remaining_budget.saturating_mul(channels);
                let written = self.drain_pending_to_output(max_samples)?;
                rendered_frames += self.accumulate_delivered_frames(written, channels);
                if self.has_pending_output() {
                    // Output backend still lacks capacity; wait for the next tick without dropping samples.
                    break;
                }

                let track_finished = self
                    .current_track
                    .as_ref()
                    .is_some_and(LoadedTrack::is_exhausted);
                if track_finished {
                    let transitioned_same_format = self.handle_track_end()?;
                    if !transitioned_same_format {
                        break;
                    }
                }
                continue;
            }

            let (track_exhausted, channels, policy_allows_dsp, is_streaming) = {
                let Some(track) = self.current_track.as_ref() else {
                    break;
                };
                (
                    track.is_exhausted(),
                    track.channels(),
                    track.policy.dsp_allowed(),
                    track.is_streaming(),
                )
            };

            if track_exhausted {
                let transitioned_same_format = self.handle_track_end()?;
                if transitioned_same_format {
                    continue;
                }
                break;
            }

            // 2. Check output capacity BEFORE decoding/advancing `cursor_sample` so callers
            //    pace writes cleanly to bounded real-time backends (e.g., CPAL ring buffers)
            //    without dropping frames.
            let output_avail_samples = self.output.available_space();
            let output_avail_frames = output_avail_samples / channels;
            if output_avail_frames == 0 {
                break;
            }

            let max_chunk_frames = (IO_SCRATCH_SAMPLES.min(STREAMING_MAX_CHUNK_SAMPLES) / channels)
                .max(1);
            let target_frames = remaining_budget
                .min(output_avail_frames)
                .min(max_chunk_frames);
            if target_frames == 0 {
                break;
            }

            self.dsp_scratch.clear();
            let sample_count = {
                let track = self
                    .current_track
                    .as_mut()
                    .expect("current_track checked above");
                match &mut track.source {
                    TrackSource::Pcm { samples } => {
                        let avail_frames =
                            samples.len().saturating_sub(track.cursor_sample) / channels;
                        let chunk_frames = target_frames.min(avail_frames);
                        let count = chunk_frames * channels;
                        if count > 0 {
                            let start = track.cursor_sample;
                            let end = start + count;
                            self.dsp_scratch.extend_from_slice(&samples[start..end]);
                        }
                        count
                    }
                    TrackSource::Streaming(decoder) => {
                        decoder.next_chunk_bounded(&mut self.dsp_scratch, target_frames * channels)?
                    }
                }
            };

            if sample_count == 0 {
                let transitioned_same_format = self.handle_track_end()?;
                if transitioned_same_format {
                    continue;
                }
                break;
            }

            let dsp_active = policy_allows_dsp && (self.eq.enabled || self.replay_gain.enabled);
            if policy_allows_dsp {
                self.eq.process_interleaved(&mut self.dsp_scratch, channels);
                self.replay_gain.process_samples(&mut self.dsp_scratch);
            } else if self.eq.enabled || self.replay_gain.enabled {
                tracing::trace!("bypassing EQ and ReplayGain due to MultiServicePolicy");
            }

            let effective_vol = if self.muted { 0.0 } else { self.volume };
            if (effective_vol - 1.0).abs() > f32::EPSILON {
                for sample in &mut self.dsp_scratch {
                    *sample *= effective_vol;
                }
            }

            if dsp_active {
                soft_clip_buffer(&mut self.dsp_scratch);
            }

            let written = self.push_through_ringbuf_to_output()?;
            if written == sample_count {
                if let Some(track) = self.current_track.as_mut() {
                    track.cursor_sample += sample_count;
                }
                rendered_frames += self.accumulate_delivered_frames(written, channels);
            } else if !is_streaming && !dsp_active && written % channels == 0 {
                // Backend accepted a partial write while stateful DSP was bypassed on an
                // in-memory PCM buffer: only advance `cursor_sample` by accepted samples.
                self.clear_pending_output();
                if let Some(track) = self.current_track.as_mut() {
                    track.cursor_sample += written;
                }
                rendered_frames += self.accumulate_delivered_frames(written, channels);
                break;
            } else {
                // Streaming decoder already consumed this chunk OR stateful DSP advanced
                // IIR filter delay lines: advance `cursor_sample` past the processed chunk
                // while retaining the exact unwritten tail in `pending_out` for the next tick.
                if let Some(track) = self.current_track.as_mut() {
                    track.cursor_sample += sample_count;
                }
                rendered_frames += self.accumulate_delivered_frames(written, channels);
                break;
            }

            let track_finished = self
                .current_track
                .as_ref()
                .is_some_and(LoadedTrack::is_exhausted);
            if track_finished && !self.has_pending_output() {
                let transitioned_same_format = self.handle_track_end()?;
                if !transitioned_same_format {
                    break;
                }
            }
        }

        Ok(rendered_frames)
    }

    /// Handles end-of-track: promotes any preloaded next track.
    ///
    /// Returns `Ok(true)` if a gapless same-format transition occurred (rendering can
    /// immediately continue in the same buffer without flushing).
    /// Returns `Ok(false)` if playback ended or if a format change occurred (flush done,
    /// new track starts on the next `render_frames` call).
    fn handle_track_end(&mut self) -> Result<bool, AudioError> {
        let Some(next_track) = self.preloaded_next.take() else {
            self.track_ended = true;
            return Ok(false);
        };

        let current_format = self.output.current_format();
        let next_format = next_track.metadata.format();

        if next_format == current_format {
            tracing::debug!(
                sample_rate_hz = next_format.sample_rate_hz,
                channels = next_format.channels,
                "gapless transition to preloaded next track"
            );
            self.current_track = Some(next_track);
            self.track_ended = false;
            Ok(true)
        } else {
            tracing::info!(
                from_rate = current_format.sample_rate_hz,
                to_rate = next_format.sample_rate_hz,
                from_channels = current_format.channels,
                to_channels = next_format.channels,
                "reconfiguring audio pipeline for sample-rate/channel change"
            );
            self.apply_format_change(next_format)?;
            self.current_track = Some(next_track);
            self.track_ended = false;
            Ok(false)
        }
    }

    fn apply_format_change(&mut self, new_format: AudioFormat) -> Result<(), AudioError> {
        self.consumer.clear();
        self.clear_pending_output();
        self.output.flush()?;
        self.output.set_format(new_format)?;
        self.eq
            .prepare(new_format.sample_rate_hz, usize::from(new_format.channels));
        Ok(())
    }

    #[inline]
    fn pending_output_len(&self) -> usize {
        self.pending_out.len().saturating_sub(self.pending_out_offset)
    }

    #[inline]
    fn has_pending_output(&self) -> bool {
        self.pending_out_offset < self.pending_out.len()
    }

    #[inline]
    fn clear_pending_output(&mut self) {
        self.pending_out.clear();
        self.pending_out_offset = 0;
        self.delivered_sample_remainder = 0;
    }

    #[inline]
    fn accumulate_delivered_frames(&mut self, written_samples: usize, channels: usize) -> usize {
        let ch = channels.max(1);
        let total = self.delivered_sample_remainder + written_samples;
        self.delivered_sample_remainder = total % ch;
        total / ch
    }

    fn drain_pending_to_output(&mut self, max_samples: usize) -> Result<usize, AudioError> {
        if !self.has_pending_output() || max_samples == 0 {
            return Ok(0);
        }

        let mut total_written = 0usize;
        while self.pending_out_offset < self.pending_out.len() && total_written < max_samples {
            let avail_space = self.output.available_space();
            if avail_space == 0 {
                break;
            }
            let remaining = self.pending_out.len() - self.pending_out_offset;
            let to_try = remaining.min(max_samples - total_written).min(avail_space);
            if to_try == 0 {
                break;
            }
            let slice = &self.pending_out[self.pending_out_offset..self.pending_out_offset + to_try];
            let n = self.output.write_samples(slice)?;
            if n == 0 {
                break;
            }
            self.pending_out_offset += n;
            total_written += n;
            if n < to_try {
                break;
            }
        }

        if self.pending_out_offset >= self.pending_out.len() {
            self.pending_out.clear();
            self.pending_out_offset = 0;
        }
        Ok(total_written)
    }

    /// Streams `self.dsp_scratch` through the internal SPSC ring buffer into `self.output`.
    ///
    /// Returns the total number of samples accepted by `self.output`. If `self.output`
    /// returns a partial write or `0`, all remaining unwritten samples are preserved in
    /// `self.pending_out` rather than dropped.
    fn push_through_ringbuf_to_output(&mut self) -> Result<usize, AudioError> {
        let mut offset = 0usize;
        let mut total_written = 0usize;

        while offset < self.dsp_scratch.len() {
            let pushed = self.producer.push_slice(&self.dsp_scratch[offset..]);
            offset += pushed;

            let (drained, blocked) = self.drain_ringbuf_to_output()?;
            total_written += drained;

            if blocked {
                // Retain any samples still inside the internal ring buffer plus the
                // unpushed tail of `dsp_scratch` in exact playback order.
                while !self.consumer.is_empty() {
                    let read = self.consumer.pop_slice(&mut self.io_scratch);
                    if read == 0 {
                        break;
                    }
                    self.pending_out.extend_from_slice(&self.io_scratch[..read]);
                }
                if offset < self.dsp_scratch.len() {
                    self.pending_out
                        .extend_from_slice(&self.dsp_scratch[offset..]);
                }
                break;
            }
        }

        Ok(total_written)
    }

    /// Drains the internal SPSC consumer into `self.output`.
    ///
    /// Returns `(written_samples, blocked)` where `blocked == true` means `self.output`
    /// returned `0` (or a partial write) and the unwritten remainder has been saved to
    /// `self.pending_out`.
    fn drain_ringbuf_to_output(&mut self) -> Result<(usize, bool), AudioError> {
        let mut total_written = 0usize;
        while !self.consumer.is_empty() {
            let read = self.consumer.pop_slice(&mut self.io_scratch);
            if read == 0 {
                break;
            }
            let mut written = 0usize;
            while written < read {
                let n = self.output.write_samples(&self.io_scratch[written..read])?;
                if n == 0 {
                    self.pending_out
                        .extend_from_slice(&self.io_scratch[written..read]);
                    return Ok((total_written, true));
                }
                written += n;
                total_written += n;
                if written < read {
                    // Partial write accepted: preserve the remainder for the next tick
                    // instead of spinning on a full real-time ring buffer.
                    self.pending_out
                        .extend_from_slice(&self.io_scratch[written..read]);
                    return Ok((total_written, true));
                }
            }
        }
        Ok((total_written, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decoder::test_helpers::build_pcm16_wav;
    use crate::output::CaptureAudioOutput;
    use nmp_core::{PolicyStatus, ProviderId};

    fn local_policy() -> PlaybackPolicyContext {
        PlaybackPolicyContext::new(
            PolicyGate {
                provider: ProviderId::Local,
                status: PolicyStatus::ApprovedNative,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "ADR-001".to_string(),
                notes: "Local user-owned files".to_string(),
            },
            PlaybackBackend::NativeAuthorized,
        )
    }

    fn spotify_sdk_policy() -> PlaybackPolicyContext {
        PlaybackPolicyContext::new(
            PolicyGate {
                provider: ProviderId::Spotify,
                status: PolicyStatus::RequiresApproval,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "ADR-002".to_string(),
                notes: "Spotify SDK prohibits DSP manipulation".to_string(),
            },
            PlaybackBackend::OfficialSdk,
        )
    }

    fn remote_control_policy() -> PlaybackPolicyContext {
        PlaybackPolicyContext::new(
            PolicyGate {
                provider: ProviderId::Local,
                status: PolicyStatus::ApprovedNative,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "ADR-003".to_string(),
                notes: "Remote device playback".to_string(),
            },
            PlaybackBackend::RemoteControl,
        )
    }

    fn synthetic_metadata(
        sample_rate_hz: u32,
        channels: u16,
        frames: usize,
        title: &str,
    ) -> DecodedMetadata {
        DecodedMetadata {
            duration_ms: (frames as u64).saturating_mul(1000) / u64::from(sample_rate_hz),
            sample_rate_hz,
            channels,
            codec: "PCM".to_string(),
            title: Some(title.to_string()),
            artist: None,
            album: None,
        }
    }

    #[test]
    fn dsp_policy_allows_local_and_blocks_spotify_and_remote() {
        let mut engine = AudioEngine::new(CaptureAudioOutput::default());
        engine.eq_mut().enabled = true;
        engine.eq_mut().set_band_gain(5, 9.0);

        let local = local_policy();
        let spotify = spotify_sdk_policy();
        let remote = remote_control_policy();

        // 1. Direct apply_dsp succeeds for Local + NativeAuthorized.
        let original: Vec<f32> = (0..512)
            .flat_map(|n| {
                let s = 0.2 * (2.0 * std::f32::consts::PI * 1000.0 * n as f32 / 44_100.0).sin();
                [s, s]
            })
            .collect();
        let mut local_buf = original.clone();
        engine
            .apply_dsp(&mut local_buf, 2, &local.gate, local.backend)
            .expect("Local NativeAuthorized must allow DSP");
        assert_ne!(local_buf, original, "EQ should modify local audio");

        // 2. Direct apply_dsp rejects Spotify OfficialSdk and leaves samples bit-exact.
        let mut spotify_buf = original.clone();
        let err = engine
            .apply_dsp(&mut spotify_buf, 2, &spotify.gate, spotify.backend)
            .expect_err("Spotify OfficialSdk must reject DSP");
        assert!(matches!(
            err,
            AudioError::DspDisallowedByPolicy {
                provider: ProviderId::Spotify,
                backend: PlaybackBackend::OfficialSdk,
            }
        ));
        assert_eq!(spotify_buf, original, "rejected DSP must not touch samples");

        // 3. Direct apply_dsp rejects RemoteControl backend even if gate allows DSP.
        let mut remote_buf = original.clone();
        assert!(matches!(
            engine.apply_dsp(&mut remote_buf, 2, &remote.gate, remote.backend),
            Err(AudioError::DspDisallowedByPolicy {
                backend: PlaybackBackend::RemoteControl,
                ..
            })
        ));
        assert_eq!(remote_buf, original);

        // 4. Playback render_frames automatically bypasses EQ when track policy forbids DSP.
        let meta = synthetic_metadata(44_100, 2, 512, "Spotify Track");
        engine
            .load_pcm(meta, original.clone(), spotify)
            .expect("load track");
        assert!(!engine.is_dsp_allowed());
        assert!(engine.set_eq_enabled(true).is_err());

        // Even if someone forces eq.enabled = true directly, render_frames STILL bypasses EQ!
        engine.eq_mut().enabled = true;
        let rendered = engine.render_frames(512).expect("render");
        assert_eq!(rendered, 512);
        assert_eq!(
            engine.output().captured_samples(),
            original.as_slice(),
            "EQ must be completely bypassed during playback for disallowed sources"
        );
    }

    #[test]
    fn gapless_preload_transitions_without_flush_on_matching_format() {
        let mut engine = AudioEngine::new(CaptureAudioOutput::default());
        let policy = local_policy();

        let track_a_samples = vec![0.25_f32; 100 * 2];
        let track_b_samples = vec![-0.5_f32; 100 * 2];

        engine
            .load_pcm(
                synthetic_metadata(44_100, 2, 100, "Track A"),
                track_a_samples.clone(),
                policy.clone(),
            )
            .expect("load track A");
        engine
            .preload_next_pcm(
                synthetic_metadata(44_100, 2, 100, "Track B"),
                track_b_samples.clone(),
                policy,
            )
            .expect("preload track B");
        assert!(engine.has_preloaded_next());

        // Render 150 frames across the boundary: 100 from Track A + 50 from Track B seamlessly.
        let rendered = engine.render_frames(150).expect("render across boundary");
        assert_eq!(rendered, 150);
        assert_eq!(engine.output().flush_count(), 0);
        assert!(!engine.has_preloaded_next());
        assert_eq!(
            engine.current_metadata().and_then(|m| m.title.as_deref()),
            Some("Track B")
        );

        let captured = engine.output().captured_samples();
        assert_eq!(captured.len(), 300);
        assert!(captured[..200].iter().all(|&s| (s - 0.25).abs() < 1e-6));
        assert!(captured[200..].iter().all(|&s| (s + 0.5).abs() < 1e-6));
    }

    #[test]
    fn sample_rate_change_reconfigures_output_and_eq() {
        let mut engine = AudioEngine::new(CaptureAudioOutput::default());
        let policy = local_policy();

        engine
            .load_pcm(
                synthetic_metadata(44_100, 2, 64, "44.1k Track"),
                vec![0.1_f32; 64 * 2],
                policy.clone(),
            )
            .expect("load 44.1k track");
        engine
            .preload_next_pcm(
                synthetic_metadata(48_000, 2, 64, "48k Track"),
                vec![0.2_f32; 64 * 2],
                policy,
            )
            .expect("preload 48k track");

        let first = engine.render_frames(128).expect("render first track");
        assert_eq!(first, 64);
        assert_eq!(engine.current_format().sample_rate_hz, 48_000);
        assert_eq!(engine.eq().sample_rate_hz(), 48_000);
        assert_eq!(engine.output().flush_count(), 1);
        assert_eq!(
            engine.current_metadata().and_then(|m| m.title.as_deref()),
            Some("48k Track")
        );

        let second = engine.render_frames(64).expect("render second track");
        assert_eq!(second, 64);
        assert!(engine.is_track_ended());
    }

    #[test]
    fn wav_load_seek_volume_and_mute() {
        let sample_rate = 44_100;
        let frames = 4_410; // 100 ms
        let samples = vec![0.4_f32; frames * 2];
        let wav = build_pcm16_wav(sample_rate, 2, &samples);

        let mut engine = AudioEngine::new(CaptureAudioOutput::default());
        let meta = engine
            .load_bytes(wav, Some("wav"), local_policy())
            .expect("load wav bytes");
        assert_eq!(meta.duration_ms, 100);

        engine.set_volume(0.5);
        engine.seek_ms(50).expect("seek to 50ms");
        assert_eq!(engine.position_ms(), 50);

        // Out-of-bounds seek returns SeekOutOfBounds.
        assert!(matches!(
            engine.seek_ms(500),
            Err(AudioError::SeekOutOfBounds { .. })
        ));

        let rendered = engine.render_frames(100).expect("render");
        assert_eq!(rendered, 100);
        assert!(engine
            .output()
            .captured_samples()
            .iter()
            .all(|&s| (s - 0.2).abs() < 1e-3));

        engine.output_mut().clear();
        engine.set_muted(true);
        engine.render_frames(50).expect("render muted");
        assert!(engine.output().captured_samples().iter().all(|&s| s == 0.0));
    }

    /// Test sink simulating a bounded CPAL ring buffer that can report either exact
    /// capacity (`report_available_space = true`) or the trait default `usize::MAX`
    /// (`report_available_space = false`, like wrapper backends).
    struct BoundedRingAudioOutput {
        format: AudioFormat,
        capacity_samples: usize,
        queued: Vec<f32>,
        all_drained: Vec<f32>,
        report_available_space: bool,
    }

    impl BoundedRingAudioOutput {
        fn new(capacity_samples: usize, report_available_space: bool) -> Self {
            Self {
                format: AudioFormat {
                    sample_rate_hz: 48_000,
                    channels: 2,
                },
                capacity_samples,
                queued: Vec::with_capacity(capacity_samples),
                all_drained: Vec::new(),
                report_available_space,
            }
        }

        fn drain_samples(&mut self, max_samples: usize) {
            let n = max_samples.min(self.queued.len());
            self.all_drained.extend(self.queued.drain(..n));
        }
    }

    impl AudioOutputBackend for BoundedRingAudioOutput {
        fn name(&self) -> &str {
            "bounded-test"
        }

        fn list_devices(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
            Ok(Vec::new())
        }

        fn write_samples(&mut self, samples: &[f32]) -> Result<usize, AudioError> {
            let free = self.capacity_samples.saturating_sub(self.queued.len());
            let n = samples.len().min(free);
            self.queued.extend_from_slice(&samples[..n]);
            Ok(n)
        }

        fn current_format(&self) -> AudioFormat {
            self.format
        }

        fn set_format(&mut self, format: AudioFormat) -> Result<(), AudioError> {
            self.format = format;
            Ok(())
        }

        fn flush(&mut self) -> Result<(), AudioError> {
            self.queued.clear();
            Ok(())
        }

        fn available_space(&self) -> usize {
            if self.report_available_space {
                self.capacity_samples.saturating_sub(self.queued.len())
            } else {
                usize::MAX
            }
        }
    }

    #[test]
    fn render_frames_paces_bounded_output_without_dropping_samples() {
        let total_frames = 2500;
        let expected: Vec<f32> = (0..(total_frames * 2))
            .map(|i| ((i % 97) as f32 - 48.0) / 100.0)
            .collect();

        // Test both: (a) backend reporting exact available_space(), and
        // (b) backend using default usize::MAX available_space() with partial writes.
        for report_space in [true, false] {
            for enable_eq in [false, true] {
                let mut ref_engine = AudioEngine::new(CaptureAudioOutput::new(AudioFormat {
                    sample_rate_hz: 48_000,
                    channels: 2,
                }));
                if enable_eq {
                    ref_engine.eq_mut().enabled = true;
                    ref_engine.eq_mut().set_band_gain(5, 6.0);
                }
                ref_engine
                    .load_pcm(
                        synthetic_metadata(48_000, 2, total_frames, "Reference"),
                        expected.clone(),
                        local_policy(),
                    )
                    .expect("load ref");
                ref_engine
                    .render_frames(total_frames)
                    .expect("render ref");
                let reference_pcm = ref_engine.output().captured_samples().to_vec();

                // Simulate a tiny 256-sample (~2.6ms) CPAL buffer pumped at 2.67x overspeed
                // (requesting 1024 frames while hardware drains only 384 frames per tick).
                let mut engine = AudioEngine::new(BoundedRingAudioOutput::new(512, report_space));
                if enable_eq {
                    engine.eq_mut().enabled = true;
                    engine.eq_mut().set_band_gain(5, 6.0);
                }
                engine
                    .load_pcm(
                        synthetic_metadata(48_000, 2, total_frames, "Paced"),
                        expected.clone(),
                        local_policy(),
                    )
                    .expect("load paced");

                let mut safety_ticks = 0;
                while !engine.is_track_ended() && safety_ticks < 200 {
                    // Call render_frames(1024) repeatedly even when buffer is completely full!
                    let _ = engine
                        .render_frames(1024)
                        .expect("full output must pace cleanly, never error");
                    // Calling again immediately while still full must return Ok(0) and drop nothing.
                    assert_eq!(engine.render_frames(1024).expect("full retry"), 0);
                    // Hardware callback drains 180 frames (360 samples) — non-multiple of chunk size.
                    engine.output_mut().drain_samples(360);
                    safety_ticks += 1;
                }
                engine.output_mut().drain_samples(usize::MAX);

                assert!(
                    engine.is_track_ended(),
                    "track should complete cleanly (report_space={report_space}, eq={enable_eq})"
                );
                assert_eq!(
                    engine.output().all_drained.len(),
                    reference_pcm.len(),
                    "zero samples may be dropped (report_space={report_space}, eq={enable_eq})"
                );
                assert_eq!(
                    engine.output().all_drained,
                    reference_pcm,
                    "paced output must be bit-exact (report_space={report_space}, eq={enable_eq})"
                );
            }
        }
    }

    #[test]
    fn streaming_file_playback_with_eq_has_zero_sample_drops_and_bounded_ram() {
        use crate::decoder::decode_file;
        use std::io::Write;

        let sample_rate = 48_000_u32;
        let channels = 2_u16;
        // 1.5 seconds stereo = 72,000 frames = 144,000 samples (576 KiB if decoded all at once,
        // streamed in <= 4096-sample chunks instead!).
        let total_frames = 72_000_usize;
        let mut raw_pcm = Vec::with_capacity(total_frames * usize::from(channels));
        for n in 0..total_frames {
            let t = n as f32 / sample_rate as f32;
            let l = 0.35 * (2.0 * std::f32::consts::PI * 220.0 * t).sin();
            let r = 0.25 * (2.0 * std::f32::consts::PI * 1_000.0 * t).cos();
            raw_pcm.push(l);
            raw_pcm.push(r);
        }
        let wav = build_pcm16_wav(sample_rate, channels, &raw_pcm);

        let mut tmp = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile()
            .expect("create temp wav");
        tmp.write_all(&wav).expect("write wav");
        tmp.flush().expect("flush wav");

        // Reference: full decode + load_pcm + EQ + CaptureAudioOutput
        let (ref_meta, ref_samples) = decode_file(tmp.path()).expect("ref decode_file");
        let mut ref_engine = AudioEngine::new(CaptureAudioOutput::new(AudioFormat {
            sample_rate_hz: sample_rate,
            channels,
        }));
        ref_engine
            .load_pcm(ref_meta, ref_samples, local_policy())
            .expect("load ref pcm");
        ref_engine.set_eq_enabled(true).expect("enable ref eq");
        ref_engine.eq_mut().set_band_gain(2, 4.5);
        ref_engine.eq_mut().set_band_gain(7, -3.0);
        while !ref_engine.is_track_ended() {
            ref_engine.render_frames(1024).expect("render ref");
        }
        let reference_out = ref_engine.output().captured_samples().to_vec();
        assert_eq!(reference_out.len(), total_frames * usize::from(channels));

        // Streaming engine: load_file (uses StreamingSymphoniaDecoder) + same EQ + bounded pacing!
        for report_space in [true, false] {
            let mut stream_engine =
                AudioEngine::new(BoundedRingAudioOutput::new(1024, report_space));
            stream_engine
                .load_file(tmp.path(), local_policy())
                .expect("streaming load_file");
            stream_engine
                .set_eq_enabled(true)
                .expect("enable streaming eq");
            stream_engine.eq_mut().set_band_gain(2, 4.5);
            stream_engine.eq_mut().set_band_gain(7, -3.0);

            let mut max_working_bytes = stream_engine.active_working_buffer_bytes();
            let mut ticks = 0usize;
            while !stream_engine.is_track_ended() && ticks < 2_000 {
                let _ = stream_engine
                    .render_frames(1024)
                    .expect("streaming render_frames");
                max_working_bytes =
                    max_working_bytes.max(stream_engine.active_working_buffer_bytes());
                // Drain non-power-of-two sample count to stress partial writes & pending_out!
                stream_engine.output_mut().drain_samples(540);
                ticks += 1;
            }
            stream_engine.output_mut().drain_samples(usize::MAX);

            assert!(
                stream_engine.is_track_ended(),
                "streaming file track should finish cleanly (report_space={report_space})"
            );
            assert!(
                max_working_bytes <= 1024 * 1024,
                "streaming working buffer must remain <= 1 MiB, got {max_working_bytes} bytes"
            );
            assert_eq!(
                stream_engine.output().all_drained.len(),
                reference_out.len(),
                "zero samples may be dropped during streaming EQ playback"
            );
            assert_eq!(
                stream_engine.output().all_drained,
                reference_out,
                "streaming EQ playback must match full PCM reference bit-for-bit"
            );
        }
    }
}
