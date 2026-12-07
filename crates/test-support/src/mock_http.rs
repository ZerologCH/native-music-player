//! Lightweight async Tokio fault-injection HTTP/1.1 mock server.
//!
//! Binds strictly to `127.0.0.1:0` (ephemeral loopback port) and supports scripted
//! FIFO responses, path-based routes, HTTP error/rate-limit injection, malformed JSON,
//! artificial latency, mid-body connection drops, and deterministic request recording.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

/// Maximum HTTP request header size accepted by [`MockHttpServer`] (64 KiB).
const MAX_HEADER_BYTES: usize = 64 * 1024;

/// Maximum HTTP request body size buffered by [`MockHttpServer`] (1 MiB).
const MAX_BODY_BYTES: usize = 1024 * 1024;

/// A scripted HTTP response or fault condition served by [`MockHttpServer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptedResponse {
    /// `200 OK` with `Content-Type: application/json` and the given JSON string.
    OkJson(String),
    /// `200 OK` with the given `Content-Type` and raw payload bytes (e.g. audio WAV/MP3).
    OkBytes { content_type: String, body: Vec<u8> },
    /// `401 Unauthorized` JSON error response.
    Unauthorized,
    /// `403 Forbidden` JSON error response.
    Forbidden,
    /// `429 Too Many Requests` with a `Retry-After: <retry_after_secs>` header.
    TooManyRequests { retry_after_secs: u64 },
    /// `500 Internal Server Error` JSON error response.
    InternalServerError,
    /// `503 Service Unavailable` JSON error response.
    ServiceUnavailable,
    /// `200 OK` with `Content-Type: application/json` and intentionally truncated/corrupt JSON.
    MalformedJson,
    /// Sleeps for `delay_ms` milliseconds, then responds with `200 OK` JSON.
    SlowResponse { delay_ms: u64 },
    /// Writes a `200 OK` header declaring more bytes than delivered, sends a partial
    /// payload, and immediately closes the TCP connection mid-body.
    DropConnectionMidBody,
    /// Custom status code, reason phrase, content type, additional headers, and body.
    Custom {
        status_code: u16,
        reason: String,
        content_type: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    },
}

impl ScriptedResponse {
    /// Serializes `value` as JSON and wraps it in [`ScriptedResponse::OkJson`].
    pub fn ok_json<T: Serialize>(value: &T) -> Result<Self, serde_json::Error> {
        Ok(Self::OkJson(serde_json::to_string(value)?))
    }

    /// Wraps raw bytes with the specified MIME content type in [`ScriptedResponse::OkBytes`].
    pub fn ok_bytes(content_type: impl Into<String>, body: Vec<u8>) -> Self {
        Self::OkBytes {
            content_type: content_type.into(),
            body,
        }
    }

    /// Wraps WAV audio bytes with `Content-Type: audio/wav`.
    pub fn ok_audio_wav(wav_bytes: Vec<u8>) -> Self {
        Self::ok_bytes("audio/wav", wav_bytes)
    }

    /// Convenience constructor for [`ScriptedResponse::TooManyRequests`].
    pub fn too_many_requests(retry_after_secs: u64) -> Self {
        Self::TooManyRequests { retry_after_secs }
    }

    /// Convenience constructor for [`ScriptedResponse::SlowResponse`].
    pub fn slow(delay_ms: u64) -> Self {
        Self::SlowResponse { delay_ms }
    }
}

/// Snapshot of an HTTP request received by [`MockHttpServer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Default)]
struct InnerState {
    queue: VecDeque<ScriptedResponse>,
    routes: HashMap<String, ScriptedResponse>,
    default_response: Option<ScriptedResponse>,
    recorded: Vec<RecordedRequest>,
}

struct ServerState {
    inner: Mutex<InnerState>,
}

/// In-process asynchronous Tokio HTTP/1.1 fault-injection server bound to `127.0.0.1:0`.
///
/// The background accept task is automatically aborted when [`MockHttpServer`] is dropped.
pub struct MockHttpServer {
    addr: SocketAddr,
    state: Arc<ServerState>,
    accept_task: JoinHandle<()>,
}

impl MockHttpServer {
    /// Starts a new [`MockHttpServer`] bound to `127.0.0.1:0` with an empty response queue.
    pub async fn start() -> io::Result<Self> {
        Self::start_with_responses(std::iter::empty()).await
    }

