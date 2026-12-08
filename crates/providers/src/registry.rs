//! Static [`ProviderRegistry`] for all compiled-in music providers.
//!
//! All providers are statically linked and registered in a deterministic [`BTreeMap`] keyed by
//! [`ProviderId`]. Dynamic DLL/shared-library plugin loading is intentionally absent for
//! supply-chain security and deterministic policy enforcement.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use nmp_core::{MultiServicePolicy, PolicyGate, ProviderId};

use crate::traits::MusicProvider;

/// Static registry of compiled-in [`MusicProvider`] implementations.
///
/// Enforces compile-time and runtime multi-service isolation rules (including Spotify
/// Policy III.5 / III.11) via [`PolicyGate`] and [`MultiServicePolicy`].
pub struct ProviderRegistry {
    providers: BTreeMap<ProviderId, Arc<dyn MusicProvider>>,
}

impl fmt::Debug for ProviderRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<ProviderId> = self.providers.keys().copied().collect();
        f.debug_struct("ProviderRegistry")
            .field("providers", &ids)
            .finish()
    }
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::with_default_providers()
    }
}

impl ProviderRegistry {
    /// Creates an empty [`ProviderRegistry`].
    pub fn new() -> Self {
        Self {
            providers: BTreeMap::new(),
        }
    }

    /// Returns `true` if this crate was compiled in standalone Spotify-only mode
    /// (`--no-default-features --features spotify-standalone`).
    pub const fn is_spotify_standalone_build() -> bool {
        cfg!(all(
            feature = "spotify-standalone",
            not(feature = "multi-service")
        ))
    }

    /// Returns `true` if this crate was compiled in standalone YouTube-only mode
    /// (`--no-default-features --features youtube-standalone`).
    pub const fn is_youtube_standalone_build() -> bool {
        cfg!(all(
            feature = "youtube-standalone",
            not(feature = "multi-service"),
            not(feature = "spotify-standalone")
        ))
    }

    /// Returns `true` if combined multi-service distribution with Spotify has been explicitly
    /// unlocked via the `spotify-approved-combined` Cargo feature.
    pub const fn is_spotify_approved_combined_build() -> bool {
        cfg!(feature = "spotify-approved-combined")
    }

