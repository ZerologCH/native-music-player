use std::collections::HashMap;
#[cfg(feature = "os-keyring")]
use std::collections::HashSet;
use std::fmt;

use nmp_core::{AccountId, ProviderId};
use parking_lot::RwLock;
use tracing::debug;

use crate::oauth::{AuthError, OAuthTokenSet};

/// OS keyring service identifier for ZeroLog Native Music Player.
pub const KEYRING_SERVICE_NAME: &str = "ch.zerolog.native-music-player";

/// Formats the strictly namespaced OS keyring user key for `(provider, account)`.
pub fn keyring_user_key(provider: ProviderId, account: &AccountId) -> String {
    format!("{}:{}", provider.as_str(), account.as_str())
}

/// Strictly namespaced credential storage trait keyed by `(ProviderId, AccountId)`.
pub trait TokenStore: Send + Sync {
    /// Saves or overwrites the token set for `(provider, account)`.
    fn save(
        &self,
        provider: ProviderId,
        account: &AccountId,
        tokens: &OAuthTokenSet,
    ) -> Result<(), AuthError>;

    /// Loads the stored token set for `(provider, account)`, if any.
    fn load(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> Result<Option<OAuthTokenSet>, AuthError>;

    /// Removes the stored token set for `(provider, account)` (e.g., on Disconnect).
    ///
    /// Succeeds idempotently if no entry exists.
    fn delete(&self, provider: ProviderId, account: &AccountId) -> Result<(), AuthError>;

    /// Removes all stored token sets belonging to `provider` without affecting
    /// any other provider.
    fn clear_provider(&self, provider: ProviderId) -> Result<(), AuthError>;
}

/// Thread-safe in-memory [`TokenStore`] implementation intended for headless tests
/// and ephemeral sessions.
#[derive(Default)]
pub struct MemoryTokenStore {
    entries: RwLock<HashMap<(ProviderId, AccountId), OAuthTokenSet>>,
}

impl MemoryTokenStore {
    /// Creates an empty in-memory token store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of stored `(provider, account)` token entries.
    pub fn len(&self) -> usize {
        self.entries.read().len()
    }

    /// Returns `true` if no token entries are currently stored.
    pub fn is_empty(&self) -> bool {
        self.entries.read().is_empty()
    }
}

impl fmt::Debug for MemoryTokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemoryTokenStore")
            .field("entry_count", &self.len())
            .finish()
    }
}

impl TokenStore for MemoryTokenStore {
    fn save(
        &self,
        provider: ProviderId,
        account: &AccountId,
        tokens: &OAuthTokenSet,
    ) -> Result<(), AuthError> {
        if account.as_str().is_empty() {
            return Err(AuthError::InvalidConfig(
                "account id must not be empty".to_owned(),
            ));
        }

        self.entries
            .write()
            .insert((provider, account.clone()), tokens.clone());

        debug!(
            provider = provider.as_str(),
            "saved OAuth token set in memory token store"
        );
        Ok(())
    }

    fn load(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> Result<Option<OAuthTokenSet>, AuthError> {
        Ok(self
            .entries
            .read()
            .get(&(provider, account.clone()))
            .cloned())
    }

    fn delete(&self, provider: ProviderId, account: &AccountId) -> Result<(), AuthError> {
        self.entries.write().remove(&(provider, account.clone()));
        debug!(
            provider = provider.as_str(),
            "deleted OAuth token set from memory token store"
        );
        Ok(())
    }

    fn clear_provider(&self, provider: ProviderId) -> Result<(), AuthError> {
        self.entries.write().retain(|(p, _), _| *p != provider);
        debug!(
            provider = provider.as_str(),
            "cleared all OAuth token sets for provider in memory token store"
        );
        Ok(())
    }
}

#[cfg(any(feature = "os-keyring", test))]
mod serialization {
    use serde::{Deserialize, Serialize};

    use crate::oauth::{AuthError, OAuthTokenSet};
    use crate::secret::{zeroize_string, SecretString};

    #[derive(Serialize, Deserialize)]
    struct StoredTokenRecord {
        access_token: String,
        refresh_token: Option<String>,
        expires_at_epoch_s: i64,
        scopes: Vec<String>,
    }

    impl Drop for StoredTokenRecord {
        fn drop(&mut self) {
            zeroize_string(&mut self.access_token);
            if let Some(ref mut refresh) = self.refresh_token {
                zeroize_string(refresh);
            }
        }
    }

