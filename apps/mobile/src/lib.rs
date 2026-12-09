//! ZeroLog Music v0.2.1 — Compliance-Hardened Pure-Rust Android 16 Mobile App.
//!
//! - Compile-time Edition Isolation (`edition-core`, `edition-youtube-proposal`,
//!   `spotify-standalone` / `edition-spotify-proposal`, `multi-service`).
//! - Zero embedded WebView auth, zero cookie harvesting, zero plaintext token storage
//!   (Android Keystore AES-256-GCM only + automatic legacy v0.2.0 `mobile_prefs.json` secret scrub).
//! - Strict per-provider workspace, search, cover-cache, and queue separation (`ActiveWorkspace`).
//! - Backend-enforced `PlaybackDomain` capability gating.
//! - Council Concept A ("ZeroLog Swiss Console") Dark / Light / High-Contrast tokens,
//!   4-inset safe areas, 100k virtualization, zero per-frame clones, and true 0-wakeup idle (`RepaintPolicy`).

// ============================================================================
// Compile-Time Mutual-Exclusion Guards (Auditable Edition Isolation)
// ============================================================================

#[cfg(all(
    feature = "edition-core",
    any(
        feature = "multi-service",
        feature = "edition-youtube-proposal",
        feature = "spotify-standalone",
        feature = "edition-spotify-proposal",
        feature = "spotify-approved-combined",
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live",
    )
))]
compile_error!(
    "Edition isolation violation: `edition-core` prohibits all commercial providers and other edition features. Build with `--no-default-features --features edition-core`."
);

#[cfg(all(
    any(feature = "spotify-standalone", feature = "edition-spotify-proposal"),
    any(
        feature = "edition-youtube-proposal",
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "multi-service",
    )
))]
compile_error!(
    "Spotify Policy III.5/III.11 prohibits combining `spotify-standalone` (`edition-spotify-proposal`) with YouTube or `multi-service`. Build either with default `multi-service` or `--no-default-features --features spotify-standalone,cpal-output`."
);

#[cfg(all(
    feature = "edition-youtube-proposal",
    any(
        feature = "spotify-standalone",
        feature = "edition-spotify-proposal",
        feature = "multi-service",
        feature = "spotify-approved-combined",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live",
    )
))]
compile_error!(
    "Edition isolation violation: `edition-youtube-proposal` prohibits any Spotify feature or multi-service edition. Build with `--no-default-features --features edition-youtube-proposal`."
);

#[cfg(all(
    feature = "provider-spotify-live",
    any(feature = "provider-youtube", feature = "multi-service"),
    not(feature = "spotify-approved-combined")
))]
compile_error!(
    "Spotify Policy III.5/III.11 prohibits combined multi-service distribution with Spotify live API without written approval (`spotify-approved-combined`)."
);

pub mod artwork;
pub mod connectors;
pub mod offline_ui;
pub mod theme;
pub mod transfer_ui;
pub mod ui_looks;
pub mod widgets;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[cfg(feature = "provider-youtube")]
use eframe::egui::Rect;
use eframe::egui::{self, Color32};
use futures::StreamExt;
use music_power::{
    EvictionAction, LocalPerfHud, LocalPerfHudSnapshot, MemoryPressureLevel, MemoryPressureMonitor,
    PerformanceProfile, ProcessMemorySample, ResourceBudget, SystemCapabilities,
};
use nmp_audio::{
    AudioEngine, AudioFormat, AudioOutputBackend, NullAudioOutput, PlaybackPolicyContext,
    TenBandEq, EQ_BAND_COUNT,
};
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use nmp_auth::{PkceChallenge, SecretString};
use nmp_core::{
    validate_remote_audio_url, AccountId, ArtworkRef, LayoutMode, PlaybackBackend, PlayerActor,
    Playlist, PolicyGate, ProviderId, RepeatMode, Track, TrackRef,
};
use nmp_gpu::{RepaintDecision, RepaintPolicy};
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
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use crate::connectors::ConnectionState;
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
use crate::connectors::SPOTIFY_LIVE_API_ENABLED;
#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
use crate::connectors::{
    validate_oauth_callback_strict, ConnectorError, OAuthCallbackResult, MOBILE_OAUTH_REDIRECT_URI,
    OAUTH_PENDING_TTL,
};
use crate::connectors::{ActiveWorkspace, PlaybackDomain};
use crate::theme::{apply_mobile_visuals, clamp_font_scale, install_mobile_fonts, MobileThemeMode};

/// Optional compile-time public OAuth 2.0 PKCE client IDs (never client secrets!).
#[cfg(feature = "provider-spotify-live")]
const COMPILED_SPOTIFY_CLIENT_ID: Option<&str> = option_env!("NMP_SPOTIFY_CLIENT_ID");
#[cfg(feature = "provider-youtube")]
const COMPILED_YOUTUBE_CLIENT_ID: Option<&str> = option_env!("NMP_YOUTUBE_CLIENT_ID");

#[cfg(feature = "provider-spotify-live")]
const SECURE_KEY_SPOTIFY_TOKEN: &str = "spotify_oauth_token";
#[cfg(feature = "provider-youtube")]
const SECURE_KEY_YOUTUBE_TOKEN: &str = "youtube_oauth_token";
#[cfg(feature = "provider-youtube")]
const SECURE_KEY_YOUTUBE_CLIENT_ID: &str = "dev_youtube_oauth_client_id";
#[cfg(feature = "provider-spotify-live")]
const SECURE_KEY_SPOTIFY_CLIENT_ID: &str = "dev_spotify_oauth_client_id";

/// Maximum tracks copied into an active playback queue window when starting playback from a 100k catalog.
const MAX_PLAYBACK_QUEUE_WINDOW: usize = 250;

/// Detects legacy v0.2.0 plaintext secret keys in `mobile_prefs.json` for immediate startup scrub
/// without embedding any commercial provider brand names in isolated edition binaries.
fn is_legacy_secret_pref_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("client_id")
        || lower.contains("cookie")
        || lower.contains("secret")
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SafeInsets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Default for SafeInsets {
    fn default() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        }
    }
}

impl SafeInsets {
    /// Sanitizes raw platform insets without destructive hardcoded minimum/maximum clamps
    /// (preserves true 0 dp edges in landscape and > 56 dp camera-cutout/foldable insets).
    pub fn sanitized(self) -> Self {
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 128.0)
            } else {
                0.0
            }
        };
        Self {
            left: clean(self.left),
            top: clean(self.top),
            right: clean(self.right),
            bottom: clean(self.bottom),
        }
    }
}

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

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum LocalLibraryView {
    #[default]
    Tracks,
    Albums,
}

#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum CloudLibraryView {
    #[default]
    Playlists,
    Tracks,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum NowPlayingTab {
    #[default]
    Player,
    UpNext,
}

#[derive(Clone, Debug)]
pub struct ShortcutTile {
    pub title: String,
    pub cover_url: Option<String>,
    pub provider: ProviderId,
    pub is_liked_tile: bool,
    pub playlist_id: Option<String>,
    pub playlist_index: Option<usize>,
    pub workspace_track_index: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct LocalAlbumSummary {
    pub title: String,
    pub artist: String,
    pub track_indices: Vec<usize>,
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

pub fn track_artwork_url(track: &Track) -> Option<&str> {
    match &track.artwork {
        ArtworkRef::RemoteHttps(u) if u.starts_with("https://") => Some(u.as_str()),
        _ => None,
    }
}

// ============================================================================
// Android 16 JNI Bridge (4-Inset Safe Areas + fontScale + Keystore + Visible YT Player)
// ============================================================================

#[cfg(target_os = "android")]
mod android_bridge {
    use parking_lot::Mutex;

    use crate::SafeInsets;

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
            let res: jni::errors::Result<Option<R>> = env.with_local_frame(16, |env| {
                let out = f(env, &act);
                let _ = env.exception_clear();
                Ok(out)
            });
            std::mem::forget(act);
            res.ok().flatten()
        }))
        .ok()
        .flatten()
    }

    fn call_optional_float(
        env: &mut jni::JNIEnv<'_>,
        act: &jni::objects::JObject<'_>,
        method: &str,
    ) -> Option<f32> {
        let out = env
            .call_method(act, method, "()F", &[])
            .ok()
            .and_then(|v| v.f().ok())
            .filter(|v| v.is_finite());
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        out
    }

    fn read_root_window_insets_4(
        env: &mut jni::JNIEnv<'_>,
        act: &jni::objects::JObject<'_>,
        density: f32,
    ) -> Option<SafeInsets> {
        if density <= 0.5 || !density.is_finite() {
            return None;
        }
        let win = env
            .call_method(act, "getWindow", "()Landroid/view/Window;", &[])
            .ok()
            .and_then(|v| v.l().ok())?;
        if win.is_null() {
            return None;
        }
        let decor = env
            .call_method(&win, "getDecorView", "()Landroid/view/View;", &[])
            .ok()
            .and_then(|v| v.l().ok())?;
        if decor.is_null() {
            return None;
        }
        let root_insets = env
            .call_method(
                &decor,
                "getRootWindowInsets",
                "()Landroid/view/WindowInsets;",
                &[],
            )
            .ok()
            .and_then(|v| v.l().ok())?;
        if root_insets.is_null() {
            return None;
        }

        // Android API 30+: WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
        let type_cls = env.find_class("android/view/WindowInsets$Type").ok()?;
        let sys_bars = env
            .call_static_method(&type_cls, "systemBars", "()I", &[])
            .ok()
            .and_then(|v| v.i().ok())?;
        let cutout = env
            .call_static_method(&type_cls, "displayCutout", "()I", &[])
            .ok()
            .and_then(|v| v.i().ok())?;
        let mask = sys_bars | cutout;

        let g_insets = env
            .call_method(
                &root_insets,
                "getInsets",
                "(I)Landroid/graphics/Insets;",
                &[jni::objects::JValue::Int(mask)],
            )
            .ok()
            .and_then(|v| v.l().ok())?;
        if g_insets.is_null() {
            return None;
        }

        let left = env.get_field(&g_insets, "left", "I").ok()?.i().ok()? as f32 / density;
        let top = env.get_field(&g_insets, "top", "I").ok()?.i().ok()? as f32 / density;
        let right = env.get_field(&g_insets, "right", "I").ok()?.i().ok()? as f32 / density;
        let bottom = env.get_field(&g_insets, "bottom", "I").ok()?.i().ok()? as f32 / density;
        Some(
            SafeInsets {
                left,
                top,
                right,
                bottom,
            }
            .sanitized(),
        )
    }

    fn read_system_font_scale(
        env: &mut jni::JNIEnv<'_>,
        act: &jni::objects::JObject<'_>,
    ) -> Option<f32> {
        let res = env
            .call_method(
                act,
                "getResources",
                "()Landroid/content/res/Resources;",
                &[],
            )
            .ok()
            .and_then(|v| v.l().ok())?;
        if res.is_null() {
            return None;
        }
        let cfg = env
            .call_method(
                &res,
                "getConfiguration",
                "()Landroid/content/res/Configuration;",
                &[],
            )
            .ok()
            .and_then(|v| v.l().ok())?;
        if cfg.is_null() {
            return None;
        }
        let scale = env.get_field(&cfg, "fontScale", "F").ok()?.f().ok()?;
        if scale.is_finite() && scale > 0.2 {
            Some(scale)
        } else {
            None
        }
    }

    /// Reads 4-side safe-area insets `(left, top, right, bottom)`, display density, and system `fontScale`.
    /// Catches and clears all JNI exceptions gracefully if optional methods or API 30+ classes are absent.
    pub fn get_display_metrics() -> (SafeInsets, f32, f32) {
        with_activity(|env, act| {
            let density = call_optional_float(env, act, "getDensityInstance")
                .filter(|d| *d > 0.5)
                .unwrap_or(3.0);

            let opt_left = call_optional_float(env, act, "getLeftInsetDpInstance");
            let opt_top = call_optional_float(env, act, "getTopInsetDpInstance");
            let opt_right = call_optional_float(env, act, "getRightInsetDpInstance");
            let opt_bottom = call_optional_float(env, act, "getBottomInsetDpInstance");

            let insets = if let (Some(left), Some(top), Some(right), Some(bottom)) =
                (opt_left, opt_top, opt_right, opt_bottom)
            {
                SafeInsets {
                    left,
                    top,
                    right,
                    bottom,
                }
                .sanitized()
            } else if let Some(sdk_insets) = read_root_window_insets_4(env, act, density) {
                sdk_insets
            } else {
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                SafeInsets {
                    left: opt_left.unwrap_or(0.0),
                    top: opt_top.unwrap_or(28.0),
                    right: opt_right.unwrap_or(0.0),
                    bottom: opt_bottom.unwrap_or(16.0),
                }
                .sanitized()
            };

            let font_scale = call_optional_float(env, act, "getFontScaleInstance")
                .or_else(|| {
                    let s = read_system_font_scale(env, act);
                    if env.exception_check().unwrap_or(false) {
                        let _ = env.exception_clear();
                    }
                    s
                })
                .unwrap_or(1.0);

            Some((insets, density, font_scale))
        })
        .unwrap_or((
            SafeInsets {
                left: 0.0,
                top: 28.0,
                right: 0.0,
                bottom: 16.0,
            },
            3.0,
            1.0,
        ))
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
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

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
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
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        })
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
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

    #[cfg(feature = "provider-youtube")]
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

    #[cfg(feature = "provider-youtube")]
    pub fn yt_prewarm_player() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "ytPrewarmPlayerInstance", "()V", &[]);
            Some(())
        });
    }

    #[cfg(feature = "provider-youtube")]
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

    #[cfg(feature = "provider-youtube")]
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

    #[cfg(feature = "provider-youtube")]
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

    #[cfg(feature = "provider-youtube")]
    pub fn yt_stop() {
        with_activity(|env, act| {
            let _ = env.call_method(act, "ytStopInstance", "()V", &[]);
            Some(())
        });
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_player_state_json() -> Option<String> {
        with_activity(|env, act| {
            let obj = env
                .call_method(
                    act,
                    "getYtPlayerStateJsonInstance",
                    "()Ljava/lang/String;",
                    &[],
                )
                .ok()?
                .l()
                .ok()?;
            if obj.is_null() {
                return None;
            }
            let jstr = jni::objects::JString::from(obj);
            let s: String = env.get_string(&jstr).ok()?.into();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        })
    }

    #[cfg(feature = "provider-youtube")]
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

    pub fn sync_media_background_service(active: bool, title: &str, artist: &str, playing: bool) {
        with_activity(|env, act| {
            let jtitle = env.new_string(title).ok()?;
            let jartist = env.new_string(artist).ok()?;
            let _ = env.call_method(
                act,
                "syncMediaBackgroundServiceInstance",
                "(ZLjava/lang/String;Ljava/lang/String;Z)V",
                &[
                    jni::objects::JValue::Bool(if active { 1 } else { 0 }),
                    jni::objects::JValue::Object(&jtitle),
                    jni::objects::JValue::Object(&jartist),
                    jni::objects::JValue::Bool(if playing { 1 } else { 0 }),
                ],
            );
            Some(())
        });
    }

    pub fn poll_media_command() -> Option<String> {
        with_activity(|env, act| {
            let obj = env
                .call_method(
                    act,
                    "pollMediaCommandInstance",
                    "()Ljava/lang/String;",
                    &[],
                )
                .ok()?
                .l()
                .ok()?;
            if obj.is_null() {
                return None;
            }
            let jstr = jni::objects::JString::from(obj);
            let s: String = env.get_string(&jstr).ok()?.into();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        })
    }

    pub fn open_transfer_import_picker() -> bool {
        with_activity(|env, act| {
            env.call_method(act, "openTransferImportPicker", "()V", &[])
                .ok()?;
            Some(true)
        })
        .unwrap_or(false)
    }

    pub fn open_transfer_export_saver(
        staged_path: &str,
        suggested_filename: &str,
        mime_type: &str,
    ) -> bool {
        with_activity(|env, act| {
            let jpath = env.new_string(staged_path).ok()?;
            let jname = env.new_string(suggested_filename).ok()?;
            let jmime = env.new_string(mime_type).ok()?;
            env.call_method(
                act,
                "openTransferExportSaver",
                "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
                &[
                    jni::objects::JValue::Object(&jpath),
                    jni::objects::JValue::Object(&jname),
                    jni::objects::JValue::Object(&jmime),
                ],
            )
            .ok()?;
            Some(true)
        })
        .unwrap_or(false)
    }

    fn call_optional_string(
        env: &mut jni::JNIEnv<'_>,
        act: &jni::objects::JObject<'_>,
        method: &str,
    ) -> Option<String> {
        let obj = env
            .call_method(act, method, "()Ljava/lang/String;", &[])
            .ok()?
            .l()
            .ok()?;
        if obj.is_null() {
            return None;
        }
        let jstr = jni::objects::JString::from(obj);
        let s: String = env.get_string(&jstr).ok()?.into();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    pub fn consume_picked_import_path() -> Option<String> {
        with_activity(|env, act| call_optional_string(env, act, "consumePickedImportPath"))
    }

    pub fn consume_transfer_error() -> Option<String> {
        with_activity(|env, act| call_optional_string(env, act, "consumeTransferError"))
    }

    pub fn consume_export_result() -> Option<String> {
        with_activity(|env, act| call_optional_string(env, act, "consumeExportResult"))
    }

    pub struct BgAudioControl {
        pub audio_tx: std::sync::mpsc::Sender<crate::AudioCmd>,
        pub telemetry: std::sync::Arc<parking_lot::Mutex<crate::AudioTelemetry>>,
        pub stream_gen: std::sync::Arc<std::sync::atomic::AtomicU64>,
        pub bg_allowed: std::sync::Arc<std::sync::atomic::AtomicBool>,
        pub bg_stop_requested: std::sync::Arc<std::sync::atomic::AtomicBool>,
        pub repaint_ctx: std::sync::Arc<parking_lot::Mutex<Option<eframe::egui::Context>>>,
    }

    static BG_AUDIO_CTL: Mutex<Option<BgAudioControl>> = Mutex::new(None);

    pub fn register_bg_audio_control(ctl: BgAudioControl) {
        *BG_AUDIO_CTL.lock() = Some(ctl);
    }

    pub fn clear_bg_audio_control() {
        *BG_AUDIO_CTL.lock() = None;
    }

    #[no_mangle]
    pub extern "system" fn Java_ch_zerolog_musicplayer_MainActivity_nativeDispatchMediaCommand(
        mut env: jni::JNIEnv<'_>,
        _class: jni::objects::JClass<'_>,
        cmd: jni::objects::JString<'_>,
    ) -> jni::sys::jint {
        const MEDIA_CMD_QUEUED: jni::sys::jint = -1;
        const MEDIA_CMD_PAUSED: jni::sys::jint = 0;
        const MEDIA_CMD_PLAYING: jni::sys::jint = 1;
        const MEDIA_CMD_STOPPED: jni::sys::jint = 2;

        let Ok(cmd_str) = env.get_string(&cmd) else {
            return MEDIA_CMD_QUEUED;
        };
        let cmd_s: String = cmd_str.into();
        let guard = BG_AUDIO_CTL.lock();
        let Some(ctl) = guard.as_ref() else {
            return MEDIA_CMD_QUEUED;
        };
        // HARD COMPLIANCE GUARD: Background media notification controls ONLY drive Local/Radio/Self-Hosted audio!
        if !ctl.bg_allowed.load(std::sync::atomic::Ordering::Acquire) {
            return MEDIA_CMD_STOPPED;
        }
        let outcome = match cmd_s.as_str() {
            "play" => {
                let _ = ctl.audio_tx.send(crate::AudioCmd::SetPlaying(true));
                MEDIA_CMD_PLAYING
            }
            "pause" => {
                let _ = ctl.audio_tx.send(crate::AudioCmd::SetPlaying(false));
                MEDIA_CMD_PAUSED
            }
            "play_pause" => {
                let next_playing = !ctl.telemetry.lock().playing;
                let _ = ctl.audio_tx.send(crate::AudioCmd::SetPlaying(next_playing));
                if next_playing {
                    MEDIA_CMD_PLAYING
                } else {
                    MEDIA_CMD_PAUSED
                }
            }
            "stop" => {
                ctl.stream_gen
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let _ = ctl.audio_tx.send(crate::AudioCmd::Stop);
                ctl.bg_stop_requested
                    .store(true, std::sync::atomic::Ordering::Release);
                MEDIA_CMD_STOPPED
            }
            _ => MEDIA_CMD_QUEUED,
        };
        if let Some(ctx) = ctl.repaint_ctx.lock().as_ref() {
            ctx.request_repaint();
        }
        outcome
    }
}

fn jni_get_display_metrics() -> (SafeInsets, f32, f32) {
    #[cfg(target_os = "android")]
    {
        android_bridge::get_display_metrics()
    }
    #[cfg(not(target_os = "android"))]
    {
        (
            SafeInsets {
                left: 0.0,
                top: 24.0,
                right: 0.0,
                bottom: 16.0,
            },
            3.0,
            1.0,
        )
    }
}

#[cfg(all(
    test,
    not(target_os = "android"),
    any(feature = "provider-youtube", feature = "provider-spotify-live")
))]
thread_local! {
    static TEST_SECURE_STORE: std::cell::RefCell<HashMap<String, String>> =
        std::cell::RefCell::new(HashMap::new());
}

