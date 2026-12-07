use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};

use chrono::Utc;
use nmp_core::ProviderId;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::debug;
use url::{Host, Url};

use crate::pkce::{PkceChallenge, PKCE_METHOD_S256};
use crate::secret::{constant_time_eq, SecretString};

/// Proactive refresh window before token expiry (5 minutes).
pub const DEFAULT_REFRESH_SKEW_SECS: i64 = 300;

/// Errors returned by OAuth 2.0 validation, callback verification, and token storage.
///
/// Error messages never embed secret tokens, verifiers, or credentials.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthError {
    #[error("invalid OAuth configuration: {0}")]
    InvalidConfig(String),

    #[error("invalid authorization URL: {0}")]
    InvalidAuthUrl(String),

    #[error("invalid loopback redirect URI: {0}")]
    InvalidRedirectUri(String),

    #[error("invalid OAuth callback URL: {0}")]
    InvalidCallbackUrl(String),

    #[error("OAuth state mismatch")]
    StateMismatch,

    #[error("OAuth authorization was cancelled by the user")]
    UserCancelled,

    #[error("OAuth provider returned error '{error}' (description: {description:?})")]
    ProviderError {
        error: String,
        description: Option<String>,
    },

    #[error("OAuth callback missing required authorization code")]
    MissingAuthCode,

    #[error("PKCE is required for public desktop OAuth clients")]
    PkceRequired,

    #[error("token store error: {0}")]
    TokenStore(String),

    #[error("token serialization error: {0}")]
    Serialization(String),
}

/// Public desktop OAuth 2.0 client configuration (RFC 8252).
///
/// Intentionally omits any `client_secret` field: native desktop clients are
/// public clients and must never embed client secrets in binaries or configs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthConfig {
    pub provider: ProviderId,
    pub client_id: String,
    pub auth_url: String,
    pub token_url: String,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub pkce_required: bool,
}

/// OAuth 2.0 token bundle with redacted secret fields and expiry helpers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OAuthTokenSet {
    pub access_token: SecretString,
    pub refresh_token: Option<SecretString>,
    pub expires_at_epoch_s: i64,
    pub scopes: Vec<String>,
}

impl OAuthTokenSet {
    /// Returns `true` if the access token is expired at `now_epoch_s` accounting
    /// for a non-negative `skew_secs` safety margin.
    pub fn is_expired(&self, now_epoch_s: i64, skew_secs: i64) -> bool {
        let effective_skew = skew_secs.max(0);
        now_epoch_s.saturating_add(effective_skew) >= self.expires_at_epoch_s
    }

    /// Returns `true` if the access token is within [`DEFAULT_REFRESH_SKEW_SECS`]
    /// of expiry (or already expired) at `now_epoch_s`.
    pub fn needs_refresh(&self, now_epoch_s: i64) -> bool {
        self.is_expired(now_epoch_s, DEFAULT_REFRESH_SKEW_SECS)
    }

    /// Convenience wrapper around [`Self::is_expired`] using the current UTC clock.
    pub fn is_expired_now(&self, skew_secs: i64) -> bool {
        self.is_expired(Utc::now().timestamp(), skew_secs)
    }

    /// Convenience wrapper around [`Self::needs_refresh`] using the current UTC clock.
    pub fn needs_refresh_now(&self) -> bool {
        self.needs_refresh(Utc::now().timestamp())
    }
}

fn validate_https_endpoint(raw: &str, is_auth_url: bool) -> Result<Url, AuthError> {
    let make_err = |msg: String| {
        if is_auth_url {
            AuthError::InvalidAuthUrl(msg)
        } else {
            AuthError::InvalidConfig(msg)
        }
    };

    let parsed = Url::parse(raw).map_err(|e| make_err(format!("failed to parse URL: {e}")))?;

    if parsed.scheme() != "https" {
        return Err(make_err(format!(
            "OAuth endpoint must use 'https' scheme, got '{}'",
            parsed.scheme()
        )));
    }

    if parsed.host().is_none() {
        return Err(make_err("OAuth endpoint must include a host".to_owned()));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(make_err(
            "OAuth endpoint must not contain embedded credentials".to_owned(),
        ));
    }

    if parsed.fragment().is_some() {
        return Err(make_err(
            "OAuth endpoint must not contain a URL fragment".to_owned(),
        ));
    }

    Ok(parsed)
}

