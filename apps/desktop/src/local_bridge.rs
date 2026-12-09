//! Security-Hardened Lazy Loopback Bridge (`127.0.0.1:<ephemeral>`).
//!
//! - Compiled ONLY when an edition enables OAuth loopback or official YouTube IFrame playback
//!   (ZERO bridge code compiled in `edition-core`).
//! - YouTube IFrame / Edge routes & code are strictly gated under `feature = "provider-youtube"`
//!   (ZERO YouTube/IFrame/Edge code or strings compiled in `edition-spotify-proposal`).
//! - Uses OS-blocking `TcpListener::accept()` with clean shutdown wake (ZERO 30ms idle polling!).
//! - Enforces exact `Host: 127.0.0.1:<port>` on all routes, plus exact `Origin`,
//!   `Sec-Fetch-Site: same-origin`, `Content-Type: application/json`, and a 256-bit OS-CSPRNG
//!   per-session CSRF header token (`X-ZeroLog-Token`) on `/api/cmd` & `/api/state`.
//! - Emits `Content-Security-Policy`, `X-Frame-Options: DENY`, `Referrer-Policy`,
//!   `X-Content-Type-Options: nosniff`, and `Cache-Control: no-store` on every response.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use eframe::egui;
use nmp_auth::PkceChallenge;

#[cfg(feature = "provider-youtube")]
use std::sync::atomic::AtomicU64;
#[cfg(feature = "provider-youtube")]
use std::time::Instant;
#[cfg(feature = "provider-youtube")]
use parking_lot::{Condvar, Mutex};
#[cfg(feature = "provider-youtube")]
use serde::{Deserialize, Serialize};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_CONCURRENT_CONNECTIONS: usize = 16;
#[cfg(feature = "provider-youtube")]
const CMD_LONG_POLL_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone)]
pub enum BridgeEvent {
    OAuthCallback(String),
}

#[cfg(feature = "provider-youtube")]
#[derive(Debug, Clone, Serialize)]
pub struct YtBridgeCommand {
    pub seq: u64,
    pub video_id: String,
    pub playing: bool,
    pub seek_ms: Option<u64>,
}

#[cfg(feature = "provider-youtube")]
#[derive(Debug, Clone, Default, Deserialize)]
pub struct YtPlayerTelemetry {
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub position_ms: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub closing: bool,
}

struct AtomicCountGuard(Arc<AtomicUsize>);

impl Drop for AtomicCountGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_slot(counter: &Arc<AtomicUsize>, limit: usize) -> Option<AtomicCountGuard> {
    let mut cur = counter.load(Ordering::Acquire);
    loop {
        if cur >= limit {
            return None;
        }
        match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(AtomicCountGuard(Arc::clone(counter))),
            Err(observed) => cur = observed,
        }
    }
}

/// Validates a canonical 11-character YouTube video ID (`[A-Za-z0-9_-]{11}`).
#[cfg(feature = "provider-youtube")]
pub fn is_valid_youtube_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub struct LocalBridge {
    port: u16,
    stop: Arc<AtomicBool>,
    #[cfg(feature = "provider-youtube")]
    session_token: Arc<String>,
    #[cfg(feature = "provider-youtube")]
    cmd: Arc<Mutex<YtBridgeCommand>>,
    #[cfg(feature = "provider-youtube")]
    cmd_seq: Arc<AtomicU64>,
    #[cfg(feature = "provider-youtube")]
    cmd_notify: Arc<Condvar>,
    #[cfg(feature = "provider-youtube")]
    active_cmd_waiters: Arc<AtomicUsize>,
    #[cfg(feature = "provider-youtube")]
    telemetry: Arc<Mutex<YtPlayerTelemetry>>,
    #[cfg(feature = "provider-youtube")]
    last_player_heartbeat: Arc<Mutex<Option<Instant>>>,
}

impl Drop for LocalBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        #[cfg(feature = "provider-youtube")]
        self.cmd_notify.notify_all();
        // Unblock OS-blocking `listener.accept()` cleanly without polling.
        let _ = TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], self.port)),
            Duration::from_millis(150),
        );
    }
}

impl LocalBridge {
    /// Lazily starts the loopback-only HTTP bridge on `127.0.0.1:<preferred_port>` or
    /// ephemeral `127.0.0.1:0` with OS-blocking `accept()` (0 wakeups/sec at idle).
    pub fn start(
        event_tx: mpsc::Sender<BridgeEvent>,
        egui_ctx: Option<egui::Context>,
        preferred_port: Option<u16>,
    ) -> Option<Self> {
        let listener = match preferred_port.filter(|&p| p > 0) {
            Some(p) => TcpListener::bind(("127.0.0.1", p))
                .or_else(|_| TcpListener::bind("127.0.0.1:0"))
                .ok()?,
            None => TcpListener::bind("127.0.0.1:0").ok()?,
        };
        let port = listener.local_addr().ok()?.port();
        // Blocking accept(): zero polling wakeups while idle!
        let _ = listener.set_nonblocking(false);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);

        #[cfg(feature = "provider-youtube")]
        let session_token = Arc::new(PkceChallenge::generate().state);
        #[cfg(not(feature = "provider-youtube"))]
        let _keep_import = PkceChallenge::generate;

