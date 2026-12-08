//! ZeroLog Native Music Player v0.2.0 — Pure Rust Android 16 Mobile App (RedMagic 11 Pro / 144 Hz).
//!
//! Fast, native, minimalist alternative to Spotify and YouTube Music built with `egui 0.31`
//! + `eframe` (`wgpu` Vulkan 1.3 + GLES fallback + `android-native-activity`), custom `egui::Painter`
//! mobile UI, multi-weight Figtree + JetBrains Mono typography, async cover-art LRU pipeline,
//! 1-click provider login (YouTube Music InnerTube + official embedded player, Spotify PKCE / Web),
//! Android MediaStore fast scanning, and Oboe / AAudio 48 kHz stereo PCM playback + 10-band EQ.

pub mod artwork;
pub mod connectors;
pub mod innertube;
pub mod theme;
pub mod ui_looks;
pub mod widgets;

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect};
use futures::StreamExt;
use nmp_audio::{
    AudioEngine, AudioFormat, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext,
    TenBandEq, EQ_BAND_COUNT,
};
use nmp_auth::{verify_oauth_callback, PkceChallenge};
use nmp_core::{
    AccountId, ArtworkRef, LayoutMode, PlaybackBackend, PlayerActor, Playlist, PolicyGate,
    ProviderId, RepeatMode, Track, TrackRef,
};
use nmp_providers::local::LocalProvider;
use nmp_providers::{MusicProvider, PageRequest, ProviderRegistry};
use nmp_storage::Storage;
use nmp_ui::next_repeat_mode;
use parking_lot::Mutex;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::artwork::ArtworkPipeline;
use crate::innertube::{YtmHomeFeed, YtmSession};
use crate::theme::{apply_mobile_visuals, install_mobile_fonts};

/// Optional compile-time public PKCE Client ID for 1-click Spotify Official OAuth (zero secret!).
const COMPILED_SPOTIFY_CLIENT_ID: Option<&str> = option_env!("NMP_SPOTIFY_CLIENT_ID");

/// Minimalist 3-tab mobile bottom navigation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MobileNavTab {
    Home,
    Search,
    Library,
}

/// VLC Look top underline sub-tabs.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VlcSubTab {
    Tracks,
    Playlists,
    Radio,
    Local,
}

/// Spotify 2×4 compact home shortcut tile.
#[derive(Clone, Debug)]
pub struct ShortcutTile {
    pub title: String,
    pub cover_url: Option<String>,
    pub is_liked_tile: bool,
    pub playlist_index: Option<usize>,
    pub track: Option<Track>,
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
            genre: "Klassik · SRG SSR (CH)".to_string(),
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
            name: "SomaFM DEF CON".to_string(),
            genre: "Electronic".to_string(),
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

/// Extracts an HTTPS cover art URL from a [`Track`]'s [`ArtworkRef`].
pub fn track_artwork_url(track: &Track) -> Option<String> {
    match &track.artwork {
        ArtworkRef::RemoteHttps(u) if u.starts_with("https://") => Some(u.clone()),
        _ => None,
    }
}

// ============================================================================
// Android 16 JNI Bridge (zero-panic, instance-method invocation on MainActivity)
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

    fn with_activity<F, R>(f: F) -> Option<R>
    where
        F: FnOnce(&mut jni::JNIEnv<'_>, &jni::objects::JObject<'_>) -> Option<R>,
    {
        let h = (*HANDLE.lock())?;
        if h.vm == 0 || h.activity == 0 {
            return None;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            let vm = jni::JavaVM::from_raw(h.vm as *mut jni::sys::JavaVM).ok()?;
            let mut env = vm.attach_current_thread().ok()?;
            let act = jni::objects::JObject::from_raw(h.activity as jni::sys::jobject);
            let res = f(&mut env, &act);
            let _ = env.exception_clear();
            std::mem::forget(act);
            res
        }))
        .ok()
        .flatten()
    }

    pub fn get_insets_and_density() -> (f32, f32, f32) {
        with_activity(|env, act| {
            let top = env
                .call_method(act, "getTopInsetDpInstance", "()F", &[])
                .ok()
                .and_then(|v| v.f().ok())
                .unwrap_or(34.0);
            let bot = env
                .call_method(act, "getBottomInsetDpInstance", "()F", &[])
                .ok()
                .and_then(|v| v.f().ok())
                .unwrap_or(20.0);
            let dens = env
                .call_method(act, "getDensityInstance", "()F", &[])
                .ok()
                .and_then(|v| v.f().ok())
                .unwrap_or(3.0);
            Some((top, bot, dens))
        })
        .unwrap_or((34.0, 20.0, 3.0))
    }

    pub fn open_external_url(url: &str) {
        if !url.starts_with("https://") {
            return;
        }
        with_activity(|env, act| {
            let jurl = env.new_string(url).ok()?;
            let _ = env.call_method(
                act,
                "openExternalUrlInstance",
                "(Ljava/lang/String;)V",
                &[jni::objects::JValue::Object(&jurl)],
            );
            Some(())
        });
    }

    pub fn open_auth_webview(provider: &str, login_url: &str, target_host: &str) {
        with_activity(|env, act| {
            let jp = env.new_string(provider).ok()?;
            let ju = env.new_string(login_url).ok()?;
            let jh = env.new_string(target_host).ok()?;
            let _ = env.call_method(
                act,
                "openAuthWebViewInstance",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                &[
                    jni::objects::JValue::Object(&jp),
                    jni::objects::JValue::Object(&ju),
                    jni::objects::JValue::Object(&jh),
                ],
            );
            Some(())
        });
    }

    pub fn clear_provider_cookies() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "clearProviderCookiesInstance", "()V", &[]);
            Some(())
        });
    }

    pub fn request_audio_permission() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "requestAudioPermissionInstance", "()V", &[]);
            Some(())
        });
    }

    pub fn scan_mediastore() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "scanMediaStoreAudioInstance", "()V", &[]);
            Some(())
        });
    }

    pub fn yt_play_video(video_id: &str) {
        with_activity(|env, act| {
            let jid = env.new_string(video_id).ok()?;
            let _ = env.call_method(
                act,
                "ytPlayVideoInstance",
                "(Ljava/lang/String;)V",
                &[jni::objects::JValue::Object(&jid)],
            );
            Some(())
        });
    }

    pub fn yt_set_playing(playing: bool) {
        with_activity(|env, act| {
            let _ = env.call_method(
                act,
                "ytSetPlayingInstance",
                "(Z)V",
                &[jni::objects::JValue::Bool(if playing { 1 } else { 0 })],
            );
            Some(())
        });
    }

    pub fn yt_seek_ms(pos_ms: u64) {
        with_activity(|env, act| {
            let _ = env.call_method(
                act,
                "ytSeekMsInstance",
                "(J)V",
                &[jni::objects::JValue::Long(pos_ms as i64)],
            );
            Some(())
        });
    }

    pub fn yt_stop() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "ytStopInstance", "()V", &[]);
            Some(())
        });
    }

    pub fn yt_set_video_box(visible: bool, left: i32, top: i32, w: i32, h: i32) {
        with_activity(|env, act| {
            let _ = env.call_method(
                act,
                "ytSetVideoBoxInstance",
                "(ZIIII)V",
                &[
                    jni::objects::JValue::Bool(if visible { 1 } else { 0 }),
                    jni::objects::JValue::Int(left),
                    jni::objects::JValue::Int(top),
                    jni::objects::JValue::Int(w),
                    jni::objects::JValue::Int(h),
                ],
            );
            Some(())
        });
    }
}

