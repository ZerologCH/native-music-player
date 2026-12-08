//! ZeroLog Music v0.2.1 — Compliance-Hardened Pure-Rust Android 16 Mobile App.
//!
//! - 100% documented official APIs only (Spotify Web API v1 + Connect, YouTube Data API v3,
//!   official visible YouTube IFrame Player >= 220x220 dp, Android MediaStore, public HTTPS Radio).
//! - Zero embedded WebView auth, zero cookie harvesting, zero plaintext token storage
//!   (Android Keystore AES-256-GCM only), zero stream extractors (Piped/yt-dlp removed).
//! - Strict per-provider workspace, search, and queue separation (`ActiveWorkspace`).
//! - Backend-enforced `PlaybackDomain` capability gating (`Local`, `Spotify`, `YouTube`).
//! - Neutral ZeroLog layouts (`Library`, `Discovery`, `Classic`) with bundled Figtree & JetBrains Mono.

pub mod artwork;
pub mod connectors;
pub mod theme;
pub mod ui_looks;
pub mod widgets;

use std::collections::{HashMap, HashSet, VecDeque};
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
use nmp_auth::{PkceChallenge, SecretString};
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
use crate::connectors::{
    validate_oauth_callback_strict, ActiveWorkspace, ConnectionState, OAuthCallbackResult,
    PlaybackDomain, MOBILE_OAUTH_REDIRECT_URI,
};
use crate::theme::{apply_mobile_visuals, install_mobile_fonts};

/// Optional compile-time public OAuth 2.0 PKCE client IDs (never client secrets!).
const COMPILED_SPOTIFY_CLIENT_ID: Option<&str> = option_env!("NMP_SPOTIFY_CLIENT_ID");
const COMPILED_YOUTUBE_CLIENT_ID: Option<&str> = option_env!("NMP_YOUTUBE_CLIENT_ID");