/// Validates an RFC 8252 loopback redirect URI for native desktop OAuth flows.
///
/// Only allows literal IPv4/IPv6 loopback addresses with an explicit non-zero port:
/// - `http://127.0.0.1:<port>/...`
/// - `http://[::1]:<port>/...`
///
/// Rejects `localhost` (DNS/hosts spoofing), remote hosts, non-loopback IPs,
/// non-`http` schemes, embedded credentials, fragments, and missing/zero ports.
pub fn validate_loopback_redirect(uri: &str) -> Result<Url, AuthError> {
    let parsed = Url::parse(uri)
        .map_err(|e| AuthError::InvalidRedirectUri(format!("failed to parse URI: {e}")))?;

    if parsed.scheme() != "http" {
        return Err(AuthError::InvalidRedirectUri(format!(
            "loopback redirect URI must use 'http' scheme, got '{}'",
            parsed.scheme()
        )));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AuthError::InvalidRedirectUri(
            "redirect URI must not contain credentials".to_owned(),
        ));
    }

    if parsed.fragment().is_some() {
        return Err(AuthError::InvalidRedirectUri(
            "redirect URI must not contain a fragment".to_owned(),
        ));
    }

    let is_literal_loopback = match parsed.host() {
        Some(Host::Ipv4(ip)) => ip == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(ip)) => ip == Ipv6Addr::LOCALHOST,
        Some(Host::Domain(_)) | None => false,
    };

    if !is_literal_loopback {
        return Err(AuthError::InvalidRedirectUri(
            "redirect URI host must be literal loopback IP 127.0.0.1 or [::1]".to_owned(),
        ));
    }

    match parsed.port() {
        Some(port) if port > 0 => {}
        _ => {
            return Err(AuthError::InvalidRedirectUri(
                "redirect URI must specify an explicit non-zero port".to_owned(),
            ));
        }
    }

    Ok(parsed)
}

/// Builds an RFC 6749 + RFC 7636 (PKCE S256) + RFC 8252 authorization URL.
///
/// Enforces:
/// - `pkce_required == true` and `pkce.method == "S256"`
/// - `https://` `auth_url` and `token_url` without credentials or fragments
/// - validated loopback `redirect_uri`
/// - `response_type=code`, `code_challenge`, `code_challenge_method=S256`, `state`
/// - deduplicated, trimmed minimal scopes
pub fn build_authorization_url(
    config: &OAuthConfig,
    pkce: &PkceChallenge,
) -> Result<Url, AuthError> {
    if !config.pkce_required {
        return Err(AuthError::PkceRequired);
    }

    if pkce.method != PKCE_METHOD_S256 {
        return Err(AuthError::InvalidConfig(format!(
            "unsupported PKCE method '{}'; expected '{}'",
            pkce.method, PKCE_METHOD_S256
        )));
    }

    if pkce.challenge.is_empty() || pkce.state.is_empty() {
        return Err(AuthError::InvalidConfig(
            "PKCE challenge and state must not be empty".to_owned(),
        ));
    }

    let client_id = config.client_id.trim();
    if client_id.is_empty() {
        return Err(AuthError::InvalidConfig(
            "client_id must not be empty".to_owned(),
        ));
    }

    let mut auth_url = validate_https_endpoint(&config.auth_url, true)?;
    let _token_url = validate_https_endpoint(&config.token_url, false)?;
    let redirect_url = validate_loopback_redirect(&config.redirect_uri)?;

    // Deduplicate and trim scopes while preserving order to request minimal scopes.
    let mut seen_scopes = HashSet::new();
    let minimal_scopes: Vec<&str> = config
        .scopes
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .filter(|s| seen_scopes.insert(*s))
        .collect();
    let scope_param = minimal_scopes.join(" ");

    {
        let mut query = auth_url.query_pairs_mut();
        query
            .append_pair("response_type", "code")
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", redirect_url.as_str())
            .append_pair("code_challenge", &pkce.challenge)
            .append_pair("code_challenge_method", pkce.method)
            .append_pair("state", &pkce.state);

        if !scope_param.is_empty() {
            query.append_pair("scope", &scope_param);
        }
    }

    debug!(
        provider = config.provider.as_str(),
        scope_count = minimal_scopes.len(),
        "built OAuth 2.0 PKCE authorization URL"
    );

    Ok(auth_url)
}