fn jni_get_insets() -> (f32, f32, f32) {
    #[cfg(target_os = "android")]
    {
        android_bridge::get_insets_and_density()
    }
    #[cfg(not(target_os = "android"))]
    {
        (34.0, 20.0, 3.0)
    }
}

fn open_external_url(url: &str) {
    #[cfg(target_os = "android")]
    android_bridge::open_external_url(url);
    #[cfg(not(target_os = "android"))]
    let _ = url;
}

fn open_auth_webview(provider: &str, login_url: &str, target_host: &str) {
    #[cfg(target_os = "android")]
    android_bridge::open_auth_webview(provider, login_url, target_host);
    #[cfg(not(target_os = "android"))]
    let _ = (provider, login_url, target_host);
}

fn clear_provider_cookies() {
    #[cfg(target_os = "android")]
    android_bridge::clear_provider_cookies();
}

fn request_audio_permission() {
    #[cfg(target_os = "android")]
    android_bridge::request_audio_permission();
}

fn scan_mediastore() {
    #[cfg(target_os = "android")]
    android_bridge::scan_mediastore();
}

fn yt_play_video(video_id: &str) {
    #[cfg(target_os = "android")]
    android_bridge::yt_play_video(video_id);
    #[cfg(not(target_os = "android"))]
    let _ = video_id;
}

fn yt_set_playing(playing: bool) {
    #[cfg(target_os = "android")]
    android_bridge::yt_set_playing(playing);
    #[cfg(not(target_os = "android"))]
    let _ = playing;
}

fn yt_seek_ms(pos_ms: u64) {
    #[cfg(target_os = "android")]
    android_bridge::yt_seek_ms(pos_ms);
    #[cfg(not(target_os = "android"))]
    let _ = pos_ms;
}

fn yt_stop() {
    #[cfg(target_os = "android")]
    android_bridge::yt_stop();
}

fn yt_set_video_box(visible: bool, left: i32, top: i32, w: i32, h: i32) {
    #[cfg(target_os = "android")]
    android_bridge::yt_set_video_box(visible, left, top, w, h);
    #[cfg(not(target_os = "android"))]
    let _ = (visible, left, top, w, h);
}

// ============================================================================
// Audio Engine Worker (Oboe / AAudio 48 kHz Stereo + 10-Band EQ)
// ============================================================================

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
    _backend_label: &'static str,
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
// Async Events + Persisted Prefs + Java Bridge Payloads
// ============================================================================

enum AsyncEvent {
    Snackbar(String),
    YtmHomeLoaded(YtmHomeFeed),
    YtmPlaylistsLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
    },
    YtmLikedLoaded(Vec<Track>),
    PlaylistTracksLoaded(Vec<Track>),
    SearchResultsLoaded(Vec<Track>),
    SpotifyLibraryLoaded {
        playlists: Vec<Playlist>,
        tracks: Vec<Track>,
    },
    OAuthTokenReady {
        provider: ProviderId,
        access_token: String,
    },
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
    spotify_client_id: String,
    spotify_token: String,
    dismiss_welcome: bool,
}

#[derive(serde::Deserialize)]
struct MediaStoreRow {
    id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    path: String,
    mime: String,
}

#[derive(serde::Deserialize)]
struct YtPlayerStateFile {
    video_id: String,
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
}

