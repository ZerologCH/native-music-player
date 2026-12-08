//! Music provider abstraction, static provider registry, and provider implementations
//! for ZeroLog Native Music Player (`nmp-providers`).
//!
//! # Compile-Time Policy Isolation (Spotify Policy III.5 / III.11)
//!
//! By default this crate builds with the `multi-service` feature enabled (where Spotify
//! remains in its non-mixing disabled/roadmap policy posture). Building a Spotify-enabled
//! standalone distribution requires `--no-default-features --features spotify-standalone`.
//! Combining `multi-service` and `spotify-standalone` is rejected at compile time unless
//! written approval is explicitly attested via `spotify-approved-combined`.

#[cfg(all(
    feature = "multi-service",
    feature = "spotify-standalone",
    not(feature = "spotify-approved-combined")
))]
compile_error!(
    "Spotify Policy III.5/III.11 prohibits combined multi-service distribution with Spotify without written approval. Build either with default `multi-service` (Spotify disabled/roadmap) or `--no-default-features --features spotify-standalone`."
);

#[cfg(all(
    feature = "spotify-standalone",
    feature = "youtube-standalone",
    not(feature = "spotify-approved-combined")
))]
compile_error!(
    "Spotify Policy III.5/III.11 prohibits combining `spotify-standalone` with `youtube-standalone` without explicit written approval (`spotify-approved-combined`)."
);

pub mod amazon;
pub mod apple;
pub mod bandcamp;
pub mod deezer;
pub mod jellyfin;
pub mod local;
pub mod mock;
pub mod plex;
pub mod qobuz;
pub mod radio;
pub mod registry;
pub mod soundcloud;
#[cfg(feature = "provider-spotify")]
pub mod spotify;
pub mod subsonic;
pub mod tidal;
pub mod traits;
#[cfg(feature = "provider-youtube")]
pub mod youtube;

pub use mock::SyntheticProvider;
pub use registry::*;
pub use traits::*;
