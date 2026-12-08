//! Real-time digital signal processing (DSP): 10-band graphic peaking equalizer,
//! ReplayGain scaling, and soft-clip ceiling limiter.

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

/// Number of bands in [`TenBandEq`].
pub const EQ_BAND_COUNT: usize = 10;

/// Standard ISO-octave center frequencies (Hz) for [`TenBandEq`].
pub const EQ_BAND_FREQUENCIES_HZ: [f32; EQ_BAND_COUNT] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

/// Minimum allowed per-band EQ gain in decibels.
pub const EQ_MIN_GAIN_DB: f32 = -12.0;

/// Maximum allowed per-band EQ gain in decibels.
pub const EQ_MAX_GAIN_DB: f32 = 12.0;

/// Default Q factor for 1-octave peaking EQ bands (`sqrt(2)`).
const EQ_PEAKING_Q: f64 = std::f64::consts::SQRT_2;

/// Soft-clip limiter ceiling (never exceeded by output samples).
pub const SOFT_CLIP_CEILING: f32 = 0.99;

/// Linear knee threshold below which [`soft_clip_sample`] is bit-exact transparent.
const SOFT_CLIP_KNEE: f32 = 0.85;

/// Default number of per-channel biquad delay state slots pre-allocated in [`TenBandEq`]
/// so mono, stereo, quad, 5.1, and 7.1 playback never reallocates inside hot audio loops.
pub const DEFAULT_PREALLOCATED_EQ_CHANNELS: usize = 8;

/// Normalized biquad filter coefficients (Direct Form II Transposed).
#[derive(Clone, Copy, Debug)]
struct BiquadCoeffs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    is_identity: bool,
}

impl BiquadCoeffs {
    const IDENTITY: Self = Self {
        b0: 1.0,
        b1: 0.0,
        b2: 0.0,
        a1: 0.0,
        a2: 0.0,
        is_identity: true,
    };

    /// Computes Audio EQ Cookbook peaking EQ coefficients for the given center
    /// frequency, sample rate, Q factor, and gain in dB.
    fn peaking(center_hz: f64, sample_rate_hz: f64, q: f64, gain_db: f64) -> Self {
        // Bypass cleanly for zero gain, invalid sample rate, or bands at/above Nyquist.
        if gain_db.abs() < 1e-4 || sample_rate_hz <= 0.0 || center_hz >= 0.49 * sample_rate_hz {
            return Self::IDENTITY;
        }

        let a = 10.0_f64.powf(gain_db / 40.0);
        let omega = 2.0 * PI * center_hz / sample_rate_hz;
        let cos_w = omega.cos();
        let sin_w = omega.sin();
        let alpha = sin_w / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            is_identity: false,
        }
    }
}

/// Per-channel, per-band Direct Form II Transposed delay state.
#[derive(Clone, Copy, Debug, Default)]
struct BiquadState {
    z1: f64,
    z2: f64,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, x: f64, c: &BiquadCoeffs) -> f64 {
        if c.is_identity {
            return x;
        }
        let y = c.b0 * x + self.z1;
        let mut z1 = c.b1 * x - c.a1 * y + self.z2;
        let mut z2 = c.b2 * x - c.a2 * y;

        // Flush tiny subnormal tails to zero to prevent denormal CPU slowdowns.
        if z1.abs() < 1e-30 {
            z1 = 0.0;
        }
        if z2.abs() < 1e-30 {
            z2 = 0.0;
        }
        self.z1 = z1;
        self.z2 = z2;
        y
    }
}

#[inline]
fn clamp_gain_db(gain_db: f32) -> f32 {
    if gain_db.is_finite() {
        gain_db.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
    } else {
        0.0
    }
}

#[inline]
fn gains_differ(a: &[f32; EQ_BAND_COUNT], b: &[f32; EQ_BAND_COUNT]) -> bool {
    a.iter()
        .zip(b.iter())
        .any(|(x, y)| x.to_bits() != y.to_bits())
}