    /// Creates a [`ProviderRegistry`] pre-populated with the statically linked built-in providers.
    ///
    /// - Under the default `multi-service` build, all 14 providers are registered using their
    ///   `::new_default()` constructors (with Spotify in its policy-gated non-mixing posture).
    /// - Under `--no-default-features` (Core build), only open/non-gated providers are compiled
    ///   and registered (zero Spotify or YouTube module code).
    /// - Under `--no-default-features --features spotify-standalone`, only
    ///   `SpotifyProvider` is compiled and registered to uphold Spotify Policy III.5/III.11
    ///   standalone isolation (zero YouTube module code).
    /// - Under `--no-default-features --features youtube-standalone`, only
    ///   `YouTubeMusicProvider` is compiled and registered (zero Spotify module code).
    pub fn with_default_providers() -> Self {
        let mut registry = Self::new();

        #[cfg(all(
            not(all(feature = "spotify-standalone", not(feature = "multi-service"))),
            not(all(feature = "youtube-standalone", not(feature = "multi-service")))
        ))]
        {
            registry.register(Arc::new(crate::local::LocalProvider::new_default()));
            registry.register(Arc::new(crate::radio::RadioProvider::new_default()));
            registry.register(Arc::new(crate::subsonic::SubsonicProvider::new_default()));
            registry.register(Arc::new(crate::jellyfin::JellyfinProvider::new_default()));
            registry.register(Arc::new(crate::plex::PlexProvider::new_default()));
            registry.register(Arc::new(crate::bandcamp::BandcampProvider::new_default()));
            registry.register(Arc::new(crate::apple::AppleMusicProvider::new_default()));
            registry.register(Arc::new(crate::tidal::TidalProvider::new_default()));
            registry.register(Arc::new(
                crate::soundcloud::SoundCloudProvider::new_default(),
            ));
            registry.register(Arc::new(crate::deezer::DeezerProvider::new_default()));
            registry.register(Arc::new(crate::qobuz::QobuzProvider::new_default()));
            registry.register(Arc::new(crate::amazon::AmazonMusicProvider::new_default()));
        }

        #[cfg(all(
            feature = "provider-youtube",
            not(all(feature = "spotify-standalone", not(feature = "multi-service")))
        ))]
        registry.register(Arc::new(crate::youtube::YouTubeMusicProvider::new_default()));

        #[cfg(all(
            feature = "provider-spotify",
            not(all(feature = "youtube-standalone", not(feature = "multi-service")))
        ))]
        registry.register(Arc::new(crate::spotify::SpotifyProvider::new_default()));

        registry
    }

    /// Registers a static provider instance under its [`MusicProvider::id`].
    pub fn register(&mut self, provider: Arc<dyn MusicProvider>) {
        let id = provider.id();
        self.providers.insert(id, provider);
    }

    /// Looks up a registered provider by [`ProviderId`].
    pub fn get(&self, id: ProviderId) -> Option<Arc<dyn MusicProvider>> {
        self.providers.get(&id).cloned()
    }

    /// Returns all registered providers in canonical [`ProviderId`] order.
    pub fn all(&self) -> Vec<Arc<dyn MusicProvider>> {
        self.providers.values().cloned().collect()
    }

    /// Returns the [`PolicyGate`] for every registered provider in canonical [`ProviderId`] order.
    pub fn policy_gates(&self) -> Vec<PolicyGate> {
        self.providers
            .values()
            .map(|provider| provider.policy_gate())
            .collect()
    }

    /// Returns the [`PolicyGate`] for a specific registered provider, if present.
    pub fn policy_gate(&self, id: ProviderId) -> Option<PolicyGate> {
        self.providers
            .get(&id)
            .map(|provider| provider.policy_gate())
    }

    /// Returns all registered [`ProviderId`] keys in canonical order.
    pub fn provider_ids(&self) -> Vec<ProviderId> {
        self.providers.keys().copied().collect()
    }

    /// Returns the number of registered providers.
    pub fn len(&self) -> usize {
        self.providers.len()
    }

    /// Returns `true` if no providers are registered.
    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    /// Returns `true` if `id` is registered in this registry.
    pub fn contains(&self, id: ProviderId) -> bool {
        self.providers.contains_key(&id)
    }

    /// Evaluates whether tracks from providers `a` and `b` may coexist in the same playback queue.
    ///
    /// Enforces both [`MultiServicePolicy::can_combine_queue`] and Spotify Policy III.5/III.11
    /// isolation (mixing Spotify with any other provider is unconditionally rejected unless
    /// compiled with `spotify-approved-combined` and permitted by both gates).
    pub fn can_combine_queue(&self, a: ProviderId, b: ProviderId) -> bool {
        let (Some(provider_a), Some(provider_b)) = (self.providers.get(&a), self.providers.get(&b))
        else {
            return false;
        };

        if a != b
            && (a == ProviderId::Spotify || b == ProviderId::Spotify)
            && !Self::is_spotify_approved_combined_build()
        {
            return false;
        }

        let gate_a = provider_a.policy_gate();
        let gate_b = provider_b.policy_gate();
        MultiServicePolicy::can_combine_queue(&gate_a, &gate_b)
    }

    /// Evaluates whether search results across all specified `ids` may be combined in one view.
    ///
    /// Enforces both [`MultiServicePolicy::can_combine_search`] and Spotify Policy III.5/III.11
    /// isolation (mixing Spotify with any other provider is unconditionally rejected unless
    /// compiled with `spotify-approved-combined` and permitted by all gates).
    pub fn can_combine_search(&self, ids: &[ProviderId]) -> bool {
        let mut gates = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(provider) = self.providers.get(id) else {
                return false;
            };
            gates.push(provider.policy_gate());
        }

        if !Self::is_spotify_approved_combined_build()
            && ids.contains(&ProviderId::Spotify)
            && ids.iter().any(|&id| id != ProviderId::Spotify)
        {
            return false;
        }

        let gate_refs: Vec<&PolicyGate> = gates.iter().collect();
        MultiServicePolicy::can_combine_search(&gate_refs)
    }
}

#[cfg(test)]
mod tests {
    use nmp_core::{PlaybackBackend, ProviderId};

    use super::*;