    pub(crate) fn serialize_token_set(tokens: &OAuthTokenSet) -> Result<SecretString, AuthError> {
        let record = StoredTokenRecord {
            access_token: tokens.access_token.expose_secret().to_owned(),
            refresh_token: tokens
                .refresh_token
                .as_ref()
                .map(|t| t.expose_secret().to_owned()),
            expires_at_epoch_s: tokens.expires_at_epoch_s,
            scopes: tokens.scopes.clone(),
        };

        let encoded = serde_json::to_string(&record)
            .map_err(|e| AuthError::Serialization(format!("failed to encode token set: {e}")))?;

        Ok(SecretString::new(encoded))
    }

    pub(crate) fn deserialize_token_set(raw: &str) -> Result<OAuthTokenSet, AuthError> {
        let mut record: StoredTokenRecord = serde_json::from_str(raw)
            .map_err(|e| AuthError::Serialization(format!("failed to decode token set: {e}")))?;

        let access_token = SecretString::new(std::mem::take(&mut record.access_token));
        let refresh_token = record.refresh_token.take().map(SecretString::new);
        let expires_at_epoch_s = record.expires_at_epoch_s;
        let scopes = std::mem::take(&mut record.scopes);

        Ok(OAuthTokenSet {
            access_token,
            refresh_token,
            expires_at_epoch_s,
            scopes,
        })
    }
}

#[cfg(all(feature = "os-keyring", target_os = "windows"))]
const _: () = {
    let _ = keyring::windows::default_credential_builder;
};

#[cfg(all(feature = "os-keyring", target_os = "macos"))]
const _: () = {
    let _ = keyring::macos::default_credential_builder;
};

#[cfg(all(feature = "os-keyring", target_os = "linux"))]
const _: () = {
    let _ = keyring::secret_service::default_credential_builder;
};

/// OS-native keyring [`TokenStore`] backed by `keyring::Entry` (Keychain, Credential Manager,
/// Secret Service).
///
/// Entries are strictly namespaced under service `"ch.zerolog.native-music-player"` and
/// user `format!("{}:{}", provider.as_str(), account.as_str())`.
///
/// Fails closed with [`AuthError::TokenStore`] if the underlying OS keyring backend is
/// unavailable or resolves to `keyring`'s in-memory mock fallback.
#[cfg(feature = "os-keyring")]
pub struct OsKeyringTokenStore {
    service: String,
    known_accounts: RwLock<HashMap<ProviderId, HashSet<AccountId>>>,
}

#[cfg(feature = "os-keyring")]
impl OsKeyringTokenStore {
    /// Creates an [`OsKeyringTokenStore`] using [`KEYRING_SERVICE_NAME`].
    pub fn new() -> Self {
        Self::with_service(KEYRING_SERVICE_NAME)
    }

    /// Creates an [`OsKeyringTokenStore`] with a custom keyring service identifier.
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            known_accounts: RwLock::new(HashMap::new()),
        }
    }

    /// Returns the keyring service name used by this store.
    pub fn service(&self) -> &str {
        &self.service
    }

    /// Deletes all credentials for `provider` across both the supplied `accounts`
    /// slice and any accounts observed during the current session.
    pub fn clear_provider_accounts(
        &self,
        provider: ProviderId,
        accounts: &[AccountId],
    ) -> Result<(), AuthError> {
        let mut to_delete: HashSet<AccountId> = self
            .known_accounts
            .write()
            .remove(&provider)
            .unwrap_or_default();
        for account in accounts {
            to_delete.insert(account.clone());
        }

        for account in &to_delete {
            self.delete(provider, account)?;
        }
        Ok(())
    }

    /// Verifies that the active `keyring` credential builder is backed by a real OS native
    /// credential store rather than `keyring`'s in-memory mock store.
    pub fn verify_native_backend(&self) -> Result<(), AuthError> {
        let probe_account = AccountId::new("backend-probe");
        let _entry = self.entry(ProviderId::Local, &probe_account)?;
        Ok(())
    }

    fn ensure_native_entry(entry: keyring::Entry) -> Result<keyring::Entry, AuthError> {
        if entry
            .get_credential()
            .is::<keyring::mock::MockCredential>()
        {
            return Err(AuthError::TokenStore(
                "OS native keyring backend is unavailable (refusing silent mock fallback)"
                    .to_owned(),
            ));
        }
        Ok(entry)
    }

    fn entry(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> Result<keyring::Entry, AuthError> {
        let user = keyring_user_key(provider, account);
        let entry = keyring::Entry::new(&self.service, &user)
            .map_err(|e| AuthError::TokenStore(format!("failed to create keyring entry: {e}")))?;
        Self::ensure_native_entry(entry)
    }
}