/// 10-band peaking biquad graphic equalizer with per-channel state and dynamic
/// sample-rate recalculation.
#[derive(Clone, Debug)]
pub struct TenBandEq {
    /// When `false`, [`TenBandEq::process_interleaved`] is a zero-cost passthrough.
    pub enabled: bool,
    /// Per-band gain in dB, clamped to `[-12.0, 12.0]` dB.
    pub gains_db: [f32; EQ_BAND_COUNT],
    sample_rate_hz: u32,
    applied_gains_db: [f32; EQ_BAND_COUNT],
    coeffs: [BiquadCoeffs; EQ_BAND_COUNT],
    channel_states: Vec<[BiquadState; EQ_BAND_COUNT]>,
}

impl Default for TenBandEq {
    fn default() -> Self {
        Self::new(44_100)
    }
}

impl TenBandEq {
    /// Creates a new flat (0 dB), disabled 10-band equalizer configured for `sample_rate_hz`.
    #[must_use]
    pub fn new(sample_rate_hz: u32) -> Self {
        let rate = sample_rate_hz.max(1);
        let mut eq = Self {
            enabled: false,
            gains_db: [0.0; EQ_BAND_COUNT],
            sample_rate_hz: rate,
            applied_gains_db: [0.0; EQ_BAND_COUNT],
            coeffs: [BiquadCoeffs::IDENTITY; EQ_BAND_COUNT],
            channel_states: vec![
                [BiquadState::default(); EQ_BAND_COUNT];
                DEFAULT_PREALLOCATED_EQ_CHANNELS
            ],
        };
        eq.recalculate_coefficients();
        eq
    }

    /// Pre-allocates per-channel filter delay state for `channels` and configures
    /// `sample_rate_hz` prior to entering the hot audio loop, resetting delay lines.
    pub fn prepare(&mut self, sample_rate_hz: u32, channels: usize) {
        self.prepare_channels(channels);
        let rate = sample_rate_hz.max(1);
        if rate != self.sample_rate_hz {
            self.sample_rate_hz = rate;
            self.recalculate_coefficients();
        }
        self.reset_state();
    }

    /// Ensures per-channel biquad state storage can accommodate at least `channels`
    /// without shrinking existing capacity.
    pub fn prepare_channels(&mut self, channels: usize) {
        if channels > self.channel_states.len() {
            self.channel_states
                .resize(channels, [BiquadState::default(); EQ_BAND_COUNT]);
        }
    }

    /// Returns the number of pre-allocated channel state slots currently available.
    #[must_use]
    pub fn preallocated_channels(&self) -> usize {
        self.channel_states.len()
    }

    /// Returns the sample rate (Hz) currently used for filter coefficients.
    #[must_use]
    pub fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    /// Updates the sample rate and recalculates all 10 biquad filter bands.
    /// Resets per-channel filter delay lines when the sample rate changes.
    pub fn set_sample_rate(&mut self, sample_rate_hz: u32) {
        let rate = sample_rate_hz.max(1);
        if rate != self.sample_rate_hz {
            self.sample_rate_hz = rate;
            self.recalculate_coefficients();
            self.reset_state();
        }
    }

    /// Sets the gain (dB) of a single band (`0..10`), clamped to `-12.0..=12.0` dB.
    pub fn set_band_gain(&mut self, band: usize, gain_db: f32) {
        if band >= EQ_BAND_COUNT {
            return;
        }
        let clamped = clamp_gain_db(gain_db);
        self.gains_db[band] = clamped;
        self.applied_gains_db[band] = clamped;
        self.coeffs[band] = BiquadCoeffs::peaking(
            f64::from(EQ_BAND_FREQUENCIES_HZ[band]),
            f64::from(self.sample_rate_hz),
            EQ_PEAKING_Q,
            f64::from(clamped),
        );
    }

    /// Replaces all 10 band gains (dB), clamping each to `-12.0..=12.0` dB.
    pub fn set_gains(&mut self, gains_db: [f32; EQ_BAND_COUNT]) {
        for (dst, src) in self.gains_db.iter_mut().zip(gains_db.iter()) {
            *dst = clamp_gain_db(*src);
        }
        self.recalculate_coefficients();
    }