        #[cfg(feature = "provider-youtube")]
        let cmd = Arc::new(Mutex::new(YtBridgeCommand {
            seq: 0,
            video_id: String::new(),
            playing: false,
            seek_ms: None,
        }));
        #[cfg(feature = "provider-youtube")]
        let cmd_seq = Arc::new(AtomicU64::new(0));
        #[cfg(feature = "provider-youtube")]
        let cmd_notify = Arc::new(Condvar::new());
        #[cfg(feature = "provider-youtube")]
        let active_cmd_waiters = Arc::new(AtomicUsize::new(0));
        #[cfg(feature = "provider-youtube")]
        let close_gen_c = Arc::new(AtomicU64::new(0));
        #[cfg(feature = "provider-youtube")]
        let telemetry = Arc::new(Mutex::new(YtPlayerTelemetry::default()));
        #[cfg(feature = "provider-youtube")]
        let last_player_heartbeat = Arc::new(Mutex::new(None));

        let active_conns = Arc::new(AtomicUsize::new(0));

        #[cfg(feature = "provider-youtube")]
        let token_c = Arc::clone(&session_token);
        #[cfg(feature = "provider-youtube")]
        let cmd_c = Arc::clone(&cmd);
        #[cfg(feature = "provider-youtube")]
        let notify_c = Arc::clone(&cmd_notify);
        #[cfg(feature = "provider-youtube")]
        let waiters_c = Arc::clone(&active_cmd_waiters);
        #[cfg(feature = "provider-youtube")]
        let tel_c = Arc::clone(&telemetry);
        #[cfg(feature = "provider-youtube")]
        let hb_c = Arc::clone(&last_player_heartbeat);

        let _ = std::thread::Builder::new()
            .name("nmp-desktop-bridge".to_string())
            .spawn(move || {
                while !stop_c.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((mut stream, _addr)) => {
                            if stop_c.load(Ordering::Acquire) {
                                break;
                            }
                            let Some(conn_guard) =
                                try_acquire_slot(&active_conns, MAX_CONCURRENT_CONNECTIONS)
                            else {
                                let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                                send_response(
                                    &mut stream,
                                    "503 Service Unavailable",
                                    "text/plain; charset=utf-8",
                                    STRICT_STATIC_CSP,
                                    "Too many concurrent loopback connections",
                                );
                                continue;
                            };

                            let stop_w = Arc::clone(&stop_c);
                            let tx_w = event_tx.clone();
                            let ctx_w = egui_ctx.clone();
                            #[cfg(feature = "provider-youtube")]
                            let token_w = Arc::clone(&token_c);
                            #[cfg(feature = "provider-youtube")]
                            let cmd_w = Arc::clone(&cmd_c);
                            #[cfg(feature = "provider-youtube")]
                            let notify_w = Arc::clone(&notify_c);
                            #[cfg(feature = "provider-youtube")]
                            let waiters_w = Arc::clone(&waiters_c);
                            #[cfg(feature = "provider-youtube")]
                            let close_gen_w = Arc::clone(&close_gen_c);
                            #[cfg(feature = "provider-youtube")]
                            let tel_w = Arc::clone(&tel_c);
                            #[cfg(feature = "provider-youtube")]
                            let hb_w = Arc::clone(&hb_c);

                            let _ = std::thread::Builder::new()
                                .name("nmp-bridge-conn".to_string())
                                .spawn(move || {
                                    let _guard = conn_guard;
                                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                                    handle_connection(
                                        &mut stream,
                                        port,
                                        &stop_w,
                                        &tx_w,
                                        ctx_w.as_ref(),
                                        #[cfg(feature = "provider-youtube")]
                                        &token_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &cmd_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &notify_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &waiters_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &close_gen_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &tel_w,
                                        #[cfg(feature = "provider-youtube")]
                                        &hb_w,
                                    );
                                });
                        }
                        Err(_) => {
                            if stop_c.load(Ordering::Acquire) {
                                break;
                            }
                        }
                    }
                }
            });

        Some(Self {
            port,
            stop,
            #[cfg(feature = "provider-youtube")]
            session_token,
            #[cfg(feature = "provider-youtube")]
            cmd,
            #[cfg(feature = "provider-youtube")]
            cmd_seq,
            #[cfg(feature = "provider-youtube")]
            cmd_notify,
            #[cfg(feature = "provider-youtube")]
            active_cmd_waiters,
            #[cfg(feature = "provider-youtube")]
            telemetry,
            #[cfg(feature = "provider-youtube")]
            last_player_heartbeat,
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn oauth_redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    #[cfg(feature = "provider-youtube")]
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn session_token(&self) -> &str {
        &self.session_token
    }

    #[cfg(feature = "provider-youtube")]
    pub fn player_url(&self, video_id: &str) -> Option<String> {
        if !is_valid_youtube_video_id(video_id) {
            return None;
        }
        Some(format!(
            "http://127.0.0.1:{}/player?v={}",
            self.port, video_id
        ))
    }

    #[cfg(feature = "provider-youtube")]
    pub fn is_player_window_alive(&self) -> bool {
        if self.active_cmd_waiters.load(Ordering::Acquire) > 0 {
            return true;
        }
        self.last_player_heartbeat
            .lock()
            .map(|t| t.elapsed() < Duration::from_secs(4))
            .unwrap_or(false)
    }

    #[cfg(feature = "provider-youtube")]
    fn set_yt_command(&self, update: impl FnOnce(&mut YtBridgeCommand, u64)) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut c = self.cmd.lock();
            update(&mut c, seq);
        }
        self.cmd_notify.notify_all();
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_play_video(&self, video_id: &str) -> bool {
        if !is_valid_youtube_video_id(video_id) {
            return false;
        }
        self.set_yt_command(|c, seq| {
            *c = YtBridgeCommand {
                seq,
                video_id: video_id.to_string(),
                playing: true,
                seek_ms: None,
            };
        });
        if !self.is_player_window_alive() {
            if let Some(url) = self.player_url(video_id) {
                open_visible_player_window(&url, self.port);
            }
        }
        true
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_set_playing(&self, playing: bool) {
        self.set_yt_command(|c, seq| {
            c.seq = seq;
            c.playing = playing;
            c.seek_ms = None;
        });
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_seek_ms(&self, pos_ms: u64) {
        self.set_yt_command(|c, seq| {
            c.seq = seq;
            c.seek_ms = Some(pos_ms);
        });
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_stop(&self) {
        self.set_yt_command(|c, seq| {
            c.seq = seq;
            c.playing = false;
            c.video_id.clear();
            c.seek_ms = None;
        });
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_telemetry(&self) -> YtPlayerTelemetry {
        self.telemetry.lock().clone()
    }
}

/// Opens a visible (`>= 480x320`) official YouTube IFrame Player window via Edge App mode
/// on Windows (or direct OS non-shell browser opener elsewhere). Strictly validates the
/// loopback URL to `http://127.0.0.1:<port>/player...`.
#[cfg(feature = "provider-youtube")]
pub fn open_visible_player_window(url: &str, expected_port: u16) {
    let prefix = format!("http://127.0.0.1:{expected_port}/player");
    if !url.starts_with(&prefix) || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let app_arg = format!("--app={url}");
        let candidates = [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
            "msedge.exe",
        ];
        for bin in candidates {
            if std::process::Command::new(bin)
                .args([&app_arg, "--window-size=480,320"])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .is_ok()
            {
                return;
            }
        }
        let _ = std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn();
    }

    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }

    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
}

struct ParsedHttpRequest {
    method: String,
    target: String,
    headers: HashMap<String, String>,
    #[cfg_attr(not(feature = "provider-youtube"), allow(dead_code))]
    body: Vec<u8>,
}

/// Reads complete HTTP/1.1 headers and exact `Content-Length` body across split TCP reads.
fn read_http_request(stream: &mut TcpStream) -> Option<ParsedHttpRequest> {
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() >= MAX_HEADER_BYTES {
            return None;
        }
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..n]);
    };

    let head_str = std::str::from_utf8(&raw[..header_end]).ok()?;
    let mut lines = head_str.split("\r\n");
    let first_line = lines.next()?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((name, val)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), val.trim().to_string());
        }
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_BODY_BYTES {
        return None;
    }

    let body_start = header_end + 4;
    let mut body = raw[body_start..].to_vec();
    while body.len() < content_len {
        let needed = (content_len - body.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..needed]).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_len);

    Some(ParsedHttpRequest {
        method,
        target,
        headers,
        body,
    })
}

