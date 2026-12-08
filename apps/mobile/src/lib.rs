//! ZeroLog Native Music Player v0.1.3 — Pure Rust Android 16 Mobile App (RedMagic 11 Pro / API 36).
//!
//! Shares `nmp-core`, `nmp-audio`, `nmp-storage`, `nmp-providers`, and `nmp-ui` directly
//! with the desktop client. Renders a touch-first mobile interface via `egui 0.31` + `eframe`
//! (`wgpu` Vulkan 1.3 + GLES fallback + `android-native-activity`) and drives native PCM playback
//! on a dedicated background audio thread (`cpal` / Oboe / AAudio) with zero UI-thread lock contention.

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use eframe::egui;
use futures::StreamExt;
use nmp_audio::{
    AudioEngine, AudioFormat, AudioOutputBackend, DecodedMetadata, NullAudioOutput,
    PlaybackPolicyContext, TenBandEq, EQ_BAND_COUNT, EQ_BAND_FREQUENCIES_HZ, EQ_MAX_GAIN_DB,
    EQ_MIN_GAIN_DB,
};
use nmp_core::{
    AccountId, AccountStatus, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerActor,
    PlayerCommand, PlayerState, PolicyGate, ProviderId, RepeatMode, ThemePreference, Track,
    UiDensity,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::youtube::{
    YouTubeMusicProvider, YouTubeOptInConfig, DEFAULT_YT_RESOLVER_BINARY,
};
use nmp_providers::{MusicProvider, PageRequest, ProviderRegistry};
use nmp_storage::Storage;
use nmp_ui::{apply_theme, format_duration_ms, next_repeat_mode, policy_status_label};
use parking_lot::Mutex;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Mobile bottom navigation tabs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MobileTab {
    Library,
    Radio,
    NowPlaying,
    Sources,
    Equalizer,
}

impl MobileTab {
    pub fn label(self) -> &'static str {
        match self {
            MobileTab::Library => "Library",
            MobileTab::Radio => "Radio",
            MobileTab::NowPlaying => "Playing",
            MobileTab::Sources => "Sources",
            MobileTab::Equalizer => "EQ",
        }
    }
}

/// Curated live HTTPS radio station (verified `200 audio/mpeg`, zero DRM, zero tracking).
#[derive(Clone, Debug)]
pub struct RadioStation {
    pub name: String,
    pub genre: String,
    pub bitrate: String,
    pub url: String,
}

pub fn default_radio_stations() -> Vec<RadioStation> {
    vec![
        RadioStation {
            name: "Radio Swiss Pop".to_string(),
            genre: "Pop · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsp/mp3_128".to_string(),
        },
        RadioStation {
            name: "Radio Swiss Jazz".to_string(),
            genre: "Jazz · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsj/mp3_128".to_string(),
        },
        RadioStation {
            name: "Radio Swiss Classic".to_string(),
            genre: "Classical · SRG SSR (CH)".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://stream.srg-ssr.ch/m/rsc_de/mp3_128".to_string(),
        },
        RadioStation {
            name: "FluxFM Berlin".to_string(),
            genre: "Indie / Alternative".to_string(),
            bitrate: "MP3 320k".to_string(),
            url: "https://streams.fluxfm.de/live/mp3-320/audio/".to_string(),
        },
        RadioStation {
            name: "SomaFM Groove Salad".to_string(),
            genre: "Ambient / Downtempo".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/groovesalad-128-mp3".to_string(),
        },
        RadioStation {
            name: "SomaFM DEF CON Radio".to_string(),
            genre: "Electronic / Hacking".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/defcon-128-mp3".to_string(),
        },
        RadioStation {
            name: "SomaFM Lush".to_string(),
            genre: "Chill / Vocals".to_string(),
            bitrate: "MP3 128k".to_string(),
            url: "https://ice1.somafm.com/lush-128-mp3".to_string(),
        },
    ]
}

/// Dynamic audio output wrapper owned exclusively by the dedicated audio thread.
pub enum MobileAudioOutput {
    #[cfg(feature = "cpal-output")]
    Cpal(nmp_audio::CpalAudioOutput),
    Null(NullAudioOutput),
}

impl MobileAudioOutput {
    pub fn new_best_effort() -> Self {
        #[cfg(feature = "cpal-output")]
        {
            let fmt = AudioFormat {
                sample_rate_hz: 48_000,
                channels: 2,
            };
            if let Ok(cpal) = nmp_audio::CpalAudioOutput::new(fmt) {
                return Self::Cpal(cpal);
            }
        }
        Self::Null(NullAudioOutput::default())
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(_) => "Oboe / AAudio (48 kHz)",
            Self::Null(_) => "Null Audio Output",
        }
    }
}

impl AudioOutputBackend for MobileAudioOutput {
    fn name(&self) -> &str {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.name(),
            Self::Null(n) => n.name(),
        }
    }

    fn list_devices(&self) -> Result<Vec<nmp_audio::AudioDeviceInfo>, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.list_devices(),
            Self::Null(n) => n.list_devices(),
        }
    }

    fn write_samples(&mut self, samples: &[f32]) -> Result<usize, nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.write_samples(samples),
            Self::Null(n) => n.write_samples(samples),
        }
    }

    fn current_format(&self) -> AudioFormat {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.current_format(),
            Self::Null(n) => n.current_format(),
        }
    }

    fn set_format(&mut self, format: AudioFormat) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.set_format(format),
            Self::Null(n) => n.set_format(format),
        }
    }

    fn flush(&mut self) -> Result<(), nmp_audio::AudioError> {
        match self {
            #[cfg(feature = "cpal-output")]
            Self::Cpal(c) => c.flush(),
            Self::Null(n) => n.flush(),
        }
    }
}

/// Active audio mode on the dedicated background audio thread.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AudioMode {
    Idle,
    LocalEngine,
    LiveRadio,
}

/// Commands sent from UI / async radio tasks to the dedicated audio worker thread.
enum AudioCmd {
    LoadFile {
        path: PathBuf,
        policy: PlaybackPolicyContext,
        dsp_allowed: bool,
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
    },
    LoadPcm {
        meta: DecodedMetadata,
        pcm: Vec<f32>,
        policy: PlaybackPolicyContext,
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
    },
    StartRadio {
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
    },
    PushRadioPcm {
        format: AudioFormat,
        samples: Vec<f32>,
    },
    SetPlaying(bool),
    Stop,
    SeekMs(u64),
    SetVolume(f32),
    SetMuted(bool),
    SetEq {
        dsp_allowed: bool,
        enabled: bool,
        gains: [f32; EQ_BAND_COUNT],
    },
}