#[cfg(feature = "os-keyring")]
impl Default for OsKeyringTokenStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "os-keyring")]
impl fmt::Debug for OsKeyringTokenStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OsKeyringTokenStore")
            .field("service", &self.service)
            .field("tracked_providers", &self.known_accounts.read().len())
            .finish()
    }
}

#[cfg(feature = "os-keyring")]
impl TokenStore for OsKeyringTokenStore {
    fn save(
        &self,
        provider: ProviderId,
        account: &AccountId,
        tokens: &OAuthTokenSet,
    ) -> Result<(), AuthError> {
        if account.as_str().is_empty() {
            return Err(AuthError::InvalidConfig(
                "account id must not be empty".to_owned(),
            ));
        }

        let entry = self.entry(provider, account)?;
        let payload = serialization::serialize_token_set(tokens)?;
        entry
            .set_password(payload.expose_secret())
            .map_err(|e| AuthError::TokenStore(format!("failed to store token in keyring: {e}")))?;

        self.known_accounts
            .write()
            .entry(provider)
            .or_default()
            .insert(account.clone());

        debug!(
            provider = provider.as_str(),
            "saved OAuth token set to OS keyring"
        );
        Ok(())
    }

    fn load(
        &self,
        provider: ProviderId,
        account: &AccountId,
    ) -> Result<Option<OAuthTokenSet>, AuthError> {
        let entry = self.entry(provider, account)?;
        match entry.get_password() {
            Ok(raw) => {
                let raw_secret = crate::secret::SecretString::new(raw);
                let tokens = serialization::deserialize_token_set(raw_secret.expose_secret())?;
                self.known_accounts
                    .write()
                    .entry(provider)
                    .or_default()
                    .insert(account.clone());
                Ok(Some(tokens))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AuthError::TokenStore(format!(
                "failed to load token from keyring: {e}"
            ))),
        }
    }

