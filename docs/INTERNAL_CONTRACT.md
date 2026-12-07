# Internal Rust Workspace Contract (`native-music-player`)

All crates use `license.workspace = true` (MIT), `edition.workspace = true` (2021), `version.workspace = true` (`0.1.0`).

## 1. `nmp-core` (`crates/core`)

Re-exports all primary domain types at crate root (`pub use ...`):

- `ProviderId` enum (`Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize`):
  `Local`, `Radio`, `Subsonic`, `Jellyfin`, `Plex`, `Bandcamp`, `YouTubeMusic`, `Spotify`, `AppleMusic`, `Tidal`, `SoundCloud`, `Deezer`, `Qobuz`, `AmazonMusic`
  - Methods: `pub fn as_str(&self) -> &'static str`, `pub fn display_name(&self) -> &'static str`, `pub fn all() -> &'static [ProviderId]`
- `AccountId(pub String)` (`Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize`)
  - Methods: `pub fn local_default() -> Self`, `pub fn as_str(&self) -> &str`
- `TrackRef` (`Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize`):
  `{ pub provider: ProviderId, pub account_scope: AccountId, pub opaque_id: String }`
- `ArtworkRef` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `None | LocalPath(String) | RemoteHttps(String)`
- `Track` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub id: TrackRef, pub title: String, pub artist: String, pub album: String, pub album_artist: Option<String>, pub track_number: Option<u32>, pub disc_number: Option<u32>, pub duration_ms: u64, pub year: Option<u32>, pub genre: Option<String>, pub artwork: ArtworkRef, pub codec: Option<String>, pub sample_rate_hz: Option<u32>, pub bitrate_kbps: Option<u32>, pub external_url: Option<String>, pub attribution: Option<String>, pub replay_gain_db: Option<i32> }`
- `Album` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub id: TrackRef, pub title: String, pub artist: String, pub year: Option<u32>, pub track_count: u32, pub artwork: ArtworkRef }`
- `Artist` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub id: TrackRef, pub name: String, pub album_count: Option<u32> }`
- `Playlist` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub id: TrackRef, pub name: String, pub description: Option<String>, pub owner: Option<String>, pub track_count: u32, pub tracks: Vec<Track>, pub editable: bool }`
- `LayoutMode` enum (`Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`):
  `#[default] Library`, `Discovery`, `Classic`
- `ThemePreference` enum (`Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`):
  `#[default] System`, `Dark`, `Light`
- `UiDensity` enum (`Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`):
  `#[default] Comfortable`, `Compact`
- `PlaybackBackend` enum (`Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize`):
  `NativeAuthorized`, `OfficialSdk`, `RemoteControl`, `Preview`, `ExternalLink`, `Unavailable`
