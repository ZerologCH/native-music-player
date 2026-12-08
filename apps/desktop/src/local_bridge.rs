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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use eframe::egui;
use nmp_auth::PkceChallenge;

#[cfg(feature = "provider-youtube")]
use std::sync::atomic::AtomicU64;
#[cfg(feature = "provider-youtube")]
use std::time::Instant;
#[cfg(feature = "provider-youtube")]
use parking_lot::Mutex;
#[cfg(feature = "provider-youtube")]
use serde::{Deserialize, Serialize};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024;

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
    telemetry: Arc<Mutex<YtPlayerTelemetry>>,
    #[cfg(feature = "provider-youtube")]
    last_player_heartbeat: Arc<Mutex<Option<Instant>>>,
}

impl Drop for LocalBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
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
        let telemetry = Arc::new(Mutex::new(YtPlayerTelemetry::default()));
        #[cfg(feature = "provider-youtube")]
        let last_player_heartbeat = Arc::new(Mutex::new(None));

        #[cfg(feature = "provider-youtube")]
        let token_c = Arc::clone(&session_token);
        #[cfg(feature = "provider-youtube")]
        let cmd_c = Arc::clone(&cmd);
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
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                            handle_connection(
                                &mut stream,
                                port,
                                &event_tx,
                                egui_ctx.as_ref(),
                                #[cfg(feature = "provider-youtube")]
                                &token_c,
                                #[cfg(feature = "provider-youtube")]
                                &cmd_c,
                                #[cfg(feature = "provider-youtube")]
                                &tel_c,
                                #[cfg(feature = "provider-youtube")]
                                &hb_c,
                            );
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
        self.last_player_heartbeat
            .lock()
            .map(|t| t.elapsed() < Duration::from_secs(4))
            .unwrap_or(false)
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_play_video(&self, video_id: &str) -> bool {
        if !is_valid_youtube_video_id(video_id) {
            return false;
        }
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        *self.cmd.lock() = YtBridgeCommand {
            seq,
            video_id: video_id.to_string(),
            playing: true,
            seek_ms: None,
        };
        if !self.is_player_window_alive() {
            if let Some(url) = self.player_url(video_id) {
                open_visible_player_window(&url, self.port);
            }
        }
        true
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_set_playing(&self, playing: bool) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.playing = playing;
        c.seek_ms = None;
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_seek_ms(&self, pos_ms: u64) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.seek_ms = Some(pos_ms);
    }

    #[cfg(feature = "provider-youtube")]
    pub fn yt_stop(&self) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.playing = false;
        c.video_id.clear();
        c.seek_ms = None;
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
    event_tx: &mpsc::Sender<BridgeEvent>,
    egui_ctx: Option<&egui::Context>,
    #[cfg(feature = "provider-youtube")] session_token: &str,
    #[cfg(feature = "provider-youtube")] cmd: &Arc<Mutex<YtBridgeCommand>>,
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
            // - controls:1, origin in playerVars, min-width/height >= 220px
            // - auto-pauses when hidden OR window.innerWidth < 200 || window.innerHeight < 200
            // - authenticates /api/cmd and /api/state with 256-bit per-session X-ZeroLog-Token
            let html = format!(
                r#"<!doctype html><html><head><meta charset="utf-8"><title>ZeroLog Music · YouTube Player</title>
<style>html,body,#p{{margin:0;padding:0;width:100%;height:100%;min-width:220px;min-height:220px;background:#0E1014;overflow:hidden;}}</style></head>
<body><div id="p"></div><script nonce="{nonce}">
var tag=document.createElement('script');tag.src='https://www.youtube.com/iframe_api';document.head.appendChild(tag);
var player=null,lastSeq=0,curVid='{init_vid}',TOKEN='{session_token}';
function isTooSmallOrHidden(){{return document.hidden||window.innerWidth<200||window.innerHeight<200;}}
function enforceVisible(){{if(isTooSmallOrHidden()&&player&&player.pauseVideo){{try{{player.pauseVideo();}}catch(_){{}}}}}}
function onYouTubeIframeAPIReady(){{
  player=new YT.Player('p',{{width:'100%',height:'100%',videoId:curVid,
    playerVars:{{autoplay:1,playsinline:1,controls:1,rel:0,origin:window.location.origin}},
    events:{{onReady:function(e){{if(!isTooSmallOrHidden()){{try{{e.target.playVideo();}}catch(_){{}}}}}}}}}});
  setInterval(syncLoop,350);
}}
document.addEventListener('visibilitychange',enforceVisible);
window.addEventListener('resize',enforceVisible);
async function syncLoop(){{
  try{{
    enforceVisible();
    var hdr={{'Content-Type':'application/json','X-ZeroLog-Token':TOKEN}};
    if(player&&player.getPlayerState){{
      var st=player.getPlayerState();
      var playing=(st===1||st===3);
      var pos=Math.floor((player.getCurrentTime?player.getCurrentTime():0)*1000);
      var dur=Math.floor((player.getDuration?player.getDuration():0)*1000);
      fetch('/api/state',{{method:'POST',headers:hdr,body:JSON.stringify({{video_id:curVid,playing:playing,position_ms:pos,duration_ms:dur}})}}).catch(()=>{{}});
    }}
    var r=await fetch('/api/cmd',{{method:'POST',headers:hdr,body:'{{}}'}});
    if(!r.ok)return;
    var c=await r.json();
    if(c.seq>lastSeq&&player){{
      lastSeq=c.seq;
      if(!c.video_id){{player.stopVideo();curVid='';}}
      else if(c.video_id!==curVid){{curVid=c.video_id;player.loadVideoById(curVid);}}
      else if(typeof c.seek_ms==='number'){{player.seekTo(c.seek_ms/1000.0,true);}}
      else if(c.playing&&!isTooSmallOrHidden()){{player.playVideo();}}
      else{{player.pauseVideo();}}
    }}
  }}catch(_){{}}
}}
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
            let json = serde_json::to_string(&*cmd.lock()).unwrap_or_else(|_| "{}".to_string());
            send_response(stream, "200 OK", "application/json", STRICT_STATIC_CSP, &json);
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
            *last_hb.lock() = Some(Instant::now());
            if let Ok(body_str) = std::str::from_utf8(&req.body) {
                if let Ok(t) = serde_json::from_str::<YtPlayerTelemetry>(body_str.trim()) {
                    if t.video_id.is_empty() || is_valid_youtube_video_id(&t.video_id) {
                        *telemetry.lock() = t;
                    }
                }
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

fn send_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    csp: &str,
    body: &str,
) {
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
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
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

        // Valid /player includes min-size auto-pause and origin in playerVars
        let ok_player = send_raw_request(
            port,
            &format!(
                "GET /player?v=dQw4w9WgXcQ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
            ),
        );
        assert!(ok_player.starts_with("HTTP/1.1 200 OK"), "{ok_player}");
        assert!(ok_player.contains("window.innerWidth<200||window.innerHeight<200"));
        assert!(ok_player.contains("origin:window.location.origin"));
    }
}
