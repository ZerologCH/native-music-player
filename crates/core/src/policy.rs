use serde::{Deserialize, Serialize};

use crate::types::{PlaybackBackend, ProviderId};

/// Compliance and authorization status governing a music provider.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PolicyStatus {
    /// Approved for native local/public playback without special commercial sign-off.
    ApprovedNative,
    /// User-hosted or user-authorized personal server (e.g. Subsonic, Jellyfin, Plex).
    UserAuthorizedServer,
    /// Metadata/external browser handoff only; no in-app audio streaming.
    ExternalOnly,
    /// Requires explicit provider developer/partner approval and strict compliance guardrails.
    RequiresApproval,
    /// Native streaming or integration is blocked due to provider ToS or absence of a public API.
    Blocked,
}

/// Policy descriptor defining compliance boundaries for a single provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyGate {
    pub provider: ProviderId,
    pub status: PolicyStatus,
    pub allows_multi_service_search: bool,
    pub allows_multi_service_queue: bool,
    pub allows_audio_cache: bool,
    pub allows_dsp_pipeline: bool,
    pub requires_attribution: bool,
    pub requires_written_approval: bool,
    pub adr_ref: String,
    pub notes: String,
}

impl PolicyGate {
    /// Returns the default compliance policy gate for any of the 14 [`ProviderId`] variants.
    pub fn default_for(provider: ProviderId) -> Self {
        match provider {
            ProviderId::Local => Self {
                provider,
                status: PolicyStatus::ApprovedNative,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-001-local-playback.md".to_string(),
                notes: "User-owned local audio files; native Symphonia decoding and DSP pipeline permitted."
                    .to_string(),
            },
            ProviderId::Radio => Self {
                provider,
                status: PolicyStatus::ApprovedNative,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: false,
                allows_dsp_pipeline: true,
                requires_attribution: true,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-002-internet-radio.md".to_string(),
                notes: "Public HTTP/HTTPS radio streams (Icecast/Shoutcast/M3U/PLS) with SSRF guardrails."
                    .to_string(),
            },
            ProviderId::Subsonic => Self {
                provider,
                status: PolicyStatus::UserAuthorizedServer,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-003-self-hosted-servers.md".to_string(),
                notes: "User-hosted Subsonic/OpenSubsonic/Navidrome server authorized by the user."
                    .to_string(),
            },
            ProviderId::Jellyfin => Self {
                provider,
                status: PolicyStatus::UserAuthorizedServer,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-003-self-hosted-servers.md".to_string(),
                notes: "User-hosted Jellyfin media server authorized by the user.".to_string(),
            },
            ProviderId::Plex => Self {
                provider,
                status: PolicyStatus::UserAuthorizedServer,
                allows_multi_service_search: true,
                allows_multi_service_queue: true,
                allows_audio_cache: true,
                allows_dsp_pipeline: true,
                requires_attribution: false,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-003-self-hosted-servers.md".to_string(),
                notes: "User-hosted Plex Media Server authorized by the user.".to_string(),
            },
            ProviderId::Bandcamp => Self {
                provider,
                status: PolicyStatus::ExternalOnly,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: false,
                adr_ref: "docs/adr/ADR-004-bandcamp-external.md".to_string(),
                notes: "No public streaming API; external HTTPS links only.".to_string(),
            },
            ProviderId::YouTubeMusic => Self {
                provider,
                status: PolicyStatus::Blocked,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-005-youtube-music-blocked.md".to_string(),
                notes: "Native audio stream extraction violates YouTube Terms of Service; blocked."
                    .to_string(),
            },
            ProviderId::Spotify => Self {
                provider,
                status: PolicyStatus::RequiresApproval,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-006-spotify-compliance.md".to_string(),
                notes: "Requires Spotify Developer approval; prohibits multi-service search/queue mixing, local audio caching, and audio DSP modification; requires attribution."
                    .to_string(),
            },
            ProviderId::AppleMusic => Self {
                provider,
                status: PolicyStatus::RequiresApproval,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-007-apple-music-policy.md".to_string(),
                notes: "Requires Apple Developer MusicKit approval and official SDK playback; no local audio cache or DSP."
                    .to_string(),
            },
            ProviderId::Tidal => Self {
                provider,
                status: PolicyStatus::RequiresApproval,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-008-tidal-policy.md".to_string(),
                notes: "Requires official TIDAL Developer SDK/API authorization; no unauthorized stream extraction or DSP."
                    .to_string(),
            },
            ProviderId::SoundCloud => Self {
                provider,
                status: PolicyStatus::RequiresApproval,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-009-soundcloud-policy.md".to_string(),
                notes: "Requires registered SoundCloud OAuth application and attribution; no offline audio caching."
                    .to_string(),
            },
            ProviderId::Deezer => Self {
                provider,
                status: PolicyStatus::Blocked,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-010-deezer-policy.md".to_string(),
                notes: "Deezer closed public third-party app creation for full playback; blocked pending partner agreement."
                    .to_string(),
            },
            ProviderId::Qobuz => Self {
                provider,
                status: PolicyStatus::Blocked,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-011-qobuz-policy.md".to_string(),
                notes: "No public open-source streaming API; requires commercial partner credentials."
                    .to_string(),
            },
            ProviderId::AmazonMusic => Self {
                provider,
                status: PolicyStatus::Blocked,
                allows_multi_service_search: false,
                allows_multi_service_queue: false,
                allows_audio_cache: false,
                allows_dsp_pipeline: false,
                requires_attribution: true,
                requires_written_approval: true,
                adr_ref: "docs/adr/ADR-012-amazon-music-policy.md".to_string(),
                notes: "No public third-party desktop playback API; blocked.".to_string(),
            },
        }
    }

