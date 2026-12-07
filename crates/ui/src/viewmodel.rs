//! Unified UI view model and interaction actions shared across all three
//! layouts (`Library`, `Discovery`, `Classic`).
//!
//! Layout switching mutates only [`AppViewModel::layout`] and NEVER resets or
//! modifies playback state (`current_track`, `player_state`, `position_ms`,
//! `duration_ms`), `queue`, or `search_query`.

use nmp_core::{
    AccountStatus, CapabilitySet, LayoutMode, MultiServicePolicy, PlaybackBackend, PlayerState,
    Playlist, PolicyGate, PolicyStatus, ProviderId, RepeatMode, ThemePreference, Track, TrackRef,
    UiDensity,
};
use nmp_gpu::{GpuDiagnostics, GpuPreference};
use serde::{Deserialize, Serialize};

/// Primary navigation sections displayed in the sidebar.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum NavSection {
    #[default]
    Home,
    Search,
    Library,
    Playlists,
    Local,
    Accounts,
    Settings,
    Diagnostics,
}

impl NavSection {
    const ALL: [NavSection; 8] = [
        NavSection::Home,
        NavSection::Search,
        NavSection::Library,
        NavSection::Playlists,
        NavSection::Local,
        NavSection::Accounts,
        NavSection::Settings,
        NavSection::Diagnostics,
    ];

    /// Returns all navigation sections in sidebar order.
    pub fn all() -> &'static [NavSection] {
        &Self::ALL
    }

    /// Human-readable label for sidebar navigation and section headers.
    pub fn display_name(&self) -> &'static str {
        match self {
            NavSection::Home => "Home",
            NavSection::Search => "Search",
            NavSection::Library => "Library",
            NavSection::Playlists => "Playlists",
            NavSection::Local => "Local",
            NavSection::Accounts => "Accounts",
            NavSection::Settings => "Settings",
            NavSection::Diagnostics => "Diagnostics",
        }
    }

    /// Returns `true` when this section renders music content using the active layout.
    pub fn is_media_view(&self) -> bool {
        matches!(
            self,
            NavSection::Home
                | NavSection::Search
                | NavSection::Library
                | NavSection::Playlists
                | NavSection::Local
        )
    }
}

/// UI projection of a provider's account state, capabilities, and compliance policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderAccountView {
    pub provider: ProviderId,
    pub status: AccountStatus,
    pub capabilities: CapabilitySet,
    pub policy: PolicyGate,
}

impl ProviderAccountView {
    /// Returns `true` when this provider is legally and technically permitted to
    /// play audio inside the application (native, official SDK, remote control, or preview).
    pub fn can_play_in_app(&self) -> bool {
        !self.is_blocked()
            && !self.is_external_only()
            && !matches!(
                self.capabilities.playback_backend,
                PlaybackBackend::Unavailable | PlaybackBackend::ExternalLink
            )
    }

    /// Returns `true` when this provider is blocked by policy or has no available backend.
    pub fn is_blocked(&self) -> bool {
        self.policy.is_blocked()
            || matches!(self.status, AccountStatus::Blocked { .. })
            || self.capabilities.playback_backend == PlaybackBackend::Unavailable
    }

    /// Returns `true` when this provider only supports opening tracks in an external browser.
    pub fn is_external_only(&self) -> bool {
        self.capabilities.playback_backend == PlaybackBackend::ExternalLink
            || self.policy.status == PolicyStatus::ExternalOnly
    }

    /// Returns `true` when local DSP processing (10-band EQ / ReplayGain) is allowed.
    pub fn dsp_allowed(&self) -> bool {
        self.capabilities.dsp_allowed
            && MultiServicePolicy::can_apply_dsp(&self.policy, self.capabilities.playback_backend)
    }
}

/// Single unified view model consumed by all three layouts (`Library`,
/// `Discovery`, `Classic`) with zero duplicated business logic.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppViewModel {
    pub layout: LayoutMode,
    pub theme: ThemePreference,
    pub density: UiDensity,
    pub font_scale: f32,
    pub sidebar_width: f32,
    pub show_queue: bool,
    pub active_section: NavSection,
    pub active_provider: ProviderId,
    pub search_query: String,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
    pub queue: Vec<Track>,
    pub current_track: Option<Track>,
    pub player_state: PlayerState,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub volume: f32,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub eq_enabled: bool,
    pub eq_gains_db: [f32; 10],
    pub replay_gain_enabled: bool,
    pub accounts: Vec<ProviderAccountView>,
    pub gpu_diagnostics: GpuDiagnostics,
    pub status_banner: Option<String>,
    pub youtube_opt_in_enabled: bool,
    pub youtube_opt_in_risk_checked: bool,
    pub youtube_resolver_binary: String,
}

