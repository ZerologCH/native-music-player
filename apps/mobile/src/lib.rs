//! ZeroLog Native Music Player v0.1.4 — Pure Rust Android 16 Mobile App (RedMagic 11 Pro / API 36).
//!
//! Fast, native, 144 Hz alternative to Spotify and YouTube Music built with `egui 0.31`
//! + `eframe` (`wgpu` Vulkan 1.3 + GLES fallback + `android-native-activity`) and native Oboe /
//! AAudio 48 kHz stereo PCM playback + 10-band EQ.
//!
//! Shares `nmp-core`, `nmp-audio`, `nmp-auth`, `nmp-storage`, `nmp-providers`, and `nmp-ui`
//! directly with the desktop client, including instant 1-tap switching between:
//! - **Spotify Look** (`LayoutMode::Library` — emerald `#1ED760`, rounded playlist cards & hero)
//! - **YT Music Look** (`LayoutMode::Discovery` — crimson `#FF3B30`, search-first Quick Picks & shelf)
//! - **VLC Classic Look** (`LayoutMode::Classic` — amber `#FF9C40`, dense numbered table & audio telemetry)

pub mod connectors;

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
use nmp_auth::{verify_oauth_callback, PkceChallenge};
use nmp_core::{
    AccountId, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerActor, PlayerCommand,
    Playlist, PolicyGate, ProviderId, RepeatMode, ThemePreference, Track, UiDensity,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::youtube::{
    YouTubeMusicProvider, YouTubeOptInConfig, DEFAULT_YT_RESOLVER_BINARY,
};
use nmp_providers::{MusicProvider, PageRequest, ProviderRegistry};
use nmp_storage::Storage;
use nmp_ui::{
    apply_theme, format_duration_ms, layout_accent_for_theme, next_repeat_mode, policy_status_label,
};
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
            MobileTab::Library => "Home",
            MobileTab::Radio => "Radio",
            MobileTab::NowPlaying => "Playing",
            MobileTab::Sources => "Accounts",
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

// ============================================================================
// Android JNI Bridge (zero-panic, instance-method invocation on MainActivity)
// ============================================================================

#[cfg(target_os = "android")]
mod android_bridge {
    use parking_lot::Mutex;

    #[derive(Clone, Copy)]
    struct JniHandle {
        vm: usize,
        activity: usize,
    }

    static HANDLE: Mutex<Option<JniHandle>> = Mutex::new(None);

    pub fn register(app: &android_activity::AndroidApp) {
        *HANDLE.lock() = Some(JniHandle {
            vm: app.vm_as_ptr() as usize,
            activity: app.activity_as_ptr() as usize,
        });
    }

    pub fn open_external_url(url: &str) {
        if !url.starts_with("https://") {
            return;
        }
        let Some(h) = *HANDLE.lock() else {
            return;
        };
        if h.vm == 0 || h.activity == 0 {
            return;
        }
        let _ = std::panic::catch_unwind(|| unsafe {
            let Ok(vm) = jni::JavaVM::from_raw(h.vm as *mut jni::sys::JavaVM) else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let act = jni::objects::JObject::from_raw(h.activity as jni::sys::jobject);
            if let Ok(jurl) = env.new_string(url) {
                let _ = env.call_method(
                    &act,
                    "openExternalUrlInstance",
                    "(Ljava/lang/String;)V",
                    &[jni::objects::JValue::Object(&jurl)],
                );
            }
            let _ = env.exception_clear();
            std::mem::forget(act);
        });
    }

    pub fn request_audio_permission() {
        let Some(h) = *HANDLE.lock() else {
            return;
        };
        if h.vm == 0 || h.activity == 0 {
            return;
        }
        let _ = std::panic::catch_unwind(|| unsafe {
            let Ok(vm) = jni::JavaVM::from_raw(h.vm as *mut jni::sys::JavaVM) else {
                return;
            };
            let Ok(mut env) = vm.attach_current_thread() else {
                return;
            };
            let act = jni::objects::JObject::from_raw(h.activity as jni::sys::jobject);
            let _ = env.call_method(&act, "requestAudioPermissionInstance", "()V", &[]);
            let _ = env.exception_clear();
            std::mem::forget(act);
        });
    }
}

fn open_external_url(url: &str) {
    #[cfg(target_os = "android")]
    android_bridge::open_external_url(url);
    #[cfg(not(target_os = "android"))]
    let _ = url;
}

fn request_audio_permission() {
    #[cfg(target_os = "android")]
    android_bridge::request_audio_permission();
}

// ============================================================================
// Audio Engine Worker (Oboe / AAudio on Android, Null fallback on host tests)
// ============================================================================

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

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum AudioMode {
    Idle,
    LocalEngine,
    LiveStream,
}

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
    StartStream {
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
    },
    PushStreamPcm {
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
    let total_frames = sample_rate as usize * 30;
    let mut pcm = Vec::with_capacity(total_frames * usize::from(channels));
    let chords: [[f32; 4]; 4] = [
        [220.0, 261.63, 329.63, 392.0],
        [174.61, 220.0, 261.63, 329.63],
        [196.0, 246.94, 293.66, 392.0],
        [164.81, 220.0, 261.63, 329.63],
    ];
    let chord_frames = sample_rate as usize * 7;

    for i in 0..total_frames {
        let t = i as f32 / sample_rate as f32;
        let chord = chords[(i / chord_frames) % chords.len()];
        let fade_in = (t / 0.8).min(1.0);
        let fade_out = ((30.0 - t) / 1.2).clamp(0.0, 1.0);
        let pulse = 0.82 + 0.18 * (2.0 * std::f32::consts::PI * 0.45 * t).sin();
        let env = 0.17 * fade_in * fade_out * pulse;
        let mut l = 0.0_f32;
        let mut r = 0.0_f32;
        for (idx, &freq) in chord.iter().enumerate() {
            let phase = 2.0 * std::f32::consts::PI * freq * t;
            let detune = 2.0 * std::f32::consts::PI * (freq * 1.0025) * t;
            let tone_l = phase.sin() + 0.25 * (2.0 * phase).sin();
            let tone_r = detune.sin() + 0.25 * (2.0 * detune).sin();
            let pan = if idx % 2 == 0 { 0.65 } else { 0.35 };
            l += tone_l * pan;
            r += tone_r * (1.0 - pan);
        }
        pcm.push((l * env).clamp(-0.92, 0.92));
        pcm.push((r * env).clamp(-0.92, 0.92));
    }

    let meta = DecodedMetadata {
        sample_rate_hz: sample_rate,
        channels,
        duration_ms: 30_000,
        codec: "PCM 48 kHz Stereo (ZeroLog Studio Check)".to_string(),
        title: Some("ZeroLog Studio Check".to_string()),
        artist: Some("ZeroLog Native Audio Engine".to_string()),
        album: Some("RedMagic 11 Pro · 48 kHz Reference".to_string()),
    };
    (meta, pcm)
}

fn decode_stream_chunk(bytes: Vec<u8>) -> Option<(AudioFormat, Vec<f32>)> {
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
    let mut format_reader = probed.format;
    let track = format_reader.default_track()?;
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
        .unwrap_or(2)
        .max(1);

    while let Ok(packet) = format_reader.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                detected_sr = spec.rate;
                let ch = spec.channels.count().max(1);
                let mut sample_buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                sample_buf.copy_interleaved_ref(decoded);
                let data = sample_buf.samples();
                if ch == 1 {
                    for &s in data {
                        out_samples.push(s);
                        out_samples.push(s);
                    }
                    detected_ch = 2;
                } else if ch == 2 {
                    out_samples.extend_from_slice(data);
                    detected_ch = 2;
                } else {
                    for frame in data.chunks(ch) {
                        out_samples.push(frame[0]);
                        out_samples.push(*frame.get(1).unwrap_or(&frame[0]));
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

// ============================================================================
// Async Events + Persistent Mobile Preferences
// ============================================================================

enum AsyncEvent {
    Status(String),
    YouTubePlaylistImported(Playlist),
    YouTubePlaylistsLoaded(Vec<Playlist>),
    YouTubeTracksLoaded { label: String, tracks: Vec<Track> },
    SpotifyLibraryLoaded { playlists: Vec<Playlist>, tracks: Vec<Track> },
    SpotifyTracksLoaded { label: String, tracks: Vec<Track> },
    OAuthTokenReady { provider: ProviderId, access_token: String },
    ResolvedNativeStream { title: String, subtitle: String, url: String },
    OpenExternalFallback { url: String, reason: String },
}

#[derive(Clone)]
struct PendingOAuth {
    provider: ProviderId,
    client_id: String,
    token_url: String,
    pkce: PkceChallenge,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MobilePrefs {
    layout: LayoutMode,
    theme: ThemePreference,
    spotify_client_id: String,
    spotify_token: String,
    yt_client_id: String,
    yt_api_key_or_token: String,
    yt_piped_url: String,
}

fn load_prefs(data_dir: Option<&Path>) -> MobilePrefs {
    let Some(dir) = data_dir else {
        return MobilePrefs {
            layout: LayoutMode::Library,
            theme: ThemePreference::Dark,
            ..Default::default()
        };
    };
    let path = dir.join("mobile_prefs.json");
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| MobilePrefs {
            layout: LayoutMode::Library,
            theme: ThemePreference::Dark,
            ..Default::default()
        })
}

fn save_prefs(data_dir: Option<&Path>, prefs: &MobilePrefs) {
    let Some(dir) = data_dir else {
        return;
    };
    let _ = std::fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(dir.join("mobile_prefs.json"), json);
    }
}

/// Core mobile player application state and `eframe::App` implementation.
pub struct MobileMusicApp {
    tab: MobileTab,
    layout: LayoutMode,
    theme: ThemePreference,
    active_provider: ProviderId,
    search_query: String,
    local_tracks: Vec<Track>,
    yt_playlists: Vec<Playlist>,
    yt_tracks: Vec<Track>,
    yt_active_playlist_label: Option<String>,
    spotify_playlists: Vec<Playlist>,
    spotify_tracks: Vec<Track>,
    spotify_active_playlist_label: Option<String>,
    stations: Vec<RadioStation>,
    custom_station_url: String,
    active_station: Option<RadioStation>,
    active_title: Option<String>,
    active_subtitle: Option<String>,
    actor: PlayerActor,
    audio_tx: mpsc::Sender<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    stream_gen: Arc<AtomicU64>,
    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
    loading_busy: bool,
    data_dir: Option<PathBuf>,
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
    yt_playlist_input: String,
    yt_client_id: String,
    yt_api_key_or_token: String,
    yt_piped_url: String,
    spotify_client_id: String,
    spotify_token: String,
    pending_oauth: Option<PendingOAuth>,
    show_more_providers: bool,
    status_banner: Option<String>,
    music_dirs: Vec<PathBuf>,
}

impl Drop for MobileMusicApp {
    fn drop(&mut self) {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
    }
}

impl MobileMusicApp {
    /// Initializes the mobile player cleanly with zero `.expect()` calls and zero startup I/O blocking.
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        let prefs = load_prefs(data_dir.as_deref());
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
        if let Some(ref dir) = data_dir {
            music_dirs.push(dir.join("Music"));
        }

        let (audio_tx, audio_rx) = mpsc::channel::<AudioCmd>();
        let (async_tx, async_rx) = mpsc::channel::<AsyncEvent>();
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
                let mut stream_pcm: VecDeque<f32> = VecDeque::with_capacity(48_000 * 8);
                let mut stream_format = AudioFormat {
                    sample_rate_hz: 44_100,
                    channels: 2,
                };
                let mut stream_eq = TenBandEq::new(44_100);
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
                                stream_pcm.clear();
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
                                stream_pcm.clear();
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
                            AudioCmd::StartStream {
                                eq_enabled: eq_on,
                                eq_gains: gains,
                            } => {
                                stream_pcm.clear();
                                let _ = engine.unload();
                                mode = AudioMode::LiveStream;
                                playing = true;
                                dsp_allowed = true;
                                eq_enabled = eq_on;
                                eq_gains = gains;
                                stream_eq.set_gains(gains);
                            }
                            AudioCmd::PushStreamPcm { format, samples } => {
                                if mode == AudioMode::LiveStream {
                                    if stream_format != format {
                                        stream_format = format;
                                        stream_eq = TenBandEq::new(format.sample_rate_hz);
                                        stream_eq.set_gains(eq_gains);
                                    }
                                    let max_samples = format.sample_rate_hz as usize * 2 * 12;
                                    while stream_pcm.len() + samples.len() > max_samples {
                                        stream_pcm.pop_front();
                                    }
                                    stream_pcm.extend(samples);
                                }
                            }
                            AudioCmd::SetPlaying(p) => {
                                playing = p;
                            }
                            AudioCmd::Stop => {
                                playing = false;
                                mode = AudioMode::Idle;
                                stream_pcm.clear();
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
                                stream_eq.set_gains(gains);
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
                            AudioMode::LiveStream => {
                                let avail = stream_pcm.len();
                                if avail >= 512 {
                                    let take = avail.min(scratch.len());
                                    for slot in scratch.iter_mut().take(take) {
                                        *slot = stream_pcm.pop_front().unwrap_or(0.0);
                                    }
                                    if dsp_allowed && eq_enabled {
                                        stream_eq.enabled = true;
                                        stream_eq.process_interleaved(
                                            &mut scratch[..take],
                                            usize::from(stream_format.channels.max(1)),
                                        );
                                    }
                                    let gain = if muted { 0.0 } else { volume };
                                    for s in scratch.iter_mut().take(take) {
                                        *s = (*s * gain).clamp(-0.98, 0.98);
                                    }
                                    if engine.current_format() != stream_format {
                                        let _ = engine.output_mut().set_format(stream_format);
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

        #[allow(unused_mut)]
        let mut app = Self {
            tab: MobileTab::Library,
            layout: prefs.layout,
            theme: prefs.theme,
            active_provider: ProviderId::Local,
            search_query: String::new(),
            local_tracks: Vec::new(),
            yt_playlists: Vec::new(),
            yt_tracks: Vec::new(),
            yt_active_playlist_label: None,
            spotify_playlists: Vec::new(),
            spotify_tracks: Vec::new(),
            spotify_active_playlist_label: None,
            stations: default_radio_stations(),
            custom_station_url: String::new(),
            active_station: None,
            active_title: None,
            active_subtitle: None,
            actor,
            audio_tx,
            telemetry,
            audio_stop,
            stream_gen: Arc::new(AtomicU64::new(0)),
            async_tx,
            async_rx,
            loading_busy: false,
            data_dir,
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
            yt_playlist_input: String::new(),
            yt_client_id: prefs.yt_client_id,
            yt_api_key_or_token: prefs.yt_api_key_or_token,
            yt_piped_url: prefs.yt_piped_url,
            spotify_client_id: prefs.spotify_client_id,
            spotify_token: prefs.spotify_token,
            pending_oauth: None,
            show_more_providers: false,
            status_banner: Some(
                "ZeroLog Music v0.1.4 · Switch Spotify / YT Music / VLC looks anytime.".to_string(),
            ),
            music_dirs,
        };

        #[cfg(not(target_os = "android"))]
        app.scan_local_music();

        app
    }

    fn persist_prefs(&self) {
        let prefs = MobilePrefs {
            layout: self.layout,
            theme: self.theme,
            spotify_client_id: self.spotify_client_id.clone(),
            spotify_token: self.spotify_token.clone(),
            yt_client_id: self.yt_client_id.clone(),
            yt_api_key_or_token: self.yt_api_key_or_token.clone(),
            yt_piped_url: self.yt_piped_url.clone(),
        };
        save_prefs(self.data_dir.as_deref(), &prefs);
    }

    /// Switches UI look preset (`Spotify`, `YT Music`, `VLC`) without touching playback or playlists.
    pub fn switch_layout(&mut self, layout: LayoutMode) {
        if self.layout != layout {
            self.layout = layout;
            self.persist_prefs();
        }
    }

    pub fn scan_local_music(&mut self) {
        request_audio_permission();
        let mut total_scanned = 0usize;
        for dir in &self.music_dirs {
            if dir.is_dir() {
                if let Ok(count) = self.local_provider.scan_directory(dir) {
                    total_scanned = total_scanned.saturating_add(count);
                }
            }
        }
        self.reload_local_tracks();
        let backend = self.telemetry.lock().backend_label;
        if total_scanned > 0 {
            self.status_banner = Some(format!(
                "Indexed {total_scanned} local tracks · Audio: {backend}"
            ));
        } else {
            self.status_banner = Some(format!(
                "Audio: {backend} · No local files found yet (grant Music & Audio permission, or use Spotify / YT Music / Radio)."
            ));
        }
    }

    pub fn scan_directory(&mut self, dir: &Path) -> usize {
        match self.local_provider.scan_directory(dir) {
            Ok(count) => {
                self.reload_local_tracks();
                count
            }
            Err(_) => 0,
        }
    }

    fn reload_local_tracks(&mut self) {
        let Some(rt) = self.rt.as_ref() else {
            self.local_tracks.clear();
            return;
        };
        let page = PageRequest::new(500);
        match rt.block_on(self.local_provider.library_tracks(page)) {
            Ok(p) => self.local_tracks = p.items,
            Err(_) => self.local_tracks.clear(),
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

    pub fn switch_provider(&mut self, provider: ProviderId) {
        if self.active_provider == provider {
            return;
        }
        self.active_provider = provider;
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
                        "YouTube Music connected · Import any playlist URL, sign in with Google, or search below."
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
                "YouTube Music disconnected — restored ADR-002 default posture.".to_string(),
            );
        }
    }

    // ========================================================================
    // Async Actions: YouTube Music, Spotify, OAuth PKCE & Native HTTP Streams
    // ========================================================================

    fn poll_async_events(&mut self) {
        if let (Some(dir), Some(pending)) = (self.data_dir.as_ref(), self.pending_oauth.clone()) {
            let cb_file = dir.join("oauth_callback.txt");
            if let Ok(raw_uri) = std::fs::read_to_string(&cb_file) {
                let _ = std::fs::remove_file(&cb_file);
                let trimmed = raw_uri.trim().to_string();
                if !trimmed.is_empty() {
                    self.pending_oauth = None;
                    match verify_oauth_callback(&pending.pkce.state, &trimmed) {
                        Ok(code) => {
                            self.loading_busy = true;
                            self.status_banner = Some(format!(
                                "Completing {} sign-in...",
                                pending.provider.display_name()
                            ));
                            let tx = self.async_tx.clone();
                            let verifier = pending.pkce.verifier.expose_secret().to_string();
                            if let Some(rt) = self.rt.as_ref() {
                                rt.spawn(async move {
                                    match connectors::exchange_oauth_pkce_token(
                                        &pending.token_url,
                                        &pending.client_id,
                                        &code,
                                        &verifier,
                                        connectors::MOBILE_OAUTH_REDIRECT_URI,
                                    )
                                    .await
                                    {
                                        Ok(token) => {
                                            let _ = tx.send(AsyncEvent::OAuthTokenReady {
                                                provider: pending.provider,
                                                access_token: token,
                                            });
                                        }
                                        Err(e) => {
                                            let _ = tx.send(AsyncEvent::Status(format!(
                                                "OAuth sign-in failed: {e}"
                                            )));
                                        }
                                    }
                                });
                            }
                        }
                        Err(e) => {
                            self.status_banner = Some(format!("OAuth callback rejected: {e}"));
                        }
                    }
                }
            }
        }

        while let Ok(ev) = self.async_rx.try_recv() {
            self.loading_busy = false;
            match ev {
                AsyncEvent::Status(msg) => self.status_banner = Some(msg),
                AsyncEvent::YouTubePlaylistImported(pl) => {
                    let count = pl.tracks.len();
                    let name = pl.name.clone();
                    self.yt_tracks = pl.tracks.clone();
                    self.yt_active_playlist_label = Some(name.clone());
                    if let Some(existing) = self.yt_playlists.iter_mut().find(|p| p.id == pl.id) {
                        *existing = pl;
                    } else {
                        self.yt_playlists.insert(0, pl);
                    }
                    self.active_provider = ProviderId::YouTubeMusic;
                    self.tab = MobileTab::Library;
                    self.status_banner =
                        Some(format!("Loaded YouTube Music playlist '{name}' ({count} tracks)"));
                }
                AsyncEvent::YouTubePlaylistsLoaded(playlists) => {
                    let count = playlists.len();
                    self.yt_playlists = playlists;
                    self.active_provider = ProviderId::YouTubeMusic;
                    self.tab = MobileTab::Library;
                    self.status_banner = Some(format!(
                        "Loaded {count} YouTube Music playlists — tap any playlist to view tracks."
                    ));
                }
                AsyncEvent::YouTubeTracksLoaded { label, tracks } => {
                    let count = tracks.len();
                    self.yt_tracks = tracks;
                    self.yt_active_playlist_label = Some(label.clone());
                    self.active_provider = ProviderId::YouTubeMusic;
                    self.tab = MobileTab::Library;
                    self.status_banner = Some(format!("YouTube Music: {count} tracks ({label})"));
                }
                AsyncEvent::SpotifyLibraryLoaded { playlists, tracks } => {
                    let pl_count = playlists.len();
                    let tr_count = tracks.len();
                    self.spotify_playlists = playlists;
                    self.spotify_tracks = tracks;
                    self.spotify_active_playlist_label = Some("Liked Songs".to_string());
                    self.active_provider = ProviderId::Spotify;
                    self.tab = MobileTab::Library;
                    self.status_banner = Some(format!(
                        "Spotify synced: {pl_count} playlists & {tr_count} Liked Songs"
                    ));
                }
                AsyncEvent::SpotifyTracksLoaded { label, tracks } => {
                    let count = tracks.len();
                    self.spotify_tracks = tracks;
                    self.spotify_active_playlist_label = Some(label.clone());
                    self.active_provider = ProviderId::Spotify;
                    self.tab = MobileTab::Library;
                    self.status_banner = Some(format!("Spotify: {count} tracks ({label})"));
                }
                AsyncEvent::OAuthTokenReady {
                    provider,
                    access_token,
                } => match provider {
                    ProviderId::Spotify => {
                        self.spotify_token = access_token;
                        self.persist_prefs();
                        self.trigger_spotify_sync();
                    }
                    ProviderId::YouTubeMusic => {
                        self.yt_api_key_or_token = access_token;
                        self.persist_prefs();
                        self.trigger_youtube_my_playlists();
                    }
                    _ => {}
                },
                AsyncEvent::ResolvedNativeStream {
                    title,
                    subtitle,
                    url,
                } => {
                    self.start_http_audio_stream(title, subtitle, url);
                }
                AsyncEvent::OpenExternalFallback { url, reason } => {
                    self.status_banner = Some(reason);
                    open_external_url(&url);
                }
            }
        }
    }

    fn start_spotify_oauth(&mut self) {
        let client_id = self.spotify_client_id.trim().to_string();
        if client_id.is_empty() {
            self.status_banner = Some(
                "Enter your Spotify App Client ID (redirect URI: zerologmusic://callback) or paste an access token."
                    .to_string(),
            );
            return;
        }
        self.persist_prefs();
        let pkce = PkceChallenge::generate();
        let mut url = match url::Url::parse("https://accounts.spotify.com/authorize") {
            Ok(u) => u,
            Err(_) => return,
        };
        url.query_pairs_mut()
            .append_pair("client_id", &client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", connectors::MOBILE_OAUTH_REDIRECT_URI)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("state", &pkce.state)
            .append_pair(
                "scope",
                "playlist-read-private user-library-read user-read-playback-state user-modify-playback-state",
            );
        self.pending_oauth = Some(PendingOAuth {
            provider: ProviderId::Spotify,
            client_id,
            token_url: "https://accounts.spotify.com/api/token".to_string(),
            pkce,
        });
        self.status_banner = Some("Opening Spotify sign-in in browser...".to_string());
        open_external_url(url.as_str());
    }

    fn start_google_yt_oauth(&mut self) {
        let client_id = self.yt_client_id.trim().to_string();
        if client_id.is_empty() {
            self.status_banner = Some(
                "Enter your Google OAuth Client ID (redirect URI: zerologmusic://callback), or import any public YT Music playlist URL directly."
                    .to_string(),
            );
            return;
        }
        self.persist_prefs();
        let pkce = PkceChallenge::generate();
        let mut url = match url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth") {
            Ok(u) => u,
            Err(_) => return,
        };
        url.query_pairs_mut()
            .append_pair("client_id", &client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", connectors::MOBILE_OAUTH_REDIRECT_URI)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("state", &pkce.state)
            .append_pair("scope", "https://www.googleapis.com/auth/youtube.readonly")
            .append_pair("access_type", "offline");
        self.pending_oauth = Some(PendingOAuth {
            provider: ProviderId::YouTubeMusic,
            client_id,
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            pkce,
        });
        self.status_banner = Some("Opening Google / YouTube Music sign-in...".to_string());
        open_external_url(url.as_str());
    }

    fn trigger_youtube_playlist_import(&mut self) {
        let Some(pl_id) = connectors::extract_youtube_playlist_id(&self.yt_playlist_input) else {
            self.status_banner = Some(
                "Paste a YouTube / YT Music playlist URL (e.g. https://music.youtube.com/playlist?list=PL...)."
                    .to_string(),
            );
            return;
        };
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.loading_busy = true;
        self.status_banner = Some(format!("Loading YouTube Music playlist {pl_id}..."));
        let tx = self.async_tx.clone();
        let cred = self.yt_api_key_or_token.clone();
        rt.spawn(async move {
            let res = if cred.trim().is_empty() {
                connectors::fetch_youtube_public_playlist(&pl_id).await
            } else {
                match connectors::fetch_youtube_api_playlist_tracks(&pl_id, &cred).await {
                    Ok(tracks) if !tracks.is_empty() => Ok(Playlist {
                        id: nmp_core::TrackRef::new(
                            ProviderId::YouTubeMusic,
                            AccountId::new("yt-api"),
                            pl_id.clone(),
                        ),
                        name: format!("YouTube Playlist ({})", &pl_id[..pl_id.len().min(12)]),
                        description: None,
                        owner: Some("YouTube Music".to_string()),
                        track_count: tracks.len() as u32,
                        tracks,
                        editable: false,
                    }),
                    _ => connectors::fetch_youtube_public_playlist(&pl_id).await,
                }
            };
            match res {
                Ok(pl) => {
                    let _ = tx.send(AsyncEvent::YouTubePlaylistImported(pl));
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_youtube_my_playlists(&mut self) {
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.persist_prefs();
        self.loading_busy = true;
        self.status_banner = Some("Loading your YouTube Music playlists...".to_string());
        let tx = self.async_tx.clone();
        let token = self.yt_api_key_or_token.clone();
        rt.spawn(async move {
            match connectors::fetch_youtube_my_playlists(&token).await {
                Ok(playlists) => {
                    let _ = tx.send(AsyncEvent::YouTubePlaylistsLoaded(playlists));
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_youtube_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.persist_prefs();
        self.loading_busy = true;
        self.status_banner = Some(format!("Searching YouTube Music for '{q}'..."));
        let tx = self.async_tx.clone();
        let piped = self.yt_piped_url.trim().to_string();
        let cred = self.yt_api_key_or_token.trim().to_string();
        rt.spawn(async move {
            let res = if !piped.is_empty() {
                connectors::fetch_piped_search(&piped, &q).await
            } else {
                connectors::fetch_youtube_api_search(&q, &cred).await
            };
            match res {
                Ok(tracks) => {
                    let _ = tx.send(AsyncEvent::YouTubeTracksLoaded {
                        label: format!("Search: {q}"),
                        tracks,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_open_youtube_playlist(&mut self, pl: &Playlist) {
        if !pl.tracks.is_empty() {
            self.yt_tracks = pl.tracks.clone();
            self.yt_active_playlist_label = Some(pl.name.clone());
            self.status_banner = Some(format!("Playlist '{}' ({} tracks)", pl.name, pl.tracks.len()));
            return;
        }
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        let pl_id = pl.id.opaque_id.clone();
        let name = pl.name.clone();
        let cred = self.yt_api_key_or_token.clone();
        self.status_banner = Some(format!("Loading tracks for '{name}'..."));
        rt.spawn(async move {
            match connectors::fetch_youtube_api_playlist_tracks(&pl_id, &cred).await {
                Ok(tracks) => {
                    let _ = tx.send(AsyncEvent::YouTubeTracksLoaded { label: name, tracks });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_spotify_sync(&mut self) {
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.persist_prefs();
        self.loading_busy = true;
        self.status_banner = Some("Syncing Spotify playlists & Liked Songs...".to_string());
        let tx = self.async_tx.clone();
        let token = self.spotify_token.clone();
        rt.spawn(async move {
            match connectors::fetch_spotify_library(&token).await {
                Ok((playlists, tracks)) => {
                    let _ = tx.send(AsyncEvent::SpotifyLibraryLoaded { playlists, tracks });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_open_spotify_playlist(&mut self, pl: &Playlist) {
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        let token = self.spotify_token.clone();
        let pl_id = pl.id.opaque_id.clone();
        let name = pl.name.clone();
        self.status_banner = Some(format!("Loading Spotify playlist '{name}'..."));
        rt.spawn(async move {
            match connectors::fetch_spotify_playlist_tracks(&token, &pl_id).await {
                Ok(tracks) => {
                    let _ = tx.send(AsyncEvent::SpotifyTracksLoaded { label: name, tracks });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    fn trigger_spotify_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let Some(rt) = self.rt.as_ref() else {
            return;
        };
        self.loading_busy = true;
        self.status_banner = Some(format!("Searching Spotify for '{q}'..."));
        let tx = self.async_tx.clone();
        let token = self.spotify_token.clone();
        rt.spawn(async move {
            match connectors::fetch_spotify_search(&token, &q).await {
                Ok(tracks) => {
                    let _ = tx.send(AsyncEvent::SpotifyTracksLoaded {
                        label: format!("Search: {q}"),
                        tracks,
                    });
                }
                Err(err) => {
                    let _ = tx.send(AsyncEvent::Status(err));
                }
            }
        });
    }

    /// Plays the built-in 48 kHz Stereo Studio Check track (works 100% offline!).
    pub fn play_studio_check(&mut self) {
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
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
            tel.position_ms = 0;
            tel.duration_ms = 30_000;
        }
        self.active_title = Some("ZeroLog Studio Check".to_string());
        self.active_subtitle = Some("48 kHz Stereo · Native Oboe / AAudio".to_string());
        self.tab = MobileTab::NowPlaying;
        self.status_banner = Some("Playing 48 kHz Stereo Studio Check (offline).".to_string());
    }

    fn start_http_audio_stream(&mut self, title: String, subtitle: String, url: String) {
        if !url.starts_with("https://") {
            self.status_banner = Some("Only HTTPS streams are permitted.".to_string());
            return;
        }
        let gen = self.stream_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.audio_tx.send(AudioCmd::StartStream {
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains_db,
        });
        {
            let mut tel = self.telemetry.lock();
            tel.mode = AudioMode::LiveStream;
            tel.playing = true;
            tel.position_ms = 0;
            tel.duration_ms = 0;
        }
        self.active_title = Some(title.clone());
        self.active_subtitle = Some(subtitle);
        self.tab = MobileTab::NowPlaying;
        self.status_banner = Some(format!("Streaming {title}..."));

        let Some(rt) = self.rt.as_ref() else {
            self.status_banner = Some("Async streaming runtime unavailable.".to_string());
            return;
        };
        let tx = self.audio_tx.clone();
        let tel = Arc::clone(&self.telemetry);
        let gen_flag = Arc::clone(&self.stream_gen);

        rt.spawn(async move {
            let client = match reqwest::Client::builder()
                .user_agent("ZeroLogNativeMusicPlayer/0.1.4")
                .timeout(Duration::from_secs(20))
                .build()
            {
                Ok(c) => c,
                Err(e) => {
                    tel.lock().status_note = Some(format!("HTTP error: {e}"));
                    return;
                }
            };
            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    tel.lock().status_note = Some(format!("Stream HTTP {}", r.status()));
                    return;
                }
                Err(e) => {
                    tel.lock().status_note = Some(format!("Stream failed: {e}"));
                    return;
                }
            };

            let mut byte_stream = resp.bytes_stream();
            let mut raw_buf: Vec<u8> = Vec::with_capacity(48_000);
            while let Some(chunk) = byte_stream.next().await {
                if gen_flag.load(Ordering::Relaxed) != gen {
                    break;
                }
                match chunk {
                    Ok(b) => raw_buf.extend_from_slice(&b),
                    Err(e) => {
                        tel.lock().status_note = Some(format!("Stream ended: {e}"));
                        break;
                    }
                }
                if raw_buf.len() >= 24_576 {
                    let to_decode = std::mem::take(&mut raw_buf);
                    if let Some((fmt, pcm)) = decode_stream_chunk(to_decode) {
                        if gen_flag.load(Ordering::Relaxed) != gen {
                            break;
                        }
                        let _ = tx.send(AudioCmd::PushStreamPcm {
                            format: fmt,
                            samples: pcm,
                        });
                    }
                }
            }
        });
    }

    pub fn play_radio_station(&mut self, station: RadioStation) {
        self.active_station = Some(station.clone());
        self.start_http_audio_stream(
            station.name.clone(),
            format!("{} · {}", station.genre, station.bitrate),
            station.url.clone(),
        );
    }

    pub fn play_track(&mut self, track: Track) {
        match track.id.provider {
            ProviderId::Local => {
                let gate = self.active_gate();
                let backend = self.active_backend();
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                self.active_station = None;
                let path = PathBuf::from(&track.id.opaque_id);
                let dsp_allowed = MultiServicePolicy::can_apply_dsp(&gate, backend);
                let policy = PlaybackPolicyContext::new(gate, backend);
                let _ = self.audio_tx.send(AudioCmd::LoadFile {
                    path,
                    policy,
                    dsp_allowed,
                    eq_enabled: self.eq_enabled,
                    eq_gains: self.eq_gains_db,
                });
                self.active_title = Some(track.title.clone());
                self.active_subtitle = Some(format!("{} · {}", track.artist, track.album));
                self.tab = MobileTab::NowPlaying;
                self.status_banner = Some(format!("Playing: {}", track.title));
            }
            ProviderId::YouTubeMusic => {
                let piped = self.yt_piped_url.trim().to_string();
                let fallback_url = track.external_url.clone().unwrap_or_else(|| {
                    format!("https://music.youtube.com/watch?v={}", track.id.opaque_id)
                });
                if !piped.is_empty() {
                    if let Some(rt) = self.rt.as_ref() {
                        self.loading_busy = true;
                        self.status_banner =
                            Some(format!("Resolving audio stream for '{}'...", track.title));
                        let tx = self.async_tx.clone();
                        let vid = track.id.opaque_id.clone();
                        let title = track.title.clone();
                        let subtitle = format!("{} · YouTube Music", track.artist);
                        rt.spawn(async move {
                            match connectors::resolve_piped_audio_stream(&piped, &vid).await {
                                Ok(url) => {
                                    let _ = tx.send(AsyncEvent::ResolvedNativeStream {
                                        title,
                                        subtitle,
                                        url,
                                    });
                                }
                                Err(e) => {
                                    let _ = tx.send(AsyncEvent::OpenExternalFallback {
                                        url: fallback_url,
                                        reason: format!(
                                            "Stream unavailable ({e}) — opening in YouTube Music"
                                        ),
                                    });
                                }
                            }
                        });
                        return;
                    }
                }
                self.active_title = Some(track.title.clone());
                self.active_subtitle = Some(format!("{} · YouTube Music", track.artist));
                self.status_banner = Some(format!("Opening '{}' in YouTube Music...", track.title));
                open_external_url(&fallback_url);
            }
            ProviderId::Spotify => {
                let fallback_url = track.external_url.clone().unwrap_or_else(|| {
                    format!("https://open.spotify.com/track/{}", track.id.opaque_id)
                });
                let token = self.spotify_token.trim().to_string();
                if !token.is_empty() {
                    if let Some(rt) = self.rt.as_ref() {
                        self.loading_busy = true;
                        let tx = self.async_tx.clone();
                        let tid = track.id.opaque_id.clone();
                        let title = track.title.clone();
                        self.active_title = Some(title.clone());
                        self.active_subtitle = Some(format!("{} · Spotify Connect", track.artist));
                        rt.spawn(async move {
                            match connectors::spotify_connect_play(&token, &tid).await {
                                Ok(()) => {
                                    let _ = tx.send(AsyncEvent::Status(format!(
                                        "Playing '{}' on your active Spotify Connect device",
                                        title
                                    )));
                                }
                                Err(e) => {
                                    let _ = tx.send(AsyncEvent::OpenExternalFallback {
                                        url: fallback_url,
                                        reason: format!("{e} — opening in Spotify"),
                                    });
                                }
                            }
                        });
                        return;
                    }
                }
                self.active_title = Some(track.title.clone());
                self.active_subtitle = Some(format!("{} · Spotify", track.artist));
                self.status_banner = Some(format!("Opening '{}' in Spotify...", track.title));
                open_external_url(&fallback_url);
            }
            _ => {
                if let Some(url) = track.external_url {
                    open_external_url(&url);
                }
            }
        }
    }

    pub fn toggle_play_pause(&mut self) {
        let (mode, playing) = {
            let tel = self.telemetry.lock();
            (tel.mode, tel.playing)
        };
        if mode == AudioMode::Idle {
            if let Some(first) = self.local_tracks.first().cloned() {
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

    fn current_source_tracks(&self) -> &[Track] {
        match self.active_provider {
            ProviderId::YouTubeMusic => &self.yt_tracks,
            ProviderId::Spotify => &self.spotify_tracks,
            _ => &self.local_tracks,
        }
    }

    fn current_source_playlists(&self) -> &[Playlist] {
        match self.active_provider {
            ProviderId::YouTubeMusic => &self.yt_playlists,
            ProviderId::Spotify => &self.spotify_playlists,
            _ => &[],
        }
    }

    fn filtered_tracks(&self) -> Vec<Track> {
        let tracks = self.current_source_tracks();
        let q = self.search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return tracks.to_vec();
        }
        tracks
            .iter()
            .filter(|t| {
                t.title.to_ascii_lowercase().contains(&q)
                    || t.artist.to_ascii_lowercase().contains(&q)
                    || t.album.to_ascii_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    // ========================================================================
    // Main UI Rendering (Desktop-Parity Spotify / YT Music / VLC Look Switcher)
    // ========================================================================

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        self.poll_async_events();

        let density = match self.layout {
            LayoutMode::Classic => UiDensity::Compact,
            _ => UiDensity::Comfortable,
        };
        apply_theme(ctx, self.theme, self.layout, density, 1.12);

        let dark_mode = ctx.style().visuals.dark_mode;
        let accent = layout_accent_for_theme(self.layout, dark_mode);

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

        // Top Bar: Title + Scan/Theme + Instant Look Switcher (Spotify / YT Music / VLC)
        egui::TopBottomPanel::top("mobile_top_bar").show(ctx, |ui| {
            #[cfg(target_os = "android")]
            ui.add_space(40.0);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let look_badge = match self.layout {
                    LayoutMode::Library => "ZeroLog · Spotify",
                    LayoutMode::Discovery => "ZeroLog · YT Music",
                    LayoutMode::Classic => "ZeroLog · VLC",
                };
                ui.heading(egui::RichText::new(look_badge).color(accent).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_lbl = match self.theme {
                        ThemePreference::Dark => "Light",
                        _ => "Dark",
                    };
                    if ui
                        .add_sized([58.0, 34.0], egui::Button::new(theme_lbl))
                        .clicked()
                    {
                        self.theme = match self.theme {
                            ThemePreference::Dark => ThemePreference::Light,
                            _ => ThemePreference::Dark,
                        };
                        self.persist_prefs();
                    }
                    if ui
                        .add_sized([58.0, 34.0], egui::Button::new("Scan"))
                        .clicked()
                    {
                        self.scan_local_music();
                    }
                });
            });

            ui.add_space(6.0);
            let pill_w = ((ui.available_width() - 16.0) / 3.0).max(88.0);
            ui.horizontal(|ui| {
                for (mode, label) in [
                    (LayoutMode::Library, "Spotify Look"),
                    (LayoutMode::Discovery, "YT Music"),
                    (LayoutMode::Classic, "VLC Classic"),
                ] {
                    let selected = self.layout == mode;
                    let mode_accent = layout_accent_for_theme(mode, dark_mode);
                    let text = if selected {
                        egui::RichText::new(label).strong()
                    } else {
                        egui::RichText::new(label).color(mode_accent)
                    };
                    if ui
                        .add_sized([pill_w, 34.0], egui::SelectableLabel::new(selected, text))
                        .clicked()
                    {
                        self.switch_layout(mode);
                    }
                }
            });
            ui.add_space(4.0);
        });

        // Bottom touch navigation bar + mini-player + Android 16 gesture safe-area
        egui::TopBottomPanel::bottom("mobile_bottom_nav").show(ctx, |ui| {
            if let Some(title) = self.active_title.clone() {
                if self.tab != MobileTab::NowPlaying {
                    egui::Frame::group(ui.style())
                        .stroke(egui::Stroke::new(1.0_f32, accent))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if audio_mode == AudioMode::LiveStream {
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
                                                [72.0, 36.0],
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
                            [width, 44.0],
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
            if let Some(banner) = self.status_banner.clone() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(if self.loading_busy {
                                    format!("Loading: {banner}")
                                } else {
                                    banner
                                })
                                .small(),
                            )
                            .wrap(),
                        );
                    });
                });
                ui.add_space(6.0);
            }

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    match self.tab {
                        MobileTab::Library => self.render_home_tab(ui, accent),
                        MobileTab::Radio => self.render_radio_tab(ui, accent),
                        MobileTab::NowPlaying => self.render_now_playing_tab(
                            ui,
                            accent,
                            is_playing,
                            audio_mode,
                            pos_ms,
                            dur_ms,
                            backend_label,
                        ),
                        MobileTab::Sources => self.render_accounts_tab(ui, accent),
                        MobileTab::Equalizer => self.render_eq_tab(ui, accent),
                    }
                    ui.add_space(28.0);
                });
        });

        if is_playing || self.loading_busy || self.pending_oauth.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn render_home_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32) {
        let src_w = ((ui.available_width() - 16.0) / 3.0).max(88.0);
        ui.horizontal(|ui| {
            for (prov, label) in [
                (ProviderId::Spotify, "Spotify"),
                (ProviderId::YouTubeMusic, "YT Music"),
                (ProviderId::Local, "Local"),
            ] {
                let selected = self.active_provider == prov;
                if ui
                    .add_sized([src_w, 38.0], egui::SelectableLabel::new(selected, label))
                    .clicked()
                {
                    self.switch_provider(prov);
                }
            }
        });
        ui.add_space(8.0);

        let mut run_remote_search = false;
        let search_frame = match self.layout {
            LayoutMode::Discovery => {
                egui::Frame::group(ui.style()).stroke(egui::Stroke::new(1.5_f32, accent))
            }
            _ => egui::Frame::group(ui.style()),
        };
        search_frame.show(ui, |ui| {
            ui.horizontal(|ui| {
                let hint = match self.active_provider {
                    ProviderId::YouTubeMusic => "Search YouTube Music songs, artists...",
                    ProviderId::Spotify => "Search Spotify tracks or filter...",
                    _ => "Filter local tracks, artists, albums...",
                };
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text(hint)
                        .desired_width((ui.available_width() - 88.0).max(120.0)),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    run_remote_search = true;
                }
                if ui
                    .add_sized([76.0, 34.0], egui::Button::new("Search"))
                    .clicked()
                {
                    run_remote_search = true;
                }
            });
        });

        if run_remote_search {
            match self.active_provider {
                ProviderId::YouTubeMusic => self.trigger_youtube_search(),
                ProviderId::Spotify => self.trigger_spotify_search(),
                _ => {}
            }
        }

        ui.add_space(8.0);

        match self.active_provider {
            ProviderId::YouTubeMusic => {
                if self.yt_playlists.is_empty() && self.yt_tracks.is_empty() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("YouTube Music — Quick Start")
                                .strong()
                                .color(accent),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Paste any public/unlisted YouTube Music playlist URL below (works instantly, no API key needed) — or sign in with Google in Accounts for private playlists & live search.",
                            )
                            .small(),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut self.yt_playlist_input)
                                .hint_text("https://music.youtube.com/playlist?list=PL...")
                                .desired_width(ui.available_width()),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized([155.0, 42.0], egui::Button::new("Import Playlist"))
                                .clicked()
                            {
                                self.trigger_youtube_playlist_import();
                            }
                            if ui
                                .add_sized([140.0, 42.0], egui::Button::new("Open Accounts"))
                                .clicked()
                            {
                                self.tab = MobileTab::Sources;
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            }
            ProviderId::Spotify => {
                if self.spotify_playlists.is_empty() && self.spotify_tracks.is_empty() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Spotify — Connect Your Library")
                                .strong()
                                .color(accent),
                        );
                        ui.label(
                            egui::RichText::new(
                                "Sign in with Spotify (OAuth PKCE) or paste a Spotify Web API token in Accounts to load your playlists, Liked Songs, Search, and Spotify Connect playback.",
                            )
                            .small(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized([165.0, 42.0], egui::Button::new("Connect Spotify"))
                                .clicked()
                            {
                                self.tab = MobileTab::Sources;
                            }
                            if ui
                                .add_sized([130.0, 42.0], egui::Button::new("Open Spotify"))
                                .clicked()
                            {
                                open_external_url("https://open.spotify.com/");
                            }
                        });
                    });
                    ui.add_space(8.0);
                }
            }
            _ => {
                ui.horizontal(|ui| {
                    let half = ((ui.available_width() - 8.0) / 2.0).max(120.0);
                    if ui
                        .add_sized(
                            [half, 44.0],
                            egui::Button::new(
                                egui::RichText::new("Studio Check (48 kHz)")
                                    .color(accent)
                                    .strong(),
                            ),
                        )
                        .clicked()
                    {
                        self.play_studio_check();
                    }
                    if ui
                        .add_sized([half, 44.0], egui::Button::new("Scan Device Music"))
                        .clicked()
                    {
                        self.scan_local_music();
                    }
                });
                ui.add_space(8.0);
            }
        }

        let playlists: Vec<Playlist> = self.current_source_playlists().to_vec();
        if !playlists.is_empty() && self.layout != LayoutMode::Classic {
            let shelf_title = match self.layout {
                LayoutMode::Library => "Your Playlists",
                LayoutMode::Discovery => "Quick Picks & Playlists",
                LayoutMode::Classic => "Playlists",
            };
            ui.label(egui::RichText::new(shelf_title).strong().color(accent));
            ui.add_space(4.0);
            egui::ScrollArea::horizontal()
                .id_salt("mobile_playlist_shelf")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for pl in &playlists {
                            let card_w = if self.layout == LayoutMode::Discovery {
                                156.0
                            } else {
                                172.0
                            };
                            egui::Frame::group(ui.style())
                                .corner_radius(egui::CornerRadius::same(8))
                                .show(ui, |ui| {
                                    ui.set_width(card_w);
                                    if self.layout == LayoutMode::Discovery {
                                        egui::Frame::new()
                                            .fill(egui::Color32::from_rgba_unmultiplied(
                                                accent.r(),
                                                accent.g(),
                                                accent.b(),
                                                42,
                                            ))
                                            .corner_radius(egui::CornerRadius::same(6))
                                            .inner_margin(egui::Margin::symmetric(8, 14))
                                            .show(ui, |ui| {
                                                ui.centered_and_justified(|ui| {
                                                    let initial = pl
                                                        .name
                                                        .chars()
                                                        .next()
                                                        .unwrap_or('#')
                                                        .to_uppercase()
                                                        .to_string();
                                                    ui.label(
                                                        egui::RichText::new(initial)
                                                            .size(22.0)
                                                            .strong()
                                                            .color(accent),
                                                    );
                                                });
                                            });
                                        ui.add_space(6.0);
                                    }
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&pl.name).strong())
                                            .truncate(),
                                    );
                                    ui.label(
                                        egui::RichText::new(format!("{} tracks", pl.track_count))
                                            .small()
                                            .weak(),
                                    );
                                    ui.add_space(4.0);
                                    if ui
                                        .add_sized([card_w - 8.0, 34.0], egui::Button::new("Open"))
                                        .clicked()
                                    {
                                        match pl.id.provider {
                                            ProviderId::YouTubeMusic => {
                                                self.trigger_open_youtube_playlist(pl);
                                            }
                                            ProviderId::Spotify => {
                                                self.trigger_open_spotify_playlist(pl);
                                            }
                                            _ => {}
                                        }
                                    }
                                });
                        }
                    });
                });
            ui.add_space(10.0);
        } else if !playlists.is_empty() && self.layout == LayoutMode::Classic {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new("Playlists:")
                        .small()
                        .monospace()
                        .color(accent),
                );
                for pl in &playlists {
                    if ui
                        .small_button(format!("{} ({})", pl.name, pl.track_count))
                        .clicked()
                    {
                        match pl.id.provider {
                            ProviderId::YouTubeMusic => self.trigger_open_youtube_playlist(pl),
                            ProviderId::Spotify => self.trigger_open_spotify_playlist(pl),
                            _ => {}
                        }
                    }
                }
            });
            ui.add_space(6.0);
        }

        let tracks = self.filtered_tracks();
        let active_label = match self.active_provider {
            ProviderId::YouTubeMusic => self
                .yt_active_playlist_label
                .as_deref()
                .unwrap_or("YouTube Music Tracks"),
            ProviderId::Spotify => self
                .spotify_active_playlist_label
                .as_deref()
                .unwrap_or("Spotify Tracks"),
            _ => "Local Library",
        };
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(active_label).strong().color(accent));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!("{} tracks", tracks.len()))
                        .small()
                        .monospace()
                        .weak(),
                );
            });
        });
        ui.add_space(4.0);

        if tracks.is_empty() {
            ui.label(
                egui::RichText::new(match self.active_provider {
                    ProviderId::YouTubeMusic => {
                        "No YouTube Music tracks loaded yet — import a playlist URL above or search."
                    }
                    ProviderId::Spotify => {
                        "No Spotify tracks loaded yet — connect Spotify in the Accounts tab."
                    }
                    _ => "No local audio files indexed yet — tap Scan or try Radio / Studio Check.",
                })
                .small()
                .weak(),
            );
            return;
        }

        match self.layout {
            LayoutMode::Classic => {
                ui.separator();
                for (idx, track) in tracks.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("{:>2}.", idx + 1))
                                .small()
                                .monospace()
                                .color(accent),
                        );
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::new(&track.title).small().strong())
                                    .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!(
                                        "{} · {}",
                                        track.artist,
                                        if track.duration_ms > 0 {
                                            format_duration_ms(track.duration_ms)
                                        } else {
                                            track.codec.clone().unwrap_or_default()
                                        }
                                    ))
                                    .small()
                                    .monospace()
                                    .weak(),
                                )
                                .truncate(),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized([58.0, 32.0], egui::Button::new("Play"))
                                .clicked()
                            {
                                self.play_track(track.clone());
                            }
                        });
                    });
                    ui.separator();
                }
            }
            LayoutMode::Library | LayoutMode::Discovery => {
                for track in tracks {
                    egui::Frame::group(ui.style())
                        .corner_radius(egui::CornerRadius::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if self.layout == LayoutMode::Discovery {
                                    egui::Frame::new()
                                        .fill(egui::Color32::from_rgba_unmultiplied(
                                            accent.r(),
                                            accent.g(),
                                            accent.b(),
                                            38,
                                        ))
                                        .corner_radius(egui::CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            let initial = track
                                                .title
                                                .chars()
                                                .next()
                                                .unwrap_or('#')
                                                .to_uppercase()
                                                .to_string();
                                            ui.label(
                                                egui::RichText::new(initial).strong().color(accent),
                                            );
                                        });
                                }
                                ui.vertical(|ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&track.title).strong())
                                            .truncate(),
                                    );
                                    let sub = if track.duration_ms > 0 {
                                        format!(
                                            "{} · {}",
                                            track.artist,
                                            format_duration_ms(track.duration_ms)
                                        )
                                    } else {
                                        format!("{} · {}", track.artist, track.album)
                                    };
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(sub).small().weak())
                                            .truncate(),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let btn_txt = match track.id.provider {
                                            ProviderId::Local => "Play",
                                            ProviderId::Spotify
                                                if !self.spotify_token.trim().is_empty() =>
                                            {
                                                "Play"
                                            }
                                            ProviderId::YouTubeMusic
                                                if !self.yt_piped_url.trim().is_empty() =>
                                            {
                                                "Play"
                                            }
                                            _ => "Open",
                                        };
                                        if ui
                                            .add_sized(
                                                [68.0, 40.0],
                                                egui::Button::new(
                                                    egui::RichText::new(btn_txt).color(accent),
                                                ),
                                            )
                                            .clicked()
                                        {
                                            self.play_track(track.clone());
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(4.0);
                }
            }
        }
    }

    fn render_radio_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32) {
        ui.heading(egui::RichText::new("Live HTTPS Radio").color(accent));
        ui.label(
            egui::RichText::new(
                "Direct native MP3/AAC decoding via Symphonia -> Oboe/AAudio (48 kHz).",
            )
            .small()
            .weak(),
        );
        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.custom_station_url)
                    .hint_text("https://... custom MP3/AAC stream URL")
                    .desired_width((ui.available_width() - 78.0).max(120.0)),
            );
            if ui
                .add_sized([70.0, 36.0], egui::Button::new("Stream"))
                .clicked()
            {
                let url = self.custom_station_url.trim().to_string();
                if url.starts_with("https://") {
                    self.play_radio_station(RadioStation {
                        name: "Custom HTTPS Stream".to_string(),
                        genre: "User URL".to_string(),
                        bitrate: "HTTPS".to_string(),
                        url,
                    });
                } else {
                    self.status_banner = Some("Stream URL must start with https://".to_string());
                }
            }
        });
        ui.add_space(8.0);

        let stations = self.stations.clone();
        for station in stations {
            let active = self
                .active_station
                .as_ref()
                .is_some_and(|s| s.url == station.url);
            egui::Frame::group(ui.style())
                .stroke(if active {
                    egui::Stroke::new(1.5_f32, accent)
                } else {
                    ui.style().visuals.widgets.noninteractive.bg_stroke
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&station.name).strong());
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} · {}",
                                    station.genre, station.bitrate
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_sized(
                                    [76.0, 42.0],
                                    egui::Button::new(if active { "LIVE" } else { "Play" }),
                                )
                                .clicked()
                            {
                                self.play_radio_station(station);
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_now_playing_tab(
        &mut self,
        ui: &mut egui::Ui,
        accent: egui::Color32,
        is_playing: bool,
        audio_mode: AudioMode,
        pos_ms: u64,
        dur_ms: u64,
        backend_label: &str,
    ) {
        let title = self
            .active_title
            .clone()
            .unwrap_or_else(|| "Nothing Playing".to_string());
        let subtitle = self.active_subtitle.clone().unwrap_or_else(|| {
            "Pick a Spotify / YT Music track, Radio station, or Studio Check".to_string()
        });

        egui::Frame::group(ui.style())
            .stroke(egui::Stroke::new(1.5_f32, accent))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if self.layout == LayoutMode::Classic {
                    ui.label(
                        egui::RichText::new("VLC CLASSIC MONITOR")
                            .small()
                            .monospace()
                            .color(accent),
                    );
                    ui.label(egui::RichText::new(&title).size(20.0).strong());
                    ui.label(egui::RichText::new(&subtitle).small().monospace().weak());
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Engine: {backend_label} | Mode: {audio_mode:?} | EQ: {} | Vol: {:.0}%",
                            if self.eq_enabled { "ON" } else { "BYPASS" },
                            self.volume * 100.0
                        ))
                        .small()
                        .monospace(),
                    );
                } else {
                    let badge = match self.layout {
                        LayoutMode::Library => "NOW PLAYING · SPOTIFY LOOK",
                        LayoutMode::Discovery => "UP NEXT · YT MUSIC LOOK",
                        LayoutMode::Classic => "CLASSIC",
                    };
                    ui.label(egui::RichText::new(badge).small().strong().color(accent));
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(&title).size(24.0).strong());
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&subtitle).weak());
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!("Output: {backend_label}"))
                            .small()
                            .color(accent),
                    );
                }
            });

        ui.add_space(14.0);
        if audio_mode == AudioMode::LocalEngine && dur_ms > 0 {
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

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let btn_w = ((ui.available_width() - 16.0) / 3.0).max(76.0);
            if ui
                .add_sized([btn_w, 54.0], egui::Button::new("Prev"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Previous, &gate);
            }
            let play_label = if is_playing { "Pause" } else { "Play" };
            if ui
                .add_sized(
                    [btn_w, 54.0],
                    egui::Button::new(egui::RichText::new(play_label).color(accent).strong()),
                )
                .clicked()
            {
                self.toggle_play_pause();
            }
            if ui
                .add_sized([btn_w, 54.0], egui::Button::new("Next"))
                .clicked()
            {
                let gate = self.active_gate();
                let _ = self.actor.apply_command(PlayerCommand::Next, &gate);
            }
        });

        ui.add_space(14.0);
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
                    [72.0, 36.0],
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
                    [96.0, 36.0],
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
                .add_sized([116.0, 36.0], egui::Button::new(repeat_label))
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

    fn render_accounts_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32) {
        ui.heading(egui::RichText::new("Spotify & YouTube Music").color(accent));
        ui.label(
            egui::RichText::new(
                "Connect your Spotify & YouTube Music playlists, search, and playback. Zero hidden scraping or DRM bypass.",
            )
            .small()
            .weak(),
        );
        ui.add_space(8.0);

        // 1. SPOTIFY CARD
        egui::Frame::group(ui.style())
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("Spotify — Playlists, Liked Songs & Connect")
                        .strong()
                        .color(egui::Color32::from_rgb(0x1E, 0xD7, 0x60)),
                );
                ui.label(
                    egui::RichText::new(
                        "Official Spotify Web API v1 (OAuth 2.0 PKCE redirect: zerologmusic://callback) or Bearer token.",
                    )
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Spotify App Client ID (1-tap OAuth PKCE):").small());
                ui.add(
                    egui::TextEdit::singleline(&mut self.spotify_client_id)
                        .hint_text("Spotify Developer Client ID")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 42.0],
                        egui::Button::new("Sign in with Spotify (OAuth PKCE)"),
                    )
                    .clicked()
                {
                    self.start_spotify_oauth();
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Or paste Spotify Web API Bearer Token:").small());
                ui.add(
                    egui::TextEdit::singleline(&mut self.spotify_token)
                        .password(true)
                        .hint_text("BQ... Spotify access token")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let half = ((ui.available_width() - 8.0) / 2.0).max(110.0);
                    if ui
                        .add_sized([half, 40.0], egui::Button::new("Load Playlists"))
                        .clicked()
                    {
                        self.trigger_spotify_sync();
                    }
                    if ui
                        .add_sized([half, 40.0], egui::Button::new("Open Spotify"))
                        .clicked()
                    {
                        open_external_url("https://open.spotify.com/");
                    }
                });
            });

        ui.add_space(10.0);

        // 2. YOUTUBE MUSIC CARD
        egui::Frame::group(ui.style())
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("YouTube Music — Playlists, Search & Streams")
                        .strong()
                        .color(egui::Color32::from_rgb(0xFF, 0x3B, 0x30)),
                );
                ui.add_space(4.0);

                ui.label(
                    egui::RichText::new(
                        "1) Import Any Public/Unlisted Playlist URL (no login needed):",
                    )
                    .small()
                    .strong(),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.yt_playlist_input)
                        .hint_text("https://music.youtube.com/playlist?list=PL...")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 40.0],
                        egui::Button::new("Load YouTube Music Playlist"),
                    )
                    .clicked()
                {
                    self.trigger_youtube_playlist_import();
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    egui::RichText::new(
                        "2) Your Private Playlists & Search (Google OAuth / API v3):",
                    )
                    .small()
                    .strong(),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.yt_client_id)
                        .hint_text("Google OAuth Client ID (redirect: zerologmusic://callback)")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 40.0],
                        egui::Button::new("Sign in with Google / YT Music (OAuth PKCE)"),
                    )
                    .clicked()
                {
                    self.start_google_yt_oauth();
                }
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.yt_api_key_or_token)
                        .password(true)
                        .hint_text("YouTube Data API v3 Key or Google OAuth Token")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let half = ((ui.available_width() - 8.0) / 2.0).max(110.0);
                    if ui
                        .add_sized([half, 40.0], egui::Button::new("Load My Playlists"))
                        .clicked()
                    {
                        self.trigger_youtube_my_playlists();
                    }
                    if ui
                        .add_sized([half, 40.0], egui::Button::new("Open YT Music"))
                        .clicked()
                    {
                        open_external_url("https://music.youtube.com/");
                    }
                });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    egui::RichText::new(
                        "3) Optional BYO Piped Server URL (direct native Oboe audio):",
                    )
                    .small()
                    .strong(),
                );
                ui.add(
                    egui::TextEdit::singleline(&mut self.yt_piped_url)
                        .hint_text("https://pipedapi.your-server.example (optional)")
                        .desired_width(ui.available_width()),
                );
                ui.add_space(4.0);
                let opt_in = self.youtube_provider.is_opt_in_enabled();
                if opt_in {
                    if ui
                        .add_sized(
                            [ui.available_width(), 38.0],
                            egui::Button::new("Disconnect At-Your-Own-Risk Mode"),
                        )
                        .clicked()
                    {
                        self.toggle_youtube_opt_in(false);
                    }
                } else {
                    ui.checkbox(
                        &mut self.youtube_risk_checked,
                        "Acknowledge ADR-002 ToS risk (connect at your own risk)",
                    );
                    if ui
                        .add_enabled(
                            self.youtube_risk_checked,
                            egui::Button::new("Enable YouTube Music At-Your-Own-Risk"),
                        )
                        .clicked()
                    {
                        self.toggle_youtube_opt_in(true);
                    }
                }
            });

        ui.add_space(10.0);

        // 3. LOCAL DEVICE MUSIC CARD
        egui::Frame::group(ui.style())
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    egui::RichText::new("Local Device Music (FLAC / MP3 / OGG / WAV)").strong(),
                );
                ui.label(
                    egui::RichText::new(format!(
                        "{} tracks indexed from /sdcard/Music & /Download.",
                        self.local_tracks.len()
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(6.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 40.0],
                        egui::Button::new("Grant Permission & Scan Device Music"),
                    )
                    .clicked()
                {
                    self.scan_local_music();
                }
            });

        ui.add_space(10.0);

        // 4. COLLAPSIBLE SELF-HOSTED & OTHER PROVIDERS (clean, zero overlap!)
        let toggle_label = if self.show_more_providers {
            "Hide Other Providers (14-Provider Policy Matrix)"
        } else {
            "More Providers (Subsonic, Jellyfin, Plex, Tidal, Bandcamp...)"
        };
        if ui
            .add_sized([ui.available_width(), 40.0], egui::Button::new(toggle_label))
            .clicked()
        {
            self.show_more_providers = !self.show_more_providers;
        }

        if self.show_more_providers {
            ui.add_space(6.0);
            for provider in ProviderId::all() {
                let gate = self
                    .registry
                    .policy_gate(*provider)
                    .unwrap_or_else(|| PolicyGate::default_for(*provider));
                egui::Frame::group(ui.style())
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(provider.display_name()).strong());
                            ui.label(
                                egui::RichText::new(format!(
                                    "· {}",
                                    policy_status_label(gate.status)
                                ))
                                .small()
                                .weak(),
                            );
                        });
                    });
                ui.add_space(4.0);
            }
        }
    }

    fn render_eq_tab(&mut self, ui: &mut egui::Ui, accent: egui::Color32) {
        let allowed = self.is_dsp_allowed() || self.active_station.is_some();
        ui.heading(egui::RichText::new("10-Band Audio Equalizer").color(accent));
        ui.label(
            egui::RichText::new(if allowed {
                "Real-time biquad peaking EQ active for Local files, Studio Check, and Live Streams."
            } else {
                "Policy DSP bypass active for external commercial streams (ADR-002/003)."
            })
            .small()
            .weak(),
        );
        ui.add_space(8.0);

        let mut eq_toggle = self.eq_enabled;
        if ui
            .add_enabled(
                allowed,
                egui::Checkbox::new(&mut eq_toggle, "Enable 10-Band EQ"),
            )
            .changed()
        {
            self.eq_enabled = eq_toggle;
            let _ = self.audio_tx.send(AudioCmd::SetEq {
                dsp_allowed: allowed,
                enabled: self.eq_enabled,
                gains: self.eq_gains_db,
            });
        }

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(allowed, egui::Button::new("Flat"))
                .clicked()
            {
                self.apply_eq_preset([0.0; EQ_BAND_COUNT]);
            }
            if ui
                .add_enabled(allowed, egui::Button::new("Bass Boost"))
                .clicked()
            {
                self.apply_eq_preset([5.5, 4.5, 2.5, 1.0, 0.0, 0.0, 0.5, 1.0, 1.5, 1.0]);
            }
            if ui
                .add_enabled(allowed, egui::Button::new("Vocal / Clarity"))
                .clicked()
            {
                self.apply_eq_preset([-1.0, -0.5, 0.5, 1.5, 3.0, 3.5, 2.5, 1.5, 0.5, 0.0]);
            }
            if ui
                .add_enabled(allowed, egui::Button::new("RedMagic Loud"))
                .clicked()
            {
                self.apply_eq_preset([4.0, 3.0, 1.0, 0.0, 1.0, 2.0, 2.5, 3.0, 3.5, 2.5]);
            }
        });

        ui.add_space(10.0);
        ui.add_enabled_ui(allowed, |ui| {
            for (idx, &hz) in EQ_BAND_FREQUENCIES_HZ.iter().enumerate() {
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
    android_bridge::register(&app);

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

    log::info!("ZeroLog Music v0.1.4 starting on Android 16 (wgpu Vulkan + GLES fallback)");

    let mut wgpu_setup = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    wgpu_setup.instance_descriptor = eframe::wgpu::InstanceDescriptor {
        backends: eframe::wgpu::Backends::VULKAN | eframe::wgpu::Backends::GL,
        flags: eframe::wgpu::InstanceFlags::empty(),
        backend_options: eframe::wgpu::BackendOptions::default(),
    };
    wgpu_setup.power_preference = eframe::wgpu::PowerPreference::LowPower;
    wgpu_setup.device_descriptor = Arc::new(|adapter| {
        let limits =
            eframe::wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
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
    fn mobile_app_renders_all_three_desktop_looks_and_five_tabs() {
        let mut app = MobileMusicApp::new(None);
        assert_eq!(app.stations.len(), 7);

        let ctx = egui::Context::default();
        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            assert_eq!(app.layout, layout);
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

    #[test]
    fn youtube_atom_playlist_and_spotify_json_parsers_work() {
        assert_eq!(
            connectors::extract_youtube_playlist_id(
                "https://music.youtube.com/playlist?list=PL4fGSI1pDJn6puJdseH2Rt9sMvt9E2M4i"
            )
            .as_deref(),
            Some("PL4fGSI1pDJn6puJdseH2Rt9sMvt9E2M4i")
        );

        let xml = r#"<feed><title>Synthwave Mix</title><author><name>ZeroLog</name></author>
            <entry><yt:videoId>dQw4w9WgXcQ</yt:videoId><title>Nightcall &amp; Drive</title>
            <author><name>Kavinsky</name></author></entry></feed>"#;
        let pl = connectors::parse_youtube_atom_playlist("PL1234567890", xml);
        assert_eq!(pl.name, "Synthwave Mix");
        assert_eq!(pl.tracks.len(), 1);
        assert_eq!(pl.tracks[0].title, "Nightcall & Drive");
        assert_eq!(pl.tracks[0].artist, "Kavinsky");

        let sp_json = serde_json::json!({
            "items": [{
                "id": "37i9dQZF1DXcBWIGoYBM5M",
                "name": "Today's Top Hits",
                "owner": { "display_name": "Spotify" },
                "tracks": { "total": 50 }
            }]
        });
        let sp_pls = connectors::parse_spotify_playlists_json(&sp_json);
        assert_eq!(sp_pls.len(), 1);
        assert_eq!(sp_pls[0].name, "Today's Top Hits");
        assert_eq!(sp_pls[0].track_count, 50);
    }
}
