//! Hardened HTTP audio stream client using `reqwest` with `rustls`.
//!
//! Security & reliability invariants:
//! - TLS certificate verification is ALWAYS enabled (never calls `danger_accept_invalid_certs`).
//! - Initial URLs and EVERY redirect target are validated via [`nmp_core::validate_remote_audio_url`]
//!   (rejects `file://`, non-HTTP(S) schemes, loopback/private/link-local IPs, and embedded credentials).
//! - Connect timeout defaults to 10 seconds; read timeout defaults to 15 seconds.
//! - Redirects are capped at 3 hops.
//! - Both full-buffer fetches and chunked readers enforce a hard upper bound on response bytes.

use crate::AudioError;
use bytes::Bytes;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, Response};
use std::time::Duration;
use url::Url;

/// Default TCP/TLS connect timeout (10 seconds).
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Default per-read socket timeout (15 seconds).
pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(15);

/// Default maximum HTTP redirect hops allowed.
pub const DEFAULT_MAX_REDIRECT_HOPS: usize = 3;

/// Default maximum response body size (128 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 128 * 1024 * 1024;

/// Default maximum bytes returned per chunk from [`HttpAudioChunkReader`].
pub const DEFAULT_MAX_CHUNK_BYTES: usize = 64 * 1024;

/// Configuration for [`AuthorizedHttpAudioStream`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpStreamConfig {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub max_redirects: usize,
    pub max_response_bytes: usize,
    pub max_chunk_bytes: usize,
    pub user_agent: String,
}

impl Default for HttpStreamConfig {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            read_timeout: DEFAULT_READ_TIMEOUT,
            max_redirects: DEFAULT_MAX_REDIRECT_HOPS,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            max_chunk_bytes: DEFAULT_MAX_CHUNK_BYTES,
            user_agent: "ZeroLog-NativeMusicPlayer/0.1".to_string(),
        }
    }
}

/// Complete bounded HTTP audio payload fetched into memory.
#[derive(Clone, Debug)]
pub struct BoundedAudioResponse {
    pub final_url: Url,
    pub content_type: Option<String>,
    pub bytes: Bytes,
}

/// Streaming bounded chunk reader over an authorized HTTP audio response.
pub struct HttpAudioChunkReader {
    final_url: Url,
    content_type: Option<String>,
    response: Response,
    max_response_bytes: usize,
    max_chunk_bytes: usize,
    bytes_read: usize,
    pending: Bytes,
}

impl HttpAudioChunkReader {
    /// Final resolved URL after any validated redirects.
    #[must_use]
    pub fn final_url(&self) -> &Url {
        &self.final_url
    }

    /// HTTP `Content-Type` header value, if supplied by the server.
    #[must_use]
    pub fn content_type(&self) -> Option<&str> {
        self.content_type.as_deref()
    }

    /// Total response body bytes consumed from the upstream stream so far.
    #[must_use]
    pub fn bytes_read(&self) -> usize {
        self.bytes_read
    }

    /// Reads the next bounded chunk (at most `max_chunk_bytes`) from the stream.
    ///
    /// Returns `Ok(None)` at clean EOF or [`AudioError::ResponseTooLarge`] if cumulative
    /// bytes exceed `max_response_bytes`.
    pub async fn next_chunk(&mut self) -> Result<Option<Bytes>, AudioError> {
        if !self.pending.is_empty() {
            let take = self.pending.len().min(self.max_chunk_bytes);
            return Ok(Some(self.pending.split_to(take)));
        }

        let Some(mut chunk) = self
            .response
            .chunk()
            .await
            .map_err(|err| AudioError::HttpStream(err.to_string()))?
        else {
            return Ok(None);
        };

        self.bytes_read = self.bytes_read.saturating_add(chunk.len());
        if self.bytes_read > self.max_response_bytes {
            return Err(AudioError::ResponseTooLarge {
                max_bytes: self.max_response_bytes,
            });
        }

        if chunk.len() > self.max_chunk_bytes {
            let out = chunk.split_to(self.max_chunk_bytes);
            self.pending = chunk;
            Ok(Some(out))
        } else {
            Ok(Some(chunk))
        }
    }
}

