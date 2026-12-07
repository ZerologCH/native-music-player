//! High-level audio playback engine integrating Symphonia decoding, lock-free
//! SPSC ring buffering, 10-band EQ, ReplayGain + soft-clip limiting, gapless
//! next-track preloading, sample-rate transitions, and strict policy enforcement.

use crate::decoder::{decode_bytes, decode_file, AudioFormat, DecodedMetadata};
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

/// Decoded PCM track resident in the engine ready for playback or gapless handoff.
#[derive(Clone, Debug)]
pub struct LoadedTrack {
    pub metadata: DecodedMetadata,
    pub samples: Vec<f32>,
    pub cursor_sample: usize,
    pub policy: PlaybackPolicyContext,
}

impl LoadedTrack {
    fn new(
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
            samples,
            cursor_sample: 0,
            policy,
        })
    }

    #[inline]
    fn channels(&self) -> usize {
        usize::from(self.metadata.channels)
    }

    #[inline]
    fn total_frames(&self) -> usize {
        self.samples.len() / self.channels()
    }

    #[inline]
    fn remaining_frames(&self) -> usize {
        self.samples.len().saturating_sub(self.cursor_sample) / self.channels()
    }

    #[inline]
    fn current_frame(&self) -> usize {
        self.cursor_sample / self.channels()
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
        Self {
            output,
            producer,
            consumer,
            eq: TenBandEq::new(initial_format.sample_rate_hz),
            replay_gain: ReplayGainConfig::default(),
            volume: 1.0,
            muted: false,
            current_track: None,
            preloaded_next: None,
            track_ended: false,
            dsp_scratch: Vec::with_capacity(IO_SCRATCH_SAMPLES),
            io_scratch: vec![0.0_f32; IO_SCRATCH_SAMPLES],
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

    /// Decodes an audio file from disk and loads it as the active track.
    pub fn load_file(
        &mut self,
        path: &Path,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let (metadata, samples) = decode_file(path)?;
        self.load_pcm(metadata.clone(), samples, policy)?;
        Ok(metadata)
    }

    /// Decodes in-memory audio bytes and loads them as the active track.
    pub fn load_bytes(
        &mut self,
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let (metadata, samples) = decode_bytes(bytes, hint_ext)?;
        self.load_pcm(metadata.clone(), samples, policy)?;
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
        let track = LoadedTrack::new(metadata, samples, policy)?;
        let new_format = track.metadata.format();
        let had_previous = self.current_track.is_some();

        self.consumer.clear();
        if new_format != self.output.current_format() {
            self.apply_format_change(new_format)?;
        } else {
            self.eq.reset_state();
            if had_previous {
                self.output.flush()?;
            }
        }

        self.current_track = Some(track);
        self.track_ended = false;
        Ok(())
    }

    /// Preloads and decodes the next audio file for gapless playback transition.
    pub fn preload_next_file(
        &mut self,
        path: &Path,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let (metadata, samples) = decode_file(path)?;
        self.preload_next_pcm(metadata.clone(), samples, policy)?;
        Ok(metadata)
    }

    /// Preloads and decodes in-memory bytes for the next gapless track.
    pub fn preload_next_bytes(
        &mut self,
        bytes: Vec<u8>,
        hint_ext: Option<&str>,
        policy: PlaybackPolicyContext,
    ) -> Result<DecodedMetadata, AudioError> {
        let (metadata, samples) = decode_bytes(bytes, hint_ext)?;
        self.preload_next_pcm(metadata.clone(), samples, policy)?;
        Ok(metadata)
    }

    /// Preloads pre-decoded PCM samples for gapless transition when the active track finishes.
    pub fn preload_next_pcm(
        &mut self,
        metadata: DecodedMetadata,
        samples: Vec<f32>,
        policy: PlaybackPolicyContext,
    ) -> Result<(), AudioError> {
        let track = LoadedTrack::new(metadata, samples, policy)?;
        self.preloaded_next = Some(track);
        Ok(())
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
        let rate = u64::from(track.metadata.sample_rate_hz.max(1));
        (track.current_frame() as u64).saturating_mul(1000) / rate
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

        let rate = u64::from(track.metadata.sample_rate_hz);
        let target_frame = (position_ms.saturating_mul(rate) / 1000) as usize;
        let clamped_frame = target_frame.min(track.total_frames());
        track.cursor_sample = clamped_frame * track.channels();

        self.consumer.clear();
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

            let (chunk_frames, channels, policy_allows_dsp) = {
                let Some(track) = self.current_track.as_ref() else {
                    break;
                };
                let avail = track.remaining_frames();
                if avail == 0 {
                    (0, track.channels(), track.policy.dsp_allowed())
                } else {
                    (
                        avail.min(remaining_budget),
                        track.channels(),
                        track.policy.dsp_allowed(),
                    )
                }
            };

            if chunk_frames == 0 {
                let transitioned_same_format = self.handle_track_end()?;
                if transitioned_same_format {
                    continue;
                }
                break;
            }

            let sample_count = chunk_frames * channels;
            self.dsp_scratch.clear();
            {
                let track = self
                    .current_track
                    .as_mut()
                    .expect("current_track checked above");
                let start = track.cursor_sample;
                let end = start + sample_count;
                self.dsp_scratch
                    .extend_from_slice(&track.samples[start..end]);
                track.cursor_sample = end;
            }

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

            if policy_allows_dsp && (self.eq.enabled || self.replay_gain.enabled) {
                soft_clip_buffer(&mut self.dsp_scratch);
            }

            self.push_through_ringbuf_to_output()?;
            rendered_frames += chunk_frames;

            let track_finished = self
                .current_track
                .as_ref()
                .is_some_and(|t| t.remaining_frames() == 0);
            if track_finished {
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
        self.output.flush()?;
        self.output.set_format(new_format)?;
        self.eq.set_sample_rate(new_format.sample_rate_hz);
        self.eq.reset_state();
        Ok(())
    }

    fn push_through_ringbuf_to_output(&mut self) -> Result<(), AudioError> {
        let mut offset = 0;
        while offset < self.dsp_scratch.len() {
            let pushed = self.producer.push_slice(&self.dsp_scratch[offset..]);
            if pushed == 0 {
                self.drain_ringbuf_to_output()?;
                continue;
            }
            offset += pushed;
            self.drain_ringbuf_to_output()?;
        }
        Ok(())
    }

    fn drain_ringbuf_to_output(&mut self) -> Result<(), AudioError> {
        while !self.consumer.is_empty() {
            let read = self.consumer.pop_slice(&mut self.io_scratch);
            if read == 0 {
                break;
            }
            let mut written = 0;
            while written < read {
                let n = self.output.write_samples(&self.io_scratch[written..read])?;
                if n == 0 {
                    return Err(AudioError::Output(
                        "audio output backend accepted 0 samples".to_string(),
                    ));
                }
                written += n;
            }
        }
        Ok(())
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
}
