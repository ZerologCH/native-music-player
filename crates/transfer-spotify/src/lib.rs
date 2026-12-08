//! `transfer-spotify`: transfer-only Spotify Web API adapter aligned to February 2026
//! endpoint changes with strict base62 validation, zero playback/stream extraction,
//! and explicit Policy III.5 / III.9 / III.11 & Development/Extended Quota honesty.

pub mod client;
pub mod manifest;

pub use client::{
    format_spotify_track_uri, validate_spotify_base62_id, SpotifyTokenRefresher,
    SpotifyTransferAdapter, SpotifyTransferConfig,
};
pub use manifest::{
    spotify_capability_manifest, SpotifyQuotaMode, SPOTIFY_API_BASE_URL,
    SPOTIFY_DEV_MODE_SEARCH_LIMIT, SPOTIFY_FEB_2026_MIGRATION_NOTE, SPOTIFY_MAX_WRITE_BATCH,
    SPOTIFY_OPEN_BASE_URL, SPOTIFY_POLICY_URL, SPOTIFY_READ_PAGE_LIMIT,
};