    /// Starts a new [`MockHttpServer`] bound to `127.0.0.1:0` pre-loaded with FIFO `responses`.
    pub async fn start_with_responses(
        responses: impl IntoIterator<Item = ScriptedResponse>,
    ) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;

        let mut inner = InnerState::default();
        inner.queue.extend(responses);

        let state = Arc::new(ServerState {
            inner: Mutex::new(inner),
        });

        let accept_state = Arc::clone(&state);
        let accept_task = tokio::spawn(async move {
            while let Ok((stream, _peer)) = listener.accept().await {
                let conn_state = Arc::clone(&accept_state);
                tokio::spawn(async move {
                    handle_connection(stream, conn_state).await;
                });
            }
        });

        Ok(Self {
            addr,
            state,
            accept_task,
        })
    }

    /// Returns the local loopback socket address (`127.0.0.1:<ephemeral_port>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Returns the assigned ephemeral port.
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Returns the base URL (e.g. `http://127.0.0.1:43210`).
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Builds a full URL for `path` against this server's base URL.
    pub fn url(&self, path: &str) -> String {
        if path.starts_with('/') {
            format!("http://{}{}", self.addr, path)
        } else {
            format!("http://{}/{}", self.addr, path)
        }
    }

    /// Appends a [`ScriptedResponse`] to the FIFO response queue.
    ///
    /// Queued responses take priority over path routes and the default response.
    pub fn enqueue(&self, response: ScriptedResponse) {
        let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.queue.push_back(response);
    }

    /// Appends multiple [`ScriptedResponse`] items to the FIFO response queue.
    pub fn enqueue_many(&self, responses: impl IntoIterator<Item = ScriptedResponse>) {
        let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.queue.extend(responses);
    }

    /// Registers a persistent response for an exact request path (with or without query string)
    /// used whenever the FIFO queue is empty.
    pub fn set_route(&self, path: impl Into<String>, response: ScriptedResponse) {
        let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.routes.insert(path.into(), response);
    }

    /// Sets a fallback response served when the FIFO queue is empty and no route matches.
    pub fn set_default_response(&self, response: Option<ScriptedResponse>) {
        let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.default_response = response;
    }

    /// Returns the total number of HTTP requests received so far.
    pub fn request_count(&self) -> usize {
        let guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded.len()
    }

    /// Returns the list of received request paths in arrival order.
    pub fn recorded_paths(&self) -> Vec<String> {
        let guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded.iter().map(|r| r.path.clone()).collect()
    }

    /// Returns full snapshots of all received requests in arrival order.
    pub fn recorded_requests(&self) -> Vec<RecordedRequest> {
        let guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded.clone()
    }

    /// Clears all recorded requests.
    pub fn clear_recorded(&self) {
        let mut guard = self.state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded.clear();
    }

    /// Explicitly stops the background accept loop.
    pub fn shutdown(&self) {
        self.accept_task.abort();
    }
}

impl Drop for MockHttpServer {
    fn drop(&mut self) {
        self.accept_task.abort();
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

async fn handle_connection(mut stream: TcpStream, state: Arc<ServerState>) {
    let mut raw = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];

    let header_end = loop {
        match stream.read(&mut chunk).await {
            Ok(0) => return,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_header_end(&raw) {
                    break pos;
                }
                if raw.len() >= MAX_HEADER_BYTES {
                    return;
                }
            }
            Err(_) => return,
        }
    };

    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.split("\r\n");
    let request_line = match lines.next() {
        Some(line) if !line.is_empty() => line,
        _ => return,
    };

    let mut request_parts = request_line.split_whitespace();
    let method = request_parts.next().unwrap_or("GET").to_string();
    let path = request_parts.next().unwrap_or("/").to_string();