    /// Returns default policy gates for all 14 providers.
    pub fn all_defaults() -> Vec<Self> {
        ProviderId::all()
            .iter()
            .copied()
            .map(Self::default_for)
            .collect()
    }

    /// Returns `true` if this provider is explicitly blocked by policy.
    pub fn is_blocked(&self) -> bool {
        self.status == PolicyStatus::Blocked
    }

    /// Returns `true` if this provider permits native local/authorized streaming playback.
    pub fn is_native_playable(&self) -> bool {
        matches!(
            self.status,
            PolicyStatus::ApprovedNative | PolicyStatus::UserAuthorizedServer
        )
    }
}

/// Evaluates cross-provider and DSP compliance rules.
pub struct MultiServicePolicy;

impl MultiServicePolicy {
    /// Returns `true` if tracks governed by `a` and `b` may coexist in the same playback queue.
    ///
    /// - Any `Blocked` provider is always rejected.
    /// - Tracks from the same non-blocked provider may share a queue.
    /// - Tracks from distinct providers require both gates to allow multi-service queues.
    pub fn can_combine_queue(a: &PolicyGate, b: &PolicyGate) -> bool {
        if a.status == PolicyStatus::Blocked || b.status == PolicyStatus::Blocked {
            return false;
        }
        if a.provider == b.provider {
            return true;
        }
        a.allows_multi_service_queue && b.allows_multi_service_queue
    }

    /// Returns `true` if search results from all provided `gates` may be combined in one view.
    ///
    /// - Empty slices or single-provider slices (when non-blocked) are permitted.
    /// - Multi-provider searches require every gate to be non-blocked and permit multi-service search.
    pub fn can_combine_search(gates: &[&PolicyGate]) -> bool {
        if gates.is_empty() {
            return true;
        }
        if gates.iter().any(|g| g.status == PolicyStatus::Blocked) {
            return false;
        }
        let first = gates[0].provider;
        if gates.iter().all(|g| g.provider == first) {
            return true;
        }
        gates.iter().all(|g| g.allows_multi_service_search)
    }

    /// Returns `true` if local DSP (equalizer, ReplayGain, etc.) may be applied.
    ///
    /// DSP is permitted only when `gate.allows_dsp_pipeline` is `true`, the provider status
    /// is native/user-authorized, and the active backend is [`PlaybackBackend::NativeAuthorized`].
    pub fn can_apply_dsp(gate: &PolicyGate, backend: PlaybackBackend) -> bool {
        gate.allows_dsp_pipeline
            && matches!(
                gate.status,
                PolicyStatus::ApprovedNative | PolicyStatus::UserAuthorizedServer
            )
            && backend == PlaybackBackend::NativeAuthorized
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_fourteen_providers_have_default_gates_with_adr_refs() {
        let gates = PolicyGate::all_defaults();
        assert_eq!(gates.len(), 14);
        for gate in &gates {
            assert!(
                gate.adr_ref.starts_with("docs/adr/ADR-"),
                "missing ADR ref for {:?}",
                gate.provider
            );
            assert!(!gate.notes.is_empty());
        }
    }

    #[test]
    fn local_and_self_hosted_policies_match_contract() {
        let local = PolicyGate::default_for(ProviderId::Local);
        assert_eq!(local.status, PolicyStatus::ApprovedNative);
        assert!(local.allows_dsp_pipeline);
        assert!(local.allows_audio_cache);
        assert!(MultiServicePolicy::can_apply_dsp(
            &local,
            PlaybackBackend::NativeAuthorized
        ));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &local,
            PlaybackBackend::RemoteControl
        ));