fn load_prefs(data_dir: Option<&Path>) -> MobilePrefs {
    let Some(dir) = data_dir else {
        return MobilePrefs {
            layout: LayoutMode::Library,
            ..Default::default()
        };
    };
    std::fs::read_to_string(dir.join("mobile_prefs.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| MobilePrefs {
            layout: LayoutMode::Library,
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

/// Core v0.2.0 Mobile Music Player State.
pub struct MobileMusicApp {
    pub layout: LayoutMode,
    pub nav_tab: MobileNavTab,
    pub vlc_sub_tab: VlcSubTab,
    pub home_filter_idx: usize,
    pub ytm_mood_idx: usize,
    pub profile_sheet_open: bool,
    pub eq_sheet_open: bool,
    pub now_playing_open: bool,
    pub yt_video_mode: bool,
    pub show_advanced_auth: bool,
    pub dismiss_welcome: bool,
    pub open_playlist_index: Option<usize>,
    pub active_playlist_tracks: Vec<Track>,

    pub search_query: String,
    pub search_results: Vec<Track>,

    pub local_tracks: Vec<Track>,
    pub ytm_session: Option<YtmSession>,
    pub ytm_home: YtmHomeFeed,
    pub yt_playlists: Vec<Playlist>,
    pub yt_tracks: Vec<Track>,
    pub spotify_client_id: String,
    pub spotify_token: String,
    pub spotify_playlists: Vec<Playlist>,
    pub spotify_tracks: Vec<Track>,
    pub playlist_covers: HashMap<String, String>,
    pub stations: Vec<RadioStation>,

    pub active_title: Option<String>,
    pub active_subtitle: Option<String>,
    pub active_artwork_uri: Option<String>,
    pub active_track_id: Option<String>,
    pub active_yt_video_id: Option<String>,
    pub yt_playing: bool,
    pub yt_pos_ms: u64,
    pub yt_dur_ms: u64,
    pub liked_current: bool,

    pub queue: Vec<Track>,
    pub queue_index: usize,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; EQ_BAND_COUNT],

    pub actor: PlayerActor,
    pub artwork: ArtworkPipeline,
    pub rt: Option<tokio::runtime::Runtime>,
    pub loading_busy: bool,
    pub snackbar: Option<(String, Instant)>,

    pub top_inset_dp: f32,
    pub bottom_inset_dp: f32,
    fonts_installed: bool,
    last_video_box: (bool, i32, i32, i32, i32),
    last_bridge_poll: Instant,

    audio_tx: mpsc::Sender<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    stream_gen: Arc<AtomicU64>,
    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
    data_dir: Option<PathBuf>,
    _storage: Option<Storage>,
    local_provider: Arc<LocalProvider>,
    pending_oauth: Option<PendingOAuth>,
    ytm_session_mtime: u64,
    mediastore_mtime: u64,
}

impl Drop for MobileMusicApp {
    fn drop(&mut self) {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
        yt_stop();
    }
}

impl MobileMusicApp {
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

        let (audio_tx, audio_rx) = mpsc::channel::<AudioCmd>();
        let audio_stop = Arc::new(AtomicBool::new(false));
        let telemetry = Arc::new(Mutex::new(AudioTelemetry {
            mode: AudioMode::Idle,
            playing: false,
            position_ms: 0,
            duration_ms: 0,
            _backend_label: "Oboe / AAudio (48 kHz)",
        }));
        spawn_audio_worker(audio_rx, Arc::clone(&telemetry), Arc::clone(&audio_stop));

        let (async_tx, async_rx) = mpsc::channel::<AsyncEvent>();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();

        let (top_inset_dp, bottom_inset_dp, _) = jni_get_insets();

        let mut app = Self {
            layout: prefs.layout,
            nav_tab: MobileNavTab::Home,
            vlc_sub_tab: VlcSubTab::Tracks,
            home_filter_idx: 0,
            ytm_mood_idx: 0,
            profile_sheet_open: false,
            eq_sheet_open: false,
            now_playing_open: false,
            yt_video_mode: false,
            show_advanced_auth: false,
            dismiss_welcome: prefs.dismiss_welcome,
            open_playlist_index: None,
            active_playlist_tracks: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            local_tracks: Vec::new(),
            ytm_session: None,
            ytm_home: YtmHomeFeed::default(),
            yt_playlists: Vec::new(),
            yt_tracks: Vec::new(),
            spotify_client_id: if !prefs.spotify_client_id.is_empty() {
                prefs.spotify_client_id
            } else {
                COMPILED_SPOTIFY_CLIENT_ID.unwrap_or_default().to_string()
            },
            spotify_token: prefs.spotify_token,
            spotify_playlists: Vec::new(),
            spotify_tracks: Vec::new(),
            playlist_covers: HashMap::new(),
            stations: default_radio_stations(),
            active_title: None,
            active_subtitle: None,
            active_artwork_uri: None,
            active_track_id: None,
            active_yt_video_id: None,
            yt_playing: false,
            yt_pos_ms: 0,
            yt_dur_ms: 0,
            liked_current: false,
            queue: Vec::new(),
            queue_index: 0,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            eq_enabled: false,
            eq_gains_db: [0.0; EQ_BAND_COUNT],
            actor: PlayerActor::new(),
            artwork: ArtworkPipeline::new(),
            rt,
            loading_busy: false,
            snackbar: None,
            top_inset_dp,
            bottom_inset_dp,
            fonts_installed: false,
            last_video_box: (false, 0, 0, 0, 0),
            last_bridge_poll: Instant::now() - Duration::from_secs(5),
            audio_tx,
            telemetry,
            audio_stop,
            stream_gen: Arc::new(AtomicU64::new(0)),
            async_tx,
            async_rx,
            data_dir,
            _storage: storage,
            local_provider,
            pending_oauth: None,
            ytm_session_mtime: 0,
            mediastore_mtime: 0,
        };

        // Restore existing YouTube Music session / Spotify token / MediaStore cache automatically on cold start
        app.poll_java_bridge_files();
        if !app.spotify_token.trim().is_empty() {
            app.sync_spotify_library();
        }
        app
    }

    pub fn persist_prefs(&self) {
        save_prefs(
            self.data_dir.as_deref(),
            &MobilePrefs {
                layout: self.layout,
                spotify_client_id: self.spotify_client_id.clone(),
                spotify_token: self.spotify_token.clone(),
                dismiss_welcome: self.dismiss_welcome,
            },
        );
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.snackbar = Some((msg.into(), Instant::now()));
    }

    pub fn should_show_welcome(&self) -> bool {
        !self.dismiss_welcome
            && self.ytm_session.is_none()
            && self.spotify_token.trim().is_empty()
            && self.local_tracks.is_empty()
    }

    pub fn has_any_cloud_account(&self) -> bool {
        self.ytm_session.is_some() || !self.spotify_token.trim().is_empty()
    }

    pub fn avatar_initial(&self) -> &'static str {
        if self.ytm_session.is_some() {
            "Y"
        } else if !self.spotify_token.trim().is_empty() {
            "S"
        } else {
            "Z"
        }
    }

    pub fn switch_layout(&mut self, layout: LayoutMode) {
        self.layout = layout;
        self.persist_prefs();
    }

    pub fn playlist_cover_url(&self, playlist_id: &str) -> Option<String> {
        self.playlist_covers.get(playlist_id).cloned()
    }

    pub fn ambient_dominant_color(&self) -> Color32 {
        if let Some(c) = self.artwork.dominant_for(self.active_artwork_uri.as_deref()) {
            return c;
        }
        if let Some(first_sd) = self.ytm_home.speed_dial.first() {
            if let Some(c) = self.artwork.dominant_for(track_artwork_url(first_sd).as_deref()) {
                return c;
            }
        }
        if let Some(first_qp) = self.ytm_home.quick_picks.first() {
            if let Some(c) = self.artwork.dominant_for(track_artwork_url(first_qp).as_deref()) {
                return c;
            }
        }
        match self.layout {
            LayoutMode::Library => Color32::from_rgb(0x1D, 0x52, 0x35),
            LayoutMode::Discovery => Color32::from_rgb(0x5E, 0x1A, 0x2C),
            LayoutMode::Classic => Color32::from_rgb(0x5C, 0x34, 0x10),
        }
    }

    pub fn is_track_active(&self, track: &Track) -> bool {
        self.active_track_id.as_deref() == Some(track.id.opaque_id.as_str())
    }

    pub fn playback_progress(&self) -> (bool, u64, u64) {
        if self.active_yt_video_id.is_some() {
            return (self.yt_playing, self.yt_pos_ms, self.yt_dur_ms);
        }
        let t = self.telemetry.lock();
        (t.playing, t.position_ms, t.duration_ms)
    }

    pub fn sync_yt_video_surface(&mut self, visible: bool, rect_dp: Rect, ppp: f32) {
        let box_px = if visible && rect_dp.width() > 10.0 && rect_dp.height() > 10.0 {
            (
                true,
                (rect_dp.left() * ppp).round() as i32,
                (rect_dp.top() * ppp).round() as i32,
                (rect_dp.width() * ppp).round() as i32,
                (rect_dp.height() * ppp).round() as i32,
            )
        } else {
            (false, 0, 0, 0, 0)
        };
        if box_px != self.last_video_box {
            self.last_video_box = box_px;
            yt_set_video_box(box_px.0, box_px.1, box_px.2, box_px.3, box_px.4);
        }
    }

    // ========================================================================
    // 1-Click Provider Logins (Zero API keys / Zero URL pasting)
    // ========================================================================

    pub fn start_youtube_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_sheet_open = false;
        self.persist_prefs();
        open_auth_webview(
            "youtube_music",
            "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F",
            "music.youtube.com",
        );
        self.notify("YouTube Music Anmeldung geöffnet…");
    }

    pub fn start_spotify_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_sheet_open = false;
        self.persist_prefs();

        let cid = self.spotify_client_id.trim().to_string();
        if !cid.is_empty() {
            let pkce = PkceChallenge::generate();
            let scopes = "playlist-read-private playlist-read-collaborative user-library-read user-read-playback-state user-modify-playback-state";
            if let Ok(mut url) = url::Url::parse("https://accounts.spotify.com/authorize") {
                url.query_pairs_mut()
                    .append_pair("client_id", &cid)
                    .append_pair("response_type", "code")
                    .append_pair("redirect_uri", connectors::MOBILE_OAUTH_REDIRECT_URI)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("code_challenge", &pkce.challenge)
                    .append_pair("state", &pkce.state)
                    .append_pair("scope", scopes);
                self.pending_oauth = Some(PendingOAuth {
                    provider: ProviderId::Spotify,
                    client_id: cid,
                    token_url: "https://accounts.spotify.com/api/token".to_string(),
                    pkce,
                });
                open_external_url(url.as_str());
                self.notify("Spotify Anmeldung im Browser geöffnet…");
                return;
            }
        }

        // Open Spotify 1-click sign-in page directly when no custom OAuth Client ID is baked in yet
        open_auth_webview(
            "spotify",
            "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
            "open.spotify.com",
        );
        self.notify("Spotify Anmeldung geöffnet…");
    }

    pub fn disconnect_youtube_music(&mut self) {
        self.ytm_session = None;
        self.ytm_home = YtmHomeFeed::default();
        self.yt_playlists.clear();
        self.yt_tracks.clear();
        self.ytm_session_mtime = 0;
        if let Some(dir) = &self.data_dir {
            let _ = std::fs::remove_file(dir.join("ytm_session.json"));
        }
        clear_provider_cookies();
        yt_stop();
        self.notify("YouTube Music abgemeldet.");
    }

    pub fn disconnect_spotify(&mut self) {
        self.spotify_token.clear();
        self.spotify_playlists.clear();
        self.spotify_tracks.clear();
        if let Some(dir) = &self.data_dir {
            let _ = std::fs::remove_file(dir.join("spotify_web_session.json"));
        }
        self.persist_prefs();
        self.notify("Spotify abgemeldet.");
    }

    pub fn request_and_scan_local(&mut self) {
        self.dismiss_welcome = true;
        self.profile_sheet_open = false;
        self.persist_prefs();
        request_audio_permission();
        scan_mediastore();
        // Also scan standard directories via LocalProvider in background as fallback
        let provider = Arc::clone(&self.local_provider);
        if let Some(rt) = &self.rt {
            let tx = self.async_tx.clone();
            rt.spawn(async move {
                let _ = provider.library_tracks(PageRequest::default()).await;
                let _ = tx.send(AsyncEvent::Snackbar("Gerätemusik wird gescannt…".to_string()));
            });
        }
    }

    // ========================================================================
    // Full Cloud Sync (YouTube Music InnerTube + Spotify Web API)
    // ========================================================================

    pub fn sync_ytm_everything(&mut self) {
        let Some(session) = self.ytm_session.clone() else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            let s1 = session.clone();
            let s2 = session.clone();
            let s3 = session;
            let (home_res, pl_res, liked_res) = tokio::join!(
                innertube::fetch_ytm_home(&s1, None),
                innertube::fetch_ytm_playlists(&s2),
                innertube::fetch_ytm_liked_songs(&s3),
            );
            match home_res {
                Ok(home) => {
                    let _ = tx.send(AsyncEvent::YtmHomeLoaded(home));
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Snackbar(e));
                }
            }
            if let Ok((playlists, covers)) = pl_res {
                let _ = tx.send(AsyncEvent::YtmPlaylistsLoaded { playlists, covers });
            }
            if let Ok(liked) = liked_res {
                let _ = tx.send(AsyncEvent::YtmLikedLoaded(liked));
            }
        });
    }

    pub fn fetch_ytm_home_with_params(&mut self, params: Option<String>) {
        let Some(session) = self.ytm_session.clone() else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            match innertube::fetch_ytm_home(&session, params.as_deref()).await {
                Ok(home) => {
                    let _ = tx.send(AsyncEvent::YtmHomeLoaded(home));
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Snackbar(e));
                }
            }
        });
    }

    pub fn sync_spotify_library(&mut self) {
        let token = self.spotify_token.trim().to_string();
        if token.is_empty() {
            return;
        }
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            match connectors::fetch_spotify_library(&token).await {
                Ok((playlists, tracks)) => {
                    let _ = tx.send(AsyncEvent::SpotifyLibraryLoaded { playlists, tracks });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Snackbar(e));
                }
            }
        });
    }

    pub fn run_unified_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_results.clear();
            return;
        }
        let Some(rt) = &self.rt else {
            return;
        };
        let tx = self.async_tx.clone();
        let ytm = self.ytm_session.clone();
        let sp = self.spotify_token.trim().to_string();

        if ytm.is_none() && sp.is_empty() {
            // Instant local + radio search when offline
            let q_low = q.to_lowercase();
            self.search_results = self
                .local_tracks
                .iter()
                .filter(|t| {
                    t.title.to_lowercase().contains(&q_low)
                        || t.artist.to_lowercase().contains(&q_low)
                })
                .cloned()
                .collect();
            return;
        }

        self.loading_busy = true;
        rt.spawn(async move {
            let mut combined = Vec::new();
            if let Some(sess) = ytm {
                if let Ok(mut yt_res) = innertube::fetch_ytm_search(&sess, &q).await {
                    combined.append(&mut yt_res);
                }
            }
            if !sp.is_empty() {
                if let Ok(mut sp_res) = connectors::fetch_spotify_search(&sp, &q).await {
                    combined.append(&mut sp_res);
                }
            }
            let _ = tx.send(AsyncEvent::SearchResultsLoaded(combined));
        });
    }

    // ========================================================================
    // Unified Data Views for the 3 Authentic Looks
    // ========================================================================

    pub fn all_playlists_cloned(&self) -> Vec<Playlist> {
        let mut out = Vec::with_capacity(self.yt_playlists.len() + self.spotify_playlists.len());
        out.extend(self.yt_playlists.iter().cloned());
        out.extend(self.spotify_playlists.iter().cloned());
        out
    }

    pub fn all_tracks_cloned(&self) -> Vec<Track> {
        let mut out = Vec::new();
        out.extend(self.ytm_home.quick_picks.iter().cloned());
        for t in &self.yt_tracks {
            if !out.iter().any(|e| e.id.opaque_id == t.id.opaque_id) {
                out.push(t.clone());
            }
        }
        out.extend(self.spotify_tracks.iter().cloned());
        out.extend(self.local_tracks.iter().cloned());
        out
    }

    pub fn filtered_home_tracks(&self) -> Vec<Track> {
        match self.home_filter_idx {
            3 => self.local_tracks.clone(),
            _ => self.all_tracks_cloned(),
        }
    }

    pub fn filtered_search_tracks(&self) -> Vec<Track> {
        if !self.search_results.is_empty() {
            return self.search_results.clone();
        }
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.all_tracks_cloned()
            .into_iter()
            .filter(|t| {
                t.title.to_lowercase().contains(&q)
                    || t.artist.to_lowercase().contains(&q)
                    || t.album.to_lowercase().contains(&q)
            })
            .collect()
    }

    pub fn build_spotify_shortcuts(&self) -> Vec<ShortcutTile> {
        let mut tiles = Vec::new();
        let all_t = self.all_tracks_cloned();
        if !all_t.is_empty() {
            tiles.push(ShortcutTile {
                title: "Lieblingssongs".to_string(),
                cover_url: None,
                is_liked_tile: true,
                playlist_index: None,
                track: all_t.first().cloned(),
            });
        }
        let playlists = self.all_playlists_cloned();
        for (idx, pl) in playlists.iter().enumerate().take(6) {
            tiles.push(ShortcutTile {
                title: pl.name.clone(),
                cover_url: self.playlist_cover_url(&pl.id.opaque_id),
                is_liked_tile: false,
                playlist_index: Some(idx),
                track: None,
            });
        }
        // Fill remaining slots up to 6 with recent tracks or radio if few playlists
        for t in all_t.iter().take(6) {
            if tiles.len() >= 6 {
                break;
            }
            if !tiles.iter().any(|x| x.title == t.title) {
                tiles.push(ShortcutTile {
                    title: t.title.clone(),
                    cover_url: track_artwork_url(t),
                    is_liked_tile: false,
                    playlist_index: None,
                    track: Some(t.clone()),
                });
            }
        }
        tiles.truncate(8);
        tiles
    }

    pub fn activate_shortcut(&mut self, tile: &ShortcutTile) {
        if let Some(pl_idx) = tile.playlist_index {
            self.open_playlist_by_index(pl_idx);
        } else if let Some(t) = &tile.track {
            let ctx = self.all_tracks_cloned();
            self.play_any_track(t.clone(), ctx);
        }
    }

    pub fn build_ytm_speed_dial(&self) -> Vec<Track> {
        if !self.ytm_home.speed_dial.is_empty() {
            return self.ytm_home.speed_dial.clone();
        }
        self.all_tracks_cloned().into_iter().take(9).collect()
    }

    pub fn build_ytm_quick_picks(&self) -> Vec<Track> {
        if !self.ytm_home.quick_picks.is_empty() {
            return self.ytm_home.quick_picks.clone();
        }
        self.all_tracks_cloned().into_iter().take(16).collect()
    }

    pub fn open_playlist_by_index(&mut self, idx: usize) {
        let playlists = self.all_playlists_cloned();
        let Some(pl) = playlists.get(idx).cloned() else {
            return;
        };
        self.open_playlist_index = Some(idx);
        self.active_playlist_tracks = pl.tracks.clone();

        let Some(rt) = &self.rt else {
            return;
        };
        let tx = self.async_tx.clone();
        let pl_id = pl.id.opaque_id.clone();

        match pl.id.provider {
            ProviderId::YouTubeMusic => {
                if let Some(sess) = self.ytm_session.clone() {
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match innertube::fetch_ytm_browse_tracks(&sess, &pl_id).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded(tracks));
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
            ProviderId::Spotify => {
                let tok = self.spotify_token.trim().to_string();
                if !tok.is_empty() {
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match connectors::fetch_spotify_playlist_tracks(&tok, &pl_id).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded(tracks));
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
            _ => {}
        }
    }

    // ========================================================================
    // Unified Playback Controller (Local Symphonia/Oboe, Live Radio, YouTube Player, Spotify Connect)
    // ========================================================================

    pub fn play_any_track(&mut self, track: Track, context_queue: Vec<Track>) {
        if !context_queue.is_empty() {
            self.queue_index = context_queue
                .iter()
                .position(|t| t.id.opaque_id == track.id.opaque_id)
                .unwrap_or(0);
            self.queue = context_queue;
        }
        self.active_title = Some(track.title.clone());
        self.active_subtitle = Some(track.artist.clone());
        self.active_artwork_uri = track_artwork_url(&track);
        self.active_track_id = Some(track.id.opaque_id.clone());

        match track.id.provider {
            ProviderId::YouTubeMusic => {
                // Stop native Oboe stream & start official embedded YouTube IFrame Player
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let vid = track.id.opaque_id.clone();
                self.active_yt_video_id = Some(vid.clone());
                self.yt_playing = true;
                self.yt_pos_ms = 0;
                self.yt_dur_ms = track.duration_ms;
                yt_play_video(&vid);
            }
            ProviderId::Spotify => {
                yt_stop();
                self.active_yt_video_id = None;
                let token = self.spotify_token.trim().to_string();
                let tid = track.id.opaque_id.clone();
                let ext = track.external_url.clone();
                if !token.is_empty() {
                    if let Some(rt) = &self.rt {
                        let tx = self.async_tx.clone();
                        rt.spawn(async move {
                            if let Err(err) = connectors::spotify_connect_play(&token, &tid).await {
                                let _ = tx.send(AsyncEvent::Snackbar(format!("Spotify Connect: {err}")));
                                if let Some(u) = ext {
                                    open_external_url(&u);
                                }
                            }
                        });
                    }
                } else if let Some(u) = ext {
                    open_external_url(&u);
                }
            }
            ProviderId::Local => {
                yt_stop();
                self.active_yt_video_id = None;
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let path = PathBuf::from(&track.id.opaque_id);
                let _ = self.audio_tx.send(AudioCmd::LoadFile {
                    path,
                    policy: PlaybackPolicyContext::new(
                        PolicyGate::default_for(ProviderId::Local),
                        PlaybackBackend::NativeAuthorized,
                    ),
                    dsp_allowed: true,
                    eq_enabled: self.eq_enabled,
                    eq_gains: self.eq_gains_db,
                });
            }
            _ => {}
        }
    }

    pub fn play_radio_station(&mut self, station: RadioStation) {
        yt_stop();
        self.active_yt_video_id = None;
        self.active_title = Some(station.name.clone());
        self.active_subtitle = Some(format!("{} · {}", station.genre, station.bitrate));
        self.active_artwork_uri = None;
        self.active_track_id = Some(station.url.clone());

        let gen = self.stream_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.audio_tx.send(AudioCmd::StartStream {
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains_db,
        });

        let Some(rt) = &self.rt else {
            return;
        };
        let audio_tx = self.audio_tx.clone();
        let stream_gen = Arc::clone(&self.stream_gen);
        let async_tx = self.async_tx.clone();
        let url = station.url;
        rt.spawn(async move {
            let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(20)).build() else {
                return;
            };
            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let _ = async_tx.send(AsyncEvent::Snackbar(format!("Radio HTTP {}", r.status())));
                    return;
                }
                Err(e) => {
                    let _ = async_tx.send(AsyncEvent::Snackbar(format!("Stream Fehler: {e}")));
                    return;
                }
            };
            let mut stream = resp.bytes_stream();
            let mut buf = Vec::with_capacity(48 * 1024);
            while let Some(chunk) = stream.next().await {
                if stream_gen.load(Ordering::Relaxed) != gen {
                    break;
                }
                let Ok(bytes) = chunk else {
                    break;
                };
                buf.extend_from_slice(&bytes);
                if buf.len() >= 24 * 1024 {
                    let batch = std::mem::take(&mut buf);
                    if let Some((fmt, pcm)) = decode_stream_chunk(batch) {
                        let _ = audio_tx.send(AudioCmd::PushStreamPcm {
                            format: fmt,
                            samples: pcm,
                        });
                    }
                }
            }
        });
    }

    pub fn play_shuffle_all(&mut self) {
        let mut tracks = self.all_tracks_cloned();
        if tracks.is_empty() {
            if let Some(st) = self.stations.first().cloned() {
                self.play_radio_station(st);
            }
            return;
        }
        // Deterministic quick shuffle based on subsec nanos
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        let start = seed % tracks.len();
        tracks.rotate_left(start);
        self.shuffle = true;
        let first = tracks[0].clone();
        self.play_any_track(first, tracks);
    }

    pub fn toggle_play_pause(&mut self) {
        if self.active_yt_video_id.is_some() {
            self.yt_playing = !self.yt_playing;
            yt_set_playing(self.yt_playing);
            return;
        }
        let now_playing = !self.telemetry.lock().playing;
        let _ = self.audio_tx.send(AudioCmd::SetPlaying(now_playing));
    }

    pub fn seek_to_ms(&mut self, pos_ms: u64) {
        if self.active_yt_video_id.is_some() {
            self.yt_pos_ms = pos_ms;
            yt_seek_ms(pos_ms);
            return;
        }
        let _ = self.audio_tx.send(AudioCmd::SeekMs(pos_ms));
    }

    pub fn next_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        self.queue_index = (self.queue_index + 1) % self.queue.len();
        let next = self.queue[self.queue_index].clone();
        let q = self.queue.clone();
        self.play_any_track(next, q);
    }

    pub fn prev_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        self.queue_index = if self.queue_index == 0 {
            self.queue.len() - 1
        } else {
            self.queue_index - 1
        };
        let prev = self.queue[self.queue_index].clone();
        let q = self.queue.clone();
        self.play_any_track(prev, q);
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = next_repeat_mode(self.repeat_mode);
    }

    pub fn apply_eq_preset(&mut self, gains: [f32; EQ_BAND_COUNT]) {
        self.eq_gains_db = gains;
        self.eq_enabled = gains.iter().any(|g| g.abs() > 0.05);
        self.push_eq_to_audio();
    }

    pub fn push_eq_to_audio(&self) {
        let _ = self.audio_tx.send(AudioCmd::SetEq {
            dsp_allowed: true,
            enabled: self.eq_enabled,
            gains: self.eq_gains_db,
        });
    }

    // ========================================================================
    // Event & Android Bridge Polling (Zero blocking on render thread!)
    // ========================================================================

    fn poll_async_events(&mut self) {
        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                AsyncEvent::Snackbar(msg) => {
                    self.loading_busy = false;
                    self.notify(msg);
                }
                AsyncEvent::YtmHomeLoaded(home) => {
                    self.loading_busy = false;
                    self.ytm_home = home;
                }
                AsyncEvent::YtmPlaylistsLoaded { playlists, covers } => {
                    self.loading_busy = false;
                    for (id, url) in covers {
                        self.playlist_covers.insert(id, url);
                    }
                    self.yt_playlists = playlists;
                }
                AsyncEvent::YtmLikedLoaded(tracks) => {
                    self.loading_busy = false;
                    self.yt_tracks = tracks;
                }
                AsyncEvent::PlaylistTracksLoaded(tracks) => {
                    self.loading_busy = false;
                    self.active_playlist_tracks = tracks;
                }
                AsyncEvent::SearchResultsLoaded(tracks) => {
                    self.loading_busy = false;
                    self.search_results = tracks;
                }
                AsyncEvent::SpotifyLibraryLoaded { playlists, tracks } => {
                    self.loading_busy = false;
                    self.spotify_playlists = playlists;
                    self.spotify_tracks = tracks;
                    self.notify("Spotify synchronisiert.");
                }
                AsyncEvent::OAuthTokenReady { provider, access_token } => {
                    self.loading_busy = false;
                    if provider == ProviderId::Spotify {
                        self.spotify_token = access_token;
                        self.persist_prefs();
                        self.sync_spotify_library();
                    }
                }
            }
        }
    }

    fn poll_java_bridge_files(&mut self) {
        let Some(dir) = self.data_dir.clone() else {
            return;
        };

        // 1. YouTube Music 1-click WebView session (`ytm_session.json`)
        let ytm_file = dir.join("ytm_session.json");
        if let Ok(meta) = std::fs::metadata(&ytm_file) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(1);
            if mtime != self.ytm_session_mtime {
                if let Ok(raw) = std::fs::read_to_string(&ytm_file) {
                    if let Ok(sess) = serde_json::from_str::<YtmSession>(&raw) {
                        self.ytm_session_mtime = mtime;
                        self.ytm_session = Some(sess);
                        self.dismiss_welcome = true;
                        self.notify("YouTube Music verbunden — lade Mediathek…");
                        self.sync_ytm_everything();
                    }
                }
            }
        }

        // 2. MediaStore fast scan output (`mediastore_tracks.json`)
        let ms_file = dir.join("mediastore_tracks.json");
        if let Ok(meta) = std::fs::metadata(&ms_file) {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(1);
            if mtime != self.mediastore_mtime {
                if let Ok(raw) = std::fs::read_to_string(&ms_file) {
                    if let Ok(rows) = serde_json::from_str::<Vec<MediaStoreRow>>(&raw) {
                        self.mediastore_mtime = mtime;
                        self.local_tracks = rows
                            .into_iter()
                            .enumerate()
                            .map(|(idx, r)| {
                                let codec = r
                                    .mime
                                    .split('/')
                                    .nth(1)
                                    .unwrap_or("AUDIO")
                                    .to_uppercase();
                                Track {
                                    id: TrackRef::new(
                                        ProviderId::Local,
                                        AccountId::new("local"),
                                        r.path,
                                    ),
                                    title: r.title,
                                    artist: r.artist,
                                    album: r.album,
                                    album_artist: None,
                                    track_number: Some((idx + 1) as u32),
                                    disc_number: None,
                                    duration_ms: r.duration_ms,
                                    year: None,
                                    genre: None,
                                    artwork: ArtworkRef::None,
                                    codec: Some(codec),
                                    sample_rate_hz: Some(48_000),
                                    bitrate_kbps: None,
                                    external_url: Some(r.id),
                                    attribution: None,
                                    replay_gain_db: None,
                                }
                            })
                            .collect();
                        if !self.local_tracks.is_empty() {
                            self.dismiss_welcome = true;
                            self.notify(format!("{} lokale Titel gefunden.", self.local_tracks.len()));
                        }
                    }
                }
            }
        }

        // 3. Official Embedded YouTube IFrame Player live playback telemetry
        if self.active_yt_video_id.is_some() {
            let yt_state_path = dir.join("yt_player_state.json");
            if let Ok(raw) = std::fs::read_to_string(&yt_state_path) {
                if let Ok(st) = serde_json::from_str::<YtPlayerStateFile>(&raw) {
                    if self.active_yt_video_id.as_deref() == Some(st.video_id.as_str()) {
                        self.yt_playing = st.playing;
                        self.yt_pos_ms = st.position_ms;
                        if st.duration_ms > 0 {
                            self.yt_dur_ms = st.duration_ms;
                        }
                    }
                }
            }
        }

        // 4. OAuth 2.0 PKCE Deep-Link Callback (`zerologmusic://callback`)
        let cb_path = dir.join("oauth_callback.txt");
        if let Ok(callback_url) = std::fs::read_to_string(&cb_path) {
            let _ = std::fs::remove_file(&cb_path);
            if let Some(pending) = self.pending_oauth.take() {
                if let Ok(code) = verify_oauth_callback(&callback_url, &pending.pkce.state) {
                    if let Some(rt) = &self.rt {
                        let tx = self.async_tx.clone();
                        self.loading_busy = true;
                        rt.spawn(async move {
                            match connectors::exchange_oauth_pkce_token(
                                &pending.token_url,
                                &pending.client_id,
                                &code,
                                pending.pkce.verifier.expose_secret(),
                                connectors::MOBILE_OAUTH_REDIRECT_URI,
                            )
                            .await
                            {
                                Ok(access_token) => {
                                    let _ = tx.send(AsyncEvent::OAuthTokenReady {
                                        provider: pending.provider,
                                        access_token,
                                    });
                                }
                                Err(e) => {
                                    let _ = tx.send(AsyncEvent::Snackbar(format!("OAuth Fehler: {e}")));
                                }
                            }
                        });
                    }
                }
            }
        }
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        if !self.fonts_installed {
            install_mobile_fonts(ctx);
            self.fonts_installed = true;
            // In egui 0.31, `set_fonts` takes effect at the start of the NEXT frame when called
            // mid-frame. Returning cleanly on a mid-frame install prevents a frame-0 panic if
            // fonts were not pre-installed via `CreationContext`.
            if !ctx.fonts(|f| f.families().contains(&egui::FontFamily::Name("bold".into()))) {
                ctx.request_repaint();
                return;
            }
        }
        apply_mobile_visuals(ctx, self.layout);

        self.poll_async_events();
        if self.last_bridge_poll.elapsed() >= Duration::from_millis(350) {
            self.last_bridge_poll = Instant::now();
            self.poll_java_bridge_files();
            let (t, b, _) = jni_get_insets();
            self.top_inset_dp = t;
            self.bottom_inset_dp = b;
        }

        let art_animating = self.artwork.poll_uploads(ctx);
        ui_looks::render_mobile_shell(self, ctx);

        let (playing, _, _) = self.playback_progress();
        if art_animating {
            ctx.request_repaint();
        } else if playing || self.loading_busy {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

fn spawn_audio_worker(
    rx: mpsc::Receiver<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    stop_flag: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("nmp-mobile-audio".to_string())
        .spawn(move || {
            let output = MobileAudioOutput::new_best_effort();
            let backend_label = output.backend_name();
            let mut engine = AudioEngine::new(output);
            let mut mode = AudioMode::Idle;
            let mut local_playing = false;
            let mut stream_playing = false;
            let mut stream_queue: VecDeque<(AudioFormat, Vec<f32>)> = VecDeque::new();
            let mut stream_eq = TenBandEq::new(48_000);
            let mut stream_eq_enabled = false;
            let mut stream_pos_ms: u64 = 0;

            telemetry.lock()._backend_label = backend_label;

            while !stop_flag.load(Ordering::Relaxed) {
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        AudioCmd::LoadFile {
                            path,
                            policy: pol,
                            dsp_allowed,
                            eq_enabled,
                            eq_gains,
                        } => {
                            stream_queue.clear();
                            stream_playing = false;
                            if engine.load_file(&path, pol).is_ok() {
                                let _ = engine.set_eq_enabled(eq_enabled && dsp_allowed);
                                for (i, g) in eq_gains.iter().enumerate() {
                                    let _ = engine.eq_mut().set_band_gain(i, *g);
                                }
                                local_playing = true;
                                mode = AudioMode::LocalEngine;
                            }
                        }
                        AudioCmd::StartStream { eq_enabled, eq_gains } => {
                            let _ = engine.unload();
                            local_playing = false;
                            stream_queue.clear();
                            stream_eq_enabled = eq_enabled;
                            for (i, g) in eq_gains.iter().enumerate() {
                                let _ = stream_eq.set_band_gain(i, *g);
                            }
                            stream_pos_ms = 0;
                            stream_playing = true;
                            mode = AudioMode::LiveStream;
                        }
                        AudioCmd::PushStreamPcm { format, samples } => {
                            if mode == AudioMode::LiveStream && stream_queue.len() < 32 {
                                stream_queue.push_back((format, samples));
                            }
                        }
                        AudioCmd::SetPlaying(p) => match mode {
                            AudioMode::LocalEngine => local_playing = p,
                            AudioMode::LiveStream => stream_playing = p,
                            AudioMode::Idle => {}
                        },
                        AudioCmd::Stop => {
                            let _ = engine.unload();
                            local_playing = false;
                            stream_queue.clear();
                            stream_playing = false;
                            mode = AudioMode::Idle;
                        }
                        AudioCmd::SeekMs(ms) => {
                            if mode == AudioMode::LocalEngine {
                                let _ = engine.seek_ms(ms);
                            }
                        }
                        AudioCmd::SetEq {
                            dsp_allowed,
                            enabled,
                            gains,
                        } => {
                            stream_eq_enabled = enabled && dsp_allowed;
                            let _ = engine.set_eq_enabled(enabled && dsp_allowed);
                            for (i, g) in gains.iter().enumerate() {
                                let _ = stream_eq.set_band_gain(i, *g);
                                let _ = engine.eq_mut().set_band_gain(i, *g);
                            }
                        }
                    }
                }

                match mode {
                    AudioMode::LocalEngine => {
                        if local_playing {
                            let _ = engine.render_frames(1024);
                            if engine.is_track_ended() {
                                local_playing = false;
                            }
                        }
                        let mut t = telemetry.lock();
                        t.mode = mode;
                        t.playing = local_playing;
                        t.position_ms = engine.position_ms();
                        t.duration_ms = engine.duration_ms();
                    }
                    AudioMode::LiveStream => {
                        if stream_playing {
                            if let Some((fmt, mut samples)) = stream_queue.pop_front() {
                                if stream_eq_enabled {
                                    stream_eq.set_sample_rate(fmt.sample_rate_hz);
                                    stream_eq.process_interleaved(&mut samples, usize::from(fmt.channels));
                                }
                                let _ = engine.output_mut().set_format(fmt);
                                let _ = engine.output_mut().write_samples(&samples);
                                let frames = samples.len() / usize::from(fmt.channels.max(1));
                                stream_pos_ms = stream_pos_ms
                                    .saturating_add((frames as u64 * 1000) / u64::from(fmt.sample_rate_hz.max(1)));
                            }
                        }
                        let mut t = telemetry.lock();
                        t.mode = mode;
                        t.playing = stream_playing;
                        t.position_ms = stream_pos_ms;
                        t.duration_ms = 0;
                    }
                    AudioMode::Idle => {
                        let mut t = telemetry.lock();
                        t.mode = AudioMode::Idle;
                        t.playing = false;
                        t.position_ms = 0;
                        t.duration_ms = 0;
                    }
                }

                std::thread::sleep(Duration::from_millis(8));
            }
        });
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

    log::info!("ZeroLog Music v0.2.0 starting on Android 16 (wgpu Vulkan + GLES fallback)");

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
        Box::new(move |cc| {
            theme::install_mobile_fonts(&cc.egui_ctx);
            Ok(Box::new(MobileMusicApp::new(data_dir)))
        }),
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
    fn renders_welcome_and_all_three_authentic_looks_cleanly() {
        let mut app = MobileMusicApp::new(None);
        let ctx = egui::Context::default();
        theme::install_mobile_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(412.0, 915.0),
            )),
            ..Default::default()
        };

        // 1. Welcome screen renders cleanly
        assert!(app.should_show_welcome());
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));

        // 2. Dismiss welcome -> all 3 looks + 3 tabs + profile sheet + now playing + EQ sheet
        app.dismiss_welcome = true;
        app.active_title = Some("Nightcall".to_string());
        app.active_subtitle = Some("Kavinsky".to_string());

        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            for tab in [MobileNavTab::Home, MobileNavTab::Search, MobileNavTab::Library] {
                app.nav_tab = tab;
                let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            }
            app.profile_sheet_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.profile_sheet_open = false;

            app.now_playing_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.eq_sheet_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.eq_sheet_open = false;
            app.now_playing_open = false;
        }
    }

    #[test]
    fn innertube_sha1_and_sapisidhash_match_rfc3174() {
        // RFC 3174 standard test vector: SHA1("abc")
        assert_eq!(
            innertube::sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        let header = innertube::build_sapisidhash("test_sapisid_value", 1700000000);
        assert!(header.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(header.len(), "SAPISIDHASH 1700000000_".len() + 40);
    }

    #[test]
    fn innertube_parsers_extract_home_quick_picks_and_playlists() {
        let sample_home = serde_json::json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "header": {
                                        "chipCloudRenderer": {
                                            "chips": [{
                                                "chipCloudChipRenderer": {
                                                    "text": { "runs": [{ "text": "Fokus" }] },
                                                    "navigationEndpoint": { "browseEndpoint": { "params": "ggMPOg1uX1JOQWZFeDByc2Jm" } }
                                                }
                                            }]
                                        }
                                    },
                                    "contents": [{
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "Quick Picks" }] }
                                                }
                                            },
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "playlistItemData": { "videoId": "MV_3Dpw-BRY" },
                                                    "thumbnail": {
                                                        "musicThumbnailRenderer": {
                                                            "thumbnail": {
                                                                "thumbnails": [{ "url": "https://lh3.googleusercontent.com/cover=w226-h226", "width": 226 }]
                                                            }
                                                        }
                                                    },
                                                    "flexColumns": [
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Nightcall" }] } } },
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Kavinsky • OutRun • 4:18" }] } } }
                                                    ]
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let feed = innertube::parse_ytm_home_json(&sample_home);
        assert_eq!(feed.mood_chips.len(), 1);
        assert_eq!(feed.mood_chips[0].0, "Fokus");
        assert_eq!(feed.quick_picks.len(), 1);
        assert_eq!(feed.quick_picks[0].title, "Nightcall");
        assert_eq!(feed.quick_picks[0].artist, "Kavinsky");
        assert_eq!(feed.quick_picks[0].duration_ms, 258_000);
        assert_eq!(
            track_artwork_url(&feed.quick_picks[0]).as_deref(),
            Some("https://lh3.googleusercontent.com/cover=w226-h226")
        );
    }

    #[test]
    fn spotify_json_parser_still_works() {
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