    /// Resets all per-channel biquad filter delay states to zero (e.g., on seek or track switch).
    pub fn reset_state(&mut self) {
        for ch in &mut self.channel_states {
            *ch = [BiquadState::default(); EQ_BAND_COUNT];
        }
    }

    /// Processes interleaved `f32` PCM samples in-place across `channels`.
    ///
    /// When `self.enabled` is `false`, returns immediately without modifying `samples`.
    pub fn process_interleaved(&mut self, samples: &mut [f32], channels: usize) {
        if !self.enabled || channels == 0 || samples.is_empty() {
            return;
        }

        if gains_differ(&self.gains_db, &self.applied_gains_db) {
            self.recalculate_coefficients();
        }

        if channels > self.channel_states.len() {
            self.channel_states
                .resize(channels, [BiquadState::default(); EQ_BAND_COUNT]);
        }

        let active_states = &mut self.channel_states[..channels];
        for frame in samples.chunks_exact_mut(channels) {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = f64::from(*sample);
                if !x.is_finite() {
                    x = 0.0;
                }
                let states = &mut active_states[ch];
                for (band, coeff) in self.coeffs.iter().enumerate() {
                    x = states[band].process(x, coeff);
                }
                *sample = x as f32;
            }
        }
    }

    fn recalculate_coefficients(&mut self) {
        let rate = f64::from(self.sample_rate_hz);
        for (band, &freq_hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
            let clamped = clamp_gain_db(self.gains_db[band]);
            self.gains_db[band] = clamped;
            self.applied_gains_db[band] = clamped;
            self.coeffs[band] =
                BiquadCoeffs::peaking(f64::from(freq_hz), rate, EQ_PEAKING_Q, f64::from(clamped));
        }
    }
}

/// ReplayGain loudness normalization configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplayGainConfig {
    /// Whether ReplayGain adjustment is active.
    pub enabled: bool,
    /// User preamp offset in dB (typically `-12.0..=12.0`).
    pub preamp_db: f32,
    /// Track-specific ReplayGain value in dB, if present in metadata.
    pub track_gain_db: Option<f32>,
}

impl Default for ReplayGainConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            preamp_db: 0.0,
            track_gain_db: None,
        }
    }
}

impl ReplayGainConfig {
    /// Computes the linear amplitude multiplier for the current ReplayGain configuration.
    ///
    /// Returns `1.0` when disabled.
    #[must_use]
    pub fn gain_linear(&self) -> f32 {
        if !self.enabled {
            return 1.0;
        }
        let preamp = if self.preamp_db.is_finite() {
            self.preamp_db
        } else {
            0.0
        };
        let track = self.track_gain_db.filter(|v| v.is_finite()).unwrap_or(0.0);
        let total_db = (preamp + track).clamp(-24.0, 24.0);
        10.0_f32.powf(total_db / 20.0)
    }

    /// Applies ReplayGain scaling and the soft-clip ceiling limiter to `samples` in-place.
    pub fn process_samples(&self, samples: &mut [f32]) {
        if !self.enabled {
            return;
        }
        let gain = self.gain_linear();
        for sample in samples.iter_mut() {
            *sample = soft_clip_sample(*sample * gain);
        }
    }
}

/// Applies a smooth `tanh`-style soft-clip limiter with a strict ceiling at `0.99`.
///
/// - Samples with `|x| <= 0.85` pass through transparently without distortion.
/// - Samples above `0.85` smoothly saturate via `tanh`, asymptotically approaching
///   `SOFT_CLIP_CEILING` (`0.99`) with C1 continuity at the knee.
/// - Non-finite samples (`NaN` / `±inf`) are safely clamped to `0.0`.
#[inline]
#[must_use]
pub fn soft_clip_sample(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    let abs = sample.abs();
    if abs <= SOFT_CLIP_KNEE {
        return sample;
    }
    let headroom = SOFT_CLIP_CEILING - SOFT_CLIP_KNEE;
    let shaped = SOFT_CLIP_KNEE + headroom * ((abs - SOFT_CLIP_KNEE) / headroom).tanh();
    sample.signum() * shaped.min(SOFT_CLIP_CEILING)
}