        let radio = PolicyGate::default_for(ProviderId::Radio);
        assert_eq!(radio.status, PolicyStatus::ApprovedNative);
        assert!(!radio.allows_audio_cache);
        assert!(MultiServicePolicy::can_apply_dsp(
            &radio,
            PlaybackBackend::NativeAuthorized
        ));

        for provider in [ProviderId::Subsonic, ProviderId::Jellyfin, ProviderId::Plex] {
            let gate = PolicyGate::default_for(provider);
            assert_eq!(gate.status, PolicyStatus::UserAuthorizedServer);
            assert!(MultiServicePolicy::can_combine_queue(&local, &gate));
            assert!(MultiServicePolicy::can_combine_search(&[&local, &gate]));
            assert!(MultiServicePolicy::can_apply_dsp(
                &gate,
                PlaybackBackend::NativeAuthorized
            ));
        }
    }

    #[test]
    fn spotify_policy_rejects_multi_service_and_dsp() {
        let local = PolicyGate::default_for(ProviderId::Local);
        let spotify = PolicyGate::default_for(ProviderId::Spotify);

        assert_eq!(spotify.status, PolicyStatus::RequiresApproval);
        assert!(!spotify.allows_multi_service_search);
        assert!(!spotify.allows_multi_service_queue);
        assert!(!spotify.allows_audio_cache);
        assert!(!spotify.allows_dsp_pipeline);
        assert!(spotify.requires_attribution);
        assert!(spotify.requires_written_approval);

        // Same-provider Spotify queue/search is permitted; cross-provider is rejected.
        assert!(MultiServicePolicy::can_combine_queue(&spotify, &spotify));
        assert!(!MultiServicePolicy::can_combine_queue(&local, &spotify));
        assert!(!MultiServicePolicy::can_combine_queue(&spotify, &local));
        assert!(MultiServicePolicy::can_combine_search(&[&spotify]));
        assert!(!MultiServicePolicy::can_combine_search(&[&local, &spotify]));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &spotify,
            PlaybackBackend::NativeAuthorized
        ));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &spotify,
            PlaybackBackend::RemoteControl
        ));
    }

    #[test]
    fn youtube_bandcamp_and_blocked_providers_enforced() {
        let yt = PolicyGate::default_for(ProviderId::YouTubeMusic);
        assert_eq!(yt.status, PolicyStatus::Blocked);
        assert!(!MultiServicePolicy::can_combine_queue(&yt, &yt));
        assert!(!MultiServicePolicy::can_combine_search(&[&yt]));
        assert!(!MultiServicePolicy::can_apply_dsp(
            &yt,
            PlaybackBackend::NativeAuthorized
        ));

        let bandcamp = PolicyGate::default_for(ProviderId::Bandcamp);
        assert_eq!(bandcamp.status, PolicyStatus::ExternalOnly);
        assert!(!MultiServicePolicy::can_apply_dsp(
            &bandcamp,
            PlaybackBackend::ExternalLink
        ));

        for provider in [
            ProviderId::Deezer,
            ProviderId::Qobuz,
            ProviderId::AmazonMusic,
        ] {
            let gate = PolicyGate::default_for(provider);
            assert_eq!(gate.status, PolicyStatus::Blocked);
            assert!(gate.requires_written_approval);
        }

        for provider in [
            ProviderId::AppleMusic,
            ProviderId::Tidal,
            ProviderId::SoundCloud,
        ] {
            let gate = PolicyGate::default_for(provider);
            assert_eq!(gate.status, PolicyStatus::RequiresApproval);
            assert!(!gate.allows_multi_service_queue);
            assert!(!gate.allows_multi_service_search);
            assert!(!gate.allows_dsp_pipeline);
        }
    }
}