    let mut headers = Vec::new();
    let mut content_length: usize = 0;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name_trimmed = name.trim().to_string();
            let value_trimmed = value.trim().to_string();
            if name_trimmed.eq_ignore_ascii_case("content-length") {
                if let Ok(parsed) = value_trimmed.parse::<usize>() {
                    content_length = parsed.min(MAX_BODY_BYTES);
                }
            }
            headers.push((name_trimmed, value_trimmed));
        }
    }

    let body_start = header_end + 4;
    let mut body = if content_length > 0 && raw.len() > body_start {
        let available = (raw.len() - body_start).min(content_length);
        raw[body_start..body_start + available].to_vec()
    } else {
        Vec::new()
    };

    while body.len() < content_length {
        match stream.read(&mut chunk).await {
            Ok(0) => break,
            Ok(n) => {
                let remaining = content_length - body.len();
                let take = n.min(remaining);
                body.extend_from_slice(&chunk[..take]);
            }
            Err(_) => break,
        }
    }

    // Never hold the mutex across an `.await` point.
    let scripted = {
        let mut guard = state.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.recorded.push(RecordedRequest {
            method,
            path: path.clone(),
            headers,
            body,
        });

        if let Some(next) = guard.queue.pop_front() {
            Some(next)
        } else {
            let path_without_query = path.split('?').next().unwrap_or(&path);
            guard
                .routes
                .get(&path)
                .or_else(|| guard.routes.get(path_without_query))
                .cloned()
                .or_else(|| guard.default_response.clone())
        }
    };

    write_scripted_response(stream, scripted).await;
}

async fn write_scripted_response(mut stream: TcpStream, scripted: Option<ScriptedResponse>) {
    match scripted {
        Some(ScriptedResponse::OkJson(json)) => {
            write_http_response(stream, 200, "OK", "application/json", &[], json.as_bytes()).await;
        }
        Some(ScriptedResponse::OkBytes { content_type, body }) => {
            write_http_response(stream, 200, "OK", &content_type, &[], &body).await;
        }
        Some(ScriptedResponse::Unauthorized) => {
            write_http_response(
                stream,
                401,
                "Unauthorized",
                "application/json",
                &[],
                br#"{"error":"unauthorized"}"#,
            )
            .await;
        }
        Some(ScriptedResponse::Forbidden) => {
            write_http_response(
                stream,
                403,
                "Forbidden",
                "application/json",
                &[],
                br#"{"error":"forbidden"}"#,
            )
            .await;
        }
        Some(ScriptedResponse::TooManyRequests { retry_after_secs }) => {
            let extra = [("Retry-After", retry_after_secs.to_string())];
            write_http_response(
                stream,
                429,
                "Too Many Requests",
                "application/json",
                &extra,
                br#"{"error":"rate_limited"}"#,
            )
            .await;
        }
        Some(ScriptedResponse::InternalServerError) => {
            write_http_response(
                stream,
                500,
                "Internal Server Error",
                "application/json",
                &[],
                br#"{"error":"internal_server_error"}"#,
            )
            .await;
        }
        Some(ScriptedResponse::ServiceUnavailable) => {
            write_http_response(
                stream,
                503,
                "Service Unavailable",
                "application/json",
                &[],
                br#"{"error":"service_unavailable"}"#,
            )
            .await;
        }
        Some(ScriptedResponse::MalformedJson) => {
            write_http_response(
                stream,
                200,
                "OK",
                "application/json",
                &[],
                br#"{"items":[{"id":"broken","truncated":"#,
            )
            .await;
        }
        Some(ScriptedResponse::SlowResponse { delay_ms }) => {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            write_http_response(
                stream,
                200,
                "OK",
                "application/json",
                &[],
                br#"{"status":"ok","delayed":true}"#,
            )
            .await;
        }
        Some(ScriptedResponse::DropConnectionMidBody) => {
            let partial = b"partial_payload!";
            let declared_len = partial.len() + 4096;
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {declared_len}\r\nConnection: close\r\n\r\n"
            );
            if stream.write_all(head.as_bytes()).await.is_ok() {
                let _ = stream.write_all(partial).await;
                let _ = stream.flush().await;
            }
            drop(stream);
        }
        Some(ScriptedResponse::Custom {
            status_code,
            reason,
            content_type,
            headers,
            body,
        }) => {
            let extra: Vec<(&str, String)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.clone()))
                .collect();
            write_http_response(stream, status_code, &reason, &content_type, &extra, &body).await;
        }
        None => {
            write_http_response(
                stream,
                404,
                "Not Found",
                "application/json",
                &[],
                br#"{"error":"no_scripted_response"}"#,
            )
            .await;
        }
    }
}

async fn write_http_response(
    mut stream: TcpStream,
    status_code: u16,
    reason: &str,
    content_type: &str,
    extra_headers: &[(&str, String)],
    body: &[u8],
) {
    let mut head = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in extra_headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");

    if stream.write_all(head.as_bytes()).await.is_ok() {
        let _ = stream.write_all(body).await;
        let _ = stream.flush().await;
    }
    let _ = stream.shutdown().await;
}