impl Default for AppViewModel {
    fn default() -> Self {
        Self {
            layout: LayoutMode::default(),
            theme: ThemePreference::default(),
            density: UiDensity::default(),
            font_scale: 1.0,
            sidebar_width: 220.0,
            show_queue: false,
            active_section: NavSection::Home,
            active_provider: ProviderId::Local,
            search_query: String::new(),
            tracks: Vec::new(),
            playlists: Vec::new(),
            queue: Vec::new(),
            current_track: None,
            player_state: PlayerState::Idle,
            position_ms: 0,
            duration_ms: 0,
            volume: 0.8,
            muted: false,
            shuffle: false,
            repeat: RepeatMode::Off,
            eq_enabled: false,
            eq_gains_db: [0.0; 10],
            replay_gain_enabled: true,
            accounts: Vec::new(),
            gpu_diagnostics: GpuDiagnostics::default(),
            status_banner: None,
            youtube_opt_in_enabled: false,
            youtube_opt_in_risk_checked: false,
            youtube_resolver_binary: "yt-dlp".to_string(),
        }
    }
}

impl AppViewModel {
    /// Switches the active UI layout without mutating playback, queue, or search state.
    pub fn switch_layout(&mut self, layout: LayoutMode) {
        self.layout = layout;
    }

    /// Looks up the [`ProviderAccountView`] matching [`Self::active_provider`], if present.
    pub fn active_account(&self) -> Option<&ProviderAccountView> {
        self.accounts
            .iter()
            .find(|acc| acc.provider == self.active_provider)
    }

    /// Returns the compliance [`PolicyGate`] governing [`Self::active_provider`].
    pub fn active_policy(&self) -> PolicyGate {
        self.active_account()
            .map(|acc| acc.policy.clone())
            .unwrap_or_else(|| PolicyGate::default_for(self.active_provider))
    }

    /// Returns the active [`PlaybackBackend`] for [`Self::active_provider`].
    pub fn active_backend(&self) -> PlaybackBackend {
        self.active_account()
            .map(|acc| acc.capabilities.playback_backend)
            .unwrap_or_else(|| default_backend_for_provider(self.active_provider))
    }

    /// Returns whether the active provider permits in-app playback.
    pub fn active_provider_can_play_in_app(&self) -> bool {
        if let Some(acc) = self.active_account() {
            return acc.can_play_in_app();
        }
        let policy = PolicyGate::default_for(self.active_provider);
        let backend = default_backend_for_provider(self.active_provider);
        !policy.is_blocked()
            && policy.status != PolicyStatus::ExternalOnly
            && !matches!(
                backend,
                PlaybackBackend::Unavailable | PlaybackBackend::ExternalLink
            )
    }

    /// Returns whether seeking is supported for the active provider.
    pub fn active_provider_can_seek(&self) -> bool {
        if let Some(acc) = self.active_account() {
            return acc.capabilities.seek && acc.can_play_in_app();
        }
        self.active_provider_can_play_in_app() && self.active_provider != ProviderId::Radio
    }

    /// Returns whether local DSP (10-band EQ / ReplayGain) is allowed for the active provider.
    pub fn is_dsp_allowed(&self) -> bool {
        if let Some(acc) = self.active_account() {
            return acc.dsp_allowed();
        }
        let policy = PolicyGate::default_for(self.active_provider);
        MultiServicePolicy::can_apply_dsp(
            &policy,
            default_backend_for_provider(self.active_provider),
        )
    }

    /// Fast, allocation-light search filtering across large track lists (10,000+ tracks).
    ///
    /// Matches all whitespace-separated query terms case-insensitively against
    /// track `title`, `artist`, `album`, and optional `genre`.
    pub fn filtered_track_indices(&self) -> Vec<usize> {
        let trimmed = self.search_query.trim();
        if trimmed.is_empty() {
            return (0..self.tracks.len()).collect();
        }

        if trimmed.is_ascii() {
            let lowered = trimmed.to_ascii_lowercase();
            let terms: Vec<&[u8]> = lowered
                .split_ascii_whitespace()
                .map(str::as_bytes)
                .collect();

            let mut result = Vec::with_capacity(self.tracks.len().min(256));
            for (idx, track) in self.tracks.iter().enumerate() {
                if terms
                    .iter()
                    .all(|term| track_matches_ascii_term(track, term))
                {
                    result.push(idx);
                }
            }
            result
        } else {
            let lowered = trimmed.to_lowercase();
            let terms: Vec<&str> = lowered.split_whitespace().collect();

            let mut result = Vec::with_capacity(self.tracks.len().min(256));
            for (idx, track) in self.tracks.iter().enumerate() {
                if terms
                    .iter()
                    .all(|term| track_matches_unicode_term(track, term))
                {
                    result.push(idx);
                }
            }
            result
        }
    }
}