/// Applies [`soft_clip_sample`] in-place to every sample in `samples`.
pub fn soft_clip_buffer(samples: &mut [f32]) {
    for sample in samples.iter_mut() {
        *sample = soft_clip_sample(*sample);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generate_sine_interleaved(
        freq_hz: f32,
        sample_rate_hz: u32,
        frames: usize,
        channels: usize,
        amplitude: f32,
    ) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames * channels);
        for n in 0..frames {
            let t = n as f32 / sample_rate_hz as f32;
            let s = amplitude * (2.0 * std::f32::consts::PI * freq_hz * t).sin();
            for _ in 0..channels {
                out.push(s);
            }
        }
        out
    }

    fn rms(samples: &[f32]) -> f32 {
        let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
        (sum_sq / samples.len().max(1) as f64).sqrt() as f32
    }

    #[test]
    fn eq_bypass_is_bit_exact() {
        let mut eq = TenBandEq::new(48_000);
        eq.set_band_gain(5, 12.0); // +12 dB at 1 kHz
        eq.enabled = false;

        let original = generate_sine_interleaved(1000.0, 48_000, 1024, 2, 0.25);
        let mut processed = original.clone();
        eq.process_interleaved(&mut processed, 2);

        assert_eq!(processed, original);
    }

    #[test]
    fn eq_boost_and_cut_frequency_response() {
        let sample_rate = 48_000;
        let frames = 4096;

        // Boost 1000 Hz band (index 5) by +6 dB (~2x amplitude).
        let mut eq = TenBandEq::new(sample_rate);
        eq.enabled = true;
        eq.set_band_gain(5, 6.0);

        let mut sine_1k = generate_sine_interleaved(1000.0, sample_rate, frames, 2, 0.2);
        let rms_1k_before = rms(&sine_1k[2048..]);
        eq.process_interleaved(&mut sine_1k, 2);
        let rms_1k_after = rms(&sine_1k[2048..]);
        let ratio_1k = rms_1k_after / rms_1k_before;
        // +6 dB = 10^(6/20) ~= 1.995
        assert!(
            (ratio_1k - 1.995).abs() < 0.12,
            "expected ~1.995x boost at 1kHz, got {ratio_1k}"
        );

        // Distant frequency (62.5 Hz) should be nearly untouched.
        eq.reset_state();
        let mut sine_62 = generate_sine_interleaved(62.5, sample_rate, frames, 2, 0.2);
        let rms_62_before = rms(&sine_62[2048..]);
        eq.process_interleaved(&mut sine_62, 2);
        let rms_62_after = rms(&sine_62[2048..]);
        let ratio_62 = rms_62_after / rms_62_before;
        assert!(
            (ratio_62 - 1.0).abs() < 0.08,
            "expected ~1.0x pass-through at 62.5Hz, got {ratio_62}"
        );

        // Cut 1000 Hz band by -6 dB (~0.501x amplitude).
        eq.set_band_gain(5, -6.0);
        eq.reset_state();
        let mut sine_1k_cut = generate_sine_interleaved(1000.0, sample_rate, frames, 2, 0.2);
        let rms_cut_before = rms(&sine_1k_cut[2048..]);
        eq.process_interleaved(&mut sine_1k_cut, 2);
        let rms_cut_after = rms(&sine_1k_cut[2048..]);
        let ratio_cut = rms_cut_after / rms_cut_before;
        assert!(
            (ratio_cut - 0.501).abs() < 0.06,
            "expected ~0.501x cut at 1kHz, got {ratio_cut}"
        );
    }

    #[test]
    fn eq_clamps_gains_and_handles_low_sample_rate_nyquist() {
        let mut eq = TenBandEq::new(22_050);
        eq.enabled = true;
        eq.set_band_gain(9, 42.0); // 16 kHz > Nyquist (11.025 kHz) and > +12 dB
        assert_eq!(eq.gains_db[9], EQ_MAX_GAIN_DB);

        eq.set_band_gain(0, -99.0);
        assert_eq!(eq.gains_db[0], EQ_MIN_GAIN_DB);

        let mut buf = generate_sine_interleaved(1000.0, 22_050, 512, 2, 0.25);
        eq.process_interleaved(&mut buf, 2);
        assert!(buf.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn eq_keeps_stereo_channels_independent() {
        let mut eq = TenBandEq::new(48_000);
        eq.enabled = true;
        eq.set_band_gain(5, 9.0);

        // Signal only on left channel; right channel is silent.
        let mut buf = vec![0.0_f32; 256 * 2];
        for i in 0..256 {
            buf[i * 2] = (i as f32 * 0.2).sin() * 0.3;
        }
        eq.process_interleaved(&mut buf, 2);

        for i in 0..256 {
            assert_eq!(buf[i * 2 + 1], 0.0, "right channel should remain silent");
        }
    }

    #[test]
    fn replay_gain_linear_and_soft_clip_ceiling() {
        let disabled = ReplayGainConfig {
            enabled: false,
            preamp_db: 6.0,
            track_gain_db: Some(-6.0),
        };
        assert_eq!(disabled.gain_linear(), 1.0);

        let cfg = ReplayGainConfig {
            enabled: true,
            preamp_db: 3.0,
            track_gain_db: Some(-9.0),
        };
        // Net -6 dB -> ~0.501187
        assert!((cfg.gain_linear() - 0.501_187_2).abs() < 1e-4);

        // Transparent below knee.
        assert_eq!(soft_clip_sample(0.5), 0.5);
        assert_eq!(soft_clip_sample(-0.8), -0.8);

        // Extreme overload must stay strictly bounded at or below 0.99.
        let hot = ReplayGainConfig {
            enabled: true,
            preamp_db: 18.0,
            track_gain_db: Some(6.0),
        };
        let mut samples = vec![0.9, -0.9, 5.0, -10.0, f32::NAN, f32::INFINITY];
        hot.process_samples(&mut samples);

        for &s in &samples {
            assert!(s.is_finite(), "output sample must be finite");
            assert!(
                s.abs() <= SOFT_CLIP_CEILING,
                "sample {s} exceeded soft clip ceiling {SOFT_CLIP_CEILING}"
            );
        }
        assert!(samples[2] > 0.95);
        assert!(samples[3] < -0.95);
        assert_eq!(samples[4], 0.0);
        assert_eq!(samples[5], 0.0);
    }

    #[test]
    fn eq_preallocated_channel_states_avoid_reallocation_in_hot_loop() {
        let mut eq = TenBandEq::new(48_000);
        eq.enabled = true;
        eq.set_band_gain(5, 6.0);

        assert!(eq.preallocated_channels() >= DEFAULT_PREALLOCATED_EQ_CHANNELS);
        let initial_ptr = eq.channel_states.as_ptr();
        let initial_cap = eq.channel_states.capacity();

        // Switching across mono, stereo, quad, 5.1, and 7.1 must never reallocate or shrink.
        for ch in [1usize, 2, 4, 6, 8, 2, 1] {
            let mut buf = generate_sine_interleaved(1000.0, 48_000, 128, ch, 0.25);
            eq.process_interleaved(&mut buf, ch);
            assert_eq!(
                eq.channel_states.as_ptr(),
                initial_ptr,
                "channel_states reallocated for {ch} channels"
            );
            assert_eq!(eq.channel_states.capacity(), initial_cap);
            assert!(buf.iter().all(|s| s.is_finite()));
        }

        // Calling prepare() pre-allocates exotic high channel counts before the loop.
        eq.prepare(96_000, 16);
        assert_eq!(eq.sample_rate_hz(), 96_000);
        assert!(eq.preallocated_channels() >= 16);
        let prepared_ptr = eq.channel_states.as_ptr();
        let prepared_cap = eq.channel_states.capacity();
        let mut buf16 = generate_sine_interleaved(1000.0, 96_000, 64, 16, 0.2);
        eq.process_interleaved(&mut buf16, 16);
        assert_eq!(eq.channel_states.as_ptr(), prepared_ptr);
        assert_eq!(eq.channel_states.capacity(), prepared_cap);
    }
}