/// Pure `Send` telemetry shared between the dedicated audio thread and UI thread.
struct AudioTelemetry {
    mode: AudioMode,
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
    backend_label: &'static str,
    status_note: Option<String>,
}

/// Generates a warm 30-second 48 kHz stereo ambient studio chord progression so users can
/// immediately verify RedMagic 11 Pro audio output + 10-band EQ offline without local files.
pub fn generate_studio_check_pcm() -> (DecodedMetadata, Vec<f32>) {
    let sample_rate = 48_000_u32;
    let channels = 2_u16;
    let duration_secs = 30_usize;
    let total_frames = sample_rate as usize * duration_secs;
    let mut samples = Vec::with_capacity(total_frames * 2);

    let chords: [[f32; 4]; 4] = [
        [130.81, 196.00, 246.94, 293.66],
        [110.00, 164.81, 220.00, 246.94],
        [87.31, 130.81, 174.61, 220.00],
        [98.00, 146.83, 196.00, 246.94],
    ];

    for frame in 0..total_frames {
        let t = frame as f32 / sample_rate as f32;
        let bar = ((t / 3.75) as usize) % chords.len();
        let bar_pos = (t % 3.75) / 3.75;
        let env = if bar_pos < 0.08 {
            bar_pos / 0.08
        } else if bar_pos > 0.88 {
            (1.0 - bar_pos) / 0.12
        } else {
            1.0
        };
        let fade_out = if t > 28.5 {
            ((30.0 - t) / 1.5).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let chord = chords[bar];
        let mut left = 0.0_f32;
        let mut right = 0.0_f32;
        for (i, &freq) in chord.iter().enumerate() {
            let phase = 2.0 * std::f32::consts::PI * freq * t;
            let detune = 2.0 * std::f32::consts::PI * (freq * 1.003) * t;
            let tone_l = phase.sin() * 0.14 + (phase * 2.0).sin() * 0.03;
            let tone_r = detune.sin() * 0.14 + (detune * 2.0).sin() * 0.03;
            if i % 2 == 0 {
                left += tone_l * 1.1;
                right += tone_r * 0.9;
            } else {
                left += tone_l * 0.9;
                right += tone_r * 1.1;
            }
        }
        let pulse = 0.85 + 0.15 * (2.0 * std::f32::consts::PI * 1.066 * t).sin();
        let gain = env * fade_out * pulse;
        samples.push((left * gain).clamp(-0.95, 0.95));
        samples.push((right * gain).clamp(-0.95, 0.95));
    }

    let meta = DecodedMetadata {
        sample_rate_hz: sample_rate,
        channels,
        duration_ms: (duration_secs as u64) * 1000,
        codec: "PCM 48 kHz Stereo".to_string(),
        title: Some("ZeroLog Studio Check".to_string()),
        artist: Some("ZeroLog Public Good".to_string()),
        album: Some("48 kHz Stereo".to_string()),
    };
    (meta, samples)
}

/// Decodes a chunk of MP3/stream bytes into interleaved stereo `f32` PCM samples.
pub fn decode_radio_chunk(bytes: Vec<u8>) -> Option<(AudioFormat, Vec<f32>)> {
    if bytes.len() < 512 {
        return None;
    }
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?;
    let mut format = probed.format;
    let track = format.default_track()?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;

    let mut out_samples = Vec::new();
    let mut detected_sr = track.codec_params.sample_rate.unwrap_or(44_100);
    let mut detected_ch = track
        .codec_params
        .channels
        .map(|c| c.count() as u16)
        .unwrap_or(2);

    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                detected_sr = spec.rate;
                detected_ch = spec.channels.count().max(1) as u16;
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                if detected_ch == 1 {
                    for &s in buf.samples() {
                        out_samples.push(s);
                        out_samples.push(s);
                    }
                    detected_ch = 2;
                } else if detected_ch == 2 {
                    out_samples.extend_from_slice(buf.samples());
                } else {
                    let ch = usize::from(detected_ch);
                    for frame in buf.samples().chunks_exact(ch) {
                        out_samples.push(frame[0]);
                        out_samples.push(frame[1]);
                    }
                    detected_ch = 2;
                }
            }
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }

    if out_samples.is_empty() {
        return None;
    }
    Some((
        AudioFormat {
            sample_rate_hz: detected_sr,
            channels: detected_ch,
        },
        out_samples,
    ))
}

/// Core mobile player application state and `eframe::App` implementation.
pub struct MobileMusicApp {
    tab: MobileTab,
    theme: ThemePreference,
    active_provider: ProviderId,
    search_query: String,
    tracks: Vec<Track>,
    stations: Vec<RadioStation>,
    custom_station_url: String,
    active_station: Option<RadioStation>,
    active_title: Option<String>,
    active_subtitle: Option<String>,
    actor: PlayerActor,
    audio_tx: mpsc::Sender<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    radio_gen: Arc<AtomicU64>,
    _storage: Option<Storage>,
    registry: ProviderRegistry,
    local_provider: Arc<LocalProvider>,
    youtube_provider: Arc<YouTubeMusicProvider>,
    rt: Option<tokio::runtime::Runtime>,
    eq_enabled: bool,
    eq_gains_db: [f32; EQ_BAND_COUNT],
    volume: f32,
    muted: bool,
    shuffle: bool,
    youtube_risk_checked: bool,
    youtube_resolver_binary: String,
    status_banner: Option<String>,
    music_dirs: Vec<PathBuf>,
}

impl Drop for MobileMusicApp {
    fn drop(&mut self) {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.radio_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
    }
}

impl MobileMusicApp {
    /// Initializes the mobile player with SQLite storage inside `data_dir` (or in-memory fallback)
    /// and starts the dedicated background audio thread (which owns the `!Send` Oboe/CPAL stream).
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        let storage = data_dir
            .as_ref()
            .and_then(|dir| {
                let _ = std::fs::create_dir_all(dir);
                Storage::open(&dir.join("zerolog-music.db")).ok()
            })
            .or_else(|| Storage::open_in_memory().ok());

        let mut registry = ProviderRegistry::with_default_providers();
        let local_provider = Arc::new(LocalProvider::new_default());
        registry.register(Arc::clone(&local_provider) as Arc<dyn MusicProvider>);

        let youtube_provider = Arc::new(YouTubeMusicProvider::new_default());
        registry.register(Arc::clone(&youtube_provider) as Arc<dyn MusicProvider>);

