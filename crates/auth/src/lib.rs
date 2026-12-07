//! Security-first authentication primitives for ZeroLog Native Music Player (`nmp-auth`).
//!
//! Provides:
//! - [`SecretString`] with always-redacted `Debug`/`Display` and volatile zeroing on `Drop`
//! - RFC 7636 PKCE S256 challenge generation and constant-time verification ([`PkceChallenge`])
//! - Public desktop OAuth 2.0 flow helpers ([`OAuthConfig`], [`OAuthTokenSet`],
//!   [`validate_loopback_redirect`], [`build_authorization_url`], [`verify_oauth_callback`])
//! - Strictly `(ProviderId, AccountId)`-namespaced credential storage ([`TokenStore`],
//!   [`MemoryTokenStore`], and optional `os-keyring`-backed `OsKeyringTokenStore`)

pub mod oauth;
pub mod pkce;
pub mod secret;
pub mod token_store;

pub use oauth::{
    build_authorization_url, validate_loopback_redirect, verify_oauth_callback, AuthError,
    OAuthConfig, OAuthTokenSet, DEFAULT_REFRESH_SKEW_SECS,
};
pub use pkce::{
    compute_s256_challenge, is_valid_code_verifier, verify_code_challenge, PkceChallenge,
    PKCE_METHOD_S256,
};
pub use secret::{constant_time_eq, SecretString, REDACTED_PLACEHOLDER};
#[cfg(feature = "os-keyring")]
pub use token_store::OsKeyringTokenStore;
pub use token_store::{keyring_user_key, MemoryTokenStore, TokenStore, KEYRING_SERVICE_NAME};

#[cfg(test)]
mod tests {
    use nmp_core::{AccountId, ProviderId};

    use super::*;

    #[test]
    fn end_to_end_public_oauth_pkce_and_disconnect_flow() {
        let config = OAuthConfig {
            provider: ProviderId::Tidal,
            client_id: "nmp-desktop-public".to_owned(),
            auth_url: "https://login.example.com/authorize".to_owned(),
            token_url: "https://auth.example.com/oauth2/token".to_owned(),
            redirect_uri: "http://127.0.0.1:49152/callback".to_owned(),
            scopes: vec!["r_usr".to_owned(), "w_sub".to_owned()],
            pkce_required: true,
        };

        let pkce = PkceChallenge::generate();
        let auth_url = build_authorization_url(&config, &pkce).unwrap();
        assert_eq!(auth_url.scheme(), "https");
        assert!(verify_code_challenge(
            pkce.verifier.expose_secret(),
            &pkce.challenge
        ));

        // Simulate provider redirect to loopback callback
        let callback = format!(
            "http://127.0.0.1:49152/callback?code=granted_auth_code&state={}",
            pkce.state
        );
        let code = verify_oauth_callback(&pkce.state, &callback).unwrap();
        assert_eq!(code, "granted_auth_code");

        // Store tokens strictly under (ProviderId, AccountId)
        let store = MemoryTokenStore::new();
        let account = AccountId("listener-1".to_owned());
        let tokens = OAuthTokenSet {
            access_token: SecretString::new("tok_access_secret_value"),
            refresh_token: Some(SecretString::new("tok_refresh_secret_value")),
            expires_at_epoch_s: 10_000,
            scopes: config.scopes.clone(),
        };

        store.save(config.provider, &account, &tokens).unwrap();
        let loaded = store.load(config.provider, &account).unwrap().unwrap();
        assert_eq!(loaded, tokens);
        assert!(!loaded.needs_refresh(9_500));
        assert!(loaded.needs_refresh(9_750));

        // Disconnect removes tokens completely
        store.delete(config.provider, &account).unwrap();
        assert_eq!(store.load(config.provider, &account).unwrap(), None);
    }
}