const SECURE_KEY_SPOTIFY_TOKEN: &str = "spotify_oauth_token";
const SECURE_KEY_YOUTUBE_TOKEN: &str = "youtube_oauth_token";

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MobileNavTab {
    Home,
    Search,
    Library,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClassicSubTab {
    Tracks,
    Playlists,
    Radio,
}

#[derive(Clone, Debug)]
pub struct ShortcutTile {
    pub title: String,
    pub cover_url: Option<String>,
    pub is_liked_tile: bool,
    pub playlist_index: Option<usize>,
    pub track: Option<Track>,
}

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

pub fn track_artwork_url(track: &Track) -> Option<String> {
    match &track.artwork {
        ArtworkRef::RemoteHttps(u) if u.starts_with("https://") => Some(u.clone()),
        _ => None,
    }
}

// ============================================================================
// Android 16 JNI Bridge (System Browser Custom Tabs + Keystore AES-256-GCM + Visible YT Player)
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

    pub fn save_secure_secret(key: &str, value: &str) -> bool {
        with_activity(|env, act| {
            let jk = env.new_string(key).ok()?;
            let jv = env.new_string(value).ok()?;
            let ok = env
                .call_method(
                    act,
                    "saveSecureSecretInstance",
                    "(Ljava/lang/String;Ljava/lang/String;)Z",
                    &[
                        jni::objects::JValue::Object(&jk),
                        jni::objects::JValue::Object(&jv),
                    ],
                )
                .ok()
                .and_then(|v| v.z().ok())
                .unwrap_or(false);
            Some(ok)
        })
        .unwrap_or(false)
    }

    pub fn load_secure_secret(key: &str) -> Option<String> {
        with_activity(|env, act| {
            let jk = env.new_string(key).ok()?;
            let obj = env
                .call_method(
                    act,
                    "loadSecureSecretInstance",
                    "(Ljava/lang/String;)Ljava/lang/String;",
                    &[jni::objects::JValue::Object(&jk)],
                )
                .ok()?
                .l()
                .ok()?;
            if obj.is_null() {
                return None;
            }
            let jstr = jni::objects::JString::from(obj);
            let s: String = env.get_string(&jstr).ok()?.into();
            if s.is_empty() { None } else { Some(s) }
        })
    }

    pub fn delete_secure_secret(key: &str) {
        with_activity(|env, act| {
            let jk = env.new_string(key).ok()?;
            let _ = env.call_method(
                act,
                "deleteSecureSecretInstance",
                "(Ljava/lang/String;)V",
                &[jni::objects::JValue::Object(&jk)],
            );
            Some(())
        });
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

fn save_secure_token(key: &str, token: &str) -> bool {
    #[cfg(target_os = "android")]
    {
        android_bridge::save_secure_secret(key, token)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (key, token);
        false
    }
}

fn load_secure_token(key: &str) -> Option<SecretString> {
    #[cfg(target_os = "android")]
    {
        android_bridge::load_secure_secret(key).map(SecretString::new)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = key;
        None
    }
}

fn delete_secure_token(key: &str) {
    #[cfg(target_os = "android")]
    android_bridge::delete_secure_secret(key);
    #[cfg(not(target_os = "android"))]
    let _ = key;
}

pub fn open_external_url(url: &str) {
    #[cfg(target_os = "android")]
    android_bridge::open_external_url(url);
    #[cfg(not(target_os = "android"))]
    let _ = url;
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
// Audio Engine Worker (Strictly Local & Public Non-DRM Radio Only)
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
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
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
    let mut detected_ch = 2u16;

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
                } else if ch == 2 {
                    out_samples.extend_from_slice(data);
                } else {
                    for frame in data.chunks(ch) {
                        out_samples.push(frame[0]);
                        out_samples.push(*frame.get(1).unwrap_or(&frame[0]));
                    }
                }
                detected_ch = 2;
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
// Non-Secret Preferences ONLY (Zero Tokens in Plaintext JSON!)
// ============================================================================

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct MobilePrefs {
    layout: LayoutMode,
    #[serde(default)]
    workspace: ActiveWorkspace,
    #[serde(default)]
    dismiss_welcome: bool,
    #[serde(default)]
    disclosure_seen: bool,
}

fn load_prefs(data_dir: Option<&Path>) -> MobilePrefs {
    let Some(dir) = data_dir else {
        return MobilePrefs {
            layout: LayoutMode::Library,
            ..Default::default()
        };
    };
    // Purge legacy plaintext session files from v0.2.0 if present on upgrade
    let _ = std::fs::remove_file(dir.join("ytm_session.json"));
    let _ = std::fs::remove_file(dir.join("spotify_web_session.json"));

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

enum AsyncEvent {
    Snackbar(String),
    YouTubeLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    SpotifyLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    PlaylistTracksLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    SearchResultsLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    OAuthTokenReady {
        provider: ProviderId,
        access_token: SecretString,
    },
}

#[derive(Clone)]
struct PendingOAuth {
    provider: ProviderId,
    client_id: String,
    token_url: String,
    pkce: PkceChallenge,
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

/// Core v0.2.1 Compliance-Hardened Mobile Music Player State.
pub struct MobileMusicApp {
    pub layout: LayoutMode,
    pub workspace: ActiveWorkspace,
    pub nav_tab: MobileNavTab,
    pub classic_sub_tab: ClassicSubTab,
    pub home_filter_idx: usize,
    pub profile_sheet_open: bool,
    pub privacy_sheet_open: bool,
    pub eq_sheet_open: bool,
    pub now_playing_open: bool,
    pub dismiss_welcome: bool,
    pub disclosure_seen: bool,
    pub open_playlist_index: Option<usize>,
    pub active_playlist_tracks: Vec<Track>,

    pub search_query: String,
    pub local_search_results: Vec<Track>,
    pub spotify_search_results: Vec<Track>,
    pub youtube_search_results: Vec<Track>,

    // Strictly separated per-provider data namespaces (zero cross-provider mixing)
    pub local_tracks: Vec<Track>,
    pub youtube_state: ConnectionState,
    pub yt_playlists: Vec<Playlist>,
    pub yt_tracks: Vec<Track>,
    pub spotify_state: ConnectionState,
    pub spotify_playlists: Vec<Playlist>,
    pub spotify_tracks: Vec<Track>,
    pub playlist_covers: HashMap<String, String>,
    pub stations: Vec<RadioStation>,

    // Active playback metadata + backend domain isolation
    pub active_domain: PlaybackDomain,
    pub active_title: Option<String>,
    pub active_subtitle: Option<String>,
    pub active_artwork_uri: Option<String>,
    pub active_external_url: Option<String>,
    pub active_track_id: Option<String>,
    pub active_yt_video_id: Option<String>,
    pub yt_playing: bool,
    pub yt_pos_ms: u64,
    pub yt_dur_ms: u64,
    pub liked_current: bool,

    // Active single-provider queue (never mixes Spotify & YouTube!)
    pub queue_domain: PlaybackDomain,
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

    // OS-Keystore-backed tokens kept strictly as SecretString in RAM only
    spotify_token: Option<SecretString>,
    youtube_token: Option<SecretString>,
    consumed_oauth_states: HashSet<String>,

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
            playing: false,
            position_ms: 0,
            duration_ms: 0,
        }));
        spawn_audio_worker(audio_rx, Arc::clone(&telemetry), Arc::clone(&audio_stop));

        let (async_tx, async_rx) = mpsc::channel::<AsyncEvent>();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();

        let (top_inset_dp, bottom_inset_dp, _) = jni_get_insets();
        let spotify_token = load_secure_token(SECURE_KEY_SPOTIFY_TOKEN);
        let youtube_token = load_secure_token(SECURE_KEY_YOUTUBE_TOKEN);

        let spotify_state = if spotify_token.is_some() {
            ConnectionState::Connected
        } else {
            ConnectionState::Disconnected
        };
        let youtube_state = if youtube_token.is_some() {
            ConnectionState::Connected
        } else {
            ConnectionState::Disconnected
        };

        let mut app = Self {
            layout: prefs.layout,
            workspace: prefs.workspace,
            nav_tab: MobileNavTab::Home,
            classic_sub_tab: ClassicSubTab::Tracks,
            home_filter_idx: 0,
            profile_sheet_open: false,
            privacy_sheet_open: false,
            eq_sheet_open: false,
            now_playing_open: false,
            dismiss_welcome: prefs.dismiss_welcome,
            disclosure_seen: prefs.disclosure_seen,
            open_playlist_index: None,
            active_playlist_tracks: Vec::new(),
            search_query: String::new(),
            local_search_results: Vec::new(),
            spotify_search_results: Vec::new(),
            youtube_search_results: Vec::new(),
            local_tracks: Vec::new(),
            youtube_state,
            yt_playlists: Vec::new(),
            yt_tracks: Vec::new(),
            spotify_state,
            spotify_playlists: Vec::new(),
            spotify_tracks: Vec::new(),
            playlist_covers: HashMap::new(),
            stations: default_radio_stations(),
            active_domain: PlaybackDomain::Local,
            active_title: None,
            active_subtitle: None,
            active_artwork_uri: None,
            active_external_url: None,
            active_track_id: None,
            active_yt_video_id: None,
            yt_playing: false,
            yt_pos_ms: 0,
            yt_dur_ms: 0,
            liked_current: false,
            queue_domain: PlaybackDomain::Local,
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
            spotify_token,
            youtube_token,
            consumed_oauth_states: HashSet::new(),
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
            mediastore_mtime: 0,
        };

        app.poll_java_bridge_files();
        if app.spotify_token.is_some() {
            app.sync_spotify_library();
        }
        if app.youtube_token.is_some() {
            app.sync_youtube_library();
        }
        app
    }

    pub fn persist_prefs(&self) {
        save_prefs(
            self.data_dir.as_deref(),
            &MobilePrefs {
                layout: self.layout,
                workspace: self.workspace,
                dismiss_welcome: self.dismiss_welcome,
                disclosure_seen: self.disclosure_seen,
            },
        );
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.snackbar = Some((msg.into(), Instant::now()));
    }

    pub fn should_show_welcome(&self) -> bool {
        !self.dismiss_welcome
            && self.youtube_token.is_none()
            && self.spotify_token.is_none()
            && self.local_tracks.is_empty()
    }

    pub fn is_spotify_connected(&self) -> bool {
        self.spotify_token.is_some()
    }

    pub fn is_youtube_connected(&self) -> bool {
        self.youtube_token.is_some()
    }

    pub fn has_any_cloud_account(&self) -> bool {
        self.is_spotify_connected() || self.is_youtube_connected()
    }

    pub fn avatar_initial(&self) -> &'static str {
        match self.workspace {
            ActiveWorkspace::Spotify => "S",
            ActiveWorkspace::YouTube => "Y",
            ActiveWorkspace::LocalAndRadio => "Z",
        }
    }

    pub fn switch_layout(&mut self, layout: LayoutMode) {
        self.layout = layout;
        self.persist_prefs();
    }

    pub fn switch_workspace(&mut self, ws: ActiveWorkspace) {
        if self.workspace != ws {
            self.workspace = ws;
            self.open_playlist_index = None;
            self.active_playlist_tracks.clear();
            self.search_query.clear();
            self.persist_prefs();
        }
    }

    pub fn playlist_cover_url(&self, playlist_id: &str) -> Option<String> {
        self.playlist_covers.get(playlist_id).cloned()
    }

    pub fn ambient_dominant_color(&self) -> Color32 {
        if let Some(c) = self.artwork.dominant_for(self.active_artwork_uri.as_deref()) {
            return c;
        }
        match self.layout {
            LayoutMode::Library => Color32::from_rgb(0x1D, 0x52, 0x35),
            LayoutMode::Discovery => Color32::from_rgb(0x4A, 0x1F, 0x3A),
            LayoutMode::Classic => Color32::from_rgb(0x5C, 0x34, 0x10),
        }
    }

    pub fn is_track_active(&self, track: &Track) -> bool {
        self.active_track_id.as_deref() == Some(track.id.opaque_id.as_str())
    }

    pub fn is_local_dsp_allowed(&self) -> bool {
        self.active_domain.allows_local_dsp()
    }

    pub fn playback_progress(&self) -> (bool, u64, u64) {
        if self.active_domain == PlaybackDomain::YouTube {
            return (self.yt_playing, self.yt_pos_ms, self.yt_dur_ms);
        }
        let t = self.telemetry.lock();
        (t.playing, t.position_ms, t.duration_ms)
    }

    pub fn sync_yt_video_surface(&mut self, visible: bool, rect_dp: Rect, ppp: f32) {
        let box_px = if visible && rect_dp.width() >= 220.0 && rect_dp.height() >= 220.0 {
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
            if !box_px.0 && self.active_domain == PlaybackDomain::YouTube {
                self.yt_playing = false;
            }
        }
    }

    // ========================================================================
    // 1-Click Official System-Browser OAuth 2.0 PKCE + Truthful Service Handoff
    // ========================================================================

    pub fn start_youtube_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.disclosure_seen = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::YouTube;
        self.persist_prefs();

        if let Some(cid) = COMPILED_YOUTUBE_CLIENT_ID.filter(|s| !s.trim().is_empty()) {
            let pkce = PkceChallenge::generate();
            if let Ok(mut url) = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth") {
                url.query_pairs_mut()
                    .append_pair("client_id", cid)
                    .append_pair("response_type", "code")
                    .append_pair("redirect_uri", MOBILE_OAUTH_REDIRECT_URI)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("code_challenge", &pkce.challenge)
                    .append_pair("state", &pkce.state)
                    .append_pair("scope", "https://www.googleapis.com/auth/youtube.readonly");
                self.pending_oauth = Some(PendingOAuth {
                    provider: ProviderId::YouTubeMusic,
                    client_id: cid.to_string(),
                    token_url: "https://oauth2.googleapis.com/token".to_string(),
                    pkce,
                });
                open_external_url(url.as_str());
                self.notify("Google OAuth im System-Browser geöffnet…");
                return;
            }
        }

        // Truthful official-service handoff when no verified public Google OAuth Client ID is built in
        self.youtube_state = ConnectionState::Unavailable(
            "Öffentliche Google OAuth-Freigabe ausstehend — offizieller YouTube-Music-Dienst geöffnet.".to_string(),
        );
        open_external_url("https://music.youtube.com/");
        self.notify("Offizielles YouTube Music im Browser geöffnet (OAuth-Freigabe ausstehend).");
    }

    pub fn start_spotify_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.disclosure_seen = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::Spotify;
        self.persist_prefs();

        if let Some(cid) = COMPILED_SPOTIFY_CLIENT_ID.filter(|s| !s.trim().is_empty()) {
            let pkce = PkceChallenge::generate();
            // Minimal endpoint-specific scopes only
            let scopes = "playlist-read-private user-library-read user-read-playback-state user-modify-playback-state";
            if let Ok(mut url) = url::Url::parse("https://accounts.spotify.com/authorize") {
                url.query_pairs_mut()
                    .append_pair("client_id", cid)
                    .append_pair("response_type", "code")
                    .append_pair("redirect_uri", MOBILE_OAUTH_REDIRECT_URI)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("code_challenge", &pkce.challenge)
                    .append_pair("state", &pkce.state)
                    .append_pair("scope", scopes);
                self.pending_oauth = Some(PendingOAuth {
                    provider: ProviderId::Spotify,
                    client_id: cid.to_string(),
                    token_url: "https://accounts.spotify.com/api/token".to_string(),
                    pkce,
                });
                open_external_url(url.as_str());
                self.notify("Spotify OAuth im System-Browser geöffnet…");
                return;
            }
        }

        // Truthful official-service handoff when Extended Quota / public Client ID is pending
        self.spotify_state = ConnectionState::Unavailable(
            "Öffentliche Spotify-API-Freigabe ausstehend — offizieller Spotify-Dienst geöffnet.".to_string(),
        );
        open_external_url("https://open.spotify.com/");
        self.notify("Offizielles Spotify im Browser geöffnet (API-Freigabe ausstehend).");
    }

    pub fn disconnect_youtube(&mut self) {
        self.youtube_token = None;
        self.youtube_state = ConnectionState::Disconnected;
        self.yt_playlists.clear();
        self.yt_tracks.clear();
        self.youtube_search_results.clear();
        if self.workspace == ActiveWorkspace::YouTube {
            self.open_playlist_index = None;
            self.active_playlist_tracks.clear();
        }
        if self.active_domain == PlaybackDomain::YouTube {
            self.active_yt_video_id = None;
            self.active_title = None;
            self.active_subtitle = None;
            self.active_artwork_uri = None;
            self.active_external_url = None;
            self.queue.clear();
            yt_stop();
        }
        delete_secure_token(SECURE_KEY_YOUTUBE_TOKEN);
        clear_provider_cookies();
        self.notify("YouTube getrennt & lokale Sitzungsdaten gelöscht.");
    }

    pub fn disconnect_spotify(&mut self) {
        self.spotify_token = None;
        self.spotify_state = ConnectionState::Disconnected;
        self.spotify_playlists.clear();
        self.spotify_tracks.clear();
        self.spotify_search_results.clear();
        if self.workspace == ActiveWorkspace::Spotify {
            self.open_playlist_index = None;
            self.active_playlist_tracks.clear();
        }
        if self.active_domain == PlaybackDomain::Spotify {
            self.active_title = None;
            self.active_subtitle = None;
            self.active_artwork_uri = None;
            self.active_external_url = None;
            self.queue.clear();
        }
        delete_secure_token(SECURE_KEY_SPOTIFY_TOKEN);
        self.notify("Spotify getrennt & lokale Sitzungsdaten gelöscht.");
    }

    pub fn request_and_scan_local(&mut self) {
        self.dismiss_welcome = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::LocalAndRadio;
        self.persist_prefs();
        request_audio_permission();
        scan_mediastore();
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
    // Official Per-Provider Data Sync (Strict Namespace Separation)
    // ========================================================================

    pub fn sync_youtube_library(&mut self) {
        let Some(tok) = self.youtube_token.as_ref().map(|s| s.expose_secret().to_string()) else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            let (pl_res, liked_res) = tokio::join!(
                connectors::fetch_youtube_my_playlists(&tok),
                connectors::fetch_youtube_my_liked_videos(&tok),
            );
            match pl_res {
                Ok((playlists, covers)) => {
                    let tracks = liked_res.unwrap_or_default();
                    let _ = tx.send(AsyncEvent::YouTubeLibraryLoaded {
                        playlists,
                        covers,
                        tracks,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Snackbar(e));
                }
            }
        });
    }

    pub fn sync_spotify_library(&mut self) {
        let Some(tok) = self.spotify_token.as_ref().map(|s| s.expose_secret().to_string()) else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            match connectors::fetch_spotify_library(&tok).await {
                Ok((playlists, covers, tracks)) => {
                    let _ = tx.send(AsyncEvent::SpotifyLibraryLoaded {
                        playlists,
                        covers,
                        tracks,
                    });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Snackbar(e));
                }
            }
        });
    }

    /// Strictly searches ONLY the currently active workspace (zero side-by-side competing catalogues).
    pub fn run_workspace_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.active_search_results_mut().clear();
            return;
        }
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => {
                let ql = q.to_lowercase();
                self.local_search_results = self
                    .local_tracks
                    .iter()
                    .filter(|t| {
                        t.title.to_lowercase().contains(&ql)
                            || t.artist.to_lowercase().contains(&ql)
                    })
                    .cloned()
                    .collect();
            }
            ActiveWorkspace::Spotify => {
                let Some(tok) = self.spotify_token.as_ref().map(|s| s.expose_secret().to_string()) else {
                    self.notify("Bitte zuerst mit Spotify anmelden.");
                    return;
                };
                if let Some(rt) = &self.rt {
                    self.loading_busy = true;
                    let tx = self.async_tx.clone();
                    rt.spawn(async move {
                        match connectors::fetch_spotify_search(&tok, &q).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::SearchResultsLoaded {
                                    workspace: ActiveWorkspace::Spotify,
                                    tracks,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
            ActiveWorkspace::YouTube => {
                let Some(tok) = self.youtube_token.as_ref().map(|s| s.expose_secret().to_string()) else {
                    self.notify("Bitte zuerst mit YouTube anmelden.");
                    return;
                };
                if let Some(rt) = &self.rt {
                    self.loading_busy = true;
                    let tx = self.async_tx.clone();
                    rt.spawn(async move {
                        match connectors::fetch_youtube_api_search(&q, &tok).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::SearchResultsLoaded {
                                    workspace: ActiveWorkspace::YouTube,
                                    tracks,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
        }
    }

    fn active_search_results_mut(&mut self) -> &mut Vec<Track> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => &mut self.local_search_results,
            ActiveWorkspace::Spotify => &mut self.spotify_search_results,
            ActiveWorkspace::YouTube => &mut self.youtube_search_results,
        }
    }

    // ========================================================================
    // Strictly Separated Per-Workspace Data Views
    // ========================================================================

    pub fn workspace_playlists_cloned(&self) -> Vec<Playlist> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => Vec::new(),
            ActiveWorkspace::Spotify => self.spotify_playlists.clone(),
            ActiveWorkspace::YouTube => self.yt_playlists.clone(),
        }
    }

    pub fn workspace_tracks_cloned(&self) -> Vec<Track> {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => self.local_tracks.clone(),
            ActiveWorkspace::Spotify => self.spotify_tracks.clone(),
            ActiveWorkspace::YouTube => self.yt_tracks.clone(),
        }
    }

    pub fn workspace_search_tracks(&self) -> Vec<Track> {
        let existing = match self.workspace {
            ActiveWorkspace::LocalAndRadio => &self.local_search_results,
            ActiveWorkspace::Spotify => &self.spotify_search_results,
            ActiveWorkspace::YouTube => &self.youtube_search_results,
        };
        if !existing.is_empty() {
            return existing.clone();
        }
        let q = self.search_query.trim().to_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        self.workspace_tracks_cloned()
            .into_iter()
            .filter(|t| t.title.to_lowercase().contains(&q) || t.artist.to_lowercase().contains(&q))
            .collect()
    }

    pub fn build_shortcuts(&self) -> Vec<ShortcutTile> {
        let mut tiles = Vec::new();
        let tracks = self.workspace_tracks_cloned();
        if !tracks.is_empty() {
            let liked_lbl = match self.workspace {
                ActiveWorkspace::LocalAndRadio => "Alle lokalen Titel",
                ActiveWorkspace::Spotify => "Spotify Favoriten",
                ActiveWorkspace::YouTube => "YouTube Favoriten",
            };
            tiles.push(ShortcutTile {
                title: liked_lbl.to_string(),
                cover_url: None,
                is_liked_tile: true,
                playlist_index: None,
                track: tracks.first().cloned(),
            });
        }
        let playlists = self.workspace_playlists_cloned();
        for (idx, pl) in playlists.iter().enumerate().take(6) {
            tiles.push(ShortcutTile {
                title: pl.name.clone(),
                cover_url: self.playlist_cover_url(&pl.id.opaque_id),
                is_liked_tile: false,
                playlist_index: Some(idx),
                track: None,
            });
        }
        for t in tracks.iter().take(6) {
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
            let ctx = self.workspace_tracks_cloned();
            self.play_track_isolated(t.clone(), ctx);
        }
    }

    pub fn open_playlist_by_index(&mut self, idx: usize) {
        let playlists = self.workspace_playlists_cloned();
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

        match self.workspace {
            ActiveWorkspace::YouTube => {
                if let Some(tok) = self.youtube_token.as_ref().map(|s| s.expose_secret().to_string()) {
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match connectors::fetch_youtube_api_playlist_tracks(&pl_id, &tok).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded {
                                    workspace: ActiveWorkspace::YouTube,
                                    tracks,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
            ActiveWorkspace::Spotify => {
                if let Some(tok) = self.spotify_token.as_ref().map(|s| s.expose_secret().to_string()) {
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match connectors::fetch_spotify_playlist_tracks(&tok, &pl_id).await {
                            Ok(tracks) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded {
                                    workspace: ActiveWorkspace::Spotify,
                                    tracks,
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(e));
                            }
                        }
                    });
                }
            }
            ActiveWorkspace::LocalAndRadio => {}
        }
    }

    // ========================================================================
    // Backend-Enforced Isolated Playback (`Local`, `Spotify`, `YouTube`)
    // ========================================================================

    pub fn play_track_isolated(&mut self, track: Track, context_queue: Vec<Track>) {
        let domain = PlaybackDomain::from_provider(track.id.provider);
        // Never mix tracks from different providers inside a single playback queue!
        let same_domain_queue: Vec<Track> = context_queue
            .into_iter()
            .filter(|t| PlaybackDomain::from_provider(t.id.provider) == domain)
            .collect();

        self.queue_domain = domain;
        if !same_domain_queue.is_empty() {
            self.queue_index = same_domain_queue
                .iter()
                .position(|t| t.id.opaque_id == track.id.opaque_id)
                .unwrap_or(0);
            self.queue = same_domain_queue;
        } else {
            self.queue = vec![track.clone()];
            self.queue_index = 0;
        }

        self.active_domain = domain;
        self.active_title = Some(track.title.clone());
        self.active_subtitle = Some(track.artist.clone());
        self.active_artwork_uri = track_artwork_url(&track);
        self.active_external_url = track.external_url.clone();
        self.active_track_id = Some(track.id.opaque_id.clone());

        match domain {
            PlaybackDomain::YouTube => {
                // Stop local Oboe audio; open visible Now Playing viewport so official YouTube IFrame Player is visible >= 220x220 dp!
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let vid = track.id.opaque_id.clone();
                self.active_yt_video_id = Some(vid.clone());
                self.yt_playing = true;
                self.yt_pos_ms = 0;
                self.yt_dur_ms = track.duration_ms;
                self.now_playing_open = true;
                yt_play_video(&vid);
            }
            PlaybackDomain::Spotify => {
                yt_stop();
                self.active_yt_video_id = None;
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let tid = track.id.opaque_id.clone();
                let ext = track
                    .external_url
                    .clone()
                    .unwrap_or_else(|| format!("https://open.spotify.com/track/{tid}"));
                if let Some(tok) = self.spotify_token.as_ref().map(|s| s.expose_secret().to_string()) {
                    if let Some(rt) = &self.rt {
                        let tx = self.async_tx.clone();
                        rt.spawn(async move {
                            if let Err(err) = connectors::spotify_connect_play(&tok, &tid).await {
                                let _ = tx.send(AsyncEvent::Snackbar(err));
                                open_external_url(&ext);
                            }
                        });
                    }
                } else {
                    open_external_url(&ext);
                }
            }
            PlaybackDomain::Local => {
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
        }
    }

    pub fn play_radio_station(&mut self, station: RadioStation) {
        yt_stop();
        self.active_yt_video_id = None;
        self.active_domain = PlaybackDomain::Local;
        self.queue_domain = PlaybackDomain::Local;
        self.queue.clear();
        self.active_title = Some(station.name.clone());
        self.active_subtitle = Some(format!("{} · {}", station.genre, station.bitrate));
        self.active_artwork_uri = None;
        self.active_external_url = None;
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

    pub fn play_shuffle_workspace(&mut self) {
        let mut tracks = self.workspace_tracks_cloned();
        if tracks.is_empty() {
            if self.workspace == ActiveWorkspace::LocalAndRadio {
                if let Some(st) = self.stations.first().cloned() {
                    self.play_radio_station(st);
                }
            }
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        let shift = seed % tracks.len();
        tracks.rotate_left(shift);
        self.shuffle = true;
        let first = tracks[0].clone();
        self.play_track_isolated(first, tracks);
    }

    pub fn toggle_play_pause(&mut self) {
        if self.active_domain == PlaybackDomain::YouTube {
            if !self.now_playing_open {
                // Must open visible player to play YouTube video
                self.now_playing_open = true;
                self.yt_playing = true;
            } else {
                self.yt_playing = !self.yt_playing;
            }
            yt_set_playing(self.yt_playing);
            return;
        }
        let now_playing = !self.telemetry.lock().playing;
        let _ = self.audio_tx.send(AudioCmd::SetPlaying(now_playing));
    }

    pub fn seek_to_ms(&mut self, pos_ms: u64) {
        if self.active_domain == PlaybackDomain::YouTube {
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
        self.play_track_isolated(next, q);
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
        self.play_track_isolated(prev, q);
    }

    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat_mode = next_repeat_mode(self.repeat_mode);
    }

    pub fn apply_eq_preset(&mut self, gains: [f32; EQ_BAND_COUNT]) {
        if !self.is_local_dsp_allowed() {
            self.notify("Equalizer ist nur für lokale Dateien & Radio aktiv.");
            return;
        }
        self.eq_gains_db = gains;
        self.eq_enabled = gains.iter().any(|g| g.abs() > 0.05);
        self.push_eq_to_audio();
    }

    pub fn push_eq_to_audio(&self) {
        let _ = self.audio_tx.send(AudioCmd::SetEq {
            dsp_allowed: self.is_local_dsp_allowed(),
            enabled: self.eq_enabled,
            gains: self.eq_gains_db,
        });
    }

    /// Processes a received OAuth callback URL with strict redirect, state, error, and replay checks.
    pub fn handle_oauth_callback_url(&mut self, callback_url: &str) {
        let Some(pending) = self.pending_oauth.take() else {
            self.notify("Unerwarteter OAuth-Callback ignoriert.");
            return;
        };
        match validate_oauth_callback_strict(
            callback_url,
            MOBILE_OAUTH_REDIRECT_URI,
            &pending.pkce.state,
            &mut self.consumed_oauth_states,
        ) {
            OAuthCallbackResult::Authorized { code } => {
                if let Some(rt) = &self.rt {
                    let tx = self.async_tx.clone();
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match connectors::exchange_oauth_pkce_token(
                            &pending.token_url,
                            &pending.client_id,
                            &code,
                            pending.pkce.verifier.expose_secret(),
                            MOBILE_OAUTH_REDIRECT_URI,
                        )
                        .await
                        {
                            Ok(tok) => {
                                let _ = tx.send(AsyncEvent::OAuthTokenReady {
                                    provider: pending.provider,
                                    access_token: SecretString::new(tok),
                                });
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Snackbar(format!("OAuth Fehler: {e}")));
                            }
                        }
                    });
                }
            }
            OAuthCallbackResult::Cancelled => {
                match pending.provider {
                    ProviderId::Spotify => self.spotify_state = ConnectionState::Cancelled,
                    ProviderId::YouTubeMusic => self.youtube_state = ConnectionState::Cancelled,
                    _ => {}
                }
                self.notify("Anmeldung abgebrochen.");
            }
            OAuthCallbackResult::Denied(err) => {
                match pending.provider {
                    ProviderId::Spotify => self.spotify_state = ConnectionState::Denied(err.clone()),
                    ProviderId::YouTubeMusic => self.youtube_state = ConnectionState::Denied(err.clone()),
                    _ => {}
                }
                self.notify(format!("Anmeldung abgelehnt: {err}"));
            }
            OAuthCallbackResult::Rejected(reason) => {
                self.notify(reason);
            }
        }
    }

    fn poll_async_events(&mut self) {
        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                AsyncEvent::Snackbar(msg) => {
                    self.loading_busy = false;
                    self.notify(msg);
                }
                AsyncEvent::YouTubeLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    for (id, url) in covers {
                        self.playlist_covers.insert(id, url);
                    }
                    self.yt_playlists = playlists;
                    self.yt_tracks = tracks;
                }
                AsyncEvent::SpotifyLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    for (id, url) in covers {
                        self.playlist_covers.insert(id, url);
                    }
                    self.spotify_playlists = playlists;
                    self.spotify_tracks = tracks;
                    self.notify("Spotify synchronisiert.");
                }
                AsyncEvent::PlaylistTracksLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    if self.workspace == workspace {
                        self.active_playlist_tracks = tracks;
                    }
                }
                AsyncEvent::SearchResultsLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    match workspace {
                        ActiveWorkspace::LocalAndRadio => self.local_search_results = tracks,
                        ActiveWorkspace::Spotify => self.spotify_search_results = tracks,
                        ActiveWorkspace::YouTube => self.youtube_search_results = tracks,
                    }
                }
                AsyncEvent::OAuthTokenReady {
                    provider,
                    access_token,
                } => {
                    self.loading_busy = false;
                    match provider {
                        ProviderId::Spotify => {
                            let stored = save_secure_token(
                                SECURE_KEY_SPOTIFY_TOKEN,
                                access_token.expose_secret(),
                            );
                            if !stored {
                                self.notify("Hinweis: Sitzung nur im RAM (Keystore nicht verfügbar).");
                            }
                            self.spotify_token = Some(access_token);
                            self.spotify_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::Spotify;
                            self.sync_spotify_library();
                        }
                        ProviderId::YouTubeMusic => {
                            let stored = save_secure_token(
                                SECURE_KEY_YOUTUBE_TOKEN,
                                access_token.expose_secret(),
                            );
                            if !stored {
                                self.notify("Hinweis: Sitzung nur im RAM (Keystore nicht verfügbar).");
                            }
                            self.youtube_token = Some(access_token);
                            self.youtube_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::YouTube;
                            self.sync_youtube_library();
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    fn poll_java_bridge_files(&mut self) {
        let Some(dir) = self.data_dir.clone() else {
            return;
        };

        // 1. MediaStore fast scan (`mediastore_tracks.json`)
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

        // 2. Visible YouTube IFrame Player telemetry
        if self.active_domain == PlaybackDomain::YouTube && self.active_yt_video_id.is_some() {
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

        // 3. Official OAuth 2.0 PKCE deep-link callback (`zerologmusic://callback`)
        let cb_path = dir.join("oauth_callback.txt");
        if let Ok(callback_url) = std::fs::read_to_string(&cb_path) {
            let _ = std::fs::remove_file(&cb_path);
            self.handle_oauth_callback_url(&callback_url);
        }
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        if !self.fonts_installed {
            install_mobile_fonts(ctx);
            self.fonts_installed = true;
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
            let mut engine = AudioEngine::new(output);
            let mut mode = AudioMode::Idle;
            let mut local_playing = false;
            let mut stream_playing = false;
            let mut stream_queue: VecDeque<(AudioFormat, Vec<f32>)> = VecDeque::new();
            let mut stream_eq = TenBandEq::new(48_000);
            let mut stream_eq_enabled = false;
            let mut stream_pos_ms: u64 = 0;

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
                        t.playing = stream_playing;
                        t.position_ms = stream_pos_ms;
                        t.duration_ms = 0;
                    }
                    AudioMode::Idle => {
                        let mut t = telemetry.lock();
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
        // Never write secrets into crash logs
        let msg = format!("ZeroLogMusic Rust panic at {:?}", info.location());
        log::error!("{msg}");
        if let Some(dir) = &crash_dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join("last_rust_crash.txt"), msg);
        }
    }));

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

    let _ = eframe::run_native(
        "ZeroLog Music",
        options,
        Box::new(move |cc| {
            theme::install_mobile_fonts(&cc.egui_ctx);
            Ok(Box::new(MobileMusicApp::new(data_dir)))
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(provider: ProviderId, id: &str, title: &str) -> Track {
        Track {
            id: TrackRef::new(provider, AccountId::new("test"), id.to_string()),
            title: title.to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: 180_000,
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: None,
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        }
    }

    #[test]
    fn oauth_strict_validation_blocks_mismatch_replay_and_cancellation() {
        let mut seen = HashSet::new();
        // Valid callback succeeds once
        let ok = validate_oauth_callback_strict(
            "zerologmusic://callback?code=abc123&state=st1",
            MOBILE_OAUTH_REDIRECT_URI,
            "st1",
            &mut seen,
        );
        assert_eq!(ok, OAuthCallbackResult::Authorized { code: "abc123".to_string() });

        // Exact replay is rejected
        let replay = validate_oauth_callback_strict(
            "zerologmusic://callback?code=abc123&state=st1",
            MOBILE_OAUTH_REDIRECT_URI,
            "st1",
            &mut seen,
        );
        assert!(matches!(replay, OAuthCallbackResult::Rejected(_)));

        // Wrong redirect URI is rejected
        let bad_redir = validate_oauth_callback_strict(
            "https://evil.example/callback?code=abc123&state=st2",
            MOBILE_OAUTH_REDIRECT_URI,
            "st2",
            &mut seen,
        );
        assert!(matches!(bad_redir, OAuthCallbackResult::Rejected(_)));

        // User cancellation is reported honestly
        let cancel = validate_oauth_callback_strict(
            "zerologmusic://callback?error=access_denied&state=st2",
            MOBILE_OAUTH_REDIRECT_URI,
            "st2",
            &mut seen,
        );
        assert_eq!(cancel, OAuthCallbackResult::Cancelled);
    }

    #[test]
    fn provider_separation_never_mixes_spotify_and_youtube_in_lists_or_queues() {
        let mut app = MobileMusicApp::new(None);
        app.spotify_tracks.push(sample_track(ProviderId::Spotify, "sp1", "Spotify Song"));
        app.yt_tracks.push(sample_track(ProviderId::YouTubeMusic, "yt1", "YouTube Video"));
        app.local_tracks.push(sample_track(ProviderId::Local, "/music/a.flac", "Local Track"));

        app.switch_workspace(ActiveWorkspace::Spotify);
        assert_eq!(app.workspace_tracks_cloned().len(), 1);
        assert_eq!(app.workspace_tracks_cloned()[0].id.provider, ProviderId::Spotify);

        app.switch_workspace(ActiveWorkspace::YouTube);
        assert_eq!(app.workspace_tracks_cloned().len(), 1);
        assert_eq!(app.workspace_tracks_cloned()[0].id.provider, ProviderId::YouTubeMusic);

        // Passing mixed context queue to play_track_isolated strips all foreign-provider tracks
        let mixed = vec![
            app.spotify_tracks[0].clone(),
            app.yt_tracks[0].clone(),
            app.local_tracks[0].clone(),
        ];
        app.play_track_isolated(app.spotify_tracks[0].clone(), mixed);
        assert_eq!(app.queue.len(), 1);
        assert_eq!(app.queue[0].id.provider, ProviderId::Spotify);
        assert!(!app.is_local_dsp_allowed());
    }

    #[test]
    fn playback_domain_capabilities_enforced_and_backoff_bounded() {
        assert!(PlaybackDomain::Local.allows_local_dsp());
        assert!(PlaybackDomain::Local.allows_offline_audio_cache());
        assert!(PlaybackDomain::Local.allows_background_audio());

        assert!(!PlaybackDomain::Spotify.allows_local_dsp());
        assert!(!PlaybackDomain::Spotify.allows_offline_audio_cache());
        assert!(!PlaybackDomain::YouTube.allows_local_dsp());
        assert!(!PlaybackDomain::YouTube.allows_background_audio());

        // Retry-After honored and capped cleanly
        assert_eq!(connectors::compute_backoff_ms(0, Some(3)), 3000);
        assert_eq!(connectors::compute_backoff_ms(0, Some(999)), 30_000);
        assert!(connectors::compute_backoff_ms(2, None) <= 10_000);
    }

    #[test]
    fn renders_welcome_neutral_layouts_and_privacy_sheet_cleanly() {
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

        assert!(app.should_show_welcome());
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));

        app.dismiss_welcome = true;
        app.active_title = Some("Nightcall".to_string());
        app.active_subtitle = Some("Kavinsky".to_string());

        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            for ws in [ActiveWorkspace::LocalAndRadio, ActiveWorkspace::Spotify, ActiveWorkspace::YouTube] {
                app.switch_workspace(ws);
                for tab in [MobileNavTab::Home, MobileNavTab::Search, MobileNavTab::Library] {
                    app.nav_tab = tab;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                }
            }
            app.profile_sheet_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.privacy_sheet_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.privacy_sheet_open = false;
            app.profile_sheet_open = false;

            app.now_playing_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.now_playing_open = false;
        }
    }
}