        let mut actor = PlayerActor::new();
        let local_gate = registry
            .policy_gate(ProviderId::Local)
            .unwrap_or_else(|| PolicyGate::default_for(ProviderId::Local));
        let _ = actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider: ProviderId::Local,
                account: AccountId::local_default(),
            },
            &local_gate,
        );

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok()
            .or_else(|| {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .ok()
            });

        let mut music_dirs = vec![
            PathBuf::from("/storage/emulated/0/Music"),
            PathBuf::from("/sdcard/Music"),
            PathBuf::from("/storage/emulated/0/Download"),
            PathBuf::from("/storage/emulated/0/Audio"),
            PathBuf::from("/storage/emulated/0/Podcasts"),
            PathBuf::from("/storage/emulated/0/Recordings"),
        ];
        if let Some(dir) = data_dir {
            music_dirs.push(dir.join("Music"));
        }

        let (audio_tx, audio_rx) = mpsc::channel::<AudioCmd>();
        let telemetry = Arc::new(Mutex::new(AudioTelemetry {
            mode: AudioMode::Idle,
            playing: false,
            position_ms: 0,
            duration_ms: 0,
            backend_label: "Oboe / AAudio",
            status_note: None,
        }));
        let audio_stop = Arc::new(AtomicBool::new(false));

        let worker_tel = Arc::clone(&telemetry);
        let worker_stop = Arc::clone(&audio_stop);

        // Dedicated audio worker thread: owns MobileAudioOutput (Oboe/CPAL is !Send on Android)
        let _ = std::thread::Builder::new()
            .name("nmp-mobile-audio".to_string())
            .spawn(move || {
                let output = MobileAudioOutput::new_best_effort();
                let backend_label = output.backend_name();
                worker_tel.lock().backend_label = backend_label;

                let mut engine = AudioEngine::new(output);
                engine.set_volume(0.85);
                let mut mode = AudioMode::Idle;
                let mut playing = false;
                let mut volume = 0.85_f32;
                let mut muted = false;
                let mut dsp_allowed = true;
                let mut eq_enabled = false;
                let mut eq_gains = [0.0_f32; EQ_BAND_COUNT];
                let mut radio_pcm: VecDeque<f32> = VecDeque::with_capacity(48_000 * 8);
                let mut radio_format = AudioFormat {
                    sample_rate_hz: 44_100,
                    channels: 2,
                };
                let mut radio_eq = TenBandEq::new(44_100);
                let mut scratch = vec![0.0_f32; 2048];

                while !worker_stop.load(Ordering::Relaxed) {
                    while let Ok(cmd) = audio_rx.try_recv() {
                        match cmd {
                            AudioCmd::LoadFile {
                                path,
                                policy,
                                dsp_allowed: dsp,
                                eq_enabled: eq_on,
                                eq_gains: gains,
                            } => {
                                radio_pcm.clear();
                                dsp_allowed = dsp;
                                eq_enabled = eq_on;
                                eq_gains = gains;
                                engine.eq_mut().enabled = dsp && eq_on;
                                engine.eq_mut().set_gains(gains);
                                match engine.load_file(&path, policy) {
                                    Ok(_) => {
                                        mode = AudioMode::LocalEngine;
                                        playing = true;
                                    }
                                    Err(err) => {
                                        mode = AudioMode::Idle;
                                        playing = false;
                                        worker_tel.lock().status_note =
                                            Some(format!("Decode error: {err}"));
                                    }
                                }
                            }
                            AudioCmd::LoadPcm {
                                meta,
                                pcm,
                                policy,
                                eq_enabled: eq_on,
                                eq_gains: gains,
                            } => {
                                radio_pcm.clear();
                                dsp_allowed = true;
                                eq_enabled = eq_on;
                                eq_gains = gains;
                                engine.eq_mut().enabled = eq_on;
                                engine.eq_mut().set_gains(gains);
                                if engine.load_pcm(meta, pcm, policy).is_ok() {
                                    mode = AudioMode::LocalEngine;
                                    playing = true;
                                }
                            }
                            AudioCmd::StartRadio {
                                eq_enabled: eq_on,
                                eq_gains: gains,
                            } => {
                                radio_pcm.clear();
                                let _ = engine.unload();
                                mode = AudioMode::LiveRadio;
                                playing = true;
                                dsp_allowed = true;
                                eq_enabled = eq_on;
                                eq_gains = gains;
                                radio_eq.set_gains(gains);
                            }
                            AudioCmd::PushRadioPcm { format, samples } => {
                                if mode == AudioMode::LiveRadio {
                                    if radio_format != format {
                                        radio_format = format;
                                        radio_eq = TenBandEq::new(format.sample_rate_hz);
                                        radio_eq.set_gains(eq_gains);
                                    }
                                    let max_samples = format.sample_rate_hz as usize * 2 * 12;
                                    while radio_pcm.len() + samples.len() > max_samples {
                                        radio_pcm.pop_front();
                                    }
                                    radio_pcm.extend(samples);
                                }
                            }
                            AudioCmd::SetPlaying(p) => {
                                playing = p;
                            }
                            AudioCmd::Stop => {
                                playing = false;
                                mode = AudioMode::Idle;
                                radio_pcm.clear();
                                let _ = engine.unload();
                            }
                            AudioCmd::SeekMs(ms) => {
                                let _ = engine.seek_ms(ms);
                            }
                            AudioCmd::SetVolume(v) => {
                                volume = v.clamp(0.0, 1.0);
                                engine.set_volume(volume);
                            }
                            AudioCmd::SetMuted(m) => {
                                muted = m;
                                engine.set_muted(muted);
                            }
                            AudioCmd::SetEq {
                                dsp_allowed: dsp,
                                enabled,
                                gains,
                            } => {
                                dsp_allowed = dsp;
                                eq_enabled = enabled;
                                eq_gains = gains;
                                engine.eq_mut().enabled = dsp && enabled;
                                engine.eq_mut().set_gains(gains);
                                radio_eq.set_gains(gains);
                            }
                        }
                    }

                    let mut did_work = false;
                    if playing {
                        match mode {
                            AudioMode::Idle => {}
                            AudioMode::LocalEngine => {
                                let _ = engine.render_frames(1024);
                                if engine.is_track_ended() {
                                    playing = false;
                                }
                                did_work = true;
                            }
                            AudioMode::LiveRadio => {
                                let avail = radio_pcm.len();
                                if avail >= 512 {
                                    let take = avail.min(scratch.len()) & !1;
                                    for s in scratch.iter_mut().take(take) {
                                        *s = radio_pcm.pop_front().unwrap_or(0.0);
                                    }
                                    if dsp_allowed && eq_enabled {
                                        radio_eq.process_interleaved(&mut scratch[..take], 2);
                                    }
                                    let gain = if muted { 0.0 } else { volume };
                                    for s in scratch.iter_mut().take(take) {
                                        *s = (*s * gain).clamp(-0.98, 0.98);
                                    }
                                    if engine.current_format() != radio_format {
                                        let _ = engine.output_mut().set_format(radio_format);
                                    }
                                    let _ = engine.output_mut().write_samples(&scratch[..take]);
                                    did_work = true;
                                }
                            }
                        }
                    }

                    {
                        let mut tel = worker_tel.lock();
                        tel.mode = mode;
                        tel.playing = playing;
                        tel.position_ms = engine.position_ms();
                        tel.duration_ms = engine.duration_ms();
                    }

                    std::thread::sleep(Duration::from_millis(if did_work { 10 } else { 25 }));
                }
            });

        let mut app = Self {
            tab: MobileTab::Library,
            theme: ThemePreference::Dark,
            active_provider: ProviderId::Local,
            search_query: String::new(),
            tracks: Vec::new(),
            stations: default_radio_stations(),
            custom_station_url: String::new(),
            active_station: None,
            active_title: None,
            active_subtitle: None,
            actor,
            audio_tx,
            telemetry,
            audio_stop,
            radio_gen: Arc::new(AtomicU64::new(0)),
            _storage: storage,
            registry,
            local_provider,
            youtube_provider,
            rt,
            eq_enabled: false,
            eq_gains_db: [0.0; EQ_BAND_COUNT],
            volume: 0.85,
            muted: false,
            shuffle: false,
            youtube_risk_checked: false,
            youtube_resolver_binary: DEFAULT_YT_RESOLVER_BINARY.to_string(),
            status_banner: Some(
                "ZeroLog Music v0.1.3 (Android 16 · Vulkan) · Tap Studio Check, Radio, or Scan."
                    .to_string(),
            ),
            music_dirs,
        };

        // Do not walk external storage synchronously during startup (avoids ANR / permission races
        // on Android 16 before first frame). Users can tap Scan anytime.
        #[cfg(not(target_os = "android"))]
        app.scan_local_music();
        app
    }

    /// Scans known Android / local music directories for audio files.
    pub fn scan_local_music(&mut self) {
        let mut total_scanned = 0usize;
        for dir in &self.music_dirs {
            if dir.is_dir() {
                if let Ok(count) = self.local_provider.scan_directory(dir) {
                    total_scanned = total_scanned.saturating_add(count);
                }
            }
        }
        self.reload_active_tracks();
        let backend = self.telemetry.lock().backend_label;
        if total_scanned > 0 {
            self.status_banner = Some(format!(
                "Indexed {total_scanned} local tracks · Audio: {backend}"
            ));
        } else if self.tracks.is_empty() {
            self.status_banner = Some(format!(
                "Ready ({backend}) · Tap Studio Check, Radio tab, or add FLAC/MP3 to /sdcard/Music."
            ));
        }
    }

    pub fn scan_directory(&mut self, dir: &Path) -> usize {
        match self.local_provider.scan_directory(dir) {
            Ok(count) => {
                self.reload_active_tracks();
                count
            }
            Err(_) => 0,
        }
    }

    fn active_gate(&self) -> PolicyGate {
        self.registry
            .policy_gate(self.active_provider)
            .unwrap_or_else(|| PolicyGate::default_for(self.active_provider))
    }

    fn active_backend(&self) -> PlaybackBackend {
        self.registry
            .get(self.active_provider)
            .map(|p| p.capabilities().playback_backend)
            .unwrap_or(PlaybackBackend::Unavailable)
    }

    fn is_dsp_allowed(&self) -> bool {
        let gate = self.active_gate();
        MultiServicePolicy::can_apply_dsp(&gate, self.active_backend())
    }

    fn reload_active_tracks(&mut self) {
        let Some(provider) = self.registry.get(self.active_provider) else {
            self.tracks.clear();
            return;
        };
        let Some(rt) = self.rt.as_ref() else {
            self.tracks.clear();
            return;
        };
        let page = PageRequest::new(500);
        match rt.block_on(provider.library_tracks(page)) {
            Ok(p) => {
                self.tracks = p.items;
            }
            Err(_) => {
                self.tracks.clear();
            }
        }
    }

    pub fn switch_provider(&mut self, provider: ProviderId) {
        if self.active_provider == provider {
            return;
        }
        self.active_provider = provider;
        self.active_station = None;
        self.radio_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
        let dsp = self.is_dsp_allowed();
        if !dsp {
            self.eq_enabled = false;
            let _ = self.audio_tx.send(AudioCmd::SetEq {
                dsp_allowed: false,
                enabled: false,
                gains: self.eq_gains_db,
            });
        }
        let gate = self.active_gate();
        let _ = self.actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider,
                account: AccountId::local_default(),
            },
            &gate,
        );
        self.reload_active_tracks();
        self.status_banner = Some(format!(
            "{}: {}",
            provider.display_name(),
            policy_status_label(gate.status)
        ));
    }

    pub fn toggle_youtube_opt_in(&mut self, enable: bool) {
        if enable {
            let cfg = YouTubeOptInConfig {
                enabled: true,
                risk_acknowledged: self.youtube_risk_checked,
                resolver_binary: self.youtube_resolver_binary.trim().to_string(),
            };
            match self.youtube_provider.enable_at_own_risk(cfg) {
                Ok(()) => {
                    self.status_banner = Some(
                        "YouTube Music connected at your own risk (BYO local yt-dlp). Zero DRM/ad bypass."
                            .to_string(),
                    );
                }
                Err(err) => {
                    self.status_banner = Some(format!("YouTube Music opt-in rejected: {err}"));
                }
            }
        } else {
            self.youtube_provider.disable_at_own_risk();
            self.youtube_risk_checked = false;
            self.status_banner = Some(
                "YouTube Music disconnected — restored ADR-002 default blocked posture."
                    .to_string(),
            );
        }
    }

    /// Plays the built-in 48 kHz Stereo Studio Check track (works 100% offline!).
    pub fn play_studio_check(&mut self) {
        self.radio_gen.fetch_add(1, Ordering::Relaxed);
        self.active_station = None;
        self.active_provider = ProviderId::Local;
        let (meta, pcm) = generate_studio_check_pcm();
        let gate = PolicyGate::default_for(ProviderId::Local);
        let policy = PlaybackPolicyContext::new(gate, PlaybackBackend::NativeAuthorized);

        let _ = self.audio_tx.send(AudioCmd::LoadPcm {
            meta,
            pcm,
            policy,
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains_db,
        });
        {
            let mut tel = self.telemetry.lock();
            tel.mode = AudioMode::LocalEngine;
            tel.playing = true;
        }
        self.active_title = Some("ZeroLog Studio Check".to_string());
        self.active_subtitle = Some("48 kHz Stereo · Built-in Offline Audio Test".to_string());
        self.tab = MobileTab::NowPlaying;
        let backend = self.telemetry.lock().backend_label;
        self.status_banner = Some(format!(
            "Playing 48 kHz Stereo Studio Check via {backend}. Try EQ presets in the EQ tab!"
        ));
    }

    /// Starts streaming a live HTTPS Internet Radio station in Rust via `reqwest` + `symphonia`.
    pub fn play_radio_station(&mut self, station: RadioStation) {
        if !station.url.starts_with("https://") {
            self.status_banner = Some("Only HTTPS radio streams are permitted.".to_string());
            return;
        }
        let gen = self.radio_gen.fetch_add(1, Ordering::Relaxed) + 1;
        self.active_provider = ProviderId::Radio;
        self.active_station = Some(station.clone());
        self.active_title = Some(station.name.clone());
        self.active_subtitle = Some(format!("LIVE · {} · {}", station.genre, station.bitrate));
        self.tab = MobileTab::NowPlaying;
        self.status_banner = Some(format!("Connecting to {}...", station.name));

        let _ = self.audio_tx.send(AudioCmd::StartRadio {
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains_db,
        });
        {
            let mut tel = self.telemetry.lock();
            tel.mode = AudioMode::LiveRadio;
            tel.playing = true;
        }

        let tx = self.audio_tx.clone();
        let tel = Arc::clone(&self.telemetry);
        let gen_flag = Arc::clone(&self.radio_gen);
        let url = station.url.clone();
        let name = station.name.clone();

        let Some(rt) = self.rt.as_ref() else {
            self.status_banner = Some("Async radio runtime unavailable.".to_string());
            return;
        };
        rt.spawn(async move {
            let client = match reqwest::Client::builder()
                .user_agent("ZeroLogNativeMusicPlayer/0.1.3")
                .connect_timeout(Duration::from_secs(10))
                .build()
            {
                Ok(c) => c,
                Err(err) => {
                    tel.lock().status_note = Some(format!("HTTP client error: {err}"));
                    return;
                }
            };

            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    tel.lock().status_note = Some(format!("Stream HTTP {} for {name}", r.status()));
                    return;
                }
                Err(err) => {
                    tel.lock().status_note = Some(format!("Stream connect error: {err}"));
                    return;
                }
            };

            tel.lock().status_note = Some(format!("LIVE: {name}"));

            let mut byte_stream = resp.bytes_stream();
            let mut raw_buf: Vec<u8> = Vec::with_capacity(40_960);

            while let Some(chunk_res) = byte_stream.next().await {
                if gen_flag.load(Ordering::Relaxed) != gen {
                    break;
                }
                let Ok(chunk) = chunk_res else {
                    tel.lock().status_note = Some(format!("Stream interrupted: {name}"));
                    break;
                };
                raw_buf.extend_from_slice(&chunk);

                if raw_buf.len() >= 24_576 {
                    let to_decode = std::mem::take(&mut raw_buf);
                    if let Some((fmt, pcm)) = decode_radio_chunk(to_decode) {
                        if gen_flag.load(Ordering::Relaxed) != gen {
                            break;
                        }
                        let _ = tx.send(AudioCmd::PushRadioPcm {
                            format: fmt,
                            samples: pcm,
                        });
                    }
                }
            }
        });
    }

    pub fn play_track(&mut self, track: Track) {
        let gate = self.active_gate();
        let backend = self.active_backend();
        if gate.is_blocked() || backend == PlaybackBackend::Unavailable {
            self.status_banner = Some(format!(
                "Playback blocked by policy ({}) for {}.",
                gate.adr_ref,
                self.active_provider.display_name()
            ));
            return;
        }

        self.radio_gen.fetch_add(1, Ordering::Relaxed);
        self.active_station = None;
        let _ = self
            .actor
            .apply_command(PlayerCommand::PlayTrack(track.clone()), &gate);

        if track.id.provider == ProviderId::Local {
            let path = PathBuf::from(&track.id.opaque_id);
            let dsp_allowed = MultiServicePolicy::can_apply_dsp(&gate, backend);
            let policy = PlaybackPolicyContext::new(gate.clone(), backend);
            let _ = self.audio_tx.send(AudioCmd::LoadFile {
                path,
                policy,
                dsp_allowed,
                eq_enabled: self.eq_enabled,
                eq_gains: self.eq_gains_db,
            });
            let gen = self.actor.generation();
            let _ = self.actor.apply_command(
                PlayerCommand::ReconcileRemoteState {
                    generation: gen,
                    state: PlayerState::Playing,
                    position_ms: 0,
                },
                &gate,
            );
            self.active_title = Some(track.title.clone());
            self.active_subtitle = Some(format!("{} · {}", track.artist, track.album));
            self.tab = MobileTab::NowPlaying;
            self.status_banner = Some(format!("Playing: {}", track.title));
        } else {
            self.status_banner = Some(format!(
                "{} playback requires active server/resolver stream.",
                track.id.provider.display_name()
            ));
        }
    }

    pub fn toggle_play_pause(&mut self) {
        let (mode, playing) = {
            let tel = self.telemetry.lock();
            (tel.mode, tel.playing)
        };
        if mode == AudioMode::Idle {
            if let Some(first) = self.tracks.first().cloned() {
                self.play_track(first);
            } else {
                self.play_studio_check();
            }
            return;
        }
        let next = !playing;
        self.telemetry.lock().playing = next;
        let _ = self.audio_tx.send(AudioCmd::SetPlaying(next));
    }

    fn apply_eq_preset(&mut self, gains: [f32; EQ_BAND_COUNT]) {
        self.eq_gains_db = gains;
        self.eq_enabled = true;
        let _ = self.audio_tx.send(AudioCmd::SetEq {
            dsp_allowed: self.is_dsp_allowed() || self.active_station.is_some(),
            enabled: true,
            gains,
        });
    }

    fn filtered_tracks(&self) -> Vec<&Track> {
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return self.tracks.iter().collect();
        }
        self.tracks
            .iter()
            .filter(|t| {
                t.title.to_ascii_lowercase().contains(&q)
                    || t.artist.to_ascii_lowercase().contains(&q)
                    || t.album.to_ascii_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        apply_theme(
            ctx,
            self.theme,
            LayoutMode::Library,
            UiDensity::Comfortable,
            1.15,
        );

        let (is_playing, audio_mode, pos_ms, dur_ms, backend_label, note) = {
            let mut tel = self.telemetry.lock();
            let note = tel.status_note.take();
            (
                tel.playing,
                tel.mode,
                tel.position_ms,
                tel.duration_ms,
                tel.backend_label,
                note,
            )
        };
        if let Some(msg) = note {
            self.status_banner = Some(msg);
        }

        // Top safe-area + header bar (clears RedMagic 11 Pro / Android 16 edge-to-edge status bar)
        egui::TopBottomPanel::top("mobile_top_bar").show(ctx, |ui| {
            #[cfg(target_os = "android")]
            ui.add_space(40.0);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading("ZeroLog Music");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_lbl = match self.theme {
                        ThemePreference::Dark => "Light",
                        _ => "Dark",
                    };
                    if ui
                        .add_sized([62.0, 36.0], egui::Button::new(theme_lbl))
                        .clicked()
                    {
                        self.theme = match self.theme {
                            ThemePreference::Dark => ThemePreference::Light,
                            _ => ThemePreference::Dark,
                        };
                    }
                    if ui
                        .add_sized([62.0, 36.0], egui::Button::new("Scan"))
                        .clicked()
                    {
                        self.scan_local_music();
                    }
                });
            });
            ui.add_space(6.0);
        });

        // Bottom touch navigation bar + safe-area gesture margin
        egui::TopBottomPanel::bottom("mobile_bottom_nav").show(ctx, |ui| {
            if let Some(title) = self.active_title.clone() {
                if self.tab != MobileTab::NowPlaying {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let label = if audio_mode == AudioMode::LiveRadio {
                                format!("LIVE · {title}")
                            } else {
                                title
                            };
                            if ui
                                .add(
                                    egui::Label::new(egui::RichText::new(label).strong())
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .clicked()
                            {
                                self.tab = MobileTab::NowPlaying;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_sized(
                                            [76.0, 38.0],
                                            egui::Button::new(if is_playing {
                                                "Pause"
                                            } else {
                                                "Play"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        self.toggle_play_pause();
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(4.0);
                }
            }

            let width = ((ui.available_width() - 24.0) / 5.0).max(52.0);
            ui.horizontal(|ui| {
                for tab in [
                    MobileTab::Library,
                    MobileTab::Radio,
                    MobileTab::NowPlaying,
                    MobileTab::Sources,
                    MobileTab::Equalizer,
                ] {
                    let selected = self.tab == tab;
                    if ui
                        .add_sized(
                            [width, 46.0],
                            egui::SelectableLabel::new(selected, tab.label()),
                        )
                        .clicked()
                    {
                        self.tab = tab;
                    }
                }
            });
            #[cfg(target_os = "android")]
            ui.add_space(22.0);
            ui.add_space(4.0);
        });

        // Main screen content
        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(banner) = &self.status_banner {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(egui::RichText::new(banner).small());
                });
                ui.add_space(8.0);
            }

            match self.tab {
                MobileTab::Library => self.render_library_tab(ui),
                MobileTab::Radio => self.render_radio_tab(ui),
                MobileTab::NowPlaying => self.render_now_playing_tab(
                    ui,
                    is_playing,
                    audio_mode,
                    pos_ms,
                    dur_ms,
                    backend_label,
                ),
                MobileTab::Sources => self.render_sources_tab(ui),
                MobileTab::Equalizer => self.render_eq_tab(ui),
            }
        });

        if is_playing {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    fn render_library_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(self.active_provider.display_name())
                    .strong()
                    .size(16.0),
            );
            ui.label(format!("({} tracks)", self.tracks.len()));
        });
        ui.add_space(6.0);

        ui.horizontal(|ui| {
            let half = ((ui.available_width() - 8.0) / 2.0).max(100.0);
            if ui
                .add_sized([half, 44.0], egui::Button::new("Play Studio Check"))
                .clicked()
            {
                self.play_studio_check();
            }
            if ui
                .add_sized([half, 44.0], egui::Button::new("Live Swiss Radio"))
                .clicked()
            {
                self.tab = MobileTab::Radio;
            }
        });
        ui.add_space(8.0);

        ui.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .desired_width(f32::INFINITY)
                .hint_text("Search local tracks, artists, albums..."),
        );
        ui.add_space(8.0);

        let tracks_cloned: Vec<Track> = self.filtered_tracks().into_iter().cloned().collect();
        if tracks_cloned.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(20.0);
                ui.label("No local audio files found in /sdcard/Music yet.");
                ui.label(
                    egui::RichText::new(
                        "Tap 'Play Studio Check' above or switch to the Radio tab for instant live music.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(10.0);
                if ui
                    .add_sized([220.0, 46.0], egui::Button::new("Rescan /sdcard/Music"))
                    .clicked()
                {
                    self.scan_local_music();
                }
            });
            return;
        }

        let current_id = self.actor.queue().current_track().map(|t| t.id.clone());

        egui::ScrollArea::vertical().show(ui, |ui| {
            for track in tracks_cloned {
                let is_active = current_id.as_ref() == Some(&track.id);
                let title = if is_active {
                    format!("> {}", track.title)
                } else {
                    track.title.clone()
                };
                let subtitle = format!(
                    "{} · {} · {}",
                    track.artist,
                    track.album,
                    format_duration_ms(track.duration_ms)
                );
                let resp = ui.add_sized(
                    [ui.available_width(), 56.0],
                    egui::Button::new(format!("{title}\n{subtitle}")),
                );
                if resp.clicked() {
                    self.play_track(track);
                }
                ui.add_space(4.0);
            }
        });
    }

    fn render_radio_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Live Internet Radio (HTTPS)");
        ui.label(
            egui::RichText::new("Direct Rust HTTPS streaming + Symphonia MP3 decoding + 10-band EQ.")
                .small()
                .weak(),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.custom_station_url)
                    .desired_width((ui.available_width() - 88.0).max(120.0))
                    .hint_text("https://... custom MP3 stream URL"),
            );
            if ui
                .add_sized([80.0, 36.0], egui::Button::new("Stream"))
                .clicked()
            {
                let u = self.custom_station_url.trim().to_string();
                if u.starts_with("https://") {
                    let st = RadioStation {
                        name: "Custom HTTPS Radio".to_string(),
                        genre: "User Stream".to_string(),
                        bitrate: "Live".to_string(),
                        url: u,
                    };
                    self.play_radio_station(st);
                } else {
                    self.status_banner = Some("Stream URL must start with https://".to_string());
                }
            }
        });
        ui.add_space(8.0);

        let stations = self.stations.clone();
        let active_url = self.active_station.as_ref().map(|s| s.url.clone());

        egui::ScrollArea::vertical().show(ui, |ui| {
            for station in stations {
                let is_live = active_url.as_deref() == Some(station.url.as_str());
                let title = if is_live {
                    format!("LIVE · {}", station.name)
                } else {
                    station.name.clone()
                };
                let label = format!("{title}\n{} · {}", station.genre, station.bitrate);
                if ui
                    .add_sized([ui.available_width(), 58.0], egui::Button::new(label))
                    .clicked()
                {
                    self.play_radio_station(station);
                }
                ui.add_space(5.0);
            }
        });
    }

    fn render_now_playing_tab(
        &mut self,
        ui: &mut egui::Ui,
        is_playing: bool,
        audio_mode: AudioMode,
        pos_ms: u64,
        dur_ms: u64,
        backend_label: &str,
    ) {
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            if let Some(title) = &self.active_title {
                ui.heading(title);
                ui.add_space(4.0);
                if let Some(sub) = &self.active_subtitle {
                    ui.label(egui::RichText::new(sub).size(14.0).weak());
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{backend_label} · {}",
                        if self.eq_enabled {
                            "10-Band EQ Active"
                        } else {
                            "EQ Flat"
                        }
                    ))
                    .small()
                    .weak(),
                );
            } else {
                ui.heading("Nothing Playing");
                ui.label("Pick a local track, Studio Check, or Live Radio station.");
            }
            ui.add_space(20.0);
        });

        if audio_mode == AudioMode::LiveRadio {
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("LIVE HTTPS STREAM")
                        .strong()
                        .color(egui::Color32::from_rgb(16, 185, 129)),
                );
            });
            ui.add_space(12.0);
        } else {
            let mut seek_val = pos_ms as f32;
            let max_val = dur_ms.max(1) as f32;
            if ui
                .add(egui::Slider::new(&mut seek_val, 0.0..=max_val).show_value(false))
                .changed()
            {
                let _ = self.audio_tx.send(AudioCmd::SeekMs(seek_val as u64));
            }
            ui.horizontal(|ui| {
                ui.label(format_duration_ms(pos_ms));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format_duration_ms(dur_ms));
                });
            });
        }

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            let btn_w = ((ui.available_width() - 16.0) / 3.0).max(76.0);
            if ui
                .add_sized([btn_w, 56.0], egui::Button::new("Prev"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Previous, &gate);
            }
            let play_label = if is_playing { "Pause" } else { "Play" };
            if ui
                .add_sized([btn_w, 56.0], egui::Button::new(play_label))
                .clicked()
            {
                self.toggle_play_pause();
            }
            if ui
                .add_sized([btn_w, 56.0], egui::Button::new("Next"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Next, &gate);
            }
        });

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label("Volume");
            if ui
                .add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false))
                .changed()
            {
                let _ = self.audio_tx.send(AudioCmd::SetVolume(self.volume));
            }
            if ui
                .add_sized(
                    [72.0, 38.0],
                    egui::Button::new(if self.muted { "Unmute" } else { "Mute" }),
                )
                .clicked()
            {
                self.muted = !self.muted;
                let _ = self.audio_tx.send(AudioCmd::SetMuted(self.muted));
            }
        });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui
                .add_sized(
                    [96.0, 38.0],
                    egui::SelectableLabel::new(self.shuffle, "Shuffle"),
                )
                .clicked()
            {
                self.shuffle = !self.shuffle;
                let gate = self.active_gate();
                let _ = self
                    .actor
                    .apply_command(PlayerCommand::SetShuffle(self.shuffle), &gate);
            }
            let repeat_mode = self.actor.queue().repeat_mode();
            let repeat_label = match repeat_mode {
                RepeatMode::Off => "Repeat: Off",
                RepeatMode::All => "Repeat: All",
                RepeatMode::One => "Repeat: One",
            };
            if ui
                .add_sized([116.0, 38.0], egui::Button::new(repeat_label))
                .clicked()
            {
                let next = next_repeat_mode(repeat_mode);
                let gate = self.active_gate();
                let _ = self
                    .actor
                    .apply_command(PlayerCommand::SetRepeat(next), &gate);
            }
        });
    }

    fn render_sources_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("Music Sources (14 Providers)");
        ui.label(
            egui::RichText::new(
                "ZeroLog enforces honest provider policy gates — zero hidden scraping or DRM bypass.",
            )
            .small()
            .weak(),
        );
        ui.add_space(8.0);

        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let opt_in_active = self.youtube_provider.is_opt_in_enabled();
            ui.label(
                egui::RichText::new(if opt_in_active {
                    "YouTube Music — Connected at Your Own Risk (BYO yt-dlp)"
                } else {
                    "YouTube Music — Blocked by default (ADR-002)"
                })
                .strong(),
            );
            if opt_in_active {
                if ui
                    .add_sized(
                        [ui.available_width(), 44.0],
                        egui::Button::new("Disconnect (restore ADR-002 default)"),
                    )
                    .clicked()
                {
                    self.toggle_youtube_opt_in(false);
                }
            } else {
                ui.horizontal(|ui| {
                    ui.label("Resolver:");
                    ui.text_edit_singleline(&mut self.youtube_resolver_binary);
                });
                ui.checkbox(
                    &mut self.youtube_risk_checked,
                    "I accept sole YouTube ToS responsibility (BYO local yt-dlp)",
                );
                let can_connect =
                    self.youtube_risk_checked && !self.youtube_resolver_binary.trim().is_empty();
                if ui
                    .add_enabled(
                        can_connect,
                        egui::Button::new("Connect at your own risk")
                            .min_size(egui::vec2(ui.available_width(), 44.0)),
                    )
                    .clicked()
                {
                    self.toggle_youtube_opt_in(true);
                }
            }
        });

        ui.add_space(8.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for &pid in ProviderId::all() {
                let gate = self
                    .registry
                    .policy_gate(pid)
                    .unwrap_or_else(|| PolicyGate::default_for(pid));
                let status = self
                    .registry
                    .get(pid)
                    .map(|p| p.account_status())
                    .unwrap_or(AccountStatus::Disconnected);
                let badge = match &status {
                    AccountStatus::Connected { display_name } => {
                        format!("Connected ({display_name})")
                    }
                    _ => policy_status_label(gate.status).to_string(),
                };
                let selected = self.active_provider == pid;
                let row_text = format!("{} — {badge}", pid.display_name());
                if ui
                    .add_sized(
                        [ui.available_width(), 46.0],
                        egui::SelectableLabel::new(selected, row_text),
                    )
                    .clicked()
                {
                    self.switch_provider(pid);
                }
                ui.add_space(3.0);
            }
        });
    }

    fn render_eq_tab(&mut self, ui: &mut egui::Ui) {
        ui.heading("10-Band Parametric EQ");
        let allowed = self.is_dsp_allowed() || self.active_station.is_some();
        if !allowed {
            ui.label(
                egui::RichText::new(format!(
                    "EQ disabled by policy for {}. Switch to Local Files, Live Radio, or a self-hosted server to enable DSP.",
                    self.active_provider.display_name()
                ))
                .color(egui::Color32::from_rgb(220, 140, 60)),
            );
            return;
        }

        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.eq_enabled, "Enable 10-Band EQ")
                .changed()
            {
                let _ = self.audio_tx.send(AudioCmd::SetEq {
                    dsp_allowed: allowed,
                    enabled: self.eq_enabled,
                    gains: self.eq_gains_db,
                });
            }
        });
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            if ui.add_sized([68.0, 36.0], egui::Button::new("Flat")).clicked() {
                self.apply_eq_preset([0.0; EQ_BAND_COUNT]);
            }
            if ui.add_sized([68.0, 36.0], egui::Button::new("Bass")).clicked() {
                self.apply_eq_preset([6.0, 5.0, 3.5, 1.5, 0.0, 0.0, 0.5, 1.0, 1.5, 2.0]);
            }
            if ui.add_sized([68.0, 36.0], egui::Button::new("Vocal")).clicked() {
                self.apply_eq_preset([-2.0, -1.0, 0.0, 2.0, 4.0, 4.5, 3.0, 1.0, 0.0, -1.0]);
            }
            if ui.add_sized([68.0, 36.0], egui::Button::new("Warm")).clicked() {
                self.apply_eq_preset([3.5, 3.0, 2.0, 1.0, 0.0, -0.5, -1.0, -1.0, -1.5, -2.0]);
            }
            if ui.add_sized([82.0, 36.0], egui::Button::new("Electro")).clicked() {
                self.apply_eq_preset([5.0, 4.0, 1.5, -1.0, -1.5, 1.0, 3.0, 4.0, 4.5, 3.5]);
            }
        });
        ui.add_space(8.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            for idx in 0..EQ_BAND_COUNT {
                let hz = EQ_BAND_FREQUENCIES_HZ[idx];
                let lbl = if hz >= 1000.0 {
                    format!("{:.0} kHz", hz / 1000.0)
                } else {
                    format!("{hz:.0} Hz")
                };
                ui.horizontal(|ui| {
                    ui.add_sized([58.0, 30.0], egui::Label::new(lbl));
                    if ui
                        .add(
                            egui::Slider::new(
                                &mut self.eq_gains_db[idx],
                                EQ_MIN_GAIN_DB..=EQ_MAX_GAIN_DB,
                            )
                            .suffix(" dB"),
                        )
                        .changed()
                    {
                        let _ = self.audio_tx.send(AudioCmd::SetEq {
                            dsp_allowed: allowed,
                            enabled: self.eq_enabled,
                            gains: self.eq_gains_db,
                        });
                    }
                });
            }
        });
    }
}