#[cfg(all(test, not(target_os = "android")))]
thread_local! {
    static TEST_LAST_OPENED_URL: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
fn save_secure_token(key: &str, token: &str) -> bool {
    #[cfg(target_os = "android")]
    {
        android_bridge::save_secure_secret(key, token)
    }
    #[cfg(all(test, not(target_os = "android")))]
    {
        TEST_SECURE_STORE.with(|store| {
            store
                .borrow_mut()
                .insert(key.to_string(), token.to_string());
        });
        true
    }
    #[cfg(all(not(test), not(target_os = "android")))]
    {
        let _ = (key, token);
        false
    }
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
fn load_secure_token(key: &str) -> Option<SecretString> {
    #[cfg(target_os = "android")]
    {
        android_bridge::load_secure_secret(key).map(SecretString::new)
    }
    #[cfg(all(test, not(target_os = "android")))]
    {
        TEST_SECURE_STORE.with(|store| store.borrow().get(key).cloned().map(SecretString::new))
    }
    #[cfg(all(not(test), not(target_os = "android")))]
    {
        let _ = key;
        None
    }
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
fn delete_secure_token(key: &str) {
    #[cfg(target_os = "android")]
    android_bridge::delete_secure_secret(key);
    #[cfg(all(test, not(target_os = "android")))]
    {
        TEST_SECURE_STORE.with(|store| {
            store.borrow_mut().remove(key);
        });
    }
    #[cfg(all(not(test), not(target_os = "android")))]
    let _ = key;
}

pub fn open_external_url(url: &str) {
    #[cfg(target_os = "android")]
    android_bridge::open_external_url(url);
    #[cfg(all(test, not(target_os = "android")))]
    {
        TEST_LAST_OPENED_URL.with(|last| {
            *last.borrow_mut() = Some(url.to_string());
        });
    }
    #[cfg(all(not(test), not(target_os = "android")))]
    let _ = url;
}

#[cfg(feature = "provider-youtube")]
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

#[cfg(feature = "provider-youtube")]
fn yt_prewarm_player() {
    #[cfg(target_os = "android")]
    android_bridge::yt_prewarm_player();
}

#[cfg(feature = "provider-youtube")]
fn yt_play_video(video_id: &str) {
    #[cfg(target_os = "android")]
    android_bridge::yt_play_video(video_id);
    #[cfg(not(target_os = "android"))]
    let _ = video_id;
}

#[cfg(feature = "provider-youtube")]
fn yt_set_playing(playing: bool) {
    #[cfg(target_os = "android")]
    android_bridge::yt_set_playing(playing);
    #[cfg(not(target_os = "android"))]
    let _ = playing;
}

#[cfg(feature = "provider-youtube")]
fn yt_seek_ms(pos_ms: u64) {
    #[cfg(target_os = "android")]
    android_bridge::yt_seek_ms(pos_ms);
    #[cfg(not(target_os = "android"))]
    let _ = pos_ms;
}

#[cfg(feature = "provider-youtube")]
fn yt_stop() {
    #[cfg(target_os = "android")]
    android_bridge::yt_stop();
}

#[cfg(feature = "provider-youtube")]
fn yt_player_state_json() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_bridge::yt_player_state_json()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

#[cfg(feature = "provider-youtube")]
fn yt_set_video_box(visible: bool, left: i32, top: i32, w: i32, h: i32) {
    #[cfg(target_os = "android")]
    android_bridge::yt_set_video_box(visible, left, top, w, h);
    #[cfg(not(target_os = "android"))]
    let _ = (visible, left, top, w, h);
}

fn sync_media_background_service(active: bool, title: &str, artist: &str, playing: bool) {
    #[cfg(target_os = "android")]
    android_bridge::sync_media_background_service(active, title, artist, playing);
    #[cfg(not(target_os = "android"))]
    let _ = (active, title, artist, playing);
}

fn poll_media_command() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_bridge::poll_media_command()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub(crate) fn saf_open_import_picker() -> bool {
    #[cfg(target_os = "android")]
    {
        android_bridge::open_transfer_import_picker()
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

pub(crate) fn saf_open_export_saver(
    staged_path: &Path,
    suggested_filename: &str,
    mime_type: &str,
) -> bool {
    #[cfg(target_os = "android")]
    {
        let path_str = staged_path.to_string_lossy();
        android_bridge::open_transfer_export_saver(&path_str, suggested_filename, mime_type)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (staged_path, suggested_filename, mime_type);
        false
    }
}

pub(crate) fn saf_consume_picked_import_path() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_bridge::consume_picked_import_path()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub(crate) fn saf_consume_transfer_error() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_bridge::consume_transfer_error()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

pub(crate) fn saf_consume_export_result() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        android_bridge::consume_export_result()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// Detects host hardware capabilities using `music-power` (with `/proc/meminfo` support on Android).
fn detect_mobile_system_capabilities() -> SystemCapabilities {
    #[cfg(target_os = "android")]
    {
        let base = SystemCapabilities::detect();
        if let Ok(raw) = std::fs::read_to_string("/proc/meminfo") {
            if let Some((total_mib, avail_mib)) = music_power::parse_proc_meminfo(&raw) {
                return SystemCapabilities::new(
                    total_mib,
                    avail_mib,
                    base.logical_cpu_cores,
                    music_power::PowerSource::Battery,
                );
            }
        }
        SystemCapabilities::new(
            base.total_ram_mib,
            base.available_ram_mib,
            base.logical_cpu_cores,
            music_power::PowerSource::Battery,
        )
    }
    #[cfg(not(target_os = "android"))]
    {
        SystemCapabilities::detect()
    }
}

/// Reads current process `VmRSS` / `VmHWM` from `/proc/self/status` and `MemAvailable` from
/// `/proc/meminfo` on both Linux and Android (100% local, zero telemetry).
fn read_mobile_process_memory_sample() -> ProcessMemorySample {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        let (rss_kib, hwm_kib) = std::fs::read_to_string("/proc/self/status")
            .map(|raw| music_power::parse_proc_self_status(&raw))
            .unwrap_or((0, 0));
        let system_available_mib = std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|raw| music_power::parse_proc_meminfo(&raw))
            .map(|(_, avail)| avail);
        ProcessMemorySample {
            rss_kib,
            hwm_kib,
            system_available_mib,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        ProcessMemorySample::read_current()
    }
}

// ============================================================================
// Audio Engine Worker (Strictly Local & Public Non-DRM Radio Only — 0-Wakeup Idle)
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

pub(crate) enum AudioCmd {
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

pub(crate) struct AudioTelemetry {
    pub(crate) playing: bool,
    pub(crate) position_ms: u64,
    pub(crate) duration_ms: u64,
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
// Non-Secret Preferences ONLY (Automatic v0.2.0 Legacy Secret Scrub on Load)
// ============================================================================

fn default_user_font_scale() -> f32 {
    1.0
}

fn deserialize_workspace_lossy<'de, D>(deserializer: D) -> Result<ActiveWorkspace, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
    Ok(serde_json::from_value(val).unwrap_or(ActiveWorkspace::LocalAndRadio))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct MobilePrefs {
    #[serde(default)]
    layout: LayoutMode,
    #[serde(default, deserialize_with = "deserialize_workspace_lossy")]
    workspace: ActiveWorkspace,
    #[serde(default)]
    theme_mode: MobileThemeMode,
    #[serde(default = "default_user_font_scale")]
    font_scale: f32,
    #[serde(default)]
    reduced_motion: bool,
    #[serde(default)]
    dismiss_welcome: bool,
    #[serde(default)]
    disclosure_seen: bool,
    #[serde(default)]
    performance_profile: PerformanceProfile,
    #[serde(default)]
    perf_hud_enabled: bool,
}

impl Default for MobilePrefs {
    fn default() -> Self {
        Self {
            layout: LayoutMode::Library,
            workspace: ActiveWorkspace::LocalAndRadio,
            theme_mode: MobileThemeMode::Dark,
            font_scale: 1.0,
            reduced_motion: false,
            dismiss_welcome: false,
            disclosure_seen: false,
            performance_profile: PerformanceProfile::Automatic,
            perf_hud_enabled: false,
        }
    }
}

fn load_prefs(data_dir: Option<&Path>) -> MobilePrefs {
    let Some(dir) = data_dir else {
        return MobilePrefs::default();
    };
    // Purge legacy v0.2.0 plaintext session files (`*_session.json`) if present on upgrade
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.ends_with("_session.json"))
            {
                let _ = std::fs::remove_file(p);
            }
        }
    }

    let prefs_path = dir.join("mobile_prefs.json");
    let Ok(raw) = std::fs::read_to_string(&prefs_path) else {
        return MobilePrefs::default();
    };

    let mut had_legacy_secrets = false;
    let parsed = match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(val) => {
            if let Some(obj) = val.as_object() {
                had_legacy_secrets = obj.keys().any(|k| is_legacy_secret_pref_key(k));
            }
            serde_json::from_value::<MobilePrefs>(val).unwrap_or_default()
        }
        Err(_) => MobilePrefs::default(),
    };

    let mut clean = parsed;
    clean.font_scale = clamp_font_scale(clean.font_scale);

    // Immediately scrub legacy v0.2.0 plaintext secret keys from disk on first startup load!
    if had_legacy_secrets {
        save_prefs(Some(dir), &clean);
    }

    clean
}

fn save_prefs(data_dir: Option<&Path>, prefs: &MobilePrefs) {
    let Some(dir) = data_dir else {
        return;
    };
    let _ = std::fs::create_dir_all(dir);
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let tmp = dir.join("mobile_prefs.json.tmp");
        let dst = dir.join("mobile_prefs.json");
        if std::fs::write(&tmp, &json).is_ok() && std::fs::rename(&tmp, &dst).is_ok() {
            return;
        }
        let _ = std::fs::write(&dst, json);
        let _ = std::fs::remove_file(&tmp);
    }
}

enum AsyncEvent {
    Snackbar(String),
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    SessionExpired {
        provider: ProviderId,
        message: String,
    },
    #[cfg(feature = "provider-youtube")]
    YouTubeLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    #[cfg(feature = "provider-spotify-live")]
    SpotifyLibraryLoaded {
        playlists: Vec<Playlist>,
        covers: Vec<(String, String)>,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    PlaylistTracksLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    SearchResultsLoaded {
        workspace: ActiveWorkspace,
        tracks: Vec<Track>,
    },
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    OAuthTokenReady {
        provider: ProviderId,
        access_token: SecretString,
    },
}

fn send_async_event(
    tx: &mpsc::Sender<AsyncEvent>,
    repaint_ctx: &Option<egui::Context>,
    event: AsyncEvent,
) {
    let _ = tx.send(event);
    if let Some(ctx) = repaint_ctx {
        ctx.request_repaint();
    }
}

#[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
#[derive(Clone)]
struct PendingOAuth {
    provider: ProviderId,
    client_id: String,
    token_url: String,
    redirect_uri: String,
    pkce: PkceChallenge,
    created_at: Instant,
}

/// Computes the Google Android reverse-client-ID redirect URI (`com.googleusercontent.apps.<id>:/oauth2redirect`)
/// for Google Android OAuth 2.0 PKCE clients, falling back to `MOBILE_OAUTH_REDIRECT_URI` for other IDs.
#[cfg(feature = "provider-youtube")]
pub fn google_android_redirect_uri(client_id: &str) -> String {
    let trimmed = client_id.trim();
    if let Some(prefix) = trimmed.strip_suffix(".apps.googleusercontent.com") {
        if !prefix.is_empty()
            && prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return format!("com.googleusercontent.apps.{prefix}:/oauth2redirect");
        }
    }
    MOBILE_OAUTH_REDIRECT_URI.to_string()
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

#[cfg(feature = "provider-youtube")]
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
    pub theme_mode: MobileThemeMode,
    pub user_font_scale: f32,
    pub system_font_scale: f32,
    pub reduced_motion: bool,
    pub workspace: ActiveWorkspace,
    pub nav_tab: MobileNavTab,
    pub classic_sub_tab: ClassicSubTab,
    pub local_library_view: LocalLibraryView,
    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    pub cloud_library_view: CloudLibraryView,
    pub now_playing_tab: NowPlayingTab,
    pub open_local_album: Option<String>,

    pub profile_sheet_open: bool,
    pub settings_sheet_open: bool,
    pub privacy_sheet_open: bool,
    pub eq_sheet_open: bool,
    pub transfer_sheet_open: bool,
    pub offline_sheet_open: bool,
    pub now_playing_open: bool,
    /// Strictly lazily initialized on first open (`None` at cold start -> 0 ms boot delta!).
    pub transfer_ui: Option<Box<transfer_ui::MobileTransferState>>,
    /// Strictly lazily initialized on first open (`None` at cold start -> 0 ms boot delta!).
    pub offline_ui: Option<Box<offline_ui::MobileOfflineState>>,
    /// Adaptive `music-power` profile (`Automatic` default; never auto-picks Extreme on battery).
    pub performance_profile: PerformanceProfile,
    pub system_capabilities: SystemCapabilities,
    pub resource_budget: ResourceBudget,
    pub memory_pressure: MemoryPressureMonitor,
    /// Strictly local opt-in Perf HUD (`false` by default; 0 telemetry egress).
    pub perf_hud: LocalPerfHud,
    pub last_rss_mib: f64,
    last_mem_eval_at: Option<Instant>,
    pub dismiss_welcome: bool,
    pub disclosure_seen: bool,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub oauth_setup_highlight: bool,
    #[cfg(feature = "provider-youtube")]
    pub youtube_client_id_input: String,
    #[cfg(feature = "provider-spotify-live")]
    pub spotify_client_id_input: String,
    pub open_playlist_index: Option<usize>,
    pub active_playlist_tracks: Vec<Track>,

    pub search_query: String,
    pub local_search_results: Vec<Track>,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_search_results: Vec<Track>,
    #[cfg(feature = "provider-youtube")]
    pub youtube_search_results: Vec<Track>,
    cached_search_key: (ActiveWorkspace, String, usize, u64),
    cached_search_indices: Vec<usize>,
    catalog_version: u64,

    // Strictly separated per-provider data namespaces (zero cross-provider mixing)
    pub local_tracks: Vec<Track>,
    pub(crate) local_albums_cache: Vec<LocalAlbumSummary>,
    local_albums_cache_key: (usize, u64),
    #[cfg(feature = "provider-youtube")]
    pub youtube_state: ConnectionState,
    #[cfg(feature = "provider-youtube")]
    pub yt_playlists: Vec<Playlist>,
    #[cfg(feature = "provider-youtube")]
    pub yt_tracks: Vec<Track>,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_state: ConnectionState,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_playlists: Vec<Playlist>,
    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub spotify_tracks: Vec<Track>,
    /// Playlist covers strictly partitioned by `(ProviderId, playlist_id)`.
    pub playlist_covers: HashMap<(ProviderId, String), String>,
    pub stations: Vec<RadioStation>,

    // Active playback metadata + backend domain isolation
    pub active_domain: PlaybackDomain,
    pub active_title: Option<String>,
    pub active_subtitle: Option<String>,
    pub active_artwork_uri: Option<String>,
    pub active_external_url: Option<String>,
    pub active_track_id: Option<String>,
    #[cfg(feature = "provider-youtube")]
    pub active_yt_video_id: Option<String>,
    #[cfg(feature = "provider-youtube")]
    pub yt_playing: bool,
    #[cfg(feature = "provider-youtube")]
    pub yt_pos_ms: u64,
    #[cfg(feature = "provider-youtube")]
    pub yt_dur_ms: u64,
    pub liked_current: bool,

    // Active single-provider queue (never mixes commercial providers!)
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

    pub safe_insets: SafeInsets,
    pub repaint_policy: RepaintPolicy,
    pub last_repaint_decision: RepaintDecision,
    started_at: Instant,
    applied_visuals_key: Option<(LayoutMode, MobileThemeMode, u32)>,
    repaint_ctx: Option<egui::Context>,
    fonts_installed: bool,
    #[cfg(feature = "provider-youtube")]
    last_video_box: (bool, i32, i32, i32, i32),
    last_bridge_poll: Instant,
    mediastore_scan_pending: bool,

    // OS-Keystore-backed tokens kept strictly as SecretString in RAM only
    #[cfg(feature = "provider-spotify-live")]
    spotify_token: Option<SecretString>,
    #[cfg(feature = "provider-youtube")]
    youtube_token: Option<SecretString>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    consumed_oauth_states: HashSet<String>,

    audio_tx: mpsc::Sender<AudioCmd>,
    telemetry: Arc<Mutex<AudioTelemetry>>,
    audio_stop: Arc<AtomicBool>,
    stream_gen: Arc<AtomicU64>,
    async_tx: mpsc::Sender<AsyncEvent>,
    async_rx: mpsc::Receiver<AsyncEvent>,
    data_dir: Option<PathBuf>,
    pub(crate) storage: Option<Storage>,
    local_provider: Arc<LocalProvider>,
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pending_oauth: Option<PendingOAuth>,
    mediastore_mtime: u64,
    // Android foreground MediaPlaybackService state (Local / Radio / Self-Hosted ONLY)
    bg_service_active_intent: bool,
    last_bg_service_state: (bool, String, String, bool),
    bg_allowed_flag: Arc<AtomicBool>,
    bg_stop_requested: Arc<AtomicBool>,
    bg_repaint_ctx: Arc<Mutex<Option<egui::Context>>>,
    #[cfg(feature = "provider-youtube")]
    yt_prewarm_triggered: bool,
}

impl Drop for MobileMusicApp {
    fn drop(&mut self) {
        self.bg_allowed_flag.store(false, Ordering::Release);
        self.audio_stop.store(true, Ordering::Relaxed);
        self.stream_gen.fetch_add(1, Ordering::Relaxed);
        let _ = self.audio_tx.send(AudioCmd::Stop);
        sync_media_background_service(false, "", "", false);
        #[cfg(target_os = "android")]
        android_bridge::clear_bg_audio_control();
        #[cfg(feature = "provider-youtube")]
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

        let (safe_insets, _, system_font_scale) = jni_get_display_metrics();
        #[cfg(feature = "provider-spotify-live")]
        let spotify_token = load_secure_token(SECURE_KEY_SPOTIFY_TOKEN);
        #[cfg(feature = "provider-youtube")]
        let youtube_token = load_secure_token(SECURE_KEY_YOUTUBE_TOKEN);
        #[cfg(feature = "provider-youtube")]
        let youtube_client_id_input = load_secure_token(SECURE_KEY_YOUTUBE_CLIENT_ID)
            .map(|s| s.expose_secret().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                COMPILED_YOUTUBE_CLIENT_ID
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        #[cfg(feature = "provider-spotify-live")]
        let spotify_client_id_input = load_secure_token(SECURE_KEY_SPOTIFY_CLIENT_ID)
            .map(|s| s.expose_secret().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                COMPILED_SPOTIFY_CLIENT_ID
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();

        #[cfg(feature = "provider-spotify-live")]
        let spotify_state = if spotify_token.is_some() {
            ConnectionState::Connected
        } else {
            ConnectionState::Disconnected
        };
        #[cfg(all(feature = "provider-spotify-gated", not(feature = "provider-spotify-live")))]
        let spotify_state = ConnectionState::Unavailable(
            "Spotify-Live-API wartet auf Freigabe (Policy III.5). In Multi-Service-Builds öffnet der Button Spotify direkt im Browser."
                .to_string(),
        );
        #[cfg(feature = "provider-youtube")]
        let youtube_state = if youtube_token.is_some() {
            ConnectionState::Connected
        } else {
            ConnectionState::Disconnected
        };

        let stream_gen = Arc::new(AtomicU64::new(0));
        let bg_allowed_flag = Arc::new(AtomicBool::new(true));
        let bg_stop_requested = Arc::new(AtomicBool::new(false));
        let bg_repaint_ctx = Arc::new(Mutex::new(None));

        let system_capabilities = detect_mobile_system_capabilities();
        let resource_budget = ResourceBudget::compute_with_accessibility(
            prefs.performance_profile,
            &system_capabilities,
            prefs.reduced_motion,
        );
        let memory_pressure =
            MemoryPressureMonitor::new(resource_budget.clone(), &system_capabilities);
        let mut perf_hud = LocalPerfHud::new();
        if prefs.perf_hud_enabled {
            perf_hud.set_enabled(true);
        }
        let playback_tick_ms = resource_budget.render_cadence.progress_tick_ms();

        #[cfg(target_os = "android")]
        android_bridge::register_bg_audio_control(android_bridge::BgAudioControl {
            audio_tx: audio_tx.clone(),
            telemetry: Arc::clone(&telemetry),
            stream_gen: Arc::clone(&stream_gen),
            bg_allowed: Arc::clone(&bg_allowed_flag),
            bg_stop_requested: Arc::clone(&bg_stop_requested),
            repaint_ctx: Arc::clone(&bg_repaint_ctx),
        });

        let mut app = Self {
            layout: prefs.layout,
            theme_mode: prefs.theme_mode,
            user_font_scale: clamp_font_scale(prefs.font_scale),
            system_font_scale: clamp_font_scale(system_font_scale),
            reduced_motion: prefs.reduced_motion,
            workspace: prefs.workspace,
            nav_tab: MobileNavTab::Home,
            classic_sub_tab: ClassicSubTab::Tracks,
            local_library_view: LocalLibraryView::Tracks,
            #[cfg(any(
                feature = "provider-youtube",
                feature = "provider-spotify-gated",
                feature = "provider-spotify-live"
            ))]
            cloud_library_view: CloudLibraryView::Playlists,
            now_playing_tab: NowPlayingTab::Player,
            open_local_album: None,
            profile_sheet_open: false,
            settings_sheet_open: false,
            privacy_sheet_open: false,
            eq_sheet_open: false,
            transfer_sheet_open: false,
            offline_sheet_open: false,
            now_playing_open: false,
            transfer_ui: None,
            offline_ui: None,
            performance_profile: prefs.performance_profile,
            system_capabilities,
            resource_budget,
            memory_pressure,
            perf_hud,
            last_rss_mib: 0.0,
            last_mem_eval_at: None,
            dismiss_welcome: prefs.dismiss_welcome,
            disclosure_seen: prefs.disclosure_seen,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            oauth_setup_highlight: false,
            #[cfg(feature = "provider-youtube")]
            youtube_client_id_input,
            #[cfg(feature = "provider-spotify-live")]
            spotify_client_id_input,
            open_playlist_index: None,
            active_playlist_tracks: Vec::new(),
            search_query: String::new(),
            local_search_results: Vec::new(),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_search_results: Vec::new(),
            #[cfg(feature = "provider-youtube")]
            youtube_search_results: Vec::new(),
            cached_search_key: (ActiveWorkspace::LocalAndRadio, String::new(), 0, 0),
            cached_search_indices: Vec::new(),
            catalog_version: 1,
            local_tracks: Vec::new(),
            local_albums_cache: Vec::new(),
            local_albums_cache_key: (0, 0),
            #[cfg(feature = "provider-youtube")]
            youtube_state,
            #[cfg(feature = "provider-youtube")]
            yt_playlists: Vec::new(),
            #[cfg(feature = "provider-youtube")]
            yt_tracks: Vec::new(),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_state,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_playlists: Vec::new(),
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            spotify_tracks: Vec::new(),
            playlist_covers: HashMap::new(),
            stations: default_radio_stations(),
            active_domain: PlaybackDomain::Local,
            active_title: None,
            active_subtitle: None,
            active_artwork_uri: None,
            active_external_url: None,
            active_track_id: None,
            #[cfg(feature = "provider-youtube")]
            active_yt_video_id: None,
            #[cfg(feature = "provider-youtube")]
            yt_playing: false,
            #[cfg(feature = "provider-youtube")]
            yt_pos_ms: 0,
            #[cfg(feature = "provider-youtube")]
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
            safe_insets: safe_insets.sanitized(),
            repaint_policy: RepaintPolicy::with_intervals(playback_tick_ms, 0),
            last_repaint_decision: RepaintDecision::Wait,
            started_at: Instant::now(),
            applied_visuals_key: None,
            repaint_ctx: None,
            fonts_installed: false,
            #[cfg(feature = "provider-youtube")]
            last_video_box: (false, 0, 0, 0, 0),
            last_bridge_poll: Instant::now() - Duration::from_secs(5),
            mediastore_scan_pending: false,
            #[cfg(feature = "provider-spotify-live")]
            spotify_token,
            #[cfg(feature = "provider-youtube")]
            youtube_token,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            consumed_oauth_states: HashSet::new(),
            audio_tx,
            telemetry,
            audio_stop,
            stream_gen,
            async_tx,
            async_rx,
            data_dir,
            storage,
            local_provider,
            #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
            pending_oauth: None,
            mediastore_mtime: 0,
            bg_service_active_intent: false,
            last_bg_service_state: (false, String::new(), String::new(), false),
            bg_allowed_flag,
            bg_stop_requested,
            bg_repaint_ctx,
            #[cfg(feature = "provider-youtube")]
            yt_prewarm_triggered: false,
        };

        app.poll_java_bridge_files();
        app.restore_persisted_local_tracks();
        if app.perf_hud.is_enabled() {
            app.sample_memory_pressure_now();
        }
        #[cfg(feature = "provider-spotify-live")]
        if app.spotify_token.is_some() {
            app.sync_spotify_library();
        }
        #[cfg(feature = "provider-youtube")]
        {
            if app.youtube_token.is_some() {
                app.sync_youtube_library();
            }
            if app.workspace == ActiveWorkspace::YouTube || app.youtube_token.is_some() {
                app.maybe_prewarm_youtube_player();
            }
        }
        app
    }

    /// Effective combined font scale (`user_font_scale * system_font_scale`, clamped safely).
    pub fn effective_font_scale(&self) -> f32 {
        clamp_font_scale(self.user_font_scale * self.system_font_scale)
    }

    pub fn persist_prefs(&self) {
        save_prefs(
            self.data_dir.as_deref(),
            &MobilePrefs {
                layout: self.layout,
                workspace: self.workspace,
                theme_mode: self.theme_mode,
                font_scale: self.user_font_scale,
                reduced_motion: self.reduced_motion,
                dismiss_welcome: self.dismiss_welcome,
                disclosure_seen: self.disclosure_seen,
                performance_profile: self.performance_profile,
                perf_hud_enabled: self.perf_hud.is_enabled(),
            },
        );
    }

    pub fn effective_data_dir(&self) -> PathBuf {
        self.data_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("zerolog-mobile-data"))
    }

    /// Lazily allocates `MobileTransferState` ONLY when the user opens Import / Export (0 ms boot delta!).
    pub fn ensure_transfer_ui(&mut self) -> &mut transfer_ui::MobileTransferState {
        let dir = self.effective_data_dir();
        self.transfer_ui
            .get_or_insert_with(|| Box::new(transfer_ui::MobileTransferState::new(&dir)))
    }

    /// Lazily allocates `MobileOfflineState` ONLY when the user opens Downloads (0 ms boot delta!).
    pub fn ensure_offline_ui(&mut self) -> &mut offline_ui::MobileOfflineState {
        let dir = self.effective_data_dir();
        let profile = self.performance_profile;
        self.offline_ui
            .get_or_insert_with(|| Box::new(offline_ui::MobileOfflineState::new(&dir, profile)))
    }

    pub fn set_performance_profile(&mut self, profile: PerformanceProfile) {
        if self.performance_profile != profile {
            self.performance_profile = profile;
            self.recompute_power_budget();
            self.persist_prefs();
        }
    }

    fn recompute_power_budget(&mut self) {
        self.resource_budget = ResourceBudget::compute_with_accessibility(
            self.performance_profile,
            &self.system_capabilities,
            self.reduced_motion,
        );
        self.memory_pressure
            .update_budget(self.resource_budget.clone(), &self.system_capabilities);
        // Static idle always remains 0-wakeup (`RepaintDecision::Wait` / 0 Hz)!
        self.repaint_policy = RepaintPolicy::with_intervals(
            self.resource_budget.render_cadence.progress_tick_ms(),
            0,
        );
        if let Some(off) = self.offline_ui.as_mut() {
            off.sync_power_profile(self.performance_profile, self.system_capabilities.clone());
        }
    }

    pub fn set_perf_hud_enabled(&mut self, enabled: bool) {
        if self.perf_hud.is_enabled() != enabled {
            self.perf_hud.set_enabled(enabled);
            if enabled {
                self.sample_memory_pressure_now();
            }
            self.persist_prefs();
        }
    }

    pub fn effective_reduced_motion(&self) -> bool {
        self.reduced_motion || !self.resource_budget.animations_allowed
    }

    pub fn perf_hud_snapshot(&self) -> LocalPerfHudSnapshot {
        self.perf_hud.snapshot(
            self.last_rss_mib,
            self.resource_budget.effective_profile,
            self.memory_pressure.current_level(),
        )
    }

    pub fn sample_memory_pressure_now(&mut self) {
        let sample = read_mobile_process_memory_sample();
        let plan = self.memory_pressure.evaluate(sample);
        self.last_rss_mib = plan.sample.rss_mib();
        self.last_mem_eval_at = Some(Instant::now());

        if plan.level >= MemoryPressureLevel::Elevated {
            for action in &plan.actions {
                if let EvictionAction::EvictArtworkGpuLru { target_cap_mib } = action {
                    let cap_bytes = (*target_cap_mib as usize).saturating_mul(1024 * 1024);
                    if self.artwork.current_bytes() > cap_bytes {
                        self.artwork.clear_all();
                    }
                    break;
                }
            }
        }
    }

    fn restore_persisted_local_tracks(&mut self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let Ok(persisted) =
            storage.list_tracks(ProviderId::Local, &AccountId::local_default(), 0, 50_000)
        else {
            return;
        };
        if persisted.is_empty() {
            return;
        }
        let mut existing_ids: HashSet<String> = self
            .local_tracks
            .iter()
            .map(|t| t.id.opaque_id.clone())
            .collect();
        let mut added = false;
        for track in persisted {
            if existing_ids.insert(track.id.opaque_id.clone()) {
                self.local_tracks.push(track);
                added = true;
            }
        }
        if added {
            self.catalog_version = self.catalog_version.saturating_add(1);
        }
    }

    /// Applies imported local tracks cleanly into `self.local_tracks` and persists via `self.storage`.
    pub fn apply_imported_local_tracks(
        &mut self,
        incoming: Vec<Track>,
        replace: bool,
        deduplicate: bool,
    ) -> (usize, usize) {
        let mut combined = if replace {
            Vec::with_capacity(incoming.len())
        } else {
            self.local_tracks.clone()
        };

        let mut seen: HashSet<(String, String)> = if deduplicate {
            combined
                .iter()
                .map(|t| (t.title.to_lowercase(), t.artist.to_lowercase()))
                .collect()
        } else {
            HashSet::new()
        };

        let mut to_persist = Vec::with_capacity(incoming.len());
        let mut applied = 0usize;
        let mut skipped = 0usize;

        for mut track in incoming {
            track.id.provider = ProviderId::Local;
            track.id.account_scope = AccountId::local_default();
            if deduplicate {
                let key = (track.title.to_lowercase(), track.artist.to_lowercase());
                if !seen.insert(key) {
                    skipped += 1;
                    continue;
                }
            }
            to_persist.push(track.clone());
            combined.push(track);
            applied += 1;
        }

        if let Some(storage) = &self.storage {
            if replace {
                let _ = storage.purge_provider_account(ProviderId::Local, &AccountId::local_default());
            }
            for chunk in to_persist.chunks(2_000) {
                let _ = storage.upsert_tracks(chunk);
            }
        }

        self.local_tracks = combined;
        self.catalog_version = self.catalog_version.saturating_add(1);
        (applied, skipped)
    }

    fn poll_saf_transfer_results(&mut self) {
        let should_poll = self.transfer_sheet_open
            || self.transfer_ui.as_ref().is_some_and(|t| t.is_saf_pending());
        if !should_poll {
            return;
        }
        if let Some(path) = saf_consume_picked_import_path() {
            let catalog = self.local_tracks.clone();
            self.ensure_transfer_ui()
                .handle_saf_import_picked(&path, &catalog);
            self.notify("Datei über Android SAF geladen.");
        }
        if let Some(export_res) = saf_consume_export_result() {
            self.ensure_transfer_ui()
                .handle_saf_export_result(&export_res);
            if let Some(name) = export_res.strip_prefix("OK:") {
                self.notify(format!("Export gespeichert: {}", name.trim()));
            }
        }
        if let Some(err) = saf_consume_transfer_error() {
            self.ensure_transfer_ui().handle_saf_transfer_error(&err);
            if err != "CANCELLED" {
                self.notify(err);
            }
        }
    }

    pub fn set_theme_mode(&mut self, mode: MobileThemeMode) {
        if self.theme_mode != mode {
            self.theme_mode = mode;
            self.persist_prefs();
        }
    }

    pub fn set_user_font_scale(&mut self, scale: f32) {
        let clamped = clamp_font_scale(scale);
        if (self.user_font_scale - clamped).abs() > 0.001 {
            self.user_font_scale = clamped;
            self.persist_prefs();
        }
    }

    pub fn set_reduced_motion(&mut self, enabled: bool) {
        if self.reduced_motion != enabled {
            self.reduced_motion = enabled;
            self.recompute_power_budget();
            self.persist_prefs();
        }
    }

    pub fn purge_artwork_cache(&mut self) {
        self.artwork.clear_all();
        self.notify("Artwork-Cache geleert.");
    }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.snackbar = Some((msg.into(), Instant::now()));
    }

    pub fn should_show_welcome(&self) -> bool {
        #[cfg(feature = "provider-youtube")]
        let has_yt = self.youtube_token.is_some();
        #[cfg(not(feature = "provider-youtube"))]
        let has_yt = false;

        #[cfg(feature = "provider-spotify-live")]
        let has_sp = self.spotify_token.is_some();
        #[cfg(not(feature = "provider-spotify-live"))]
        let has_sp = false;

        !self.dismiss_welcome && !has_yt && !has_sp && self.local_tracks.is_empty()
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn is_spotify_connected(&self) -> bool {
        #[cfg(feature = "provider-spotify-live")]
        {
            SPOTIFY_LIVE_API_ENABLED && self.spotify_token.is_some()
        }
        #[cfg(not(feature = "provider-spotify-live"))]
        {
            false
        }
    }

    #[cfg(feature = "provider-youtube")]
    pub fn is_youtube_connected(&self) -> bool {
        self.youtube_token.is_some()
    }

    pub fn has_any_cloud_account(&self) -> bool {
        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        if self.is_spotify_connected() {
            return true;
        }
        #[cfg(feature = "provider-youtube")]
        if self.is_youtube_connected() {
            return true;
        }
        false
    }

    pub fn avatar_initial(&self) -> &'static str {
        match self.workspace {
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => "S",
            #[cfg(feature = "provider-youtube")]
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
            self.open_local_album = None;
            self.active_playlist_tracks.clear();
            self.search_query.clear();
            self.cached_search_indices.clear();
            self.persist_prefs();
            #[cfg(feature = "provider-youtube")]
            if ws == ActiveWorkspace::YouTube {
                self.maybe_prewarm_youtube_player();
            }
        }
    }

    /// Lazily prewarms the official YouTube IFrame shell ONLY when the user enters the YouTube tab.
    /// Zero cold-start overhead on local startup; strictly silent (`autoplay:0`, hidden host).
    #[cfg(feature = "provider-youtube")]
    pub fn maybe_prewarm_youtube_player(&mut self) {
        if !self.yt_prewarm_triggered {
            self.yt_prewarm_triggered = true;
            yt_prewarm_player();
        }
    }

    /// Computes the authoritative `(active, title, artist, playing)` state for Android's
    /// foreground `MediaPlaybackService`.
    ///
    /// HARD COMPLIANCE GUARD: NEVER active when `PlaybackDomain::YouTube` (or `Spotify`) is active!
    pub fn compute_background_service_state(
        &self,
        playing_override: Option<bool>,
    ) -> (bool, String, String, bool) {
        if !self.active_domain.allows_background_audio() {
            return (false, String::new(), String::new(), false);
        }
        let playing = playing_override.unwrap_or_else(|| self.playback_progress().0);
        let active = self.bg_service_active_intent && self.active_title.is_some();
        if !active {
            return (false, String::new(), String::new(), false);
        }
        (
            true,
            self.active_title.clone().unwrap_or_default(),
            self.active_subtitle.clone().unwrap_or_default(),
            playing,
        )
    }

    fn sync_background_media_service_with(&mut self, playing_override: Option<bool>) {
        let allowed = self.active_domain.allows_background_audio();
        self.bg_allowed_flag.store(allowed, Ordering::Release);
        let next = self.compute_background_service_state(playing_override);
        if next != self.last_bg_service_state {
            self.last_bg_service_state = next.clone();
            sync_media_background_service(next.0, &next.1, &next.2, next.3);
        }
    }

    pub fn sync_background_media_service(&mut self) {
        self.sync_background_media_service_with(None);
    }

    /// Applies a media notification / MediaSession command (`play`, `pause`, `play_pause`,
    /// `next`, `prev`, `stop`). Strictly blocked when active playback is YouTube/Spotify.
    pub fn apply_media_command(&mut self, cmd: &str) {
        if cmd == "stop" {
            self.stream_gen.fetch_add(1, Ordering::Relaxed);
            let _ = self.audio_tx.send(AudioCmd::Stop);
            self.bg_service_active_intent = false;
            if self.active_domain.allows_background_audio() {
                self.active_title = None;
                self.active_subtitle = None;
                self.active_artwork_uri = None;
                self.active_external_url = None;
                self.active_track_id = None;
            }
            self.sync_background_media_service_with(Some(false));
            return;
        }
        // HARD COMPLIANCE GUARD: Background media notification controls ONLY drive Local/Radio/Self-Hosted.
        if !self.active_domain.allows_background_audio() {
            self.bg_service_active_intent = false;
            self.sync_background_media_service_with(Some(false));
            return;
        }
        match cmd {
            "play" => {
                let _ = self.audio_tx.send(AudioCmd::SetPlaying(true));
                self.bg_service_active_intent = self.active_title.is_some();
                self.sync_background_media_service_with(Some(true));
            }
            "pause" => {
                let _ = self.audio_tx.send(AudioCmd::SetPlaying(false));
                self.sync_background_media_service_with(Some(false));
            }
            "play_pause" => {
                self.toggle_play_pause();
            }
            "next" => {
                self.next_track();
            }
            "prev" => {
                self.prev_track();
            }
            _ => {}
        }
    }

    fn drain_media_commands(&mut self) {
        if self.bg_stop_requested.swap(false, Ordering::AcqRel) {
            self.bg_service_active_intent = false;
            if self.active_domain.allows_background_audio() {
                self.active_title = None;
                self.active_subtitle = None;
                self.active_artwork_uri = None;
                self.active_external_url = None;
                self.active_track_id = None;
            }
            self.sync_background_media_service_with(Some(false));
        }
        for _ in 0..8 {
            let Some(cmd) = poll_media_command() else {
                break;
            };
            self.apply_media_command(&cmd);
        }
    }

    pub fn playlist_cover_url(&self, provider: ProviderId, playlist_id: &str) -> Option<&str> {
        self.playlist_covers
            .get(&(provider, playlist_id.to_string()))
            .map(String::as_str)
    }

    pub fn active_domain_provider(&self) -> ProviderId {
        match self.active_domain {
            PlaybackDomain::Local => ProviderId::Local,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            PlaybackDomain::Spotify => ProviderId::Spotify,
            #[cfg(feature = "provider-youtube")]
            PlaybackDomain::YouTube => ProviderId::YouTubeMusic,
        }
    }

    pub fn ambient_dominant_color(&self) -> Color32 {
        let provider = self.active_domain_provider();
        if let Some(c) = self
            .artwork
            .dominant_for(provider, self.active_artwork_uri.as_deref())
        {
            return c;
        }
        match self.layout {
            LayoutMode::Library => Color32::from_rgb(0x19, 0x3A, 0x39),
            LayoutMode::Discovery => Color32::from_rgb(0x1E, 0x2F, 0x52),
            LayoutMode::Classic => Color32::from_rgb(0x46, 0x33, 0x1A),
        }
    }

    pub fn is_track_active(&self, track: &Track) -> bool {
        self.active_track_id.as_deref() == Some(track.id.opaque_id.as_str())
    }

    pub fn is_local_dsp_allowed(&self) -> bool {
        self.active_domain.allows_local_dsp()
    }

    pub fn playback_progress(&self) -> (bool, u64, u64) {
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube {
            return (self.yt_playing, self.yt_pos_ms, self.yt_dur_ms);
        }
        let t = self.telemetry.lock();
        (t.playing, t.position_ms, t.duration_ms)
    }

    #[cfg(feature = "provider-youtube")]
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
    // Keystore-Backed Personal Developer/Test OAuth 2.0 PKCE Client IDs
    // (NEVER persisted to `mobile_prefs.json`!)
    // ========================================================================

    #[cfg(feature = "provider-youtube")]
    pub fn effective_youtube_client_id(&self) -> Option<String> {
        let typed = self.youtube_client_id_input.trim();
        if !typed.is_empty() && !typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Some(typed.to_string());
        }
        COMPILED_YOUTUBE_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    #[cfg(feature = "provider-youtube")]
    pub fn save_youtube_client_id(&mut self) -> bool {
        let trimmed = self.youtube_client_id_input.trim().to_string();
        self.youtube_client_id_input = trimmed.clone();
        if trimmed.is_empty() {
            delete_secure_token(SECURE_KEY_YOUTUBE_CLIENT_ID);
            self.notify("YouTube OAuth Client ID geleert.");
            return false;
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            self.notify("Ungültige OAuth Client ID (keine Leer- oder Steuerzeichen erlaubt).");
            return false;
        }
        let stored = save_secure_token(SECURE_KEY_YOUTUBE_CLIENT_ID, &trimmed);
        if stored {
            self.notify("YouTube OAuth Client ID sicher im Android Keystore gespeichert.");
        } else {
            self.notify(
                "Android Keystore nicht verfügbar — Client ID nur im RAM für diese Sitzung aktiv (kein Klartext gespeichert).",
            );
        }
        true
    }

    #[cfg(feature = "provider-youtube")]
    pub fn clear_youtube_client_id(&mut self) {
        self.youtube_client_id_input.clear();
        delete_secure_token(SECURE_KEY_YOUTUBE_CLIENT_ID);
        self.notify("YouTube OAuth Client ID aus dem Android Keystore entfernt.");
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn effective_spotify_client_id(&self) -> Option<String> {
        let typed = self.spotify_client_id_input.trim();
        if !typed.is_empty() && !typed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Some(typed.to_string());
        }
        COMPILED_SPOTIFY_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn save_spotify_client_id(&mut self) -> bool {
        let trimmed = self.spotify_client_id_input.trim().to_string();
        self.spotify_client_id_input = trimmed.clone();
        if trimmed.is_empty() {
            delete_secure_token(SECURE_KEY_SPOTIFY_CLIENT_ID);
            self.notify("Spotify OAuth Client ID geleert.");
            return false;
        }
        if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
            self.notify("Ungültige OAuth Client ID (keine Leer- oder Steuerzeichen erlaubt).");
            return false;
        }
        let stored = save_secure_token(SECURE_KEY_SPOTIFY_CLIENT_ID, &trimmed);
        if stored {
            self.notify("Spotify OAuth Client ID sicher im Android Keystore gespeichert.");
        } else {
            self.notify(
                "Android Keystore nicht verfügbar — Client ID nur im RAM für diese Sitzung aktiv (kein Klartext gespeichert).",
            );
        }
        true
    }

    #[cfg(feature = "provider-spotify-live")]
    pub fn clear_spotify_client_id(&mut self) {
        self.spotify_client_id_input.clear();
        delete_secure_token(SECURE_KEY_SPOTIFY_CLIENT_ID);
        self.notify("Spotify OAuth Client ID aus dem Android Keystore entfernt.");
    }

    // ========================================================================
    // 1-Click Official System-Browser OAuth 2.0 PKCE + Truthful Service Handoff
    // ========================================================================

    #[cfg(feature = "provider-youtube")]
    pub fn start_youtube_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.disclosure_seen = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::YouTube;
        self.persist_prefs();
        self.maybe_prewarm_youtube_player();

        if let Some(cid) = self.effective_youtube_client_id() {
            let redirect_uri = google_android_redirect_uri(&cid);
            let pkce = PkceChallenge::generate();
            if let Ok(mut url) = url::Url::parse("https://accounts.google.com/o/oauth2/v2/auth") {
                url.query_pairs_mut()
                    .append_pair("client_id", &cid)
                    .append_pair("response_type", "code")
                    .append_pair("redirect_uri", &redirect_uri)
                    .append_pair("code_challenge_method", "S256")
                    .append_pair("code_challenge", &pkce.challenge)
                    .append_pair("state", &pkce.state)
                    .append_pair("scope", "https://www.googleapis.com/auth/youtube.readonly");
                self.pending_oauth = Some(PendingOAuth {
                    provider: ProviderId::YouTubeMusic,
                    client_id: cid,
                    token_url: "https://oauth2.googleapis.com/token".to_string(),
                    redirect_uri,
                    pkce,
                    created_at: Instant::now(),
                });
                self.settings_sheet_open = false;
                self.oauth_setup_highlight = false;
                open_external_url(url.as_str());
                self.notify("Google OAuth (PKCE S256) im System-Browser geöffnet…");
                return;
            }
        }

        // Live YouTube API is enabled, but no Client ID is set yet:
        // DO NOT blindly launch music.youtube.com — open Settings directly on the OAuth Client ID setup!
        self.settings_sheet_open = true;
        self.oauth_setup_highlight = true;
        self.youtube_state = ConnectionState::Unavailable(format!(
            "Google OAuth Client ID fehlt — bitte in den Einstellungen eintragen & Redirect URI {MOBILE_OAUTH_REDIRECT_URI} registrieren."
        ));
        self.notify(format!(
            "Bitte Google OAuth Client ID in den Einstellungen eintragen (Redirect URI: {MOBILE_OAUTH_REDIRECT_URI})."
        ));
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn start_spotify_one_click_login(&mut self) {
        self.dismiss_welcome = true;
        self.disclosure_seen = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::Spotify;
        self.persist_prefs();

        #[cfg(feature = "provider-spotify-live")]
        {
            if let Some(cid) = self.effective_spotify_client_id() {
                let pkce = PkceChallenge::generate();
                let scopes = "playlist-read-private user-library-read user-read-playback-state user-modify-playback-state";
                if let Ok(mut url) = url::Url::parse("https://accounts.spotify.com/authorize") {
                    url.query_pairs_mut()
                        .append_pair("client_id", &cid)
                        .append_pair("response_type", "code")
                        .append_pair("redirect_uri", MOBILE_OAUTH_REDIRECT_URI)
                        .append_pair("code_challenge_method", "S256")
                        .append_pair("code_challenge", &pkce.challenge)
                        .append_pair("state", &pkce.state)
                        .append_pair("scope", scopes);
                    self.pending_oauth = Some(PendingOAuth {
                        provider: ProviderId::Spotify,
                        client_id: cid,
                        token_url: "https://accounts.spotify.com/api/token".to_string(),
                        redirect_uri: MOBILE_OAUTH_REDIRECT_URI.to_string(),
                        pkce,
                        created_at: Instant::now(),
                    });
                    self.settings_sheet_open = false;
                    self.oauth_setup_highlight = false;
                    open_external_url(url.as_str());
                    self.notify("Spotify OAuth (PKCE S256) im System-Browser geöffnet…");
                    return;
                }
            }

            // Live Spotify API is enabled (`provider-spotify-live`),
            // but no Client ID is set yet: open Settings on the OAuth Client ID input!
            self.settings_sheet_open = true;
            self.oauth_setup_highlight = true;
            self.spotify_state = ConnectionState::Unavailable(format!(
                "Spotify Developer Client ID fehlt — bitte in den Einstellungen eintragen & Redirect URI {MOBILE_OAUTH_REDIRECT_URI} registrieren."
            ));
            self.notify(format!(
                "Bitte Spotify Developer Client ID in den Einstellungen eintragen (Redirect URI: {MOBILE_OAUTH_REDIRECT_URI})."
            ));
        }

        // Default multi-service builds (`provider-spotify-gated` without `provider-spotify-live`):
        // preserve truthful Policy III.5 Approval Pending status + official Spotify handoff.
        #[cfg(not(feature = "provider-spotify-live"))]
        {
            self.spotify_state = ConnectionState::Unavailable(
                "Spotify-API-Freigabe ausstehend (Policy III.5) — offizieller Spotify-Dienst im Browser geöffnet."
                    .to_string(),
            );
            open_external_url("https://open.spotify.com/");
            self.notify("Offizielles Spotify im Browser geöffnet (Freigabe ausstehend).");
        }
    }

    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    fn clear_provider_session_state(&mut self, provider: ProviderId, next_state: ConnectionState) {
        match provider {
            #[cfg(feature = "provider-youtube")]
            ProviderId::YouTubeMusic => {
                self.youtube_token = None;
                self.youtube_state = next_state;
                self.yt_playlists.clear();
                self.yt_tracks.clear();
                self.youtube_search_results.clear();
                self.playlist_covers
                    .retain(|(p, _), _| *p != ProviderId::YouTubeMusic);
                self.artwork.clear_provider(ProviderId::YouTubeMusic);
                if self.workspace == ActiveWorkspace::YouTube {
                    self.open_playlist_index = None;
                    self.active_playlist_tracks.clear();
                    self.cached_search_indices.clear();
                }
                if self.active_domain == PlaybackDomain::YouTube {
                    self.active_yt_video_id = None;
                    self.active_title = None;
                    self.active_subtitle = None;
                    self.active_artwork_uri = None;
                    self.active_external_url = None;
                    self.active_track_id = None;
                    self.yt_playing = false;
                    self.yt_pos_ms = 0;
                    self.yt_dur_ms = 0;
                    self.queue.clear();
                    self.queue_index = 0;
                    yt_stop();
                }
                delete_secure_token(SECURE_KEY_YOUTUBE_TOKEN);
                clear_provider_cookies();
                self.yt_prewarm_triggered = false;
                self.catalog_version = self.catalog_version.saturating_add(1);
            }
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ProviderId::Spotify => {
                #[cfg(feature = "provider-spotify-live")]
                {
                    self.spotify_token = None;
                }
                self.spotify_state = next_state;
                self.spotify_playlists.clear();
                self.spotify_tracks.clear();
                self.spotify_search_results.clear();
                self.playlist_covers
                    .retain(|(p, _), _| *p != ProviderId::Spotify);
                self.artwork.clear_provider(ProviderId::Spotify);
                if self.workspace == ActiveWorkspace::Spotify {
                    self.open_playlist_index = None;
                    self.active_playlist_tracks.clear();
                    self.cached_search_indices.clear();
                }
                if self.active_domain == PlaybackDomain::Spotify {
                    self.active_title = None;
                    self.active_subtitle = None;
                    self.active_artwork_uri = None;
                    self.active_external_url = None;
                    self.active_track_id = None;
                    self.queue.clear();
                    self.queue_index = 0;
                }
                #[cfg(feature = "provider-spotify-live")]
                delete_secure_token(SECURE_KEY_SPOTIFY_TOKEN);
                self.catalog_version = self.catalog_version.saturating_add(1);
            }
            _ => {}
        }
    }

    #[cfg(feature = "provider-youtube")]
    pub fn disconnect_youtube(&mut self) {
        self.clear_provider_session_state(ProviderId::YouTubeMusic, ConnectionState::Disconnected);
        self.notify("YouTube getrennt & lokale Sitzungsdaten gelöscht.");
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn disconnect_spotify(&mut self) {
        let next_state = if SPOTIFY_LIVE_API_ENABLED {
            ConnectionState::Disconnected
        } else {
            ConnectionState::Unavailable(
                "Spotify-Live-API wartet auf Freigabe (Policy III.5).".to_string(),
            )
        };
        self.clear_provider_session_state(ProviderId::Spotify, next_state);
        self.notify("Spotify getrennt & lokale Sitzungsdaten gelöscht.");
    }

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub fn handle_session_expired(&mut self, provider: ProviderId, message: String) {
        self.clear_provider_session_state(provider, ConnectionState::Expired);
        self.notify(message);
    }

    pub fn request_and_scan_local(&mut self) {
        self.dismiss_welcome = true;
        self.profile_sheet_open = false;
        self.workspace = ActiveWorkspace::LocalAndRadio;
        self.mediastore_scan_pending = true;
        self.persist_prefs();
        request_audio_permission();
        scan_mediastore();
        let provider = Arc::clone(&self.local_provider);
        if let Some(rt) = &self.rt {
            let tx = self.async_tx.clone();
            let repaint_ctx = self.repaint_ctx.clone();
            rt.spawn(async move {
                let _ = provider.library_tracks(PageRequest::default()).await;
                send_async_event(
                    &tx,
                    &repaint_ctx,
                    AsyncEvent::Snackbar("Gerätemusik wird gescannt…".to_string()),
                );
            });
        }
    }

    // ========================================================================
    // Official Per-Provider Data Sync (Strict Namespace Separation + HTTP 401 Handling)
    // ========================================================================

    #[cfg(feature = "provider-youtube")]
    pub fn sync_youtube_library(&mut self) {
        let Some(tok) = self
            .youtube_token
            .as_ref()
            .map(|s| s.expose_secret().to_string())
        else {
            return;
        };
        let Some(rt) = &self.rt else {
            return;
        };
        self.loading_busy = true;
        let tx = self.async_tx.clone();
        let repaint_ctx = self.repaint_ctx.clone();
        rt.spawn(async move {
            let (pl_res, liked_res) = tokio::join!(
                connectors::fetch_youtube_my_playlists(&tok),
                connectors::fetch_youtube_my_liked_videos(&tok),
            );
            if let Err(ConnectorError::Unauthorized(msg)) = &pl_res {
                send_async_event(
                    &tx,
                    &repaint_ctx,
                    AsyncEvent::SessionExpired {
                        provider: ProviderId::YouTubeMusic,
                        message: msg.clone(),
                    },
                );
                return;
            }
            if let Err(ConnectorError::Unauthorized(msg)) = &liked_res {
                send_async_event(
                    &tx,
                    &repaint_ctx,
                    AsyncEvent::SessionExpired {
                        provider: ProviderId::YouTubeMusic,
                        message: msg.clone(),
                    },
                );
                return;
            }
            match pl_res {
                Ok((playlists, covers)) => {
                    let tracks = liked_res.unwrap_or_default();
                    send_async_event(
                        &tx,
                        &repaint_ctx,
                        AsyncEvent::YouTubeLibraryLoaded {
                            playlists,
                            covers,
                            tracks,
                        },
                    );
                }
                Err(e) => {
                    send_async_event(&tx, &repaint_ctx, AsyncEvent::Snackbar(e.to_string()));
                }
            }
        });
    }

    #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
    pub fn sync_spotify_library(&mut self) {
        #[cfg(not(feature = "provider-spotify-live"))]
        {
            self.notify("Spotify-Sync in Multi-Service-Builds deaktiviert (Policy III.5).");
        }
        #[cfg(feature = "provider-spotify-live")]
        {
            let Some(tok) = self
                .spotify_token
                .as_ref()
                .map(|s| s.expose_secret().to_string())
            else {
                return;
            };
            let Some(rt) = &self.rt else {
                return;
            };
            self.loading_busy = true;
            let tx = self.async_tx.clone();
            let repaint_ctx = self.repaint_ctx.clone();
            rt.spawn(async move {
                match connectors::fetch_spotify_library(&tok).await {
                    Ok((playlists, covers, tracks)) => {
                        send_async_event(
                            &tx,
                            &repaint_ctx,
                            AsyncEvent::SpotifyLibraryLoaded {
                                playlists,
                                covers,
                                tracks,
                            },
                        );
                    }
                    Err(ConnectorError::Unauthorized(msg)) => {
                        send_async_event(
                            &tx,
                            &repaint_ctx,
                            AsyncEvent::SessionExpired {
                                provider: ProviderId::Spotify,
                                message: msg,
                            },
                        );
                    }
                    Err(e) => {
                        send_async_event(&tx, &repaint_ctx, AsyncEvent::Snackbar(e.to_string()));
                    }
                }
            });
        }
    }

    /// Strictly searches ONLY the currently active workspace (zero side-by-side competing catalogues).
    pub fn run_workspace_search(&mut self) {
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.active_search_results_mut().clear();
            self.cached_search_indices.clear();
            return;
        }
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => {
                self.ensure_search_cache();
            }
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => {
                #[cfg(not(feature = "provider-spotify-live"))]
                {
                    let _ = q;
                    self.notify("Spotify-Suche wartet auf Freigabe (Policy III.5).");
                }
                #[cfg(feature = "provider-spotify-live")]
                {
                    let Some(tok) = self
                        .spotify_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    else {
                        self.notify("Bitte zuerst mit Spotify anmelden.");
                        return;
                    };
                    if let Some(rt) = &self.rt {
                        self.loading_busy = true;
                        let tx = self.async_tx.clone();
                        let repaint_ctx = self.repaint_ctx.clone();
                        rt.spawn(async move {
                            match connectors::fetch_spotify_search(&tok, &q).await {
                                Ok(tracks) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::SearchResultsLoaded {
                                            workspace: ActiveWorkspace::Spotify,
                                            tracks,
                                        },
                                    );
                                }
                                Err(ConnectorError::Unauthorized(msg)) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::SessionExpired {
                                            provider: ProviderId::Spotify,
                                            message: msg,
                                        },
                                    );
                                }
                                Err(e) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::Snackbar(e.to_string()),
                                    );
                                }
                            }
                        });
                    }
                }
            }
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => {
                let Some(tok) = self
                    .youtube_token
                    .as_ref()
                    .map(|s| s.expose_secret().to_string())
                else {
                    self.notify("Bitte zuerst mit YouTube anmelden.");
                    return;
                };
                if let Some(rt) = &self.rt {
                    self.loading_busy = true;
                    let tx = self.async_tx.clone();
                    let repaint_ctx = self.repaint_ctx.clone();
                    rt.spawn(async move {
                        match connectors::fetch_youtube_api_search(&q, &tok).await {
                            Ok(tracks) => {
                                send_async_event(
                                    &tx,
                                    &repaint_ctx,
                                    AsyncEvent::SearchResultsLoaded {
                                        workspace: ActiveWorkspace::YouTube,
                                        tracks,
                                    },
                                );
                            }
                            Err(ConnectorError::Unauthorized(msg)) => {
                                send_async_event(
                                    &tx,
                                    &repaint_ctx,
                                    AsyncEvent::SessionExpired {
                                        provider: ProviderId::YouTubeMusic,
                                        message: msg,
                                    },
                                );
                            }
                            Err(e) => {
                                send_async_event(
                                    &tx,
                                    &repaint_ctx,
                                    AsyncEvent::Snackbar(e.to_string()),
                                );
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
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => &mut self.spotify_search_results,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => &mut self.youtube_search_results,
        }
    }

    // ========================================================================
    // Zero-Clone Borrowed Per-Workspace Data Views + Cached Indices
    // ========================================================================

    pub fn workspace_playlists(&self) -> &[Playlist] {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => &[],
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => &self.spotify_playlists,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => &self.yt_playlists,
        }
    }

    pub fn workspace_tracks(&self) -> &[Track] {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => &self.local_tracks,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => &self.spotify_tracks,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => &self.yt_tracks,
        }
    }

    pub fn active_remote_search_results(&self) -> &[Track] {
        match self.workspace {
            ActiveWorkspace::LocalAndRadio => &self.local_search_results,
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify => &self.spotify_search_results,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube => &self.youtube_search_results,
        }
    }

    /// Recomputes cached local/offline search indices ONLY when query, workspace, or track count changed.
    pub fn ensure_search_cache(&mut self) {
        let trimmed = self.search_query.trim();
        let tracks_len = self.workspace_tracks().len();
        let key = (
            self.workspace,
            trimmed.to_string(),
            tracks_len,
            self.catalog_version,
        );
        if self.cached_search_key == key {
            return;
        }
        self.cached_search_key = key;
        self.cached_search_indices.clear();
        if trimmed.is_empty() || !self.active_remote_search_results().is_empty() {
            return;
        }
        let ql = trimmed.to_lowercase();
        let tracks = self.workspace_tracks();
        let mut out = Vec::with_capacity(tracks.len().min(256));
        for (idx, t) in tracks.iter().enumerate() {
            if t.title.to_lowercase().contains(&ql)
                || t.artist.to_lowercase().contains(&ql)
                || t.album.to_lowercase().contains(&ql)
            {
                out.push(idx);
            }
        }
        self.cached_search_indices = out;
    }

    pub fn search_result_len(&self) -> usize {
        let remote = self.active_remote_search_results();
        if !remote.is_empty() {
            remote.len()
        } else {
            self.cached_search_indices.len()
        }
    }

    pub fn search_result_at(&self, row_idx: usize) -> Option<&Track> {
        let remote = self.active_remote_search_results();
        if !remote.is_empty() {
            return remote.get(row_idx);
        }
        let track_idx = *self.cached_search_indices.get(row_idx)?;
        self.workspace_tracks().get(track_idx)
    }

    /// Rebuilds the cached local album index ONLY when `local_tracks` changes (zero per-frame scan).
    pub fn ensure_local_albums_cache(&mut self) {
        let key = (self.local_tracks.len(), self.catalog_version);
        if self.local_albums_cache_key == key {
            return;
        }
        self.local_albums_cache_key = key;
        let mut grouped: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
        for (idx, t) in self.local_tracks.iter().enumerate() {
            let album_name = if t.album.trim().is_empty() {
                "Unbekanntes Album".to_string()
            } else {
                t.album.clone()
            };
            let entry = grouped
                .entry(album_name)
                .or_insert_with(|| (t.artist.clone(), Vec::new()));
            entry.1.push(idx);
        }
        self.local_albums_cache = grouped
            .into_iter()
            .map(|(title, (artist, track_indices))| LocalAlbumSummary {
                title,
                artist,
                track_indices,
            })
            .collect();
    }

    pub fn local_albums(&self) -> &[LocalAlbumSummary] {
        &self.local_albums_cache
    }

    pub fn selected_local_album_indices(&self) -> Option<&[usize]> {
        let name = self.open_local_album.as_deref()?;
        self.local_albums_cache
            .iter()
            .find(|a| a.title == name)
            .map(|a| a.track_indices.as_slice())
    }

    /// Builds up to 8 Home shortcut tiles in O(1) without cloning the catalog,
    /// deduplicating playlists by playlist ID and case-insensitive title.
    pub fn build_shortcuts(&self) -> Vec<ShortcutTile> {
        let mut tiles = Vec::with_capacity(8);
        let mut seen_playlist_ids: HashSet<String> = HashSet::new();
        let mut seen_titles: HashSet<String> = HashSet::new();
        let provider = self.workspace.provider_id();
        let tracks = self.workspace_tracks();
        if !tracks.is_empty() {
            let liked_lbl = match self.workspace {
                ActiveWorkspace::LocalAndRadio => "Alle lokalen Titel",
                #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
                ActiveWorkspace::Spotify => "Spotify Favoriten",
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => "YouTube Favoriten",
            };
            seen_titles.insert(liked_lbl.to_ascii_lowercase());
            tiles.push(ShortcutTile {
                title: liked_lbl.to_string(),
                cover_url: None,
                provider,
                is_liked_tile: true,
                playlist_id: None,
                playlist_index: None,
                workspace_track_index: Some(0),
            });
        }
        let playlists = self.workspace_playlists();
        let mut added_playlists = 0usize;
        for (idx, pl) in playlists.iter().enumerate() {
            if added_playlists >= 6 {
                break;
            }
            let norm_title = pl.name.trim().to_ascii_lowercase();
            if !seen_playlist_ids.insert(pl.id.opaque_id.clone())
                || !seen_titles.insert(norm_title)
            {
                continue;
            }
            tiles.push(ShortcutTile {
                title: pl.name.clone(),
                cover_url: self
                    .playlist_cover_url(pl.id.provider, &pl.id.opaque_id)
                    .map(ToString::to_string),
                provider: pl.id.provider,
                is_liked_tile: false,
                playlist_id: Some(pl.id.opaque_id.clone()),
                playlist_index: Some(idx),
                workspace_track_index: None,
            });
            added_playlists += 1;
        }
        for (idx, t) in tracks.iter().enumerate() {
            if tiles.len() >= 6 {
                break;
            }
            let norm_title = t.title.trim().to_ascii_lowercase();
            if seen_titles.insert(norm_title) {
                tiles.push(ShortcutTile {
                    title: t.title.clone(),
                    cover_url: track_artwork_url(t).map(ToString::to_string),
                    provider: t.id.provider,
                    is_liked_tile: false,
                    playlist_id: None,
                    playlist_index: None,
                    workspace_track_index: Some(idx),
                });
            }
        }
        tiles.truncate(8);
        tiles
    }

    pub fn activate_shortcut(&mut self, tile: &ShortcutTile) {
        if let Some(pl_idx) = tile.playlist_index {
            self.open_playlist_by_index(pl_idx);
        } else if let Some(track_idx) = tile.workspace_track_index {
            self.play_workspace_track_at(track_idx);
        }
    }

    pub fn open_playlist_by_index(&mut self, idx: usize) {
        let Some((pl_id, cached_tracks)) = self
            .workspace_playlists()
            .get(idx)
            .map(|pl| (pl.id.opaque_id.clone(), pl.tracks.clone()))
        else {
            return;
        };
        self.open_playlist_index = Some(idx);
        self.active_playlist_tracks = cached_tracks;

        #[cfg(not(any(feature = "provider-youtube", feature = "provider-spotify-live")))]
        let _ = pl_id;

        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            let Some(rt) = &self.rt else {
                return;
            };
            let tx = self.async_tx.clone();
            let repaint_ctx = self.repaint_ctx.clone();

            match self.workspace {
                #[cfg(feature = "provider-youtube")]
                ActiveWorkspace::YouTube => {
                    if let Some(tok) = self
                        .youtube_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    {
                        self.loading_busy = true;
                        rt.spawn(async move {
                            match connectors::fetch_youtube_api_playlist_tracks(&pl_id, &tok).await
                            {
                                Ok(tracks) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::PlaylistTracksLoaded {
                                            workspace: ActiveWorkspace::YouTube,
                                            tracks,
                                        },
                                    );
                                }
                                Err(ConnectorError::Unauthorized(msg)) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::SessionExpired {
                                            provider: ProviderId::YouTubeMusic,
                                            message: msg,
                                        },
                                    );
                                }
                                Err(e) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::Snackbar(e.to_string()),
                                    );
                                }
                            }
                        });
                    }
                }
                #[cfg(feature = "provider-spotify-live")]
                ActiveWorkspace::Spotify => {
                    if let Some(tok) = self
                        .spotify_token
                        .as_ref()
                        .map(|s| s.expose_secret().to_string())
                    {
                        self.loading_busy = true;
                        rt.spawn(async move {
                            match connectors::fetch_spotify_playlist_tracks(&tok, &pl_id).await {
                                Ok(tracks) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::PlaylistTracksLoaded {
                                            workspace: ActiveWorkspace::Spotify,
                                            tracks,
                                        },
                                    );
                                }
                                Err(ConnectorError::Unauthorized(msg)) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::SessionExpired {
                                            provider: ProviderId::Spotify,
                                            message: msg,
                                        },
                                    );
                                }
                                Err(e) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::Snackbar(e.to_string()),
                                    );
                                }
                            }
                        });
                    }
                }
                _ => {}
            }
        }
    }

    // ========================================================================
    // Backend-Enforced Isolated Playback (`Local`, `Spotify`, `YouTube`)
    // ========================================================================

    fn bounded_window_slice(tracks: &[Track], target_idx: usize) -> Vec<Track> {
        if tracks.len() <= MAX_PLAYBACK_QUEUE_WINDOW {
            return tracks.to_vec();
        }
        let half = MAX_PLAYBACK_QUEUE_WINDOW / 2;
        let start = target_idx.saturating_sub(half);
        let end = (start + MAX_PLAYBACK_QUEUE_WINDOW).min(tracks.len());
        tracks[start..end].to_vec()
    }

    pub fn play_workspace_track_at(&mut self, index: usize) {
        let tracks = self.workspace_tracks();
        let Some(track) = tracks.get(index).cloned() else {
            return;
        };
        let window = Self::bounded_window_slice(tracks, index);
        self.play_track_isolated(track, window);
    }

    pub fn play_playlist_track_at(&mut self, index: usize) {
        let Some(track) = self.active_playlist_tracks.get(index).cloned() else {
            return;
        };
        let window = Self::bounded_window_slice(&self.active_playlist_tracks, index);
        self.play_track_isolated(track, window);
    }

    pub fn play_search_track_at(&mut self, row_idx: usize) {
        let remote = self.active_remote_search_results();
        if !remote.is_empty() {
            let Some(track) = remote.get(row_idx).cloned() else {
                return;
            };
            let window = Self::bounded_window_slice(remote, row_idx);
            self.play_track_isolated(track, window);
            return;
        }
        let Some(&track_idx) = self.cached_search_indices.get(row_idx) else {
            return;
        };
        let tracks = self.workspace_tracks();
        let Some(track) = tracks.get(track_idx).cloned() else {
            return;
        };
        let start = row_idx.saturating_sub(MAX_PLAYBACK_QUEUE_WINDOW / 2);
        let end = (start + MAX_PLAYBACK_QUEUE_WINDOW).min(self.cached_search_indices.len());
        let window: Vec<Track> = self.cached_search_indices[start..end]
            .iter()
            .filter_map(|&idx| tracks.get(idx).cloned())
            .collect();
        self.play_track_isolated(track, window);
    }

    pub fn play_local_album_track(&mut self, album_name: &str, row_in_album: usize) {
        self.ensure_local_albums_cache();
        let Some(album) = self
            .local_albums_cache
            .iter()
            .find(|a| a.title == album_name)
        else {
            return;
        };
        let Some(&track_idx) = album.track_indices.get(row_in_album) else {
            return;
        };
        let Some(track) = self.local_tracks.get(track_idx).cloned() else {
            return;
        };
        let window: Vec<Track> = album
            .track_indices
            .iter()
            .take(MAX_PLAYBACK_QUEUE_WINDOW)
            .filter_map(|&i| self.local_tracks.get(i).cloned())
            .collect();
        self.play_track_isolated(track, window);
    }

    /// Starts playback of `track` inside an isolated single-provider queue.
    pub fn play_track_isolated(&mut self, track: Track, context_queue: Vec<Track>) {
        let domain = PlaybackDomain::from_provider(track.id.provider);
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

        self.activate_track_playback(track, domain);
    }

    /// Plays a track already in `self.queue` at `index` with ZERO queue cloning.
    pub fn play_queue_index(&mut self, index: usize) {
        let Some(track) = self.queue.get(index).cloned() else {
            return;
        };
        self.queue_index = index;
        let domain = PlaybackDomain::from_provider(track.id.provider);
        self.activate_track_playback(track, domain);
    }

    fn activate_track_playback(&mut self, track: Track, domain: PlaybackDomain) {
        self.active_domain = domain;
        self.active_title = Some(track.title.clone());
        self.active_subtitle = Some(track.artist.clone());
        self.active_artwork_uri = track_artwork_url(&track).map(ToString::to_string);
        self.active_external_url = track.external_url.clone();
        self.active_track_id = Some(track.id.opaque_id.clone());

        match domain {
            #[cfg(feature = "provider-youtube")]
            PlaybackDomain::YouTube => {
                // HARD COMPLIANCE GUARD: Explicitly stop MediaPlaybackService BEFORE YouTube playback!
                self.bg_service_active_intent = false;
                self.bg_allowed_flag.store(false, Ordering::Release);
                self.last_bg_service_state = (false, String::new(), String::new(), false);
                sync_media_background_service(false, "", "", false);

                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let vid = track.id.opaque_id.clone();
                self.active_yt_video_id = Some(vid.clone());
                self.yt_playing = true;
                self.yt_pos_ms = 0;
                self.yt_dur_ms = track.duration_ms;
                self.now_playing_tab = NowPlayingTab::Player;
                self.now_playing_open = true;
                yt_play_video(&vid);
            }
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            PlaybackDomain::Spotify => {
                self.bg_service_active_intent = false;
                self.bg_allowed_flag.store(false, Ordering::Release);
                self.sync_background_media_service_with(Some(false));
                #[cfg(feature = "provider-youtube")]
                {
                    yt_stop();
                    self.active_yt_video_id = None;
                }
                self.stream_gen.fetch_add(1, Ordering::Relaxed);
                let _ = self.audio_tx.send(AudioCmd::Stop);
                let tid = track.id.opaque_id.clone();
                let ext = track
                    .external_url
                    .clone()
                    .unwrap_or_else(|| format!("https://open.spotify.com/track/{tid}"));
                #[cfg(feature = "provider-spotify-live")]
                if let Some(tok) = self
                    .spotify_token
                    .as_ref()
                    .map(|s| s.expose_secret().to_string())
                {
                    if let Some(rt) = &self.rt {
                        let tx = self.async_tx.clone();
                        let repaint_ctx = self.repaint_ctx.clone();
                        rt.spawn(async move {
                            match connectors::spotify_connect_play(&tok, &tid).await {
                                Ok(()) => {}
                                Err(ConnectorError::Unauthorized(msg)) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::SessionExpired {
                                            provider: ProviderId::Spotify,
                                            message: msg,
                                        },
                                    );
                                }
                                Err(err) => {
                                    send_async_event(
                                        &tx,
                                        &repaint_ctx,
                                        AsyncEvent::Snackbar(err.to_string()),
                                    );
                                    open_external_url(&ext);
                                }
                            }
                        });
                        return;
                    }
                }
                open_external_url(&ext);
            }
            PlaybackDomain::Local => {
                #[cfg(feature = "provider-youtube")]
                {
                    yt_stop();
                    self.active_yt_video_id = None;
                }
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
                self.bg_service_active_intent = true;
                self.sync_background_media_service_with(Some(true));
            }
        }
    }

    pub fn play_radio_station_at(&mut self, index: usize) {
        if let Some(station) = self.stations.get(index).cloned() {
            self.play_radio_station(station);
        }
    }

    pub fn play_radio_station(&mut self, station: RadioStation) {
        if validate_remote_audio_url(&station.url).is_err() {
            self.notify("Ungültige oder blockierte Radio-Stream-URL.");
            return;
        }
        #[cfg(feature = "provider-youtube")]
        {
            yt_stop();
            self.active_yt_video_id = None;
        }
        self.active_domain = PlaybackDomain::Local;
        self.queue_domain = PlaybackDomain::Local;
        self.queue.clear();
        self.queue_index = 0;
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
        self.bg_service_active_intent = true;
        self.sync_background_media_service_with(Some(true));

        let Some(rt) = &self.rt else {
            return;
        };
        let audio_tx = self.audio_tx.clone();
        let stream_gen = Arc::clone(&self.stream_gen);
        let async_tx = self.async_tx.clone();
        let repaint_ctx = self.repaint_ctx.clone();
        let url = station.url;
        rt.spawn(async move {
            let Ok(client) = reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .user_agent(concat!(
                    "ZeroLogMusic/",
                    env!("CARGO_PKG_VERSION"),
                    " (+https://github.com/ZerologCH/native-music-player)"
                ))
                .build()
            else {
                return;
            };
            let resp = match client.get(&url).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    send_async_event(
                        &async_tx,
                        &repaint_ctx,
                        AsyncEvent::Snackbar(format!("Radio HTTP {}", r.status())),
                    );
                    return;
                }
                Err(e) => {
                    send_async_event(
                        &async_tx,
                        &repaint_ctx,
                        AsyncEvent::Snackbar(format!("Stream Fehler: {e}")),
                    );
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
        let len = self.workspace_tracks().len();
        if len == 0 {
            if self.workspace == ActiveWorkspace::LocalAndRadio {
                self.play_radio_station_at(0);
            }
            return;
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        let pick = seed % len;
        self.shuffle = true;
        self.play_workspace_track_at(pick);
    }

    pub fn toggle_play_pause(&mut self) {
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube {
            if !self.now_playing_open {
                self.now_playing_open = true;
                self.now_playing_tab = NowPlayingTab::Player;
                self.yt_playing = true;
            } else {
                self.yt_playing = !self.yt_playing;
            }
            yt_set_playing(self.yt_playing);
            return;
        }
        let now_playing = !self.telemetry.lock().playing;
        let _ = self.audio_tx.send(AudioCmd::SetPlaying(now_playing));
        if now_playing && self.active_title.is_some() {
            self.bg_service_active_intent = true;
        }
        self.sync_background_media_service_with(Some(now_playing));
    }

    pub fn seek_to_ms(&mut self, pos_ms: u64) {
        #[cfg(feature = "provider-youtube")]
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
        let next_idx = (self.queue_index + 1) % self.queue.len();
        self.play_queue_index(next_idx);
    }

    pub fn prev_track(&mut self) {
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = if self.queue_index == 0 {
            self.queue.len() - 1
        } else {
            self.queue_index - 1
        };
        self.play_queue_index(prev_idx);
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

    /// Processes a received OAuth callback URL with 5-minute TTL, strict `state`-first validation,
    /// and zero premature consumption of `pending_oauth` on forged/mismatched callbacks.
    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    pub fn handle_oauth_callback_url(&mut self, callback_url: &str) {
        let Some(pending_ref) = self.pending_oauth.as_ref() else {
            self.notify("Unerwarteter OAuth-Callback ignoriert.");
            return;
        };

        if pending_ref.created_at.elapsed() > OAUTH_PENDING_TTL {
            let provider = pending_ref.provider;
            self.pending_oauth = None;
            match provider {
                #[cfg(feature = "provider-spotify-live")]
                ProviderId::Spotify => self.spotify_state = ConnectionState::Expired,
                #[cfg(feature = "provider-youtube")]
                ProviderId::YouTubeMusic => self.youtube_state = ConnectionState::Expired,
                _ => {}
            }
            self.notify("OAuth-Anfrage abgelaufen (> 5 Min.) — bitte erneut anmelden.");
            return;
        }

        let expected_state = pending_ref.pkce.state.clone();
        let expected_redirect_uri = pending_ref.redirect_uri.clone();
        let outcome = validate_oauth_callback_strict(
            callback_url,
            &expected_redirect_uri,
            &expected_state,
            &mut self.consumed_oauth_states,
        );

        match outcome {
            OAuthCallbackResult::Rejected(reason) => {
                // Security: keep `self.pending_oauth` intact so a forged callback cannot DoS
                // an in-flight legitimate login flow!
                self.notify(reason);
            }
            OAuthCallbackResult::Authorized { code } => {
                let Some(pending) = self.pending_oauth.take() else {
                    return;
                };
                if let Some(rt) = &self.rt {
                    let tx = self.async_tx.clone();
                    let repaint_ctx = self.repaint_ctx.clone();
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
                            Ok(tok) => {
                                send_async_event(
                                    &tx,
                                    &repaint_ctx,
                                    AsyncEvent::OAuthTokenReady {
                                        provider: pending.provider,
                                        access_token: SecretString::new(tok),
                                    },
                                );
                            }
                            Err(e) => {
                                send_async_event(
                                    &tx,
                                    &repaint_ctx,
                                    AsyncEvent::Snackbar(format!("OAuth Fehler: {e}")),
                                );
                            }
                        }
                    });
                }
            }
            OAuthCallbackResult::Cancelled => {
                if let Some(pending) = self.pending_oauth.take() {
                    match pending.provider {
                        #[cfg(feature = "provider-spotify-live")]
                        ProviderId::Spotify => self.spotify_state = ConnectionState::Cancelled,
                        #[cfg(feature = "provider-youtube")]
                        ProviderId::YouTubeMusic => self.youtube_state = ConnectionState::Cancelled,
                        _ => {}
                    }
                }
                self.notify("Anmeldung abgebrochen.");
            }
            OAuthCallbackResult::Denied(err) => {
                if let Some(pending) = self.pending_oauth.take() {
                    match pending.provider {
                        #[cfg(feature = "provider-spotify-live")]
                        ProviderId::Spotify => {
                            self.spotify_state = ConnectionState::Denied(err.clone())
                        }
                        #[cfg(feature = "provider-youtube")]
                        ProviderId::YouTubeMusic => {
                            self.youtube_state = ConnectionState::Denied(err.clone())
                        }
                        _ => {}
                    }
                }
                self.notify(format!("Anmeldung abgelehnt: {err}"));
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
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::SessionExpired { provider, message } => {
                    self.loading_busy = false;
                    self.handle_session_expired(provider, message);
                }
                #[cfg(feature = "provider-youtube")]
                AsyncEvent::YouTubeLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    self.playlist_covers
                        .retain(|(p, _), _| *p != ProviderId::YouTubeMusic);
                    for (id, url) in covers {
                        self.playlist_covers
                            .insert((ProviderId::YouTubeMusic, id), url);
                    }
                    self.yt_playlists = playlists;
                    self.yt_tracks = tracks;
                    self.catalog_version = self.catalog_version.saturating_add(1);
                }
                #[cfg(feature = "provider-spotify-live")]
                AsyncEvent::SpotifyLibraryLoaded {
                    playlists,
                    covers,
                    tracks,
                } => {
                    self.loading_busy = false;
                    self.playlist_covers
                        .retain(|(p, _), _| *p != ProviderId::Spotify);
                    for (id, url) in covers {
                        self.playlist_covers.insert((ProviderId::Spotify, id), url);
                    }
                    self.spotify_playlists = playlists;
                    self.spotify_tracks = tracks;
                    self.catalog_version = self.catalog_version.saturating_add(1);
                    self.notify("Spotify synchronisiert.");
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::PlaylistTracksLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    if self.workspace == workspace {
                        self.active_playlist_tracks = tracks;
                    }
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::SearchResultsLoaded { workspace, tracks } => {
                    self.loading_busy = false;
                    match workspace {
                        ActiveWorkspace::LocalAndRadio => self.local_search_results = tracks,
                        #[cfg(any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        ))]
                        ActiveWorkspace::Spotify => self.spotify_search_results = tracks,
                        #[cfg(feature = "provider-youtube")]
                        ActiveWorkspace::YouTube => self.youtube_search_results = tracks,
                    }
                    self.catalog_version = self.catalog_version.saturating_add(1);
                }
                #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
                AsyncEvent::OAuthTokenReady {
                    provider,
                    access_token,
                } => {
                    self.loading_busy = false;
                    match provider {
                        #[cfg(feature = "provider-spotify-live")]
                        ProviderId::Spotify => {
                            let stored = save_secure_token(
                                SECURE_KEY_SPOTIFY_TOKEN,
                                access_token.expose_secret(),
                            );
                            if !stored {
                                self.notify(
                                    "Hinweis: Sitzung nur im RAM (Keystore nicht verfügbar).",
                                );
                            }
                            self.spotify_token = Some(access_token);
                            self.spotify_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::Spotify;
                            self.sync_spotify_library();
                        }
                        #[cfg(feature = "provider-youtube")]
                        ProviderId::YouTubeMusic => {
                            let stored = save_secure_token(
                                SECURE_KEY_YOUTUBE_TOKEN,
                                access_token.expose_secret(),
                            );
                            if !stored {
                                self.notify(
                                    "Hinweis: Sitzung nur im RAM (Keystore nicht verfügbar).",
                                );
                            }
                            self.youtube_token = Some(access_token);
                            self.youtube_state = ConnectionState::Connected;
                            self.workspace = ActiveWorkspace::YouTube;
                            self.maybe_prewarm_youtube_player();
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
            self.mediastore_scan_pending = false;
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
                        self.mediastore_scan_pending = false;
                        self.local_tracks = rows
                            .into_iter()
                            .enumerate()
                            .map(|(idx, r)| {
                                let codec =
                                    r.mime.split('/').nth(1).unwrap_or("AUDIO").to_uppercase();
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
                        self.catalog_version = self.catalog_version.saturating_add(1);
                        if !self.local_tracks.is_empty() {
                            self.dismiss_welcome = true;
                            self.notify(format!(
                                "{} lokale Titel gefunden.",
                                self.local_tracks.len()
                            ));
                        }
                    }
                }
            }
        }

        // 2. Visible YouTube IFrame Player telemetry (prefers in-memory JNI bridge, falls back to file)
        #[cfg(feature = "provider-youtube")]
        if self.active_domain == PlaybackDomain::YouTube && self.active_yt_video_id.is_some() {
            let raw_opt = yt_player_state_json().or_else(|| {
                let yt_state_path = dir.join("yt_player_state.json");
                std::fs::read_to_string(&yt_state_path).ok()
            });
            if let Some(raw) = raw_opt {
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
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        {
            let cb_path = dir.join("oauth_callback.txt");
            if let Ok(callback_url) = std::fs::read_to_string(&cb_path) {
                let _ = std::fs::remove_file(&cb_path);
                self.handle_oauth_callback_url(&callback_url);
            }
        }
    }

    pub fn render_ui(&mut self, ctx: &egui::Context) {
        let hud_frame_start = self.perf_hud.is_enabled().then(Instant::now);

        if self.repaint_ctx.is_none() {
            self.repaint_ctx = Some(ctx.clone());
            *self.bg_repaint_ctx.lock() = Some(ctx.clone());
        }
        if !self.fonts_installed {
            install_mobile_fonts(ctx);
            self.fonts_installed = true;
            if !ctx.fonts(|f| {
                f.families()
                    .contains(&egui::FontFamily::Name("bold".into()))
            }) {
                ctx.request_repaint();
                return;
            }
        }

        self.poll_async_events();
        self.drain_media_commands();
        self.sync_background_media_service();
        #[cfg(feature = "provider-youtube")]
        if self.workspace == ActiveWorkspace::YouTube {
            self.maybe_prewarm_youtube_player();
        }
        #[cfg(feature = "provider-youtube")]
        let bridge_poll_interval = if self.active_domain == PlaybackDomain::YouTube
            && self.active_yt_video_id.is_some()
        {
            Duration::from_millis(150)
        } else {
            Duration::from_millis(350)
        };
        #[cfg(not(feature = "provider-youtube"))]
        let bridge_poll_interval = Duration::from_millis(350);
        if self.last_bridge_poll.elapsed() >= bridge_poll_interval {
            self.last_bridge_poll = Instant::now();
            self.poll_java_bridge_files();
            self.poll_saf_transfer_results();
            let (insets, _, sys_scale) = jni_get_display_metrics();
            self.safe_insets = insets.sanitized();
            self.system_font_scale = clamp_font_scale(sys_scale);
        }

        // Sample local process RSS at most once per second while painting if opt-in Perf HUD is ON
        if self.perf_hud.is_enabled() {
            let needs_sample = self
                .last_mem_eval_at
                .map(|at| at.elapsed() >= Duration::from_secs(1))
                .unwrap_or(true);
            if needs_sample {
                self.sample_memory_pressure_now();
            }
        }

        // Step active synthetic offline demo transfers ONLY while downloads > 0 (0 Hz idle when empty!)
        let offline_active_downloads = if let Some(off) = self.offline_ui.as_mut() {
            if off.active_downloading_count() > 0 {
                off.tick_active_transfers()
            } else {
                false
            }
        } else {
            false
        };

        // Apply egui visuals ONLY when layout, theme mode, or effective font scale changes!
        let eff_scale = self.effective_font_scale();
        let visuals_key = (self.layout, self.theme_mode, eff_scale.to_bits());
        if self.applied_visuals_key != Some(visuals_key) {
            apply_mobile_visuals(ctx, self.layout, self.theme_mode, eff_scale);
            self.applied_visuals_key = Some(visuals_key);
        }

        let effective_reduced = self.effective_reduced_motion();
        let art_animating = self.artwork.poll_uploads(ctx, effective_reduced);
        ui_looks::render_mobile_shell(self, ctx);

        if let Some(frame_start) = hud_frame_start {
            self.perf_hud.record_frame_duration(frame_start.elapsed());
        }

        // True 0-wakeup idle scheduling via `nmp_gpu::RepaintPolicy`
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        let has_user_input = ctx.input(|i| {
            !i.events.is_empty() || i.pointer.any_down() || i.pointer.delta() != egui::Vec2::ZERO
        });
        if has_user_input {
            self.repaint_policy.record_interaction(now_ms);
        }

        let (playing, _, _) = self.playback_progress();
        self.repaint_policy.set_playing(playing);
        self.repaint_policy.set_active_animation(art_animating);

        let decision = self.repaint_policy.on_frame_painted(now_ms);
        self.last_repaint_decision = decision;

        let mut next_wait: Option<Duration> = decision.as_duration();

        // Single exact wakeup to auto-dismiss an active snackbar (never a permanent idle timer!)
        if let Some((_, shown_at)) = &self.snackbar {
            let remaining = Duration::from_secs(4).saturating_sub(shown_at.elapsed());
            let wake = remaining.max(Duration::from_millis(50));
            next_wait = Some(match next_wait {
                Some(cur) => cur.min(wake),
                None => wake,
            });
        }

        // Bounded check ONLY while waiting for an external OAuth deep-link, MediaStore scan, or SAF picker
        let saf_pending = self.transfer_ui.as_ref().is_some_and(|t| t.is_saf_pending());
        #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
        let oauth_pending = self.pending_oauth.is_some();
        #[cfg(not(any(feature = "provider-youtube", feature = "provider-spotify-live")))]
        let oauth_pending = false;
        if oauth_pending || self.mediastore_scan_pending || saf_pending {
            let poll = Duration::from_millis(350);
            next_wait = Some(match next_wait {
                Some(cur) => cur.min(poll),
                None => poll,
            });
        }

        if offline_active_downloads {
            let dl_poll = Duration::from_millis(120);
            next_wait = Some(match next_wait {
                Some(cur) => cur.min(dl_poll),
                None => dl_poll,
            });
        }

        if let Some(delay) = next_wait {
            if delay.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(delay);
            }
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

            let apply_cmd = |cmd: AudioCmd,
                             engine: &mut AudioEngine<MobileAudioOutput>,
                             mode: &mut AudioMode,
                             local_playing: &mut bool,
                             stream_playing: &mut bool,
                             stream_queue: &mut VecDeque<(AudioFormat, Vec<f32>)>,
                             stream_eq: &mut TenBandEq,
                             stream_eq_enabled: &mut bool,
                             stream_pos_ms: &mut u64| {
                match cmd {
                    AudioCmd::LoadFile {
                        path,
                        policy: pol,
                        dsp_allowed,
                        eq_enabled,
                        eq_gains,
                    } => {
                        stream_queue.clear();
                        *stream_playing = false;
                        if engine.load_file(&path, pol).is_ok() {
                            let _ = engine.set_eq_enabled(eq_enabled && dsp_allowed);
                            for (i, g) in eq_gains.iter().enumerate() {
                                engine.eq_mut().set_band_gain(i, *g);
                            }
                            *local_playing = true;
                            *mode = AudioMode::LocalEngine;
                        }
                    }
                    AudioCmd::StartStream {
                        eq_enabled,
                        eq_gains,
                    } => {
                        let _ = engine.unload();
                        *local_playing = false;
                        stream_queue.clear();
                        *stream_eq_enabled = eq_enabled;
                        for (i, g) in eq_gains.iter().enumerate() {
                            stream_eq.set_band_gain(i, *g);
                        }
                        *stream_pos_ms = 0;
                        *stream_playing = true;
                        *mode = AudioMode::LiveStream;
                    }
                    AudioCmd::PushStreamPcm { format, samples } => {
                        if *mode == AudioMode::LiveStream && stream_queue.len() < 32 {
                            stream_queue.push_back((format, samples));
                        }
                    }
                    AudioCmd::SetPlaying(p) => match *mode {
                        AudioMode::LocalEngine => *local_playing = p,
                        AudioMode::LiveStream => *stream_playing = p,
                        AudioMode::Idle => {}
                    },
                    AudioCmd::Stop => {
                        let _ = engine.unload();
                        *local_playing = false;
                        stream_queue.clear();
                        *stream_playing = false;
                        *mode = AudioMode::Idle;
                    }
                    AudioCmd::SeekMs(ms) => {
                        if *mode == AudioMode::LocalEngine {
                            let _ = engine.seek_ms(ms);
                        }
                    }
                    AudioCmd::SetEq {
                        dsp_allowed,
                        enabled,
                        gains,
                    } => {
                        *stream_eq_enabled = enabled && dsp_allowed;
                        let _ = engine.set_eq_enabled(enabled && dsp_allowed);
                        for (i, g) in gains.iter().enumerate() {
                            stream_eq.set_band_gain(i, *g);
                            engine.eq_mut().set_band_gain(i, *g);
                        }
                    }
                }
            };

            while !stop_flag.load(Ordering::Relaxed) {
                let is_active = (mode == AudioMode::LocalEngine && local_playing)
                    || (mode == AudioMode::LiveStream && stream_playing);

                if !is_active {
                    // Publish settled idle/paused telemetry once, then block on `rx.recv()` (0 CPU wakeups!)
                    {
                        let mut t = telemetry.lock();
                        t.playing = false;
                        match mode {
                            AudioMode::LocalEngine => {
                                t.position_ms = engine.position_ms();
                                t.duration_ms = engine.duration_ms();
                            }
                            AudioMode::LiveStream => {
                                t.position_ms = stream_pos_ms;
                                t.duration_ms = 0;
                            }
                            AudioMode::Idle => {
                                t.position_ms = 0;
                                t.duration_ms = 0;
                            }
                        }
                    }
                    match rx.recv() {
                        Ok(cmd) => {
                            if stop_flag.load(Ordering::Relaxed) {
                                break;
                            }
                            apply_cmd(
                                cmd,
                                &mut engine,
                                &mut mode,
                                &mut local_playing,
                                &mut stream_playing,
                                &mut stream_queue,
                                &mut stream_eq,
                                &mut stream_eq_enabled,
                                &mut stream_pos_ms,
                            );
                        }
                        Err(_) => break,
                    }
                    continue;
                }

                // Drain any pending commands while actively playing
                while let Ok(cmd) = rx.try_recv() {
                    apply_cmd(
                        cmd,
                        &mut engine,
                        &mut mode,
                        &mut local_playing,
                        &mut stream_playing,
                        &mut stream_queue,
                        &mut stream_eq,
                        &mut stream_eq_enabled,
                        &mut stream_pos_ms,
                    );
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
                        drop(t);
                        if local_playing {
                            std::thread::sleep(Duration::from_millis(8));
                        }
                    }
                    AudioMode::LiveStream => {
                        if stream_playing {
                            if let Some((fmt, mut samples)) = stream_queue.pop_front() {
                                if stream_eq_enabled {
                                    stream_eq.set_sample_rate(fmt.sample_rate_hz);
                                    stream_eq.process_interleaved(
                                        &mut samples,
                                        usize::from(fmt.channels),
                                    );
                                }
                                let _ = engine.output_mut().set_format(fmt);
                                let _ = engine.output_mut().write_samples(&samples);
                                let frames = samples.len() / usize::from(fmt.channels.max(1));
                                stream_pos_ms = stream_pos_ms.saturating_add(
                                    (frames as u64 * 1000) / u64::from(fmt.sample_rate_hz.max(1)),
                                );
                                let mut t = telemetry.lock();
                                t.playing = stream_playing;
                                t.position_ms = stream_pos_ms;
                                t.duration_ms = 0;
                            } else {
                                // Block waiting for next decoded PCM chunk or command (no spin!)
                                {
                                    let mut t = telemetry.lock();
                                    t.playing = stream_playing;
                                    t.position_ms = stream_pos_ms;
                                    t.duration_ms = 0;
                                }
                                if let Ok(cmd) = rx.recv_timeout(Duration::from_millis(40)) {
                                    apply_cmd(
                                        cmd,
                                        &mut engine,
                                        &mut mode,
                                        &mut local_playing,
                                        &mut stream_playing,
                                        &mut stream_queue,
                                        &mut stream_eq,
                                        &mut stream_eq_enabled,
                                        &mut stream_pos_ms,
                                    );
                                }
                            }
                        }
                    }
                    AudioMode::Idle => {}
                }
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

    #[cfg(any(feature = "provider-youtube", feature = "provider-spotify-live"))]
    #[test]
    fn oauth_strict_validation_checks_state_before_error_and_blocks_replay() {
        let mut seen = HashSet::new();

        // Forged `?error=access_denied` with wrong/missing state MUST be Rejected (not Cancelled!)
        let forged_err = validate_oauth_callback_strict(
            "zerologmusic://callback?error=access_denied&state=wrong",
            MOBILE_OAUTH_REDIRECT_URI,
            "st1",
            &mut seen,
        );
        assert!(matches!(forged_err, OAuthCallbackResult::Rejected(_)));

        let missing_state_err = validate_oauth_callback_strict(
            "zerologmusic://callback?error=access_denied",
            MOBILE_OAUTH_REDIRECT_URI,
            "st1",
            &mut seen,
        );
        assert!(matches!(
            missing_state_err,
            OAuthCallbackResult::Rejected(_)
        ));

        // Valid callback still succeeds because forged errors did NOT consume `st1`
        let ok = validate_oauth_callback_strict(
            "zerologmusic://callback?code=abc123&state=st1",
            MOBILE_OAUTH_REDIRECT_URI,
            "st1",
            &mut seen,
        );
        assert_eq!(
            ok,
            OAuthCallbackResult::Authorized {
                code: "abc123".to_string()
            }
        );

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

        // Genuine user cancellation WITH matching state is reported honestly
        let cancel = validate_oauth_callback_strict(
            "zerologmusic://callback?error=access_denied&state=st2",
            MOBILE_OAUTH_REDIRECT_URI,
            "st2",
            &mut seen,
        );
        assert_eq!(cancel, OAuthCallbackResult::Cancelled);
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn oauth_forged_callback_preserves_pending_oauth_and_enforces_5min_ttl() {
        let mut app = MobileMusicApp::new(None);
        let pkce = PkceChallenge::generate();
        let valid_state = pkce.state.clone();
        app.pending_oauth = Some(PendingOAuth {
            provider: ProviderId::YouTubeMusic,
            client_id: "test-client".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            redirect_uri: MOBILE_OAUTH_REDIRECT_URI.to_string(),
            pkce,
            created_at: Instant::now(),
        });

        // Forged callback with wrong state MUST NOT consume pending_oauth
        app.handle_oauth_callback_url("zerologmusic://callback?error=access_denied&state=forged");
        assert!(app.pending_oauth.is_some());
        assert_ne!(app.youtube_state, ConnectionState::Cancelled);

        // Legitimate cancellation with matching state consumes pending_oauth
        app.handle_oauth_callback_url(&format!(
            "zerologmusic://callback?error=access_denied&state={valid_state}"
        ));
        assert!(app.pending_oauth.is_none());
        assert_eq!(app.youtube_state, ConnectionState::Cancelled);

        // Expired pending_oauth (> 5 minutes) is rejected and sets ConnectionState::Expired
        let pkce2 = PkceChallenge::generate();
        let st2 = pkce2.state.clone();
        app.pending_oauth = Some(PendingOAuth {
            provider: ProviderId::YouTubeMusic,
            client_id: "test-client".to_string(),
            token_url: "https://oauth2.googleapis.com/token".to_string(),
            redirect_uri: MOBILE_OAUTH_REDIRECT_URI.to_string(),
            pkce: pkce2,
            created_at: Instant::now() - Duration::from_secs(301),
        });
        app.handle_oauth_callback_url(&format!("zerologmusic://callback?code=xyz&state={st2}"));
        assert!(app.pending_oauth.is_none());
        assert_eq!(app.youtube_state, ConnectionState::Expired);
    }

    #[test]
    fn legacy_v020_plaintext_secrets_are_scrubbed_on_startup_load() {
        let dir = std::env::temp_dir().join(format!(
            "nmp_mobile_scrub_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let prefs_path = dir.join("mobile_prefs.json");
        let legacy_json = r#"{
            "layout": "Classic",
            "workspace": "LocalAndRadio",
            "dismiss_welcome": true,
            "spotify_token": "BQA-secret-plaintext-token",
            "spotify_client_id": "deadbeef1234"
        }"#;
        std::fs::write(&prefs_path, legacy_json).expect("write legacy prefs");

        let app = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app.layout, LayoutMode::Classic);
        assert!(app.dismiss_welcome);

        let rewritten = std::fs::read_to_string(&prefs_path).expect("read scrubbed prefs");
        assert!(!rewritten.contains("spotify_token"));
        assert!(!rewritten.contains("spotify_client_id"));
        assert!(!rewritten.contains("BQA-secret-plaintext-token"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(
        feature = "provider-youtube",
        any(feature = "provider-spotify-gated", feature = "provider-spotify-live")
    ))]
    #[test]
    fn spotify_base62_validation_and_provider_partitioned_cleanup() {
        assert!(connectors::is_valid_spotify_base62_id(
            "37i9dQZF1DXcBWIGoYBM5M"
        ));
        assert!(!connectors::is_valid_spotify_base62_id(""));
        assert!(!connectors::is_valid_spotify_base62_id("../me/player"));
        assert!(!connectors::is_valid_spotify_base62_id("abc?limit=1"));

        let mut app = MobileMusicApp::new(None);
        let ctx = egui::Context::default();
        app.playlist_covers.insert(
            (ProviderId::Spotify, "pl1".to_string()),
            "https://i.scdn.co/image/sp".to_string(),
        );
        app.playlist_covers.insert(
            (ProviderId::YouTubeMusic, "pl1".to_string()),
            "https://i.ytimg.com/vi/yt".to_string(),
        );
        app.artwork.insert_test_entry(
            &ctx,
            ProviderId::Spotify,
            "https://i.scdn.co/image/sp",
            32,
            32,
        );
        app.artwork.insert_test_entry(
            &ctx,
            ProviderId::YouTubeMusic,
            "https://i.ytimg.com/vi/yt",
            32,
            32,
        );

        app.handle_session_expired(ProviderId::YouTubeMusic, "401 expired".to_string());
        assert_eq!(app.youtube_state, ConnectionState::Expired);
        assert!(app
            .playlist_cover_url(ProviderId::YouTubeMusic, "pl1")
            .is_none());
        assert!(app.playlist_cover_url(ProviderId::Spotify, "pl1").is_some());
        assert_eq!(app.artwork.cached_count(), 1);
    }

    #[test]
    fn artwork_ssrf_and_capped_failed_set() {
        assert!(artwork::validate_artwork_url("https://i.scdn.co/image/ab67616d").is_ok());
        assert!(artwork::validate_artwork_url("http://i.scdn.co/image/ab67616d").is_err());
        assert!(artwork::validate_artwork_url("https://127.0.0.1/secret.png").is_err());
        assert!(artwork::validate_artwork_url("https://169.254.169.254/latest").is_err());
        assert!(artwork::validate_artwork_url("https://[::1]/a.png").is_err());
        assert!(artwork::validate_artwork_url("https://user:pass@i.scdn.co/a.png").is_err());

        let mut pipe = ArtworkPipeline::new();
        let ctx = egui::Context::default();
        pipe.insert_test_entry(&ctx, ProviderId::Local, "https://example.com/cover.jpg", 32, 32);
        assert_eq!(pipe.cached_count(), 1);
        pipe.clear_all();
        assert_eq!(pipe.cached_count(), 0);
        for i in 0..(artwork::MAX_FAILED_ENTRIES + 50) {
            pipe.record_test_failure(ProviderId::Local, &format!("https://example.com/{i}.jpg"));
        }
        assert_eq!(pipe.failed_count(), artwork::MAX_FAILED_ENTRIES);
    }

    #[cfg(all(
        feature = "provider-youtube",
        any(feature = "provider-spotify-gated", feature = "provider-spotify-live")
    ))]
    #[test]
    fn provider_separation_never_mixes_spotify_and_youtube_in_lists_or_queues() {
        let mut app = MobileMusicApp::new(None);
        app.spotify_tracks
            .push(sample_track(ProviderId::Spotify, "sp1", "Spotify Song"));
        app.yt_tracks.push(sample_track(
            ProviderId::YouTubeMusic,
            "yt1",
            "YouTube Video",
        ));
        app.local_tracks.push(sample_track(
            ProviderId::Local,
            "/music/a.flac",
            "Local Track",
        ));

        app.switch_workspace(ActiveWorkspace::Spotify);
        assert_eq!(app.workspace_tracks().len(), 1);
        assert_eq!(app.workspace_tracks()[0].id.provider, ProviderId::Spotify);

        app.switch_workspace(ActiveWorkspace::YouTube);
        assert_eq!(app.workspace_tracks().len(), 1);
        assert_eq!(
            app.workspace_tracks()[0].id.provider,
            ProviderId::YouTubeMusic
        );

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

        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        {
            assert!(!PlaybackDomain::Spotify.allows_local_dsp());
            assert!(!PlaybackDomain::Spotify.allows_offline_audio_cache());
        }
        #[cfg(feature = "provider-youtube")]
        {
            assert!(!PlaybackDomain::YouTube.allows_local_dsp());
            assert!(!PlaybackDomain::YouTube.allows_background_audio());
        }

        assert_eq!(connectors::compute_backoff_ms(0, Some(3)), 3000);
        assert_eq!(connectors::compute_backoff_ms(0, Some(999)), 30_000);
        assert!(connectors::compute_backoff_ms(2, None) <= 10_000);
    }

    #[test]
    fn idle_app_reaches_zero_wakeup_repaint_wait_and_100k_virtualizes_fast() {
        let mut app = MobileMusicApp::new(None);
        app.dismiss_welcome = true;
        app.local_tracks = (0..100_000)
            .map(|i| {
                let mut t = sample_track(
                    ProviderId::Local,
                    &format!("/music/track_{i}.flac"),
                    &format!("Track {i}"),
                );
                t.album = format!("Album {}", i % 250);
                t
            })
            .collect();
        app.catalog_version += 1;

        let ctx = egui::Context::default();
        theme::install_mobile_fonts(&ctx);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(412.0, 915.0),
            )),
            ..Default::default()
        };

        // Render Classic tracks list (100,000 tracks virtualized) & Library local tracks/albums
        app.switch_layout(LayoutMode::Classic);
        app.classic_sub_tab = ClassicSubTab::Tracks;
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        let t0 = Instant::now();
        let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
        assert!(
            t0.elapsed().as_millis() < 150,
            "100k virtualized frame should render rapidly, took {:?}",
            t0.elapsed()
        );

        // Idle app with no input, no playback, no snackbar MUST settle to RepaintDecision::Wait (0 FPS!)
        app.snackbar = None;
        app.repaint_policy.last_interaction_ms = None;
        let _ = ctx.run(raw, |ctx| app.render_ui(ctx));
        assert_eq!(app.last_repaint_decision, RepaintDecision::Wait);
    }

    #[test]
    fn renders_portrait_landscape_all_themes_and_sheets_cleanly() {
        let mut app = MobileMusicApp::new(None);
        let ctx = egui::Context::default();
        theme::install_mobile_fonts(&ctx);

        let portrait = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(412.0, 915.0),
            )),
            ..Default::default()
        };
        let landscape = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(915.0, 412.0),
            )),
            ..Default::default()
        };

        assert!(app.should_show_welcome());
        let _ = ctx.run(portrait.clone(), |ctx| app.render_ui(ctx));

        app.dismiss_welcome = true;
        app.active_title = Some("Nightcall".to_string());
        app.active_subtitle = Some("Kavinsky".to_string());
        app.local_tracks.push(sample_track(
            ProviderId::Local,
            "/music/1.flac",
            "Nightcall",
        ));
        app.queue = app.local_tracks.clone();
        app.safe_insets = SafeInsets {
            left: 44.0,
            top: 28.0,
            right: 24.0,
            bottom: 16.0,
        };

        for theme_mode in MobileThemeMode::all() {
            app.set_theme_mode(theme_mode);
            for raw in [&portrait, &landscape] {
                for layout in [
                    LayoutMode::Library,
                    LayoutMode::Discovery,
                    LayoutMode::Classic,
                ] {
                    app.switch_layout(layout);
                    let workspaces = [
                        ActiveWorkspace::LocalAndRadio,
                        #[cfg(any(
                            feature = "provider-spotify-gated",
                            feature = "provider-spotify-live"
                        ))]
                        ActiveWorkspace::Spotify,
                        #[cfg(feature = "provider-youtube")]
                        ActiveWorkspace::YouTube,
                    ];
                    for ws in workspaces {
                        app.switch_workspace(ws);
                        for tab in [
                            MobileNavTab::Home,
                            MobileNavTab::Search,
                            MobileNavTab::Library,
                        ] {
                            app.nav_tab = tab;
                            let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                        }
                    }

                    app.profile_sheet_open = true;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.profile_sheet_open = false;

                    app.settings_sheet_open = true;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.settings_sheet_open = false;

                    app.privacy_sheet_open = true;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.privacy_sheet_open = false;

                    app.eq_sheet_open = true;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.eq_sheet_open = false;

                    app.now_playing_open = true;
                    app.now_playing_tab = NowPlayingTab::Player;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.now_playing_tab = NowPlayingTab::UpNext;
                    let _ = ctx.run(raw.clone(), |ctx| app.render_ui(ctx));
                    app.now_playing_open = false;
                }
            }
        }
    }

    #[test]
    fn background_media_service_and_lazy_youtube_prewarm_enforce_compliance() {
        let mut app = MobileMusicApp::new(None);
        // Zero cold-start overhead on local startup: YouTube prewarm MUST NOT run until YouTube tab is entered!
        #[cfg(feature = "provider-youtube")]
        assert!(!app.yt_prewarm_triggered);
        assert_eq!(
            app.compute_background_service_state(None),
            (false, String::new(), String::new(), false)
        );

        // Local playback enables foreground MediaPlaybackService
        let local = sample_track(ProviderId::Local, "/music/alpine.flac", "Alpine Echo");
        app.play_track_isolated(local.clone(), vec![local]);
        assert_eq!(
            app.compute_background_service_state(Some(true)),
            (
                true,
                "Alpine Echo".to_string(),
                "Artist".to_string(),
                true
            )
        );
        // Pausing keeps notification state updated to paused
        app.apply_media_command("pause");
        assert_eq!(
            app.compute_background_service_state(Some(false)),
            (
                true,
                "Alpine Echo".to_string(),
                "Artist".to_string(),
                false
            )
        );
        // Stopping tears down foreground MediaPlaybackService
        app.apply_media_command("stop");
        assert_eq!(
            app.compute_background_service_state(None),
            (false, String::new(), String::new(), false)
        );

        // Radio playback enables foreground MediaPlaybackService
        app.play_radio_station_at(0);
        let radio_state = app.compute_background_service_state(Some(true));
        assert!(radio_state.0);
        assert!(radio_state.3);

        #[cfg(feature = "provider-youtube")]
        {
            // Entering YouTube tab lazily prewarms official IFrame shell
            app.switch_workspace(ActiveWorkspace::YouTube);
            assert!(app.yt_prewarm_triggered);

            // HARD COMPLIANCE GUARD: Starting YouTube playback MUST immediately disable MediaPlaybackService!
            let yt = sample_track(ProviderId::YouTubeMusic, "dQw4w9WgXcQ", "YT Video");
            app.play_track_isolated(yt.clone(), vec![yt]);
            assert_eq!(
                app.compute_background_service_state(Some(true)),
                (false, String::new(), String::new(), false)
            );
            assert!(!app.bg_allowed_flag.load(Ordering::Acquire));
            // Media notification controls MUST NEVER reactivate background service for YouTube
            app.apply_media_command("play");
            assert_eq!(
                app.compute_background_service_state(Some(true)),
                (false, String::new(), String::new(), false)
            );
        }
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn mobile_youtube_dev_oauth_client_id_keystore_and_settings_redirect() {
        #[cfg(not(target_os = "android"))]
        {
            TEST_SECURE_STORE.with(|s| s.borrow_mut().clear());
            TEST_LAST_OPENED_URL.with(|u| *u.borrow_mut() = None);
        }

        let dir = std::env::temp_dir().join(format!(
            "nmp_mobile_yt_dev_oauth_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);

        let mut app = MobileMusicApp::new(Some(dir.clone()));
        app.youtube_client_id_input.clear();

        if COMPILED_YOUTUBE_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            assert!(app.effective_youtube_client_id().is_none());
            app.start_youtube_one_click_login();
            assert!(app.settings_sheet_open);
            assert!(app.oauth_setup_highlight);
            assert!(app.pending_oauth.is_none());
            #[cfg(not(target_os = "android"))]
            assert!(
                TEST_LAST_OPENED_URL.with(|u| u.borrow().is_none()),
                "missing Client ID MUST NOT auto-launch music.youtube.com"
            );
        }

        // Save valid personal Developer OAuth Client ID into Android Keystore (NEVER mobile_prefs.json!)
        let test_cid = "9876543210-android.apps.googleusercontent.com";
        app.youtube_client_id_input = format!("  {test_cid}  ");
        assert!(app.save_youtube_client_id());
        assert_eq!(app.effective_youtube_client_id().as_deref(), Some(test_cid));
        app.persist_prefs();

        let prefs_raw =
            std::fs::read_to_string(dir.join("mobile_prefs.json")).expect("mobile prefs written");
        assert!(!prefs_raw.contains("youtube_client_id"));
        assert!(!prefs_raw.contains(test_cid));

        // Startup restore from Keystore into fresh instance
        let mut app2 = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app2.effective_youtube_client_id().as_deref(), Some(test_cid));

        app2.start_youtube_one_click_login();
        assert!(app2.pending_oauth.is_some());
        assert!(!app2.settings_sheet_open);
        #[cfg(not(target_os = "android"))]
        {
            let opened = TEST_LAST_OPENED_URL
                .with(|u| u.borrow().clone())
                .expect("Google OAuth PKCE URL opened");
            assert!(opened.starts_with("https://accounts.google.com/o/oauth2/v2/auth"));
            assert!(opened.contains("code_challenge_method=S256"));
            assert!(opened.contains("com.googleusercontent.apps.9876543210-android%3A%2Foauth2redirect"));
            assert!(opened.contains(test_cid));
            assert!(!opened.contains("client_secret"));
        }

        // Clear wipes Keystore entry
        app2.clear_youtube_client_id();
        assert!(load_secure_token(SECURE_KEY_YOUTUBE_CLIENT_ID).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "provider-spotify-live")]
    #[test]
    fn mobile_spotify_dev_oauth_client_id_keystore_and_settings_redirect() {
        #[cfg(not(target_os = "android"))]
        {
            TEST_SECURE_STORE.with(|s| s.borrow_mut().clear());
            TEST_LAST_OPENED_URL.with(|u| *u.borrow_mut() = None);
        }

        let dir = std::env::temp_dir().join(format!(
            "nmp_mobile_sp_dev_oauth_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);

        let mut app = MobileMusicApp::new(Some(dir.clone()));
        app.spotify_client_id_input.clear();

        if COMPILED_SPOTIFY_CLIENT_ID
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_none()
        {
            assert!(app.effective_spotify_client_id().is_none());
            app.start_spotify_one_click_login();
            assert!(app.settings_sheet_open);
            assert!(app.oauth_setup_highlight);
            assert!(app.pending_oauth.is_none());
            #[cfg(not(target_os = "android"))]
            assert!(
                TEST_LAST_OPENED_URL.with(|u| u.borrow().is_none()),
                "missing Client ID MUST NOT auto-launch open.spotify.com"
            );
        }

        let test_cid = "abcdef0123456789abcdef0123456789";
        app.spotify_client_id_input = format!("  {test_cid}  ");
        assert!(app.save_spotify_client_id());
        assert_eq!(app.effective_spotify_client_id().as_deref(), Some(test_cid));
        app.persist_prefs();

        let prefs_raw =
            std::fs::read_to_string(dir.join("mobile_prefs.json")).expect("mobile prefs written");
        assert!(!prefs_raw.contains("spotify_client_id"));
        assert!(!prefs_raw.contains(test_cid));

        let mut app2 = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app2.effective_spotify_client_id().as_deref(), Some(test_cid));

        app2.start_spotify_one_click_login();
        assert!(app2.pending_oauth.is_some());
        assert!(!app2.settings_sheet_open);
        #[cfg(not(target_os = "android"))]
        {
            let opened = TEST_LAST_OPENED_URL
                .with(|u| u.borrow().clone())
                .expect("Spotify OAuth PKCE URL opened");
            assert!(opened.starts_with("https://accounts.spotify.com/authorize"));
            assert!(opened.contains("code_challenge_method=S256"));
            assert!(opened.contains("zerologmusic%3A%2F%2Fcallback"));
            assert!(opened.contains(test_cid));
            assert!(opened.contains(
                "scope=playlist-read-private+user-library-read+user-read-playback-state+user-modify-playback-state"
            ));
            assert!(!opened.contains("client_secret"));
        }

        app2.clear_spotify_client_id();
        assert!(load_secure_token(SECURE_KEY_SPOTIFY_CLIENT_ID).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(all(feature = "provider-spotify-gated", not(feature = "provider-spotify-live")))]
    #[test]
    fn mobile_multi_service_preserves_spotify_policy_handoff() {
        #[cfg(not(target_os = "android"))]
        TEST_LAST_OPENED_URL.with(|u| *u.borrow_mut() = None);

        let mut app = MobileMusicApp::new(None);
        app.start_spotify_one_click_login();
        assert!(matches!(app.spotify_state, ConnectionState::Unavailable(_)));
        #[cfg(not(target_os = "android"))]
        assert_eq!(
            TEST_LAST_OPENED_URL.with(|u| u.borrow().clone()).as_deref(),
            Some("https://open.spotify.com/")
        );
    }

    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    #[test]
    fn shortcuts_deduplicate_playlists_and_status_cards_fit_380dp_phone_width() {
        let mut app = MobileMusicApp::new(None);
        app.dismiss_welcome = true;

        #[cfg(feature = "provider-youtube")]
        {
            app.switch_workspace(ActiveWorkspace::YouTube);
            let mk_pl = |id: &str, name: &str| Playlist {
                id: TrackRef::new(
                    ProviderId::YouTubeMusic,
                    AccountId::new("youtube-oauth"),
                    id.to_string(),
                ),
                name: name.to_string(),
                description: None,
                owner: Some("Luca".to_string()),
                track_count: 10,
                tracks: Vec::new(),
                editable: false,
            };
            app.yt_playlists = vec![
                mk_pl("PL_1", "Synthwave Drive"),
                mk_pl("PL_1", "Synthwave Drive"),
                mk_pl("PL_2", "synthwave drive"),
                mk_pl("PL_3", "Late Night Acoustic"),
            ];
            let shortcuts = app.build_shortcuts();
            assert_eq!(shortcuts.len(), 2);
            assert_eq!(shortcuts[0].title, "Synthwave Drive");
            assert_eq!(shortcuts[1].title, "Late Night Acoustic");
        }

        // Verify disconnected provider status cards never overflow horizontally on 380 dp phone width
        let ctx = egui::Context::default();
        theme::install_mobile_fonts(&ctx);
        let phone = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(380.0, 844.0),
            )),
            ..Default::default()
        };
        let cloud_workspaces = [
            #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
            ActiveWorkspace::Spotify,
            #[cfg(feature = "provider-youtube")]
            ActiveWorkspace::YouTube,
        ];
        for ws in cloud_workspaces {
            app.switch_workspace(ws);
            app.nav_tab = MobileNavTab::Home;
            let _ = ctx.run(phone.clone(), |ctx| app.render_ui(ctx));
            let used = ctx.used_rect();
            assert!(
                used.right() <= 380.5,
                "status card for {ws:?} overflowed 380dp phone width: right={}",
                used.right()
            );
        }
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn youtube_prewarm_triggers_on_startup_when_youtube_workspace_or_token_restored() {
        #[cfg(not(target_os = "android"))]
        TEST_SECURE_STORE.with(|s| s.borrow_mut().clear());

        let dir = std::env::temp_dir().join(format!(
            "nmp_mobile_yt_prewarm_startup_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let prefs_json = r#"{
            "layout": "Library",
            "workspace": "YouTube",
            "dismiss_welcome": true
        }"#;
        std::fs::write(dir.join("mobile_prefs.json"), prefs_json).expect("write yt prefs");

        let app_ws = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app_ws.workspace, ActiveWorkspace::YouTube);
        assert!(app_ws.yt_prewarm_triggered);

        // Also test token restore on LocalAndRadio workspace triggers prewarm immediately
        let prefs_local = r#"{
            "layout": "Library",
            "workspace": "LocalAndRadio",
            "dismiss_welcome": true
        }"#;
        std::fs::write(dir.join("mobile_prefs.json"), prefs_local).expect("write local prefs");
        assert!(save_secure_token(SECURE_KEY_YOUTUBE_TOKEN, "ya29.test_restored"));
        let app_tok = MobileMusicApp::new(Some(dir.clone()));
        assert!(app_tok.youtube_token.is_some());
        assert!(app_tok.yt_prewarm_triggered);

        delete_secure_token(SECURE_KEY_YOUTUBE_TOKEN);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mobile_wave8a_lazy_sheets_power_profiles_perf_hud_and_back_navigation() {
        let dir = std::env::temp_dir().join(format!(
            "nmp_mobile_wave8a_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&dir);

        let mut app = MobileMusicApp::new(Some(dir.clone()));
        assert!(app.transfer_ui.is_none(), "transfer_ui MUST be lazy None at boot");
        assert!(app.offline_ui.is_none(), "offline_ui MUST be lazy None at boot");
        assert_eq!(app.performance_profile, PerformanceProfile::Automatic);
        assert!(!app.perf_hud.is_enabled(), "Perf HUD MUST default disabled");

        // Persist profile & opt-in HUD cleanly in mobile_prefs.json (zero secrets!)
        app.set_performance_profile(PerformanceProfile::Eco);
        app.set_perf_hud_enabled(true);
        assert!(app.perf_hud.is_enabled());

        let app2 = MobileMusicApp::new(Some(dir.clone()));
        assert_eq!(app2.performance_profile, PerformanceProfile::Eco);
        assert!(app2.perf_hud.is_enabled());
        assert!(app2.transfer_ui.is_none());
        assert!(app2.offline_ui.is_none());

        // Render Transfer sheet, Offline sheet, Settings sheet, and Perf HUD in portrait & landscape
        let ctx = egui::Context::default();
        theme::install_mobile_fonts(&ctx);
        let phone = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(380.0, 844.0),
            )),
            ..Default::default()
        };
        let landscape = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(915.0, 412.0),
            )),
            ..Default::default()
        };

        app.dismiss_welcome = true;
        app.set_performance_profile(PerformanceProfile::ExtremePerformance);
        app.settings_sheet_open = true;
        let _ = ctx.run(phone.clone(), |ctx| app.render_ui(ctx));
        app.settings_sheet_open = false;

        app.transfer_sheet_open = true;
        for tab in [
            transfer_ui::TransferModeTab::ExportLocal,
            transfer_ui::TransferModeTab::ImportLocal,
            transfer_ui::TransferModeTab::ProviderPreview,
        ] {
            app.ensure_transfer_ui().mode_tab = tab;
            let _ = ctx.run(phone.clone(), |ctx| app.render_ui(ctx));
            let _ = ctx.run(landscape.clone(), |ctx| app.render_ui(ctx));
        }

        // Back (Escape) closes transfer_sheet_open cleanly
        let mut esc = phone.clone();
        esc.events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(esc.clone(), |ctx| app.render_ui(ctx));
        assert!(!app.transfer_sheet_open);

        app.offline_sheet_open = true;
        for &sec in offline_ui::OfflineSection::all() {
            app.ensure_offline_ui().active_section = sec;
            let _ = ctx.run(phone.clone(), |ctx| app.render_ui(ctx));
        }
        let _ = ctx.run(landscape, |ctx| app.render_ui(ctx));
        // Back (Escape) closes offline_sheet_open cleanly
        let _ = ctx.run(esc, |ctx| app.render_ui(ctx));
        assert!(!app.offline_sheet_open);

        // Verify Perf HUD snapshot reports zero telemetry
        let snap = app.perf_hud_snapshot();
        assert!(snap.enabled);
        assert!(!snap.telemetry_enabled);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
