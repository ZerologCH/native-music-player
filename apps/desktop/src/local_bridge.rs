//! Lightweight Localhost Loopback Bridge (`127.0.0.1:<port>`) for Windows & Linux Desktop.
//!
//! Zero external HTTP server crates — uses pure `std::net::TcpListener` bound strictly to
//! `127.0.0.1` (loopback only, never exposed on LAN).
//!
//! Compliance-hardened:
//! 1. `GET /callback?...` — RFC 8252 OAuth 2.0 PKCE redirect catcher (Spotify & Google OAuth)
//!    with explicit error/cancellation handling and zero manual cookie-pasting routes.
//! 2. `GET /player` + `GET /api/cmd` + `POST /api/state` — Visible-only official YouTube IFrame
//!    Player API host (`controls: 1`, `>= 420x300`, ads & attribution preserved).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub enum BridgeEvent {
    OAuthCallback(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct YtBridgeCommand {
    pub seq: u64,
    pub video_id: String,
    pub playing: bool,
    pub seek_ms: Option<u64>,
}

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

pub struct LocalBridge {
    port: u16,
    stop: Arc<AtomicBool>,
    cmd: Arc<Mutex<YtBridgeCommand>>,
    cmd_seq: Arc<AtomicU64>,
    telemetry: Arc<Mutex<YtPlayerTelemetry>>,
    last_player_heartbeat: Arc<Mutex<Option<Instant>>>,
}

impl Drop for LocalBridge {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl LocalBridge {
    /// Starts the loopback-only HTTP bridge on port `43821` (falling back to an OS-assigned port).
    pub fn start(event_tx: mpsc::Sender<BridgeEvent>) -> Option<Self> {
        let listener = TcpListener::bind("127.0.0.1:43821")
            .or_else(|_| TcpListener::bind("127.0.0.1:0"))
            .ok()?;
        let port = listener.local_addr().ok()?.port();
        let _ = listener.set_nonblocking(true);

        let stop = Arc::new(AtomicBool::new(false));
        let cmd = Arc::new(Mutex::new(YtBridgeCommand {
            seq: 0,
            video_id: String::new(),
            playing: false,
            seek_ms: None,
        }));
        let cmd_seq = Arc::new(AtomicU64::new(0));
        let telemetry = Arc::new(Mutex::new(YtPlayerTelemetry::default()));
        let last_player_heartbeat = Arc::new(Mutex::new(None));

        let stop_c = Arc::clone(&stop);
        let cmd_c = Arc::clone(&cmd);
        let tel_c = Arc::clone(&telemetry);
        let hb_c = Arc::clone(&last_player_heartbeat);

        let _ = std::thread::Builder::new()
            .name("nmp-desktop-bridge".to_string())
            .spawn(move || {
                while !stop_c.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _addr)) => {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                            handle_connection(
                                &mut stream,
                                port,
                                &event_tx,
                                &cmd_c,
                                &tel_c,
                                &hb_c,
                            );
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(30));
                        }
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
            });

        Some(Self {
            port,
            stop,
            cmd,
            cmd_seq,
            telemetry,
            last_player_heartbeat,
        })
    }

    pub fn oauth_redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    pub fn player_url(&self, video_id: &str) -> String {
        format!("http://127.0.0.1:{}/player?v={}", self.port, video_id)
    }

    pub fn is_player_window_alive(&self) -> bool {
        self.last_player_heartbeat
            .lock()
            .map(|t| t.elapsed() < Duration::from_secs(4))
            .unwrap_or(false)
    }

    pub fn yt_play_video(&self, video_id: &str) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        *self.cmd.lock() = YtBridgeCommand {
            seq,
            video_id: video_id.to_string(),
            playing: true,
            seek_ms: None,
        };
        if !self.is_player_window_alive() {
            open_visible_player_window(&self.player_url(video_id));
        }
    }

    pub fn yt_set_playing(&self, playing: bool) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.playing = playing;
        c.seek_ms = None;
    }

    pub fn yt_seek_ms(&self, pos_ms: u64) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.seek_ms = Some(pos_ms);
    }

    pub fn yt_stop(&self) {
        let seq = self.cmd_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let mut c = self.cmd.lock();
        c.seq = seq;
        c.playing = false;
        c.video_id.clear();
        c.seek_ms = None;
    }

    pub fn yt_telemetry(&self) -> YtPlayerTelemetry {
        self.telemetry.lock().clone()
    }
}

/// Opens a visible (`>= 420x300`) official YouTube IFrame Player window via Edge App mode
/// on Windows (or the system browser elsewhere). Never hidden or minimized.
pub fn open_visible_player_window(url: &str) {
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
    }
    let _ = webbrowser::open(url);
}