    #[cfg(feature = "multi-service")]
    #[test]
    fn all_14_providers_are_statically_registered() {
        let registry = ProviderRegistry::with_default_providers();

        assert_eq!(registry.len(), 14);
        assert_eq!(registry.all().len(), 14);
        assert_eq!(registry.policy_gates().len(), 14);

        for &id in ProviderId::all() {
            let provider = registry
                .get(id)
                .unwrap_or_else(|| panic!("provider {id:?} must be statically registered"));
            assert_eq!(provider.id(), id);
            assert_eq!(provider.policy_gate().provider, id);
        }
    }

    #[cfg(all(not(feature = "provider-spotify"), not(feature = "provider-youtube")))]
    #[test]
    fn core_build_excludes_spotify_and_youtube_completely() {
        let registry = ProviderRegistry::with_default_providers();

        assert_eq!(registry.len(), 12);
        assert!(registry.contains(ProviderId::Local));
        assert!(registry.contains(ProviderId::Radio));
        assert!(!registry.contains(ProviderId::Spotify));
        assert!(!registry.contains(ProviderId::YouTubeMusic));
    }

    #[cfg(all(feature = "spotify-standalone", not(feature = "multi-service")))]
    #[test]
    fn spotify_standalone_registers_only_spotify() {
        let registry = ProviderRegistry::with_default_providers();

        assert_eq!(registry.len(), 1);
        assert!(registry.contains(ProviderId::Spotify));
        assert!(!registry.contains(ProviderId::YouTubeMusic));
        assert!(!registry.contains(ProviderId::Local));
    }

    #[cfg(all(
        feature = "youtube-standalone",
        not(feature = "multi-service"),
        not(feature = "spotify-standalone")
    ))]
    #[test]
    fn youtube_standalone_registers_only_youtube() {
        let registry = ProviderRegistry::with_default_providers();

        assert!(ProviderRegistry::is_youtube_standalone_build());
        assert_eq!(registry.len(), 1);
        assert!(registry.contains(ProviderId::YouTubeMusic));
        assert!(!registry.contains(ProviderId::Spotify));
        assert!(!registry.contains(ProviderId::Local));
    }

    #[test]
    fn youtube_music_and_spotify_never_claim_native_authorized() {
        let registry = ProviderRegistry::with_default_providers();

        if let Some(spotify) = registry.get(ProviderId::Spotify) {
            assert_ne!(
                spotify.capabilities().playback_backend,
                PlaybackBackend::NativeAuthorized,
                "Spotify must never falsely claim PlaybackBackend::NativeAuthorized"
            );
        }

        if let Some(youtube) = registry.get(ProviderId::YouTubeMusic) {
            assert_ne!(
                youtube.capabilities().playback_backend,
                PlaybackBackend::NativeAuthorized,
                "YouTubeMusic must never falsely claim PlaybackBackend::NativeAuthorized"
            );
        }
    }

    #[cfg(all(
        feature = "provider-spotify",
        not(feature = "spotify-approved-combined"),
        not(all(feature = "youtube-standalone", not(feature = "multi-service")))
    ))]
    #[test]
    fn multi_service_mixing_with_spotify_is_always_rejected_by_default_policy() {
        let registry = ProviderRegistry::with_default_providers();

        let spotify_gate = registry
            .policy_gate(ProviderId::Spotify)
            .expect("Spotify policy gate must exist");
        assert!(!spotify_gate.allows_multi_service_queue);
        assert!(!spotify_gate.allows_multi_service_search);

        for &other in ProviderId::all() {
            if other == ProviderId::Spotify {
                continue;
            }
            assert!(
                !registry.can_combine_queue(ProviderId::Spotify, other),
                "combining queue with Spotify and {other:?} must be rejected"
            );
            assert!(
                !registry.can_combine_queue(other, ProviderId::Spotify),
                "combining queue with {other:?} and Spotify must be rejected"
            );
            assert!(
                !registry.can_combine_search(&[ProviderId::Spotify, other]),
                "combining search with Spotify and {other:?} must be rejected"
            );
            assert!(
                !registry.can_combine_search(&[other, ProviderId::Spotify]),
                "combining search with {other:?} and Spotify must be rejected"
            );
        }

        assert!(
            !registry.can_combine_search(&[
                ProviderId::Local,
                ProviderId::Radio,
                ProviderId::Spotify,
            ]),
            "multi-provider search containing Spotify must be rejected"
        );
    }
}