/// User interaction events emitted by [`crate::render_app`] for the application controller.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum UiAction {
    PlayTrack(TrackRef),
    TogglePlayPause,
    Next,
    Previous,
    SeekMs(u64),
    SetVolume(f32),
    ToggleMute,
    ToggleShuffle,
    CycleRepeat,
    SwitchLayout(LayoutMode),
    SwitchProvider(ProviderId),
    SearchChanged(String),
    ToggleQueue,
    SetTheme(ThemePreference),
    SetDensity(UiDensity),
    SetFontScale(f32),
    SetEqEnabled(bool),
    SetEqBand {
        band: usize,
        gain_db: f32,
    },
    SetGpuPreference(GpuPreference),
    DisconnectAccount(ProviderId),
    ClearProviderCache(ProviderId),
    OpenExternalUrl(String),
    ScanLocalFolder,
    SetYouTubeOptIn {
        enabled: bool,
        risk_acknowledged: bool,
        resolver_binary: String,
    },
}

/// Returns a human-readable honest badge label for a [`PlaybackBackend`].
pub fn playback_backend_badge(backend: PlaybackBackend) -> &'static str {
    match backend {
        PlaybackBackend::NativeAuthorized => "Native",
        PlaybackBackend::OfficialSdk => "Official SDK",
        PlaybackBackend::RemoteControl => "Remote Control",
        PlaybackBackend::Preview => "Preview",
        PlaybackBackend::ExternalLink => "External Only",
        PlaybackBackend::Unavailable => "Blocked",
    }
}

/// Returns a human-readable label for a [`LayoutMode`].
pub fn layout_mode_label(layout: LayoutMode) -> &'static str {
    match layout {
        LayoutMode::Library => "Library",
        LayoutMode::Discovery => "Discovery",
        LayoutMode::Classic => "Classic",
    }
}

/// Returns a human-readable label for a [`PolicyStatus`].
pub fn policy_status_label(status: PolicyStatus) -> &'static str {
    match status {
        PolicyStatus::ApprovedNative => "Approved Native",
        PolicyStatus::UserAuthorizedServer => "User-Authorized Server",
        PolicyStatus::ExternalOnly => "External Only",
        PolicyStatus::RequiresApproval => "Requires Approval",
        PolicyStatus::Blocked => "Blocked / Roadmap",
    }
}

/// Cycles repeat mode in canonical UI order: `Off -> All -> One -> Off`.
pub fn next_repeat_mode(mode: RepeatMode) -> RepeatMode {
    match mode {
        RepeatMode::Off => RepeatMode::All,
        RepeatMode::All => RepeatMode::One,
        RepeatMode::One => RepeatMode::Off,
    }
}

/// Formats a millisecond duration as `M:SS` or `H:MM:SS`.
pub fn format_duration_ms(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// Conservative fallback backend classification when `vm.accounts` has no entry
/// for a provider yet.
pub(crate) fn default_backend_for_provider(provider: ProviderId) -> PlaybackBackend {
    match PolicyGate::default_for(provider).status {
        PolicyStatus::ApprovedNative | PolicyStatus::UserAuthorizedServer => {
            PlaybackBackend::NativeAuthorized
        }
        PolicyStatus::ExternalOnly => PlaybackBackend::ExternalLink,
        PolicyStatus::RequiresApproval | PolicyStatus::Blocked => PlaybackBackend::Unavailable,
    }
}

#[inline]
fn track_matches_ascii_term(track: &Track, needle_lower: &[u8]) -> bool {
    contains_ascii_case_insensitive(track.title.as_bytes(), needle_lower)
        || contains_ascii_case_insensitive(track.artist.as_bytes(), needle_lower)
        || contains_ascii_case_insensitive(track.album.as_bytes(), needle_lower)
        || track
            .genre
            .as_deref()
            .is_some_and(|g| contains_ascii_case_insensitive(g.as_bytes(), needle_lower))
}

#[inline]
fn contains_ascii_case_insensitive(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let n = needle_lower.len();
    if n == 0 {
        return true;
    }
    if haystack.len() < n {
        return false;
    }
    let first = needle_lower[0];
    let last_start = haystack.len() - n;
    let mut i = 0;
    while i <= last_start {
        if haystack[i].to_ascii_lowercase() == first {
            let mut matched = true;
            let mut j = 1;
            while j < n {
                if haystack[i + j].to_ascii_lowercase() != needle_lower[j] {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn track_matches_unicode_term(track: &Track, needle_lower: &str) -> bool {
    track.title.to_lowercase().contains(needle_lower)
        || track.artist.to_lowercase().contains(needle_lower)
        || track.album.to_lowercase().contains(needle_lower)
        || track
            .genre
            .as_deref()
            .is_some_and(|g| g.to_lowercase().contains(needle_lower))
}