fn handle_connection(
    stream: &mut TcpStream,
    port: u16,
    event_tx: &mpsc::Sender<BridgeEvent>,
    cmd: &Arc<Mutex<YtBridgeCommand>>,
    telemetry: &Arc<Mutex<YtPlayerTelemetry>>,
    last_hb: &Arc<Mutex<Option<Instant>>>,
) {
    let mut buf = vec![0u8; 32 * 1024];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first_line = req.lines().next().unwrap_or_default();
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let body = req.split("\r\n\r\n").nth(1).unwrap_or("");

    if method == "GET" && target.starts_with("/callback") {
        let full_url = format!("http://127.0.0.1:{port}{target}");
        let is_err = target.contains("error=");
        let _ = event_tx.send(BridgeEvent::OAuthCallback(full_url));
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
<style>body{{background:#121212;color:#fff;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}}
.card{{background:#1e1e1e;padding:32px 40px;border-radius:16px;text-align:center;max-width:400px}}
h1{{font-size:20px;margin:0 0 8px}}p{{color:#b3b3b3;font-size:14px;margin:0}}</style></head>
<body><div class="card"><h1>{title}</h1><p>{msg}</p></div></body></html>"#
        );
        send_response(stream, "200 OK", "text/html; charset=utf-8", &html);
        return;
    }

    if method == "GET" && target.starts_with("/player") {
        let init_vid = target
            .split("v=")
            .nth(1)
            .unwrap_or("")
            .split('&')
            .next()
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect::<String>();
        // Official visible YouTube IFrame Player API (controls:1, min-width/height >= 220px, ads untouched)
        let html = format!(
            r#"<!doctype html><html><head><meta charset="utf-8"><title>ZeroLog Music · YouTube Player</title>
<style>html,body,#p{{margin:0;padding:0;width:100%;height:100%;min-width:220px;min-height:220px;background:#030303;overflow:hidden;}}</style></head>
<body><div id="p"></div><script>
var tag=document.createElement('script');tag.src='https://www.youtube.com/iframe_api';document.head.appendChild(tag);
var player=null,lastSeq=0,curVid='{init_vid}';
function onYouTubeIframeAPIReady(){{
  player=new YT.Player('p',{{width:'100%',height:'100%',videoId:curVid,
    playerVars:{{autoplay:1,playsinline:1,controls:1,rel:0}},
    events:{{onReady:function(e){{try{{e.target.playVideo();}}catch(_){{}}}}}}}});
  setInterval(syncLoop,350);
}}
document.addEventListener('visibilitychange',function(){{
  if(document.hidden&&player&&player.pauseVideo){{try{{player.pauseVideo();}}catch(_){{}}}}
}});
async function syncLoop(){{
  try{{
    if(player&&player.getPlayerState){{
      var st=player.getPlayerState();
      var playing=(st===1||st===3);
      var pos=Math.floor((player.getCurrentTime?player.getCurrentTime():0)*1000);
      var dur=Math.floor((player.getDuration?player.getDuration():0)*1000);
      fetch('/api/state',{{method:'POST',headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{video_id:curVid,playing:playing,position_ms:pos,duration_ms:dur}})}}).catch(()=>{{}});
    }}
    var r=await fetch('/api/cmd');
    var c=await r.json();
    if(c.seq>lastSeq&&player){{
      lastSeq=c.seq;
      if(!c.video_id){{player.stopVideo();curVid='';}}
      else if(c.video_id!==curVid){{curVid=c.video_id;player.loadVideoById(curVid);}}
      else if(typeof c.seek_ms==='number'){{player.seekTo(c.seek_ms/1000.0,true);}}
      else if(c.playing&&!document.hidden){{player.playVideo();}}
      else{{player.pauseVideo();}}
    }}
  }}catch(_){{}}
}}
</script></body></html>"#
        );
        send_response(stream, "200 OK", "text/html; charset=utf-8", &html);
        return;
    }

    if method == "GET" && target == "/api/cmd" {
        *last_hb.lock() = Some(Instant::now());
        let json = serde_json::to_string(&*cmd.lock()).unwrap_or_else(|_| "{}".to_string());
        send_response(stream, "200 OK", "application/json", &json);
        return;
    }

    if method == "POST" && target == "/api/state" {
        *last_hb.lock() = Some(Instant::now());
        if let Ok(t) = serde_json::from_str::<YtPlayerTelemetry>(body.trim()) {
            *telemetry.lock() = t;
        }
        send_response(stream, "200 OK", "application/json", r#"{"ok":true}"#);
        return;
    }

    send_response(stream, "404 Not Found", "text/plain", "Not Found");
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}