- `PlaybackSource` enum (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  - `NativeFile { path: String }`
  - `AuthorizedHttpStream { url: String, content_type: Option<String>, is_live: bool }`
  - `OfficialSdkToken { provider: ProviderId, media_id: String }`
  - `RemoteDevice { provider: ProviderId, device_id: String, device_name: String }`
  - `PreviewStream { url: String, max_duration_ms: u64 }`
  - `ExternalOnly { url: String, reason: String }`
  - `Blocked { reason: String, adr_ref: String }`
- `AccountStatus` enum (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `Disconnected`, `Connected { display_name: String }`, `NeedsRefresh { reason: String }`, `Restricted { reason: String }`, `Blocked { reason: String, adr_ref: String }`
- `CapabilitySet` (`Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`):
  `{ pub search: bool, pub library: bool, pub playlists: bool, pub likes: bool, pub playlist_mutations: bool, pub seek: bool, pub background_playback: bool, pub quality_selection: bool, pub offline_cache: bool, pub dsp_allowed: bool, pub playback_backend: PlaybackBackend }`
- `PolicyGate` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub provider: ProviderId, pub status: PolicyStatus, pub allows_multi_service_search: bool, pub allows_multi_service_queue: bool, pub allows_audio_cache: bool, pub allows_dsp_pipeline: bool, pub requires_attribution: bool, pub requires_written_approval: bool, pub adr_ref: String, pub notes: String }`
- `PolicyStatus` enum (`Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `ApprovedNative`, `UserAuthorizedServer`, `ExternalOnly`, `RequiresApproval`, `Blocked`
- `MultiServicePolicy`:
  - `pub fn can_combine_queue(a: &PolicyGate, b: &PolicyGate) -> bool`
  - `pub fn can_combine_search(gates: &[&PolicyGate]) -> bool`
  - `pub fn can_apply_dsp(gate: &PolicyGate, backend: PlaybackBackend) -> bool`
- `RepeatMode` enum (`Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`): `#[default] Off`, `One`, `All`
- `PlayerState` enum (`Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`):
  `#[default] Idle`, `Loading`, `Playing`, `Paused`, `Buffering`, `Ended`, `Error(String)`
- `GenerationId(pub u64)` (`Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize`)
- `PlaybackLease` (`Clone, Debug, PartialEq, Eq, Serialize, Deserialize`):
  `{ pub provider: ProviderId, pub account: AccountId, pub generation: GenerationId, pub backend: PlaybackBackend }`
- `PlayerCommand` enum: `PlayTrack(Track)`, `TogglePlayPause`, `Pause`, `Resume`, `Stop`, `Next`, `Previous`, `SeekMs(u64)`, `SetVolume(f32)`, `ToggleMute`, `SetRepeat(RepeatMode)`, `SetShuffle(bool)`, `SwitchProvider { provider: ProviderId, account: AccountId }`, `ReconcileRemoteState { generation: GenerationId, state: PlayerState, position_ms: u64 }`
- `PlayerEvent` enum: `StateChanged(PlayerState)`, `TrackChanged(Option<Track>)`, `PositionUpdated { position_ms: u64, duration_ms: u64 }`, `LeaseChanged(Option<PlaybackLease>)`, `QueueChanged`, `Error(String)`
- `Queue` struct (`queue.rs`): single-provider enforcement via `PolicyGate`, deterministic shuffle, reorder, play_next, push, clear, next/prev respecting `RepeatMode`.
- `PlayerActor` struct (`actor.rs`): holds `Queue`, `PlayerState`, `GenerationId`, `Option<PlaybackLease>`, volume/mute, position/duration; `apply_command(&mut self, cmd: PlayerCommand, gate: &PolicyGate) -> Vec<PlayerEvent>`.
- `playlist_io` module: `parse_m3u`, `parse_pls`, `validate_remote_audio_url` (rejects non-http(s), loopback/private IPs, credentials in URL, file://), `validate_local_playlist_path` (prevents traversal).
- `CoreError` enum (`thiserror::Error`).

## 2. `nmp-gpu` (`crates/gpu`)
- `GpuPreference` (`Auto`, `Integrated`, `HighPerformance`, `SoftwareFallback`)
- `DeviceKind` (`IntegratedGpu`, `DiscreteGpu`, `VirtualGpu`, `Cpu`, `Other`)
- `GraphicsBackend` (`Dx12`, `Vulkan`, `Metal`, `Gl`, `BrowserWebGpu`, `Other`)
- `AdapterInfoSummary` (`name`, `vendor_id`, `device_id`, `device_kind`, `backend`, `driver`, `driver_info`)
- `select_best_adapter(adapters: &[AdapterInfoSummary], pref: GpuPreference) -> Option<usize>`
- `TextureCache` (bounded byte-cap LRU cache for decoded RGBA cover textures)
- `RepaintPolicy` (render-on-demand tracker: active interaction vs idle vs minimized)
- `GpuDiagnostics` (`selected_adapter`, `available_adapters`, `preference`, `texture_cache_bytes`, `texture_cache_entries`, `render_on_demand_active`)
- `enumerate_wgpu_adapters() -> Vec<AdapterInfoSummary>` (safe wrapper around `wgpu::Instance::enumerate_adapters`)

## 3. `nmp-audio` (`crates/audio`)
- `AudioFormat` (`sample_rate_hz: u32`, `channels: u16`)
- `SpscRingBuffer` (lock-free bounded atomic SPSC ring buffer of `f32` samples)
- `TenBandEq` (10-band biquad EQ: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz; `enabled: bool`, `gains_db: [f32; 10]`, `process_interleaved(&mut self, samples: &mut [f32], channels: usize)`)
- `ReplayGainConfig` (`enabled: bool`, `preamp_db: f32`, `track_gain_db: Option<f32>`)
- `AudioDecoder` (Symphonia-based decoder for file path or byte cursor: FLAC, MP3, AAC, Ogg/Vorbis, WAV; returns metadata + decoded PCM frames)
- `AudioOutputBackend` trait + `NullAudioOutput` + `CaptureAudioOutput` + `#[cfg(feature = "cpal-output")] CpalAudioOutput`
- `AudioEngine` (manages decode, ringbuffer, EQ bypass when `!policy.can_apply_dsp`, ReplayGain, volume/mute, seek, gapless next-track preload, device listing)
- `AuthorizedHttpAudioStream` (reqwest rustls client, strict TLS verification, URL validation, timeouts, bounded read buffer)

## 4. `nmp-storage` (`crates/storage`)
- `Storage` (wraps `rusqlite::Connection` or `Mutex<Connection>`, `open(path)` and `open_in_memory()`)
- Transactional migrations (`schema_migrations`)
- Strictly partitioned tables keyed by `(provider_id, account_id)`: `tracks`, `playlists`, `playlist_tracks`, `accounts`, `cover_cache`, `app_settings`, `playback_session`
- `AppSettings` (`layout_mode`, `theme`, `density`, `font_scale`, `sidebar_width`, `show_queue`, `gpu_preference`, `volume`, `muted`, `eq_enabled`, `eq_gains_db`, `replay_gain_enabled`, `minimize_to_tray`)
- `PlaybackSession` (`provider_id`, `account_id`, `queue_track_ids`, `current_index`, `position_ms`, `autoplay_on_restart: bool` — always `false`!)
- `purge_provider_account(provider: ProviderId, account: &AccountId)` (complete removal on Disconnect)
- `CoverCachePolicy` (per-provider TTL, max total bytes, LRU eviction)

## 5. `nmp-auth` (`crates/auth`)
- `SecretString` (redacted `Debug`/`Display` showing `[REDACTED]`)
- `PkceChallenge` (`verifier: SecretString`, `challenge: String`, `method: &'static str` = `"S256"`, `state: String`)
- `OAuthConfig` (`client_id`, `auth_url`, `token_url`, `redirect_host` = `"127.0.0.1"`, `scopes: Vec<String>`, `pkce_required: bool`)
- `OAuthTokenSet` (`access_token: SecretString`, `refresh_token: Option<SecretString>`, `expires_at_epoch_s: i64`, `scopes: Vec<String>`)
- `TokenStore` trait (`save`, `load`, `delete`, `clear_provider`) + `MemoryTokenStore` + `#[cfg(feature = "os-keyring")] OsKeyringTokenStore`
- `validate_loopback_redirect(uri: &str) -> Result<url::Url, AuthError>`
- `verify_oauth_callback(expected_state: &str, callback_url: &str) -> Result<String, AuthError>`

## 6. `nmp-platform` (`crates/platform`)
- `MediaMetadata`, `MediaPlaybackStatus`, `MediaKeyEvent`, `PlatformEvent` (`MediaKey`, `SystemSuspend`, `SystemResume`, `AudioDeviceChanged`)
- `MediaSessionBridge` trait + `NoopMediaSession` + platform contract adapters (SMTC/MPRIS)
- `SingleInstanceGuard` (lockfile in OS temp/runtime dir)
- `open_external_https_url(url: &str) -> Result<(), PlatformError>` (strict `https://` validation, zero shell execution!)

## 7. `nmp-providers` (`crates/providers`)
- `PageRequest { cursor: Option<String>, limit: u32 }`, `Page<T> { items: Vec<T>, next_cursor: Option<String>, total: Option<u64> }`
- `SearchResult { tracks: Page<Track>, albums: Vec<Album>, artists: Vec<Artist>, playlists: Vec<Playlist> }`
- `ProviderError` (`Unauthorized`, `Forbidden`, `RateLimited { retry_after_secs: Option<u64> }`, `Network(String)`, `Upstream(u16, String)`, `Blocked { reason: String, adr_ref: String }`, `Unsupported(String)`, `InvalidInput(String)`)
- `#[async_trait] pub trait MusicProvider: Send + Sync`:
  `id()`, `capabilities()`, `policy_gate()`, `account_status()`, `search()`, `library_tracks()`, `playlists()`, `resolve_playback()`, `disconnect()`
- `ProviderRegistry`: static map of registered providers, `get(ProviderId)`, `all()`, `policy_gates()`, enforces compile-time feature policy (`spotify-standalone` vs `multi-service`).
- Modules: `local`, `radio`, `subsonic`, `jellyfin`, `plex`, `bandcamp`, `youtube`, `spotify`, `apple`, `tidal`, `soundcloud`, `deezer`, `qobuz`, `amazon`.

## 8. `nmp-ui` (`crates/ui`)
- `AppViewModel`: single unified view model consumed by all 3 layouts (`Library`, `Discovery`, `Classic`)!
- `UiAction` enum emitted by UI interactions (PlayTrack, TogglePlayPause, Seek, SwitchLayout, SwitchProvider, SearchChanged, DisconnectAccount, ClearCache, UpdateEq, SelectGpuPref, etc.)
- `render_app(ctx: &egui::Context, vm: &mut AppViewModel) -> Vec<UiAction>`
- Layout switching NEVER mutates queue, playback position, or search query!