/// Verifies an OAuth 2.0 callback URL and extracts the authorization `code`.
///
/// - Verifies `state` against `expected_state` in constant time.
/// - Cleanly maps `error=access_denied` to [`AuthError::UserCancelled`].
/// - Maps other provider errors to [`AuthError::ProviderError`].
/// - Rejects duplicate `state`, `code`, or `error` query parameters.
pub fn verify_oauth_callback(
    expected_state: &str,
    callback_url: &str,
) -> Result<String, AuthError> {
    if expected_state.is_empty() {
        return Err(AuthError::StateMismatch);
    }

    let parsed = Url::parse(callback_url)
        .map_err(|e| AuthError::InvalidCallbackUrl(format!("failed to parse callback URL: {e}")))?;

    let mut state: Option<String> = None;
    let mut code: Option<String> = None;
    let mut error: Option<String> = None;
    let mut error_description: Option<String> = None;

    for (key, value) in parsed.query_pairs() {
        match key.as_ref() {
            "state" => {
                if state.is_some() {
                    return Err(AuthError::InvalidCallbackUrl(
                        "duplicate 'state' query parameter".to_owned(),
                    ));
                }
                state = Some(value.into_owned());
            }
            "code" => {
                if code.is_some() {
                    return Err(AuthError::InvalidCallbackUrl(
                        "duplicate 'code' query parameter".to_owned(),
                    ));
                }
                code = Some(value.into_owned());
            }
            "error" => {
                if error.is_some() {
                    return Err(AuthError::InvalidCallbackUrl(
                        "duplicate 'error' query parameter".to_owned(),
                    ));
                }
                error = Some(value.into_owned());
            }
            "error_description" => {
                error_description = Some(value.into_owned());
            }
            _ => {}
        }
    }

    if let Some(ref received_state) = state {
        if !constant_time_eq(expected_state.as_bytes(), received_state.as_bytes()) {
            return Err(AuthError::StateMismatch);
        }
    }

    if let Some(err) = error {
        if err == "access_denied" {
            return Err(AuthError::UserCancelled);
        }
        return Err(AuthError::ProviderError {
            error: err,
            description: error_description,
        });
    }

    if state.is_none() {
        return Err(AuthError::StateMismatch);
    }

    match code {
        Some(auth_code) if !auth_code.is_empty() => Ok(auth_code),
        _ => Err(AuthError::MissingAuthCode),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn sample_config() -> OAuthConfig {
        OAuthConfig {
            provider: ProviderId::Spotify,
            client_id: "public-desktop-client-id".to_owned(),
            auth_url: "https://accounts.example.com/authorize".to_owned(),
            token_url: "https://accounts.example.com/api/token".to_owned(),
            redirect_uri: "http://127.0.0.1:43821/oauth/callback".to_owned(),
            scopes: vec![
                "user-library-read".to_owned(),
                "playlist-read-private".to_owned(),
                "user-library-read".to_owned(), // duplicate should be collapsed
                "   ".to_owned(),               // whitespace-only should be ignored
            ],
            pkce_required: true,
        }
    }

    #[test]
    fn loopback_redirect_accepts_ipv4_and_ipv6_loopback_with_port() {
        let v4 = validate_loopback_redirect("http://127.0.0.1:43821/callback").unwrap();
        assert_eq!(v4.port(), Some(43821));

        let v6 = validate_loopback_redirect("http://[::1]:43821/callback").unwrap();
        assert_eq!(v6.port(), Some(43821));
    }

    #[test]
    fn loopback_redirect_rejects_evil_hosts_schemes_and_credentials() {
        let invalid_cases = [
            // localhost spoofing / domain names
            "http://localhost:8080/callback",
            "http://evil.example.com:8080/callback",
            "http://127.0.0.1.evil.com:8080/callback",
            // non-exact loopback or remote IPs
            "http://127.0.0.2:8080/callback",
            "http://0.0.0.0:8080/callback",
            "http://192.168.1.10:8080/callback",
            "http://[::]:8080/callback",
            "http://[::2]:8080/callback",
            // disallowed schemes
            "https://127.0.0.1:8080/callback",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "myapp://127.0.0.1:8080/callback",
            // credentials in URI
            "http://user:pass@127.0.0.1:8080/callback",
            "http://user@127.0.0.1:8080/callback",
            // missing or zero port
            "http://127.0.0.1/callback",
            "http://[::1]/callback",
            "http://127.0.0.1:0/callback",
            // fragment disallowed per RFC 6749
            "http://127.0.0.1:8080/callback#frag",
        ];

        for uri in invalid_cases {
            let result = validate_loopback_redirect(uri);
            assert!(
                matches!(result, Err(AuthError::InvalidRedirectUri(_))),
                "expected InvalidRedirectUri for '{uri}', got {result:?}"
            );
        }
    }

    #[test]
    fn build_authorization_url_enforces_https_pkce_and_minimal_scopes() {
        let config = sample_config();
        let pkce = PkceChallenge::generate();

        let url = build_authorization_url(&config, &pkce).unwrap();
        assert_eq!(url.scheme(), "https");

        let params: HashMap<String, String> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();

        assert_eq!(
            params.get("response_type").map(String::as_str),
            Some("code")
        );
        assert_eq!(
            params.get("client_id").map(String::as_str),
            Some("public-desktop-client-id")
        );
        assert_eq!(
            params.get("redirect_uri").map(String::as_str),
            Some("http://127.0.0.1:43821/oauth/callback")
        );
        assert_eq!(
            params.get("code_challenge").map(String::as_str),
            Some(pkce.challenge.as_str())
        );
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            params.get("state").map(String::as_str),
            Some(pkce.state.as_str())
        );
        assert_eq!(
            params.get("scope").map(String::as_str),
            Some("user-library-read playlist-read-private")
        );
        // Never leak code_verifier or client_secret into the authorization URL
        assert!(!params.contains_key("code_verifier"));
        assert!(!params.contains_key("client_secret"));
    }

    #[test]
    fn build_authorization_url_rejects_http_auth_url_and_disabled_pkce() {
        let pkce = PkceChallenge::generate();

        let mut http_auth = sample_config();
        http_auth.auth_url = "http://accounts.example.com/authorize".to_owned();
        assert!(matches!(
            build_authorization_url(&http_auth, &pkce),
            Err(AuthError::InvalidAuthUrl(_))
        ));

        let mut no_pkce = sample_config();
        no_pkce.pkce_required = false;
        assert_eq!(
            build_authorization_url(&no_pkce, &pkce),
            Err(AuthError::PkceRequired)
        );

        let mut bad_redirect = sample_config();
        bad_redirect.redirect_uri = "http://evil.example.com:8080/cb".to_owned();
        assert!(matches!(
            build_authorization_url(&bad_redirect, &pkce),
            Err(AuthError::InvalidRedirectUri(_))
        ));
    }

    #[test]
    fn verify_callback_handles_success_state_mismatch_cancellation_and_errors() {
        let expected_state = "state-token-xyz-123";

        // Valid callback
        let code = verify_oauth_callback(
            expected_state,
            "http://127.0.0.1:43821/oauth/callback?code=auth_code_999&state=state-token-xyz-123",
        )
        .unwrap();
        assert_eq!(code, "auth_code_999");

        // State mismatch
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?code=auth_code_999&state=tampered-state",
            ),
            Err(AuthError::StateMismatch)
        );

        // Missing state on success callback
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?code=auth_code_999",
            ),
            Err(AuthError::StateMismatch)
        );

        // User cancellation with matching state
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?error=access_denied&state=state-token-xyz-123",
            ),
            Err(AuthError::UserCancelled)
        );

        // User cancellation without state (some providers omit state on error)
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?error=access_denied",
            ),
            Err(AuthError::UserCancelled)
        );

        // Cancellation with WRONG state must still fail with StateMismatch
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?error=access_denied&state=wrong-state",
            ),
            Err(AuthError::StateMismatch)
        );

        // Other provider error
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?error=server_error&error_description=try+later&state=state-token-xyz-123",
            ),
            Err(AuthError::ProviderError {
                error: "server_error".to_owned(),
                description: Some("try later".to_owned()),
            })
        );

        // Missing code
        assert_eq!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?state=state-token-xyz-123",
            ),
            Err(AuthError::MissingAuthCode)
        );

        // Duplicate state parameter rejected
        assert!(matches!(
            verify_oauth_callback(
                expected_state,
                "http://127.0.0.1:43821/oauth/callback?code=abc&state=state-token-xyz-123&state=other",
            ),
            Err(AuthError::InvalidCallbackUrl(_))
        ));
    }

    #[test]
    fn token_set_expiry_and_refresh_window_and_debug_redaction() {
        let tokens = OAuthTokenSet {
            access_token: SecretString::new("live_access_token_secret"),
            refresh_token: Some(SecretString::new("live_refresh_token_secret")),
            expires_at_epoch_s: 2_000,
            scopes: vec!["read".to_owned()],
        };

        // Well before expiry
        assert!(!tokens.is_expired(1_000, 0));
        assert!(!tokens.is_expired(1_000, 60));
        assert!(!tokens.needs_refresh(1_699));

        // Entering default 300s proactive refresh window
        assert!(tokens.needs_refresh(1_700));
        assert!(!tokens.is_expired(1_700, 0));
        assert!(tokens.is_expired(1_940, 60));
        assert!(!tokens.is_expired(1_939, 60));

        // Exact expiry and past expiry
        assert!(tokens.is_expired(2_000, 0));
        assert!(tokens.is_expired(2_500, 0));
        assert!(tokens.needs_refresh(2_500));

        // Negative skew never extends lifetime
        assert!(tokens.is_expired(2_000, -100));

        // Overflow safety
        assert!(tokens.is_expired(i64::MAX, 60));

        // Debug must never leak either token
        let dbg = format!("{tokens:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("live_access_token_secret"));
        assert!(!dbg.contains("live_refresh_token_secret"));
    }
}