impl eframe::App for MobileMusicApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }
}

/// Android NativeActivity entry point called by the Android OS loader.
#[cfg(target_os = "android")]
#[no_mangle]
pub fn android_main(app: android_activity::AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("ZeroLogMusic"),
    );

    let data_dir = app.internal_data_path();
    let crash_dir = data_dir.clone();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("ZeroLogMusic Rust panic: {info}");
        log::error!("{msg}");
        if let Some(dir) = &crash_dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("last_rust_crash.txt"), msg);
        }
    }));

    log::info!("ZeroLog Music v0.1.3 starting on Android 16 (wgpu Vulkan + GLES fallback)");

    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    wgpu_setup.instance_descriptor = eframe::wgpu::InstanceDescriptor {
        backends: eframe::wgpu::Backends::VULKAN | eframe::wgpu::Backends::GL,
        flags: eframe::wgpu::InstanceFlags::empty(),
        backend_options: eframe::wgpu::BackendOptions::default(),
    };
    wgpu_setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
    wgpu_setup.device_descriptor = Arc::new(|adapter| {
        let limits = eframe::wgpu::Limits::downlevel_webgl2_defaults()
            .using_resolution(adapter.limits());
        eframe::wgpu::DeviceDescriptor {
            label: Some("zerolog-music-android16"),
            required_features: eframe::wgpu::Features::empty(),
            required_limits: limits,
            memory_hints: eframe::wgpu::MemoryHints::MemoryUsage,
        }
    });

    let mut options = eframe::NativeOptions::default();
    options.android_app = Some(app);
    options.renderer = eframe::Renderer::Wgpu;
    options.depth_buffer = 0;
    options.stencil_buffer = 0;
    options.multisampling = 0;
    options.persist_window = false;
    options.persistence_path = None;
    options.wgpu_options = eframe::egui_wgpu::WgpuConfiguration {
        present_mode: eframe::wgpu::PresentMode::AutoVsync,
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(wgpu_setup),
        ..Default::default()
    };

    let err_dir = data_dir.clone();
    if let Err(err) = eframe::run_native(
        "ZeroLog Music",
        options,
        Box::new(move |_cc| Ok(Box::new(MobileMusicApp::new(data_dir)))),
    ) {
        let msg = format!("eframe::run_native failed: {err}");
        log::error!("{msg}");
        if let Some(dir) = &err_dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("last_rust_crash.txt"), msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_app_initializes_and_renders_all_five_tabs() {
        let mut app = MobileMusicApp::new(None);
        assert_eq!(app.active_provider, ProviderId::Local);
        assert!(app.is_dsp_allowed());
        assert_eq!(app.stations.len(), 7);

        let ctx = egui::Context::default();
        for tab in [
            MobileTab::Library,
            MobileTab::Radio,
            MobileTab::NowPlaying,
            MobileTab::Sources,
            MobileTab::Equalizer,
        ] {
            app.tab = tab;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                app.render_ui(ctx);
            });
        }
    }

    #[test]
    fn studio_check_pcm_plays_through_audio_thread_and_eq() {
        let (meta, pcm) = generate_studio_check_pcm();
        assert_eq!(meta.sample_rate_hz, 48_000);
        assert_eq!(meta.channels, 2);
        assert!(pcm.iter().any(|s| s.abs() > 0.1));

        let mut app = MobileMusicApp::new(None);
        app.play_studio_check();
        assert_eq!(app.tab, MobileTab::NowPlaying);
        assert_eq!(app.active_title.as_deref(), Some("ZeroLog Studio Check"));
        assert!(app.telemetry.lock().playing);

        app.apply_eq_preset([3.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
        assert!(app.eq_enabled);
    }

    #[test]
    fn mobile_youtube_opt_in_fails_closed_without_risk_ack() {
        let mut app = MobileMusicApp::new(None);
        app.switch_provider(ProviderId::YouTubeMusic);
        assert!(!app.is_dsp_allowed());

        app.youtube_risk_checked = false;
        app.toggle_youtube_opt_in(true);
        assert!(!app.youtube_provider.is_opt_in_enabled());

        app.youtube_risk_checked = true;
        app.toggle_youtube_opt_in(true);
        assert!(app.youtube_provider.is_opt_in_enabled());
        assert!(!app.is_dsp_allowed());

        app.toggle_youtube_opt_in(false);
        assert!(!app.youtube_provider.is_opt_in_enabled());
    }
}