    fn delete(&self, provider: ProviderId, account: &AccountId) -> Result<(), AuthError> {
        let entry = self.entry(provider, account)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {
                if let Some(accounts) = self.known_accounts.write().get_mut(&provider) {
                    accounts.remove(account);
                }
                debug!(
                    provider = provider.as_str(),
                    "deleted OAuth token set from OS keyring"
                );
                Ok(())
            }
            Err(e) => Err(AuthError::TokenStore(format!(
                "failed to delete token from keyring: {e}"
            ))),
        }
    }

    fn clear_provider(&self, provider: ProviderId) -> Result<(), AuthError> {
        self.clear_provider_accounts(provider, &[])
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use super::*;
    use crate::secret::SecretString;

    fn sample_tokens(tag: &str) -> OAuthTokenSet {
        OAuthTokenSet {
            access_token: SecretString::new(format!("access-{tag}")),
            refresh_token: Some(SecretString::new(format!("refresh-{tag}"))),
            expires_at_epoch_s: 1_900_000_000,
            scopes: vec!["library.read".to_owned()],
        }
    }

    #[test]
    fn keyring_user_key_is_namespaced_by_provider_and_account() {
        let account = AccountId("user-42".to_owned());
        assert_eq!(KEYRING_SERVICE_NAME, "ch.zerolog.native-music-player");
        assert_eq!(
            keyring_user_key(ProviderId::Spotify, &account),
            format!("{}:user-42", ProviderId::Spotify.as_str())
        );
        assert_ne!(
            keyring_user_key(ProviderId::Spotify, &account),
            keyring_user_key(ProviderId::Tidal, &account)
        );
    }

    #[test]
    fn memory_store_isolates_providers_and_accounts_and_deletes_on_disconnect() {
        let store = MemoryTokenStore::new();
        let alice = AccountId("alice".to_owned());
        let bob = AccountId("bob".to_owned());

        let spotify_alice = sample_tokens("spotify-alice");
        let spotify_bob = sample_tokens("spotify-bob");
        let tidal_alice = sample_tokens("tidal-alice");

        store
            .save(ProviderId::Spotify, &alice, &spotify_alice)
            .unwrap();
        store.save(ProviderId::Spotify, &bob, &spotify_bob).unwrap();
        store.save(ProviderId::Tidal, &alice, &tidal_alice).unwrap();

        assert_eq!(store.len(), 3);
        assert_eq!(
            store.load(ProviderId::Spotify, &alice).unwrap(),
            Some(spotify_alice.clone())
        );
        assert_eq!(
            store.load(ProviderId::Spotify, &bob).unwrap(),
            Some(spotify_bob.clone())
        );
        assert_eq!(
            store.load(ProviderId::Tidal, &alice).unwrap(),
            Some(tidal_alice.clone())
        );
        assert_eq!(store.load(ProviderId::Tidal, &bob).unwrap(), None);

        // Disconnect Spotify/alice: only that entry disappears
        store.delete(ProviderId::Spotify, &alice).unwrap();
        assert_eq!(store.load(ProviderId::Spotify, &alice).unwrap(), None);
        assert_eq!(
            store.load(ProviderId::Spotify, &bob).unwrap(),
            Some(spotify_bob.clone())
        );
        assert_eq!(
            store.load(ProviderId::Tidal, &alice).unwrap(),
            Some(tidal_alice.clone())
        );

        // Idempotent delete
        store.delete(ProviderId::Spotify, &alice).unwrap();

        // Clear all Spotify entries without affecting Tidal
        store.clear_provider(ProviderId::Spotify).unwrap();
        assert_eq!(store.load(ProviderId::Spotify, &bob).unwrap(), None);
        assert_eq!(
            store.load(ProviderId::Tidal, &alice).unwrap(),
            Some(tidal_alice)
        );
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn memory_store_rejects_empty_account_id() {
        let store = MemoryTokenStore::new();
        let empty = AccountId(String::new());
        let tokens = sample_tokens("empty");

        assert!(matches!(
            store.save(ProviderId::Jellyfin, &empty, &tokens),
            Err(AuthError::InvalidConfig(_))
        ));
    }

    #[test]
    fn memory_store_is_object_safe_and_thread_safe() {
        let store: Arc<dyn TokenStore> = Arc::new(MemoryTokenStore::new());
        let mut handles = Vec::new();

        for i in 0..4 {
            let store_clone = Arc::clone(&store);
            handles.push(thread::spawn(move || {
                let account = AccountId(format!("worker-{i}"));
                let tokens = sample_tokens(&format!("t-{i}"));
                store_clone
                    .save(ProviderId::Subsonic, &account, &tokens)
                    .unwrap();
                let loaded = store_clone.load(ProviderId::Subsonic, &account).unwrap();
                assert_eq!(loaded, Some(tokens));
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
    }

    #[test]
    fn memory_store_debug_never_leaks_tokens() {
        let store = MemoryTokenStore::new();
        let alice = AccountId("alice".to_owned());
        store
            .save(
                ProviderId::Spotify,
                &alice,
                &sample_tokens("top-secret-999"),
            )
            .unwrap();

        let dbg = format!("{store:?}");
        assert!(!dbg.contains("top-secret-999"));
        assert!(dbg.contains("entry_count"));
    }

    #[test]
    fn token_serialization_round_trip() {
        let tokens = sample_tokens("roundtrip");
        let encoded = serialization::serialize_token_set(&tokens).unwrap();
        assert_eq!(format!("{encoded}"), "[REDACTED]");

        let decoded = serialization::deserialize_token_set(encoded.expose_secret()).unwrap();
        assert_eq!(decoded, tokens);
    }

    #[cfg(feature = "os-keyring")]
    #[test]
    fn os_keyring_rejects_mock_credential_and_wires_native_backend() {
        let mock_entry =
            keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()));
        let err = OsKeyringTokenStore::ensure_native_entry(mock_entry)
            .expect_err("mock credential store must be rejected fail-closed");
        assert!(
            matches!(err, AuthError::TokenStore(ref msg) if msg.contains("mock")),
            "expected TokenStore mock rejection error, got {err:?}"
        );

        let store = OsKeyringTokenStore::new();
        #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
        store
            .verify_native_backend()
            .expect("desktop builds must resolve a real native OS keyring backend, not mock");

        let empty = AccountId(String::new());
        assert!(matches!(
            store.save(ProviderId::Spotify, &empty, &sample_tokens("empty")),
            Err(AuthError::InvalidConfig(_))
        ));
    }
}