const STRICT_STATIC_CSP: &str =
    "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

#[allow(clippy::too_many_arguments)]
fn handle_connection(
    stream: &mut TcpStream,
    port: u16,
    #[cfg_attr(not(feature = "provider-youtube"), allow(unused_variables))] stop: &Arc<AtomicBool>,
    event_tx: &mpsc::Sender<BridgeEvent>,
    egui_ctx: Option<&egui::Context>,
    #[cfg(feature = "provider-youtube")] session_token: &str,
    #[cfg(feature = "provider-youtube")] cmd: &Arc<Mutex<YtBridgeCommand>>,
    #[cfg(feature = "provider-youtube")] cmd_notify: &Arc<Condvar>,
    #[cfg(feature = "provider-youtube")] active_cmd_waiters: &Arc<AtomicUsize>,
    #[cfg(feature = "provider-youtube")] player_close_gen: &Arc<AtomicU64>,
    #[cfg(feature = "provider-youtube")] telemetry: &Arc<Mutex<YtPlayerTelemetry>>,
    #[cfg(feature = "provider-youtube")] last_hb: &Arc<Mutex<Option<Instant>>>,
) {
    let Some(req) = read_http_request(stream) else {
        send_response(
            stream,
            "400 Bad Request",
            "text/plain; charset=utf-8",
            STRICT_STATIC_CSP,
            "Bad Request",
        );
        return;
    };

    // Enforce exact `Host: 127.0.0.1:<port>` on EVERY route (defeats DNS rebinding).
    let expected_host = format!("127.0.0.1:{port}");
    if req.headers.get("host").map(String::as_str) != Some(expected_host.as_str()) {
        send_response(
            stream,
            "403 Forbidden",
            "text/plain; charset=utf-8",
            STRICT_STATIC_CSP,
            "Forbidden: invalid Host header",
        );
        return;
    }

    let path = req.target.split('?').next().unwrap_or("/");

    if req.method == "GET" && path == "/callback" {
        let full_url = format!("http://127.0.0.1:{port}{}", req.target);
        let is_err = req.target.contains("error=");
        let _ = event_tx.send(BridgeEvent::OAuthCallback(full_url));
        if let Some(ctx) = egui_ctx {
            ctx.request_repaint();
        }
        let (title, msg) = if is_err {
            (
                "Anmeldung abgebrochen",
                "Die Anmeldung wurde abgebrochen oder abgelehnt. Du kannst dieses Fenster schliessen.",
            )
        } else {
            (
                "Anmeldung abgeschlossen",
                "Du kannst dieses Fenster jetzt schliessen und zu ZeroLog Music zurückkehren.",
            )
        };
        let html = format!(
            r#"<!doctype html><html><head><meta charset="utf-8"><title>ZeroLog Music</title>
<style>body{{background:#0E1014;color:#F3F5F8;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}}
.card{{background:#15181F;border:1px solid #2E3545;padding:32px 40px;border-radius:14px;text-align:center;max-width:420px}}
h1{{font-size:20px;margin:0 0 8px}}p{{color:#B8C0CC;font-size:14px;margin:0}}</style></head>
<body><div class="card"><h1>{title}</h1><p>{msg}</p></div></body></html>"#
        );
        send_response(
            stream,
            "200 OK",
            "text/html; charset=utf-8",
            STRICT_STATIC_CSP,
            &html,
        );
        return;
    }

    #[cfg(feature = "provider-youtube")]
    {
        if req.method == "GET" && path == "/player" {
            let query = req.target.split_once('?').map(|(_, q)| q).unwrap_or("");
            let raw_vid = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("v="))
                .unwrap_or("");
            if !raw_vid.is_empty() && !is_valid_youtube_video_id(raw_vid) {
                send_response(
                    stream,
                    "400 Bad Request",
                    "text/plain; charset=utf-8",
                    STRICT_STATIC_CSP,
                    "Invalid video_id",
                );
                return;
            }
            let init_vid = raw_vid;
            let nonce = PkceChallenge::generate().state;
            let player_csp = format!(
                "default-src 'none'; script-src 'nonce-{nonce}' https://www.youtube.com https://s.ytimg.com; \
                 frame-src https://www.youtube.com https://www.youtube-nocookie.com; \
                 style-src 'unsafe-inline'; connect-src 'self'; img-src https://i.ytimg.com https://*.ytimg.com; \
                 frame-ancestors 'none'; base-uri 'none'"
            );
            // Official visible YouTube IFrame Player API:
            // - Preconnect hints reduce TLS/DNS track-start overhead
            // - controls:1, origin in playerVars, min-width/height >= 220px
            // - auto-pauses when hidden OR window.innerWidth < 200 || window.innerHeight < 200
            // - instant Condvar long-poll `/api/cmd?wait_seq=<lastSeq>` (< 1 ms dispatch!)
            // - active-only telemetry timer (zero idle spam when paused!)
            // - authenticates /api/cmd and /api/state with 256-bit per-session X-ZeroLog-Token
            let html = format!(
                r#"<!doctype html><html><head><meta charset="utf-8"><title>ZeroLog Music · YouTube Player</title>
<link rel="preconnect" href="https://www.youtube.com">
<link rel="preconnect" href="https://www.youtube-nocookie.com">
<link rel="preconnect" href="https://s.ytimg.com">
<link rel="preconnect" href="https://i.ytimg.com">
<style>html,body,#p{{margin:0;padding:0;width:100%;height:100%;min-width:220px;min-height:220px;background:#0E1014;overflow:hidden;}}</style></head>
<body><div id="p"></div><script nonce="{nonce}">
var tag=document.createElement('script');tag.src='https://www.youtube.com/iframe_api';document.head.appendChild(tag);
var player=null,ytReady=false,lastSeq=0,curVid='{init_vid}',TOKEN='{session_token}',pendingCmd=null,stateTimer=null,closing=false,cmdAbort=null;
var HDR={{'Content-Type':'application/json','X-ZeroLog-Token':TOKEN}};
function isTooSmallOrHidden(){{return document.hidden||window.innerWidth<200||window.innerHeight<200;}}
function ensureStateTimer(active){{
  if(active&&!stateTimer){{stateTimer=setInterval(function(){{reportState(false);}},500);}}
  else if(!active&&stateTimer){{clearInterval(stateTimer);stateTimer=null;}}
}}
function reportState(isClosing){{
  try{{
    var playing=false,pos=0,dur=0;
    if(!isClosing&&player&&ytReady&&player.getPlayerState){{
      var st=player.getPlayerState();
      playing=(st===1||st===3);
      if(playing&&isTooSmallOrHidden()){{try{{player.pauseVideo();}}catch(_){{}}playing=false;ensureStateTimer(false);}}
      pos=Math.floor((player.getCurrentTime?player.getCurrentTime():0)*1000);
      dur=Math.floor((player.getDuration?player.getDuration():0)*1000);
    }}
    fetch('/api/state',{{method:'POST',headers:HDR,keepalive:!!isClosing,body:JSON.stringify({{video_id:isClosing?'':curVid,playing:playing,position_ms:pos,duration_ms:dur,closing:!!isClosing}})}}).catch(function(){{}});
  }}catch(_){{}}
}}
function enforceVisible(){{
  if(isTooSmallOrHidden()&&player&&player.pauseVideo){{
    try{{player.pauseVideo();}}catch(_){{}}
    ensureStateTimer(false);
    reportState(false);
  }}
}}
function applyCmd(c){{
  if(!c||c.seq<=lastSeq)return;
  lastSeq=c.seq;
  if(!player||!ytReady){{pendingCmd=c;return;}}
  try{{
    if(!c.video_id){{player.stopVideo();curVid='';ensureStateTimer(false);reportState(false);}}
    else if(c.video_id!==curVid){{
      curVid=c.video_id;
      if(!isTooSmallOrHidden()){{player.loadVideoById(curVid);ensureStateTimer(true);}}
      else{{player.cueVideoById(curVid);ensureStateTimer(false);}}
    }}
    else if(typeof c.seek_ms==='number'){{player.seekTo(c.seek_ms/1000.0,true);reportState(false);}}
    else if(c.playing&&!isTooSmallOrHidden()){{
      var st=player.getPlayerState?player.getPlayerState():-1;
      if(st!==1&&st!==3){{player.playVideo();}}
      ensureStateTimer(true);
    }}
    else{{player.pauseVideo();ensureStateTimer(false);reportState(false);}}
  }}catch(_){{}}
}}
function onYouTubeIframeAPIReady(){{
  player=new YT.Player('p',{{width:'100%',height:'100%',videoId:curVid,
    playerVars:{{autoplay:1,playsinline:1,controls:1,rel:0,origin:window.location.origin}},
    events:{{
      onReady:function(e){{
        ytReady=true;
        if(pendingCmd){{var c=pendingCmd;pendingCmd=null;lastSeq=Math.max(0,c.seq-1);applyCmd(c);}}
        else if(!isTooSmallOrHidden()){{try{{e.target.playVideo();ensureStateTimer(true);}}catch(_){{}}}}
        reportState(false);
      }},
      onStateChange:function(e){{
        var active=(e.data===1||e.data===3);
        if(active&&isTooSmallOrHidden()){{try{{e.target.pauseVideo();}}catch(_){{}}active=false;}}
        ensureStateTimer(active);
        reportState(false);
      }}
    }}}});
}}
async function cmdLoop(){{
  while(!closing){{
    try{{
      cmdAbort=typeof AbortController!=='undefined'?new AbortController():null;
      var opts={{method:'POST',headers:HDR,body:'{{}}'}};
      if(cmdAbort){{opts.signal=cmdAbort.signal;}}
      var r=await fetch('/api/cmd?wait_seq='+lastSeq,opts);
      if(!r.ok){{await new Promise(function(res){{setTimeout(res,250);}});continue;}}
      var c=await r.json();
      enforceVisible();
      if(c&&c.seq>lastSeq){{applyCmd(c);}}
    }}catch(_){{
      if(closing)break;
      await new Promise(function(res){{setTimeout(res,250);}});
    }}
  }}
}}
document.addEventListener('visibilitychange',enforceVisible);
window.addEventListener('resize',enforceVisible);
window.addEventListener('pagehide',function(){{closing=true;ensureStateTimer(false);if(cmdAbort){{try{{cmdAbort.abort();}}catch(_){{}}}}reportState(true);}});
cmdLoop();
</script></body></html>"#
            );
            send_response(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                &player_csp,
                &html,
            );
            return;
        }

        if (req.method == "GET" || req.method == "POST") && path == "/api/cmd" {
            if let Some((status, msg)) = validate_api_headers(&req.headers, port, session_token) {
                send_response(
                    stream,
                    status,
                    "application/json",
                    STRICT_STATIC_CSP,
                    msg,
                );
                return;
            }
            *last_hb.lock() = Some(Instant::now());

            let wait_seq = req.target.split_once('?').and_then(|(_, q)| {
                q.split('&')
                    .find_map(|pair| pair.strip_prefix("wait_seq="))
                    .and_then(|v| v.parse::<u64>().ok())
            });

            let (snapshot, long_poll_close_gen) = if let Some(since_seq) = wait_seq {
                active_cmd_waiters.fetch_add(1, Ordering::AcqRel);
                let _waiter_guard = AtomicCountGuard(Arc::clone(active_cmd_waiters));
                let init_close_gen = player_close_gen.load(Ordering::Acquire);
                let deadline = Instant::now() + CMD_LONG_POLL_TIMEOUT;
                let mut guard = cmd.lock();
                while guard.seq <= since_seq
                    && !stop.load(Ordering::Acquire)
                    && player_close_gen.load(Ordering::Acquire) == init_close_gen
                {
                    if cmd_notify.wait_until(&mut guard, deadline).timed_out() {
                        break;
                    }
                }
                (guard.clone(), Some(init_close_gen))
            } else {
                (cmd.lock().clone(), None)
            };

            let peer_open = long_poll_close_gen.is_none() || is_peer_still_open(stream);
            let json = serde_json::to_string(&snapshot).unwrap_or_else(|_| "{}".to_string());
            let sent_ok =
                send_response(stream, "200 OK", "application/json", STRICT_STATIC_CSP, &json);
            // Refresh `last_hb` ONLY when the peer is still connected AND `send_response`
            // succeeded so abrupt browser SIGKILL without `pagehide` expires timely instead
            // of falsely extending the heartbeat window.
            if peer_open && sent_ok {
                if let Some(init_close_gen) = long_poll_close_gen {
                    if !stop.load(Ordering::Acquire)
                        && player_close_gen.load(Ordering::Acquire) == init_close_gen
                    {
                        *last_hb.lock() = Some(Instant::now());
                    }
                }
            }
            return;
        }

        if req.method == "POST" && path == "/api/state" {
            if let Some((status, msg)) = validate_api_headers(&req.headers, port, session_token) {
                send_response(
                    stream,
                    status,
                    "application/json",
                    STRICT_STATIC_CSP,
                    msg,
                );
                return;
            }
            let mut player_closing = false;
            if let Ok(body_str) = std::str::from_utf8(&req.body) {
                if let Ok(t) = serde_json::from_str::<YtPlayerTelemetry>(body_str.trim()) {
                    player_closing = t.closing;
                    if t.video_id.is_empty() || is_valid_youtube_video_id(&t.video_id) {
                        *telemetry.lock() = t;
                    }
                }
            }
            if player_closing {
                *last_hb.lock() = None;
                player_close_gen.fetch_add(1, Ordering::AcqRel);
                cmd_notify.notify_all();
            } else {
                *last_hb.lock() = Some(Instant::now());
            }
            send_response(
                stream,
                "200 OK",
                "application/json",
                STRICT_STATIC_CSP,
                r#"{"ok":true}"#,
            );
            return;
        }
    }

    send_response(
        stream,
        "404 Not Found",
        "text/plain; charset=utf-8",
        STRICT_STATIC_CSP,
        "Not Found",
    );
}

#[cfg(feature = "provider-youtube")]
fn validate_api_headers(
    headers: &HashMap<String, String>,
    port: u16,
    expected_token: &str,
) -> Option<(&'static str, &'static str)> {
    let expected_origin = format!("http://127.0.0.1:{port}");
    if headers.get("origin").map(String::as_str) != Some(expected_origin.as_str()) {
        return Some(("403 Forbidden", r#"{"error":"invalid origin"}"#));
    }
    if headers.get("sec-fetch-site").map(String::as_str) != Some("same-origin") {
        return Some(("403 Forbidden", r#"{"error":"invalid sec-fetch-site"}"#));
    }
    let ct_ok = headers
        .get("content-type")
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        .unwrap_or(false);
    if !ct_ok {
        return Some((
            "415 Unsupported Media Type",
            r#"{"error":"content-type must be application/json"}"#,
        ));
    }
    let token_ok = headers
        .get("x-zerolog-token")
        .map(|tok| nmp_auth::constant_time_eq(tok.as_bytes(), expected_token.as_bytes()))
        .unwrap_or(false);
    if !token_ok {
        return Some(("403 Forbidden", r#"{"error":"invalid csrf token"}"#));
    }
    None
}

#[cfg(feature = "provider-youtube")]
fn is_peer_still_open(stream: &TcpStream) -> bool {
    let _ = stream.set_nonblocking(true);
    let open = match stream.peek(&mut [0u8; 1]) {
        Ok(0) => false,
        Ok(_) => true,
        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => true,
        Err(_) => false,
    };
    let _ = stream.set_nonblocking(false);
    open
}

fn send_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    csp: &str,
    body: &str,
) -> bool {
    let resp = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Content-Security-Policy: {csp}\r\n\
         X-Frame-Options: DENY\r\n\
         Referrer-Policy: strict-origin-when-cross-origin\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).is_ok() && stream.flush().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send_raw_request(port: u16, raw: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback bridge");
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        s.flush().unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn bridge_enforces_host_header_and_security_headers() {
        let (tx, _rx) = mpsc::channel();
        let bridge = LocalBridge::start(tx, None, None).expect("start bridge");
        let port = bridge.port();

        // Evil Host (DNS rebinding attempt) must be rejected with 403
        let bad_host = send_raw_request(
            port,
            "GET /callback?code=x&state=y HTTP/1.1\r\nHost: evil.attacker:80\r\n\r\n",
        );
        assert!(bad_host.starts_with("HTTP/1.1 403 Forbidden"), "{bad_host}");
        assert!(bad_host.contains("X-Frame-Options: DENY"));
        assert!(bad_host.contains("Content-Security-Policy:"));
        assert!(bad_host.contains("Referrer-Policy: strict-origin-when-cross-origin"));

        // Exact Host succeeds on /callback
        let ok_cb = send_raw_request(
            port,
            &format!("GET /callback?code=abc&state=xyz HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
        );
        assert!(ok_cb.starts_with("HTTP/1.1 200 OK"), "{ok_cb}");
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn bridge_enforces_csrf_origin_sec_fetch_site_content_type_and_video_id() {
        assert!(is_valid_youtube_video_id("dQw4w9WgXcQ"));
        assert!(is_valid_youtube_video_id("abc_123-XYZ"));
        assert!(!is_valid_youtube_video_id("short"));
        assert!(!is_valid_youtube_video_id("dQw4w9WgXcQ'alert(1)"));
        assert!(!is_valid_youtube_video_id("dQw4w9WgXcQ1"));

        let (tx, _rx) = mpsc::channel();
        let bridge = LocalBridge::start(tx, None, None).expect("start bridge");
        let port = bridge.port();
        let tok = bridge.session_token().to_string();

        // Missing CSRF token -> 403
        let no_csrf = send_raw_request(
            port,
            &format!(
                "POST /api/state HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 Content-Length: 2\r\n\r\n{{}}"
            ),
        );
        assert!(no_csrf.starts_with("HTTP/1.1 403 Forbidden"), "{no_csrf}");

        // Wrong Origin -> 403
        let bad_origin = send_raw_request(
            port,
            &format!(
                "GET /api/cmd HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: https://evil.example\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\r\n"
            ),
        );
        assert!(bad_origin.starts_with("HTTP/1.1 403 Forbidden"), "{bad_origin}");

        // Wrong Sec-Fetch-Site -> 403
        let bad_sfs = send_raw_request(
            port,
            &format!(
                "GET /api/cmd HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: cross-site\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\r\n"
            ),
        );
        assert!(bad_sfs.starts_with("HTTP/1.1 403 Forbidden"), "{bad_sfs}");

        // Wrong Content-Type -> 415
        let bad_ct = send_raw_request(
            port,
            &format!(
                "POST /api/state HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: text/plain\r\n\
                 X-ZeroLog-Token: {tok}\r\n\
                 Content-Length: 2\r\n\r\n{{}}"
            ),
        );
        assert!(
            bad_ct.starts_with("HTTP/1.1 415 Unsupported Media Type"),
            "{bad_ct}"
        );

        // Valid request with all security headers + CSRF token -> 200 OK
        let body = r#"{"video_id":"dQw4w9WgXcQ","playing":true,"position_ms":1234,"duration_ms":9999}"#;
        let ok_state = send_raw_request(
            port,
            &format!(
                "POST /api/state HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        assert!(ok_state.starts_with("HTTP/1.1 200 OK"), "{ok_state}");
        assert_eq!(bridge.yt_telemetry().video_id, "dQw4w9WgXcQ");
        assert_eq!(bridge.yt_telemetry().position_ms, 1234);

        // Invalid video_id on /player -> 400 Bad Request
        let bad_vid = send_raw_request(
            port,
            &format!(
                "GET /player?v=bad'xss HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            ),
        );
        assert!(bad_vid.starts_with("HTTP/1.1 400 Bad Request"), "{bad_vid}");

        // Valid /player includes preconnect hints, min-size auto-pause, Condvar long-poll, and origin in playerVars
        let ok_player = send_raw_request(
            port,
            &format!(
                "GET /player?v=dQw4w9WgXcQ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            ),
        );
        assert!(ok_player.starts_with("HTTP/1.1 200 OK"), "{ok_player}");
        assert!(ok_player.contains("window.innerWidth<200||window.innerHeight<200"));
        assert!(ok_player.contains("origin:window.location.origin"));
        assert!(ok_player.contains(r#"<link rel="preconnect" href="https://www.youtube.com">"#));
        assert!(ok_player.contains(r#"<link rel="preconnect" href="https://www.youtube-nocookie.com">"#));
        assert!(ok_player.contains(r#"<link rel="preconnect" href="https://s.ytimg.com">"#));
        assert!(ok_player.contains(r#"<link rel="preconnect" href="https://i.ytimg.com">"#));
        assert!(ok_player.contains("/api/cmd?wait_seq="));
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn bridge_condvar_long_poll_wakes_under_25ms_and_never_blocks_concurrent_state() {
        let (tx, rx) = mpsc::channel();
        let bridge = LocalBridge::start(tx, None, None).expect("start bridge");
        let port = bridge.port();
        let tok = bridge.session_token().to_string();

        // 1. Legacy non-blocking POST /api/cmd still returns immediately with seq 0
        let immediate = send_raw_request(
            port,
            &format!(
                "POST /api/cmd HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\
                 Content-Length: 2\r\n\r\n{{}}"
            ),
        );
        assert!(immediate.starts_with("HTTP/1.1 200 OK"), "{immediate}");
        assert!(immediate.contains(r#""seq":0"#), "{immediate}");

        // 2. Park a Condvar long-poll client on POST /api/cmd?wait_seq=0
        let tok_lp = tok.clone();
        let long_poll_handle = std::thread::spawn(move || {
            let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect long-poll");
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let req = format!(
                "POST /api/cmd?wait_seq=0 HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok_lp}\r\n\
                 Content-Length: 2\r\n\r\n{{}}"
            );
            s.write_all(req.as_bytes()).unwrap();
            s.flush().unwrap();
            let mut resp = String::new();
            let _ = s.read_to_string(&mut resp);
            (resp, Instant::now())
        });

        // Wait until the long-poll worker thread has registered on the Condvar
        let wait_start = Instant::now();
        while bridge.active_cmd_waiters.load(Ordering::Acquire) == 0 {
            assert!(
                wait_start.elapsed() < Duration::from_secs(2),
                "long-poll waiter did not park in time"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(bridge.is_player_window_alive());

        // 3. While /api/cmd?wait_seq=0 is parked, concurrent /api/state & /callback MUST NOT block!
        let state_t0 = Instant::now();
        let body = r#"{"video_id":"dQw4w9WgXcQ","playing":true,"position_ms":420,"duration_ms":10000}"#;
        let state_resp = send_raw_request(
            port,
            &format!(
                "POST /api/state HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\
                 Content-Length: {}\r\n\r\n{body}",
                body.len()
            ),
        );
        let state_ms = state_t0.elapsed().as_secs_f64() * 1000.0;
        assert!(state_resp.starts_with("HTTP/1.1 200 OK"), "{state_resp}");
        assert!(
            state_ms < 250.0,
            "concurrent /api/state was blocked by long-poll: {state_ms:.2} ms"
        );

        let cb_t0 = Instant::now();
        let cb_resp = send_raw_request(
            port,
            &format!(
                "GET /callback?code=fast&state=ok HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            ),
        );
        let cb_ms = cb_t0.elapsed().as_secs_f64() * 1000.0;
        assert!(cb_resp.starts_with("HTTP/1.1 200 OK"), "{cb_resp}");
        assert!(
            cb_ms < 250.0,
            "concurrent /callback was blocked by long-poll: {cb_ms:.2} ms"
        );
        assert!(rx.try_recv().is_ok());

        // 4. Fire command via Condvar (player window is alive so zero browser spawn!) and measure wake latency
        assert!(bridge.is_player_window_alive());
        let fire_at = Instant::now();
        assert!(bridge.yt_play_video("dQw4w9WgXcQ"));

        let (lp_resp, received_at) = long_poll_handle.join().expect("join long-poll");
        let wake_ms = received_at.saturating_duration_since(fire_at).as_secs_f64() * 1000.0;
        eprintln!(
            "MEASURED_CONDVAR_LONG_POLL_WAKE_MS={wake_ms:.3} (concurrent_state_ms={state_ms:.3}, concurrent_cb_ms={cb_ms:.3})"
        );
        assert!(lp_resp.starts_with("HTTP/1.1 200 OK"), "{lp_resp}");
        assert!(lp_resp.contains(r#""seq":1"#), "{lp_resp}");
        assert!(lp_resp.contains(r#""video_id":"dQw4w9WgXcQ""#), "{lp_resp}");
        assert!(
            wake_ms < 25.0,
            "Condvar long-poll wake latency exceeded 25 ms budget: {wake_ms:.3} ms"
        );

        // 5. Closing telemetry clears liveness cleanly
        let close_body = r#"{"video_id":"","playing":false,"position_ms":0,"duration_ms":0,"closing":true}"#;
        let close_resp = send_raw_request(
            port,
            &format!(
                "POST /api/state HTTP/1.1\r\n\
                 Host: 127.0.0.1:{port}\r\n\
                 Origin: http://127.0.0.1:{port}\r\n\
                 Sec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\n\
                 X-ZeroLog-Token: {tok}\r\n\
                 Content-Length: {}\r\n\r\n{close_body}",
                close_body.len()
            ),
        );
        assert!(close_resp.starts_with("HTTP/1.1 200 OK"), "{close_resp}");
        assert!(!bridge.is_player_window_alive());
    }

    #[cfg(feature = "provider-youtube")]
    #[test]
    fn bridge_long_poll_abrupt_disconnect_does_not_refresh_heartbeat() {
        let (tx, _rx) = mpsc::channel();
        let bridge = LocalBridge::start(tx, None, None).expect("start bridge");
        let port = bridge.port();
        let tok = bridge.session_token().to_string();

        // Connect and park on Condvar long-poll
        let mut client = TcpStream::connect(("127.0.0.1", port)).expect("connect long-poll");
        let req = format!(
            "POST /api/cmd?wait_seq=0 HTTP/1.1\r\n\
             Host: 127.0.0.1:{port}\r\n\
             Origin: http://127.0.0.1:{port}\r\n\
             Sec-Fetch-Site: same-origin\r\n\
             Content-Type: application/json\r\n\
             X-ZeroLog-Token: {tok}\r\n\
             Content-Length: 2\r\n\r\n{{}}"
        );
        client.write_all(req.as_bytes()).unwrap();
        client.flush().unwrap();

        let wait_start = Instant::now();
        while bridge.active_cmd_waiters.load(Ordering::Acquire) == 0 {
            assert!(
                wait_start.elapsed() < Duration::from_secs(2),
                "waiter did not park"
            );
            std::thread::sleep(Duration::from_millis(2));
        }

        // Simulate time passing (> 4 s heartbeat window) and abrupt browser SIGKILL (no pagehide)
        *bridge.last_player_heartbeat.lock() = Some(Instant::now() - Duration::from_secs(10));
        drop(client);
        std::thread::sleep(Duration::from_millis(20));

        // Wake the parked Condvar waiter
        bridge.yt_set_playing(false);
        let done_wait = Instant::now();
        while bridge.active_cmd_waiters.load(Ordering::Acquire) > 0 {
            assert!(
                done_wait.elapsed() < Duration::from_secs(2),
                "waiter did not exit after wake"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        // Give the connection thread a brief moment to finish send_response
        std::thread::sleep(Duration::from_millis(20));

        assert!(
            !bridge.is_player_window_alive(),
            "abrupt peer disconnect MUST NOT falsely refresh last_player_heartbeat"
        );
    }
}
