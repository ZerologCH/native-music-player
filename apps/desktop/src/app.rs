//! ZeroLog Native Music Player v0.2.0 — Desktop Controller (Windows / Linux · wgpu + WASAPI/CPAL).

use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use anyhow::Result;
use eframe::egui::{self, Color32};
use futures::StreamExt;
use nmp_audio::{
    AudioEngine, AudioFormat, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext,
    TenBandEq, EQ_BAND_COUNT,
};
use nmp_auth::{verify_oauth_callback, PkceChallenge};
use nmp_core::{
    AccountId, ArtworkRef, LayoutMode, PlaybackBackend, Playlist, PolicyGate, ProviderId,
    RepeatMode, Track, TrackRef,
};
use nmp_gpu::GpuPreference;
use nmp_platform::SingleInstanceGuard;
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
use walkdir::WalkDir;

use crate::artwork::ArtworkPipeline;
use crate::connectors;
use crate::innertube::{self, YtmHomeFeed, YtmSession};
use crate::local_bridge::{BridgeEvent, LocalBridge};
use crate::theme::{apply_mobile_visuals, install_mobile_fonts};
use crate::ui_desktop;

const COMPILED_SPOTIFY_CLIENT_ID: Option<&str> = option_env!("NMP_SPOTIFY_CLIENT_ID");

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DesktopNavTab {
    Home,
    Search,
    Library,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VlcSubTab {
    Tracks,
    Playlists,
    Radio,
    Local,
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

pub fn parse_gpu_preference(raw: &str) -> GpuPreference {
    match raw.trim().to_ascii_lowercase().as_str() {
        "igpu" | "low-power" | "low_power" => GpuPreference::Integrated,
        "dgpu" | "high-performance" | "high_performance" => GpuPreference::HighPerformance,
        "software" => GpuPreference::SoftwareFallback,
        _ => GpuPreference::Auto,
    }
}

// ============================================================================
// Desktop Audio Output (WASAPI/CPAL when `cpal-output` is enabled, Null fallback)
// ============================================================================

pub enum DesktopAudioOutput {
    #[cfg(feature = "cpal-output")]
    Cpal(nmp_audio::CpalAudioOutput),
    Null(NullAudioOutput),
}

impl DesktopAudioOutput {
    pub fn default_for_desktop() -> Self {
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

impl AudioOutputBackend for DesktopAudioOutput {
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
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
        volume: f32,
    },
    StartStream {
        eq_enabled: bool,
        eq_gains: [f32; EQ_BAND_COUNT],
        volume: f32,
    },
    PushStreamPcm {
        format: AudioFormat,
        samples: Vec<f32>,
    },
    SetPlaying(bool),
    Stop,
    SeekMs(u64),
    SetVolume(f32),
    SetEq {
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
                let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
                buf.copy_interleaved_ref(decoded);
                let data = buf.samples();
                if ch == 1 {
                    for &s in data {
                        out_samples.push(s);
                        out_samples.push(s);
                    }
                } else if ch == 2 {
                    out_samples.extend_from_slice(data);
                } else {
                    for f in data.chunks(ch) {
                        out_samples.push(f[0]);
                        out_samples.push(*f.get(1).unwrap_or(&f[0]));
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
// Persisted Desktop Prefs & Async Events
// ============================================================================

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct DesktopPrefs {
    layout: LayoutMode,
    spotify_client_id: String,
    spotify_token: String,
    dismiss_welcome: bool,
    volume: f32,
}

fn desktop_data_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(d) = std::env::var_os("LOCALAPPDATA") {
            if !d.is_empty() {
                return PathBuf::from(d).join("ZeroLog").join("NativeMusicPlayer");
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(d) = std::env::var_os("XDG_DATA_HOME") {
            if !d.is_empty() {
                return PathBuf::from(d).join("zerolog-native-music-player");
            }
        }
        if let Some(h) = std::env::var_os("HOME") {
            if !h.is_empty() {
                return PathBuf::from(h)
                    .join(".local")
                    .join("share")
                    .join("zerolog-native-music-player");
            }
        }
    }
    std::env::temp_dir().join("zerolog-native-music-player")
}

fn default_music_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("USERPROFILE") {
            let dir = PathBuf::from(p).join("Music");
            if dir.exists() {
                return Some(dir);
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(h) = std::env::var_os("HOME") {
            let dir = PathBuf::from(h).join("Music");
            if dir.exists() {
                return Some(dir);
            }
        }
    }
    None
}

fn load_prefs(dir: &Path) -> DesktopPrefs {
    std::fs::read_to_string(dir.join("desktop_prefs.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<DesktopPrefs>(&s).ok())
        .map(|mut p| {
            if p.volume <= 0.0 || p.volume > 1.0 {
                p.volume = 0.85;
            }
            p
        })
        .unwrap_or_else(|| DesktopPrefs {
            layout: LayoutMode::Library,
            volume: 0.85,
            ..Default::default()
        })
}

fn save_prefs(dir: &Path, prefs: &DesktopPrefs) {
    let _ = std::fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(dir.join("desktop_prefs.json"), json);
    }
}

enum AsyncEvent {
    Toast(String),
    LocalTracksLoaded(Vec<Track>),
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
    redirect_uri: String,
    pkce: PkceChallenge,
}

pub struct NativeMusicPlayerApp {
    pub layout: LayoutMode,
    pub nav_tab: DesktopNavTab,
    pub vlc_sub_tab: VlcSubTab,
    pub home_filter_idx: usize,
    pub ytm_mood_idx: usize,
    pub profile_modal_open: bool,
    pub eq_modal_open: bool,
    pub now_playing_open: bool,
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

    pub queue: Vec<Track>,
    pub queue_index: usize,
    pub shuffle: bool,
    pub repeat_mode: RepeatMode,
    pub volume: f32,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; EQ_BAND_COUNT],

    pub artwork: ArtworkPipeline,
    pub rt: Option<tokio::runtime::Runtime>,
    pub loading_busy: bool,
    pub toast: Option<(String, Instant)>,

    fonts_installed: bool,
    data_dir: PathBuf,
    initial_music_dir: Option<PathBuf>,
    _storage: Storage,
    _single_instance: Option<SingleInstanceGuard>,
    bridge: Option<LocalBridge>,
    bridge_rx: mpsc::Receiver<BridgeEvent>,
    audio_tx: mpsc::Sender<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    stream_gen: Arc<AtomicU64>,
    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
    pending_oauth: Option<PendingOAuth>,
}

impl Drop for NativeMusicPlayerApp {
    fn drop(&mut self) {
        self.audio_stop.store(true, Ordering::Relaxed);
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
    }
}

impl NativeMusicPlayerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
    ) -> Result<Self> {
        install_mobile_fonts(&cc.egui_ctx);
        let mut app = Self::new_headless(storage, single_instance, initial_music_dir);
        app.fonts_installed = true;
        apply_mobile_visuals(&cc.egui_ctx, app.layout);
        Ok(app)
    }

    pub fn new_headless(
        storage: Storage,
        single_instance: Option<SingleInstanceGuard>,
        initial_music_dir: Option<PathBuf>,
    ) -> Self {
        let data_dir = desktop_data_dir();
        let prefs = load_prefs(&data_dir);

        let (audio_tx, audio_rx) = mpsc::channel::<AudioCmd>();
        let audio_stop = Arc::new(AtomicBool::new(false));
        let telemetry = Arc::new(Mutex::new(AudioTelemetry {
            playing: false,
            position_ms: 0,
            duration_ms: 0,
        }));
        spawn_audio_worker(audio_rx, Arc::clone(&telemetry), Arc::clone(&audio_stop));

        let (async_tx, async_rx) = mpsc::channel::<AsyncEvent>();
        let (bridge_tx, bridge_rx) = mpsc::channel::<BridgeEvent>();
        let bridge = LocalBridge::start(bridge_tx);

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok();

        let saved_ytm = std::fs::read_to_string(data_dir.join("ytm_session.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<YtmSession>(&s).ok());

        let mut app = Self {
            layout: prefs.layout,
            nav_tab: DesktopNavTab::Home,
            vlc_sub_tab: VlcSubTab::Tracks,
            home_filter_idx: 0,
            ytm_mood_idx: 0,
            profile_modal_open: false,
            eq_modal_open: false,
            now_playing_open: false,
            show_advanced_auth: false,
            dismiss_welcome: prefs.dismiss_welcome || saved_ytm.is_some() || !prefs.spotify_token.is_empty(),
            open_playlist_index: None,
            active_playlist_tracks: Vec::new(),
            search_query: String::new(),
            search_results: Vec::new(),
            local_tracks: Vec::new(),
            ytm_session: saved_ytm,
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
            queue: Vec::new(),
            queue_index: 0,
            shuffle: false,
            repeat_mode: RepeatMode::Off,
            volume: prefs.volume.clamp(0.0, 1.0),
            eq_enabled: false,
            eq_gains_db: [0.0; EQ_BAND_COUNT],
            artwork: ArtworkPipeline::new(),
            rt,
            loading_busy: false,
            toast: None,
            fonts_installed: false,
            data_dir,
            initial_music_dir: initial_music_dir.clone(),
            _storage: storage,
            _single_instance: single_instance,
            bridge,
            bridge_rx,
            audio_tx,
            telemetry,
            audio_stop,
            stream_gen: Arc::new(AtomicU64::new(0)),
            async_tx,
            async_rx,
            pending_oauth: None,
        };

        if app.ytm_session.is_some() {
            app.sync_ytm_everything();
        }
        if !app.spotify_token.trim().is_empty() {
            app.sync_spotify_library();
        }
        if initial_music_dir.is_some() {
            app.scan_local_music();
        }
        app
    }

    pub fn persist_prefs(&self) {
        save_prefs(
            &self.data_dir,
            &DesktopPrefs {
                layout: self.layout,
                spotify_client_id: self.spotify_client_id.clone(),
                spotify_token: self.spotify_token.clone(),
                dismiss_welcome: self.dismiss_welcome,
                volume: self.volume,
            },
        );
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    pub fn oauth_redirect_uri(&self) -> String {
        self.bridge
            .as_ref()
            .map(|b| b.oauth_redirect_uri())
            .unwrap_or_else(|| "http://127.0.0.1:43821/callback".to_string())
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

    pub fn playlist_cover_url(&self, id: &str) -> Option<String> {
        self.playlist_covers.get(id).cloned()
    }

    pub fn ambient_dominant_color(&self) -> Color32 {
        if let Some(c) = self.artwork.dominant_for(self.active_artwork_uri.as_deref()) {
            return c;
        }
        if let Some(first) = self.ytm_home.quick_picks.first() {
            if let Some(c) = self.artwork.dominant_for(track_artwork_url(first).as_deref()) {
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

    // ========================================================================
    // 1-Click Logins & Local Scan
    // ========================================================================

    pub fn start_youtube_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.persist_prefs();
        if let Some(b) = &self.bridge {
            let _ = webbrowser::open(&b.ytm_connect_url());
            self.notify("YouTube Music Anmeldung im Browser geöffnet…");
        } else {
            let _ = webbrowser::open("https://music.youtube.com/");
        }
    }

    pub fn start_spotify_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.persist_prefs();

        let cid = self.spotify_client_id.trim().to_string();
        if !cid.is_empty() {
            let redirect_uri = self.oauth_redirect_uri();
            let pkce = PkceChallenge::generate();
            let scopes = "playlist-read-private playlist-read-collaborative user-library-read user-read-playback-state user-modify-playback-state";
            if let Ok(mut url) = url::Url::parse("https://accounts.spotify.com/authorize") {
                url.query_pairs_mut()
                    .append_pair("client_id", &cid)
                    .append_pair("response_type", "code")
                    .append_pair("redirect_uri", &redirect_uri)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("code_challenge", &pkce.challenge)
                    .append_pair("state", &pkce.state)
                    .append_pair("scope", scopes);
                self.pending_oauth = Some(PendingOAuth {
                    provider: ProviderId::Spotify,
                    client_id: cid,
                    token_url: "https://accounts.spotify.com/api/token".to_string(),
                    redirect_uri,
                    pkce,
                });
                let _ = webbrowser::open(url.as_str());
                self.notify("Spotify 1-Klick-Anmeldung im Browser geöffnet…");
                return;
            }
        }
        let _ = webbrowser::open("https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F");
        self.notify("Spotify geöffnet — für API-Sync optional Client ID unter Avatar -> Erweitert eintragen.");
    }

    pub fn disconnect_youtube_music(&mut self) {
        self.ytm_session = None;
        self.ytm_home = YtmHomeFeed::default();
        self.yt_playlists.clear();
        self.yt_tracks.clear();
        let _ = std::fs::remove_file(self.data_dir.join("ytm_session.json"));
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
        self.notify("YouTube Music getrennt.");
    }

    pub fn disconnect_spotify(&mut self) {
        self.spotify_token.clear();
        self.spotify_playlists.clear();
        self.spotify_tracks.clear();
        self.persist_prefs();
        self.notify("Spotify getrennt.");
    }

    pub fn scan_local_music(&mut self) {
        self.dismiss_welcome = true;
        self.profile_modal_open = false;
        self.persist_prefs();
        let dir = self.initial_music_dir.clone().or_else(default_music_dir);
        let Some(root) = dir else {
            self.notify("Kein Standard-Musikordner gefunden (starte mit --music-dir <PFAD>).");
            return;
        };
        let tx = self.async_tx.clone();
        self.loading_busy = true;
        std::thread::spawn(move || {
            let mut found = Vec::new();
            for entry in WalkDir::new(&root).max_depth(6).into_iter().flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let ext = entry
                    .path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if !matches!(ext.as_str(), "flac" | "mp3" | "ogg" | "wav" | "m4a" | "aac") {
                    continue;
                }
                let stem = entry
                    .path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Unbekannt")
                    .to_string();
                let album = entry
                    .path()
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("Lokale Musik")
                    .to_string();
                found.push(Track {
                    id: TrackRef::new(
                        ProviderId::Local,
                        AccountId::new("local"),
                        entry.path().display().to_string(),
                    ),
                    title: stem,
                    artist: album.clone(),
                    album,
                    album_artist: None,
                    track_number: Some((found.len() + 1) as u32),
                    disc_number: None,
                    duration_ms: 0,
                    year: None,
                    genre: None,
                    artwork: ArtworkRef::None,
                    codec: Some(ext.to_uppercase()),
                    sample_rate_hz: Some(48_000),
                    bitrate_kbps: None,
                    external_url: None,
                    attribution: None,
                    replay_gain_db: None,
                });
                if found.len() >= 4000 {
                    break;
                }
            }
            let _ = tx.send(AsyncEvent::LocalTracksLoaded(found));
        });
    }

    // ========================================================================
    // Cloud Sync & Unified Views
    // ========================================================================

    pub fn sync_ytm_everything(&mut self) {
        let Some(sess) = self.ytm_session.clone() else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            let (h, p, l) = tokio::join!(
                innertube::fetch_ytm_home(&sess, None),
                innertube::fetch_ytm_playlists(&sess),
                innertube::fetch_ytm_liked_songs(&sess),
            );
            match h {
                Ok(home) => {
                    let _ = tx.send(AsyncEvent::YtmHomeLoaded(home));
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Toast(e));
                }
            }
            if let Ok((playlists, covers)) = p {
                let _ = tx.send(AsyncEvent::YtmPlaylistsLoaded { playlists, covers });
            }
            if let Ok(liked) = l {
                let _ = tx.send(AsyncEvent::YtmLikedLoaded(liked));
            }
        });
    }

    pub fn sync_spotify_library(&mut self) {
        let tok = self.spotify_token.trim().to_string();
        if tok.is_empty() {
            return;
        }
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            match connectors::fetch_spotify_library(&tok).await {
                Ok((playlists, tracks)) => {
                    let _ = tx.send(AsyncEvent::SpotifyLibraryLoaded { playlists, tracks });
                }
                Err(e) => {
                    let _ = tx.send(AsyncEvent::Toast(e));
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
        let ytm = self.ytm_session.clone();
        let sp = self.spotify_token.trim().to_string();
        if ytm.is_none() && sp.is_empty() {
            let ql = q.to_lowercase();
            self.search_results = self
                .local_tracks
                .iter()
                .filter(|t| t.title.to_lowercase().contains(&ql) || t.artist.to_lowercase().contains(&ql))
                .cloned()
                .collect();
            return;
        }
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        rt.spawn(async move {
            let mut out = Vec::new();
            if let Some(s) = ytm {
                if let Ok(mut r) = innertube::fetch_ytm_search(&s, &q).await {
                    out.append(&mut r);
                }
            }
            if !sp.is_empty() {
                if let Ok(mut r) = connectors::fetch_spotify_search(&sp, &q).await {
                    out.append(&mut r);
                }
            }
            let _ = tx.send(AsyncEvent::SearchResultsLoaded(out));
        });
    }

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
        if self.home_filter_idx == 3 {
            self.local_tracks.clone()
        } else {
            self.all_tracks_cloned()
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
            .filter(|t| t.title.to_lowercase().contains(&q) || t.artist.to_lowercase().contains(&q))
            .collect()
    }

    pub fn build_shortcuts(&self) -> Vec<ShortcutTile> {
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
        for (idx, pl) in self.all_playlists_cloned().iter().enumerate().take(6) {
            tiles.push(ShortcutTile {
                title: pl.name.clone(),
                cover_url: self.playlist_cover_url(&pl.id.opaque_id),
                is_liked_tile: false,
                playlist_index: Some(idx),
                track: None,
            });
        }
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
        tiles.truncate(6);
        tiles
    }

    pub fn activate_shortcut(&mut self, tile: &ShortcutTile) {
        if let Some(idx) = tile.playlist_index {
            self.open_playlist_by_index(idx);
        } else if let Some(t) = &tile.track {
            let ctx = self.all_tracks_cloned();
            self.play_any_track(t.clone(), ctx);
        }
    }

    pub fn build_ytm_speed_dial(&self) -> Vec<Track> {
        if !self.ytm_home.speed_dial.is_empty() {
            return self.ytm_home.speed_dial.clone();
        }
        self.all_tracks_cloned().into_iter().take(12).collect()
    }

    pub fn build_ytm_quick_picks(&self) -> Vec<Track> {
        if !self.ytm_home.quick_picks.is_empty() {
            return self.ytm_home.quick_picks.clone();
        }
        self.all_tracks_cloned().into_iter().take(16).collect()
    }

    pub fn open_playlist_by_index(&mut self, idx: usize) {
        let Some(pl) = self.all_playlists_cloned().get(idx).cloned() else {
            return;
        };
        self.open_playlist_index = Some(idx);
        self.active_playlist_tracks = pl.tracks.clone();
        let Some(rt) = &self.rt else {
            return;
        };
        let tx = self.async_tx.clone();
        let id = pl.id.opaque_id.clone();
        match pl.id.provider {
            ProviderId::YouTubeMusic => {
                if let Some(s) = self.ytm_session.clone() {
                    self.loading_busy = true;
                    rt.spawn(async move {
                        match innertube::fetch_ytm_browse_tracks(&s, &id).await {
                            Ok(tr) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded(tr));
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Toast(e));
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
                        match connectors::fetch_spotify_playlist_tracks(&tok, &id).await {
                            Ok(tr) => {
                                let _ = tx.send(AsyncEvent::PlaylistTracksLoaded(tr));
                            }
                            Err(e) => {
                                let _ = tx.send(AsyncEvent::Toast(e));
                            }
                        }
                    });
                }
            }
            _ => {}
        }
    }

    // ========================================================================
    // Playback Controller
    // ========================================================================

    pub fn play_any_track(&mut self, track: Track, queue_ctx: Vec<Track>) {
        if !queue_ctx.is_empty() {
            self.queue_index = queue_ctx
                .iter()
                .position(|t| t.id.opaque_id == track.id.opaque_id)
                .unwrap_or(0);
            self.queue = queue_ctx;
        }
        self.active_title = Some(track.title.clone());
        self.active_subtitle = Some(track.artist.clone());
        self.active_artwork_uri = track_artwork_url(&track);
        self.active_track_id = Some(track.id.opaque_id.clone());

        match track.id.provider {
            ProviderId::YouTubeMusic => {
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let vid = track.id.opaque_id.clone();
                self.active_yt_video_id = Some(vid.clone());
                self.yt_playing = true;
                self.yt_pos_ms = 0;
                self.yt_dur_ms = track.duration_ms;
                if let Some(b) = &self.bridge {
                    b.yt_play_video(&vid);
                }
            }
            ProviderId::Spotify => {
                if let Some(b) = &self.bridge {
                    b.yt_stop();
                }
                self.active_yt_video_id = None;
                let tok = self.spotify_token.trim().to_string();
                let tid = track.id.opaque_id.clone();
                let ext = track.external_url.clone();
                if !tok.is_empty() {
                    if let Some(rt) = &self.rt {
                        let tx = self.async_tx.clone();
                        rt.spawn(async move {
                            if let Err(e) = connectors::spotify_connect_play(&tok, &tid).await {
                                let _ = tx.send(AsyncEvent::Toast(format!("Spotify Connect: {e}")));
                                if let Some(u) = ext {
                                    let _ = webbrowser::open(&u);
                                }
                            }
                        });
                    }
                } else if let Some(u) = ext {
                    let _ = webbrowser::open(&u);
                }
            }
            ProviderId::Local => {
                if let Some(b) = &self.bridge {
                    b.yt_stop();
                }
                self.active_yt_video_id = None;
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::LoadFile {
                    path: PathBuf::from(&track.id.opaque_id),
                    policy: PlaybackPolicyContext::new(
                        PolicyGate::default_for(ProviderId::Local),
                        PlaybackBackend::NativeAuthorized,
                    ),
                    eq_enabled: self.eq_enabled,
                    eq_gains: self.eq_gains_db,
                    volume: self.volume,
                });
            }
            _ => {}
        }
    }

    pub fn play_radio_station(&mut self, st: RadioStation) {
        if let Some(b) = &self.bridge {
            b.yt_stop();
        }
        self.active_yt_video_id = None;
        self.active_title = Some(st.name.clone());
        self.active_subtitle = Some(format!("{} · {}", st.genre, st.bitrate));
        self.active_artwork_uri = None;
        self.active_track_id = Some(st.url.clone());

        let gen = self.stream_gen.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.audio_tx.send(AudioCmd::StartStream {
            eq_enabled: self.eq_enabled,
            eq_gains: self.eq_gains_db,
            volume: self.volume,
        });

        let Some(rt) = &self.rt else {
            return;
        };
        let audio_tx = self.audio_tx.clone();
        let stream_gen = Arc::clone(&self.stream_gen);
        let async_tx = self.async_tx.clone();
        let url = st.url;
        rt.spawn(async move {
            let Ok(client) = reqwest::Client::builder().timeout(Duration::from_secs(20)).build() else {
                return;
            };
            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    let _ = async_tx.send(AsyncEvent::Toast(format!("Radio HTTP {}", r.status())));
                    return;
                }
                Err(e) => {
                    let _ = async_tx.send(AsyncEvent::Toast(format!("Stream Fehler: {e}")));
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
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        let shift = seed % tracks.len();
        tracks.rotate_left(shift);
        self.shuffle = true;
        let first = tracks[0].clone();
        self.play_any_track(first, tracks);
    }

    pub fn toggle_play_pause(&mut self) {
        if self.active_yt_video_id.is_some() {
            self.yt_playing = !self.yt_playing;
            if let Some(b) = &self.bridge {
                b.yt_set_playing(self.yt_playing);
            }
            return;
        }
        let p = !self.telemetry.lock().playing;
        let _ = self.audio_tx.send(AudioCmd::SetPlaying(p));
    }

    pub fn seek_to_ms(&mut self, pos_ms: u64) {
        if self.active_yt_video_id.is_some() {
            self.yt_pos_ms = pos_ms;
            if let Some(b) = &self.bridge {
                b.yt_seek_ms(pos_ms);
            }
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

    pub fn set_volume(&mut self, v: f32) {
        self.volume = v.clamp(0.0, 1.0);
        let _ = self.audio_tx.send(AudioCmd::SetVolume(self.volume));
        self.persist_prefs();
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
            enabled: self.eq_enabled,
            gains: self.eq_gains_db,
        });
    }

    fn poll_events(&mut self) {
        while let Ok(ev) = self.bridge_rx.try_recv() {
            match ev {
                BridgeEvent::OAuthCallback(cb_url) => {
                    if let Some(pending) = self.pending_oauth.take() {
                        if let Ok(code) = verify_oauth_callback(&cb_url, &pending.pkce.state) {
                            if let Some(rt) = &self.rt {
                                let tx = self.async_tx.clone();
                                self.loading_busy = true;
                                rt.spawn(async move {
                                    match connectors::exchange_oauth_pkce_token(
                                        &pending.token_url,
                                        &pending.client_id,
                                        &code,
                                        pending.pkce.verifier.expose_secret(),
                                        &pending.redirect_uri,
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
                                            let _ = tx.send(AsyncEvent::Toast(format!("OAuth Fehler: {e}")));
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
                BridgeEvent::YtmSessionReceived(sess) => {
                    let _ = std::fs::create_dir_all(&self.data_dir);
                    if let Ok(j) = serde_json::to_string_pretty(&sess) {
                        let _ = std::fs::write(self.data_dir.join("ytm_session.json"), j);
                    }
                    self.ytm_session = Some(sess);
                    self.dismiss_welcome = true;
                    self.persist_prefs();
                    self.notify("YouTube Music verbunden — synchronisiere…");
                    self.sync_ytm_everything();
                }
            }
        }

        if self.active_yt_video_id.is_some() {
            if let Some(b) = &self.bridge {
                let t = b.yt_telemetry();
                if self.active_yt_video_id.as_deref() == Some(t.video_id.as_str()) {
                    self.yt_playing = t.playing;
                    self.yt_pos_ms = t.position_ms;
                    if t.duration_ms > 0 {
                        self.yt_dur_ms = t.duration_ms;
                    }
                }
            }
        }

        while let Ok(ev) = self.async_rx.try_recv() {
            match ev {
                AsyncEvent::Toast(m) => {
                    self.loading_busy = false;
                    self.notify(m);
                }
                AsyncEvent::LocalTracksLoaded(tracks) => {
                    self.loading_busy = false;
                    let n = tracks.len();
                    self.local_tracks = tracks;
                    self.notify(format!("{n} lokale Titel gefunden."));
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

        // Desktop Keyboard Shortcuts (only when not typing in a text box)
        if !ctx.wants_keyboard_input() {
            if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                self.toggle_play_pause();
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num1)) {
                self.switch_layout(LayoutMode::Library);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num2)) {
                self.switch_layout(LayoutMode::Discovery);
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Num3)) {
                self.switch_layout(LayoutMode::Classic);
            }
        }

        self.poll_events();
        let art_anim = self.artwork.poll_uploads(ctx);
        ui_desktop::render_desktop_shell(self, ctx);

        let (playing, _, _) = self.playback_progress();
        if art_anim {
            ctx.request_repaint();
        } else if playing || self.loading_busy {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

impl eframe::App for NativeMusicPlayerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render_ui(ctx);
    }
}

fn spawn_audio_worker(
    rx: mpsc::Receiver<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    stop_flag: Arc<AtomicBool>,
) {
    let _ = std::thread::Builder::new()
        .name("nmp-desktop-audio".to_string())
        .spawn(move || {
            let output = DesktopAudioOutput::default_for_desktop();
            let mut engine = AudioEngine::new(output);
            let mut mode = AudioMode::Idle;
            let mut local_playing = false;
            let mut stream_playing = false;
            let mut stream_queue: VecDeque<(AudioFormat, Vec<f32>)> = VecDeque::new();
            let mut stream_eq = TenBandEq::new(48_000);
            let mut stream_eq_enabled = false;
            let mut stream_vol = 0.85_f32;
            let mut stream_pos_ms: u64 = 0;

            while !stop_flag.load(Ordering::Relaxed) {
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        AudioCmd::LoadFile {
                            path,
                            policy,
                            eq_enabled,
                            eq_gains,
                            volume,
                        } => {
                            stream_queue.clear();
                            stream_playing = false;
                            if engine.load_file(&path, policy).is_ok() {
                                engine.set_volume(volume);
                                let _ = engine.set_eq_enabled(eq_enabled);
                                for (i, g) in eq_gains.iter().enumerate() {
                                    let _ = engine.eq_mut().set_band_gain(i, *g);
                                }
                                local_playing = true;
                                mode = AudioMode::LocalEngine;
                            }
                        }
                        AudioCmd::StartStream {
                            eq_enabled,
                            eq_gains,
                            volume,
                        } => {
                            let _ = engine.unload();
                            local_playing = false;
                            stream_queue.clear();
                            stream_eq_enabled = eq_enabled;
                            stream_vol = volume;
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
                        AudioCmd::SetVolume(v) => {
                            stream_vol = v;
                            engine.set_volume(v);
                        }
                        AudioCmd::SetEq { enabled, gains } => {
                            stream_eq_enabled = enabled;
                            let _ = engine.set_eq_enabled(enabled);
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
                                if (stream_vol - 1.0).abs() > 0.001 {
                                    for s in &mut samples {
                                        *s *= stream_vol;
                                    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_renders_welcome_and_all_three_authentic_looks_cleanly() {
        let storage = Storage::open_in_memory().expect("in-memory sqlite");
        let mut app = NativeMusicPlayerApp::new_headless(storage, None, None);
        let ctx = egui::Context::default();
        install_mobile_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        };

        // Welcome renders cleanly
        app.dismiss_welcome = false;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));

        // All 3 authentic desktop looks + search + library + modals + now playing
        app.dismiss_welcome = true;
        app.active_title = Some("Nightcall".to_string());
        app.active_subtitle = Some("Kavinsky".to_string());

        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            app.switch_layout(layout);
            for tab in [DesktopNavTab::Home, DesktopNavTab::Search, DesktopNavTab::Library] {
                app.nav_tab = tab;
                let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            }
            app.profile_modal_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.profile_modal_open = false;

            app.now_playing_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.eq_modal_open = true;
            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
            app.eq_modal_open = false;
            app.now_playing_open = false;
        }
    }
}