/// Hardened HTTP client for authorized remote audio streams (e.g. Internet Radio,
/// user-authorized Subsonic/Jellyfin/Plex streams, and preview URLs).
#[derive(Clone, Debug)]
pub struct AuthorizedHttpAudioStream {
    client: Client,
    config: HttpStreamConfig,
}

impl AuthorizedHttpAudioStream {
    /// Creates an [`AuthorizedHttpAudioStream`] with default hardened settings
    /// (10s connect timeout, 15s read timeout, max 3 validated redirects, 128 MiB cap).
    pub fn new() -> Result<Self, AudioError> {
        Self::with_config(HttpStreamConfig::default())
    }

    /// Creates an [`AuthorizedHttpAudioStream`] with custom [`HttpStreamConfig`].
    pub fn with_config(mut config: HttpStreamConfig) -> Result<Self, AudioError> {
        config.max_chunk_bytes = config.max_chunk_bytes.max(1024);
        config.max_response_bytes = config.max_response_bytes.max(1);

        let max_redirects = config.max_redirects;
        let redirect_policy = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > max_redirects {
                return attempt.error(std::io::Error::other(format!(
                    "exceeded maximum of {max_redirects} HTTP redirects"
                )));
            }
            if let Err(err) = Self::validate_url(attempt.url().as_str()) {
                return attempt.error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("redirect target rejected by URL policy: {err}"),
                ));
            }
            attempt.follow()
        });

        // Strict rustls TLS verification is enforced; invalid certs are NEVER accepted.
        let client = Client::builder()
            .use_rustls_tls()
            .connect_timeout(config.connect_timeout)
            .read_timeout(config.read_timeout)
            .redirect(redirect_policy)
            .user_agent(config.user_agent.clone())
            .build()
            .map_err(|err| AudioError::HttpStream(err.to_string()))?;

        Ok(Self { client, config })
    }

    /// Returns the active [`HttpStreamConfig`].
    #[must_use]
    pub fn config(&self) -> &HttpStreamConfig {
        &self.config
    }

    /// Validates a remote audio URL against [`nmp_core::validate_remote_audio_url`].
    ///
    /// Rejects `file://`, non-HTTP(S) schemes, embedded credentials, loopback addresses,
    /// and private/link-local IP ranges.
    pub fn validate_url(raw_url: &str) -> Result<Url, AudioError> {
        let _ = nmp_core::validate_remote_audio_url(raw_url)
            .map_err(|err| AudioError::InvalidUrl(err.to_string()))?;
        let parsed = Url::parse(raw_url).map_err(|err| AudioError::InvalidUrl(err.to_string()))?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(AudioError::InvalidUrl(format!(
                "unsupported scheme '{}'",
                parsed.scheme()
            )));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(AudioError::InvalidUrl(
                "embedded credentials in remote audio URL are disallowed".to_string(),
            ));
        }
        match parsed.host() {
            Some(url::Host::Domain(domain)) => {
                let lower = domain.to_ascii_lowercase();
                if lower == "localhost" || lower.ends_with(".localhost") {
                    return Err(AudioError::InvalidUrl(
                        "localhost remote audio URLs are disallowed".to_string(),
                    ));
                }
            }
            Some(url::Host::Ipv4(ip)) => {
                if ip.is_loopback()
                    || ip.is_private()
                    || ip.is_link_local()
                    || ip.is_unspecified()
                    || ip.is_broadcast()
                    || ip.is_multicast()
                {
                    return Err(AudioError::InvalidUrl(format!(
                        "non-public IPv4 address '{ip}' is disallowed"
                    )));
                }
            }
            Some(url::Host::Ipv6(ip)) => {
                let is_unique_local = (ip.segments()[0] & 0xfe00) == 0xfc00;
                let is_link_local = (ip.segments()[0] & 0xffc0) == 0xfe80;
                if ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || is_unique_local
                    || is_link_local
                {
                    return Err(AudioError::InvalidUrl(format!(
                        "non-public IPv6 address '{ip}' is disallowed"
                    )));
                }
            }
            None => {
                return Err(AudioError::InvalidUrl(
                    "remote audio URL must include a host".to_string(),
                ));
            }
        }
        Ok(parsed)
    }

    /// Opens a streaming bounded chunk reader for `raw_url`.
    pub async fn open_chunk_stream(
        &self,
        raw_url: &str,
    ) -> Result<HttpAudioChunkReader, AudioError> {
        let validated = Self::validate_url(raw_url)?;
        let response = self
            .client
            .get(validated)
            .send()
            .await
            .map_err(|err| AudioError::HttpStream(err.to_string()))?;

        let status = response.status();
        if !status.is_success() {
            return Err(AudioError::HttpStream(format!(
                "upstream HTTP status {status}"
            )));
        }

        // Defense-in-depth re-validation of the final resolved URL.
        let final_url = Self::validate_url(response.url().as_str())?;

        if let Some(content_length) = response.content_length() {
            if content_length > self.config.max_response_bytes as u64 {
                return Err(AudioError::ResponseTooLarge {
                    max_bytes: self.config.max_response_bytes,
                });
            }
        }

        let content_type = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|val| val.to_str().ok())
            .map(ToOwned::to_owned);

        Ok(HttpAudioChunkReader {
            final_url,
            content_type,
            response,
            max_response_bytes: self.config.max_response_bytes,
            max_chunk_bytes: self.config.max_chunk_bytes,
            bytes_read: 0,
            pending: Bytes::new(),
        })
    }

    /// Fetches a bounded remote audio payload into memory, failing fast if the
    /// response exceeds [`HttpStreamConfig::max_response_bytes`].
    pub async fn fetch_bounded_bytes(
        &self,
        raw_url: &str,
    ) -> Result<BoundedAudioResponse, AudioError> {
        let mut reader = self.open_chunk_stream(raw_url).await?;
        let mut collected = Vec::new();
        while let Some(chunk) = reader.next_chunk().await? {
            if collected.len().saturating_add(chunk.len()) > self.config.max_response_bytes {
                return Err(AudioError::ResponseTooLarge {
                    max_bytes: self.config.max_response_bytes,
                });
            }
            collected.extend_from_slice(&chunk);
        }

        Ok(BoundedAudioResponse {
            final_url: reader.final_url,
            content_type: reader.content_type,
            bytes: Bytes::from(collected),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_enforces_timeouts_and_redirect_cap() {
        let stream = AuthorizedHttpAudioStream::new().expect("build hardened HTTP audio client");
        assert_eq!(stream.config().connect_timeout, Duration::from_secs(10));
        assert_eq!(stream.config().read_timeout, Duration::from_secs(15));
        assert_eq!(stream.config().max_redirects, 3);
        assert!(stream.config().max_response_bytes > 0);
    }

    #[test]
    fn validate_url_rejects_unsafe_schemes_private_ips_and_credentials() {
        let rejected = [
            "file:///etc/passwd",
            "ftp://example.com/track.mp3",
            "http://127.0.0.1/stream.mp3",
            "http://localhost/stream.mp3",
            "http://10.0.0.5/audio.flac",
            "http://192.168.1.10/audio.flac",
            "http://172.16.0.1/audio.flac",
            "https://user:secret@example.com/stream.mp3",
            "https://user@example.com/stream.mp3",
        ];

        for bad in rejected {
            assert!(
                AuthorizedHttpAudioStream::validate_url(bad).is_err(),
                "expected URL '{bad}' to be rejected"
            );
        }

        let ok = AuthorizedHttpAudioStream::validate_url("https://stream.example.com/radio.mp3")
            .expect("public HTTPS audio URL should be accepted");
        assert_eq!(ok.scheme(), "https");
        assert_eq!(ok.host_str(), Some("stream.example.com"));
    }

    #[tokio::test]
    async fn fetch_rejects_invalid_url_before_network_io() {
        let client = AuthorizedHttpAudioStream::new().expect("build client");
        let err = client
            .fetch_bounded_bytes("file:///etc/hosts")
            .await
            .expect_err("file:// must be rejected");
        assert!(matches!(err, AudioError::InvalidUrl(_)));
    }
}
