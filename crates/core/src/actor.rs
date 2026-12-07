use crate::policy::{PolicyGate, PolicyStatus};
use crate::queue::Queue;
use crate::types::{
    AccountId, GenerationId, PlaybackBackend, PlaybackLease, PlayerCommand, PlayerEvent,
    PlayerState, ProviderId, Track,
};

/// Central deterministic state machine governing playback lifecycle, exclusive
/// [`PlaybackLease`] ownership, monotonic [`GenerationId`] tracking, and remote
/// state reconciliation.
#[derive(Clone, Debug)]
pub struct PlayerActor {
    queue: Queue,
    state: PlayerState,
    generation: GenerationId,
    lease: Option<PlaybackLease>,
    active_provider: ProviderId,
    active_account: AccountId,
    volume: f32,
    muted: bool,
    position_ms: u64,
    duration_ms: u64,
    remote_confirmed: bool,
}

impl Default for PlayerActor {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerActor {
    /// Creates a new idle [`PlayerActor`] scoped to the default local provider/account.
    pub fn new() -> Self {
        Self {
            queue: Queue::new(),
            state: PlayerState::Idle,
            generation: GenerationId(0),
            lease: None,
            active_provider: ProviderId::Local,
            active_account: AccountId::local_default(),
            volume: 1.0,
            muted: false,
            position_ms: 0,
            duration_ms: 0,
            remote_confirmed: false,
        }
    }

    /// Immutable reference to the playback queue.
    pub fn queue(&self) -> &Queue {
        &self.queue
    }

    /// Mutable reference to the playback queue.
    pub fn queue_mut(&mut self) -> &mut Queue {
        &mut self.queue
    }

    /// Current playback lifecycle state.
    pub fn state(&self) -> &PlayerState {
        &self.state
    }

    /// Current monotonic generation identifier.
    pub fn generation(&self) -> GenerationId {
        self.generation
    }

    /// Active exclusive playback lease, if any.
    pub fn lease(&self) -> Option<&PlaybackLease> {
        self.lease.as_ref()
    }

    /// Active provider scope.
    pub fn active_provider(&self) -> ProviderId {
        self.active_provider
    }

    /// Active account scope.
    pub fn active_account(&self) -> &AccountId {
        &self.active_account
    }

    /// Raw volume in `[0.0, 1.0]`.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Whether audio output is currently muted.
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Effective output volume (`0.0` when muted, otherwise `volume()`).
    pub fn effective_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.volume
        }
    }

    /// Current playback position in milliseconds.
    pub fn position_ms(&self) -> u64 {
        self.position_ms
    }

    /// Current track duration in milliseconds.
    pub fn duration_ms(&self) -> u64 {
        self.duration_ms
    }

    /// Returns `true` if playback state for the current generation has been confirmed
    /// via [`PlayerCommand::ReconcileRemoteState`].
    pub fn is_remote_confirmed(&self) -> bool {
        self.remote_confirmed
    }

    /// Returns `true` if `generation` matches the actor's active generation.
    pub fn is_current_generation(&self, generation: GenerationId) -> bool {
        self.generation == generation
    }

    /// Applies a single [`PlayerCommand`] under the supplied [`PolicyGate`] and returns
    /// all resulting [`PlayerEvent`]s in order.
    pub fn apply_command(&mut self, cmd: PlayerCommand, gate: &PolicyGate) -> Vec<PlayerEvent> {
        let mut events = Vec::new();
        match cmd {
            PlayerCommand::PlayTrack(track) => {
                self.handle_play_track(track, gate, &mut events);
            }
            PlayerCommand::TogglePlayPause => {
                if matches!(
                    self.state,
                    PlayerState::Playing | PlayerState::Loading | PlayerState::Buffering
                ) {
                    self.handle_pause(&mut events);
                } else {
                    self.handle_resume(gate, &mut events);
                }
            }
            PlayerCommand::Pause => {
                self.handle_pause(&mut events);
            }
            PlayerCommand::Resume => {
                self.handle_resume(gate, &mut events);
            }
            PlayerCommand::Stop => {
                self.handle_stop(&mut events);
            }
            PlayerCommand::Next => {
                self.handle_next(gate, &mut events);
            }
            PlayerCommand::Previous => {
                self.handle_previous(gate, &mut events);
            }
            PlayerCommand::SeekMs(target_ms) => {
                let clamped = if self.duration_ms > 0 {
                    target_ms.min(self.duration_ms)
                } else {
                    target_ms
                };
                self.position_ms = clamped;
                events.push(PlayerEvent::PositionUpdated {
                    position_ms: self.position_ms,
                    duration_ms: self.duration_ms,
                });
            }
            PlayerCommand::SetVolume(vol) => {
                if !vol.is_nan() {
                    self.volume = vol.clamp(0.0, 1.0);
                }
            }
            PlayerCommand::ToggleMute => {
                self.muted = !self.muted;
            }
            PlayerCommand::SetRepeat(mode) => {
                self.queue.set_repeat_mode(mode);
                events.push(PlayerEvent::QueueChanged);
            }
            PlayerCommand::SetShuffle(enabled) => {
                self.queue.set_shuffle(enabled);
                events.push(PlayerEvent::QueueChanged);
            }
            PlayerCommand::SwitchProvider { provider, account } => {
                self.handle_switch_provider(provider, account, gate, &mut events);
            }
            PlayerCommand::ReconcileRemoteState {
                generation,
                state,
                position_ms,
            } => {
                self.handle_reconcile_remote(generation, state, position_ms, &mut events);
            }
        }
        events
    }

    fn handle_play_track(
        &mut self,
        track: Track,
        gate: &PolicyGate,
        events: &mut Vec<PlayerEvent>,
    ) {
        if let Err(msg) = validate_playable_gate(&track, gate) {
            events.push(PlayerEvent::Error(msg));
            return;
        }

        if let Some(order_pos) = self.queue.find_by_ref(&track.id) {
            let _ = self.queue.set_current_index(order_pos);
        } else {
            if let Err(err) = self.queue.push(track.clone(), gate) {
                events.push(PlayerEvent::Error(err.to_string()));
                return;
            }
            let last_idx = self.queue.len().saturating_sub(1);
            let _ = self.queue.set_current_index(last_idx);
            events.push(PlayerEvent::QueueChanged);
        }

        self.start_loading_track(track, gate, events);
    }

    fn handle_pause(&mut self, events: &mut Vec<PlayerEvent>) {
        if matches!(
            self.state,
            PlayerState::Playing | PlayerState::Loading | PlayerState::Buffering
        ) {
            if matches!(
                self.lease.as_ref().map(|l| l.backend),
                Some(PlaybackBackend::RemoteControl | PlaybackBackend::OfficialSdk)
            ) {
                self.remote_confirmed = false;
            }
            self.set_state(PlayerState::Paused, events);
        }
    }

    fn handle_resume(&mut self, gate: &PolicyGate, events: &mut Vec<PlayerEvent>) {
        match self.state {
            PlayerState::Paused => {
                if let Some(lease) = &self.lease {
                    if lease.backend == PlaybackBackend::NativeAuthorized && self.remote_confirmed {
                        self.set_state(PlayerState::Playing, events);
                    } else {
                        // Never report optimistic playback as confirmed success for remote/SDK
                        // or unconfirmed playback: wait for ReconcileRemoteState.
                        self.remote_confirmed = false;
                        self.set_state(PlayerState::Loading, events);
                    }
                } else if let Some(track) = self.queue.current_track().cloned() {
                    if let Err(msg) = validate_playable_gate(&track, gate) {
                        events.push(PlayerEvent::Error(msg));
                        return;
                    }
                    self.start_loading_track(track, gate, events);
                }
            }
            PlayerState::Idle | PlayerState::Ended => {
                if let Some(track) = self.queue.current_track().cloned() {
                    if let Err(msg) = validate_playable_gate(&track, gate) {
                        events.push(PlayerEvent::Error(msg));
                        return;
                    }
                    self.start_loading_track(track, gate, events);
                }
            }
            PlayerState::Loading
            | PlayerState::Playing
            | PlayerState::Buffering
            | PlayerState::Error(_) => {}
        }
    }

    fn handle_stop(&mut self, events: &mut Vec<PlayerEvent>) {
        self.generation = self.generation.next();
        if self.lease.take().is_some() {
            events.push(PlayerEvent::LeaseChanged(None));
        }
        self.position_ms = 0;
        self.remote_confirmed = false;
        self.set_state(PlayerState::Idle, events);
        events.push(PlayerEvent::PositionUpdated {
            position_ms: 0,
            duration_ms: self.duration_ms,
        });
    }

    fn handle_next(&mut self, gate: &PolicyGate, events: &mut Vec<PlayerEvent>) {
        if let Some(track) = self.queue.next().cloned() {
            if let Err(msg) = validate_playable_gate(&track, gate) {
                events.push(PlayerEvent::Error(msg));
                return;
            }
            self.start_loading_track(track, gate, events);
        } else {
            self.generation = self.generation.next();
            if self.lease.take().is_some() {
                events.push(PlayerEvent::LeaseChanged(None));
            }
            self.remote_confirmed = false;
            let next_state = if self.queue.is_empty() {
                PlayerState::Idle
            } else {
                PlayerState::Ended
            };
            self.set_state(next_state, events);
        }
    }

    fn handle_previous(&mut self, gate: &PolicyGate, events: &mut Vec<PlayerEvent>) {
        if let Some(track) = self.queue.previous().cloned() {
            if let Err(msg) = validate_playable_gate(&track, gate) {
                events.push(PlayerEvent::Error(msg));
                return;
            }
            self.start_loading_track(track, gate, events);
        } else if self.queue.current_track().is_some() {
            self.position_ms = 0;
            events.push(PlayerEvent::PositionUpdated {
                position_ms: 0,
                duration_ms: self.duration_ms,
            });
        }
    }

    fn handle_switch_provider(
        &mut self,
        provider: ProviderId,
        account: AccountId,
        gate: &PolicyGate,
        events: &mut Vec<PlayerEvent>,
    ) {
        // Monotonically advance generation so all prior async/remote events become stale.
        self.generation = self.generation.next();

        // Always revoke any existing playback lease immediately.
        if self.lease.take().is_some() {
            events.push(PlayerEvent::LeaseChanged(None));
        }

        let scope_changed = self.active_provider != provider || self.active_account != account;
        self.active_provider = provider;
        self.active_account = account;

        if !self.queue.is_empty() && (scope_changed || !self.queue.is_compatible_with(gate)) {
            self.queue.clear();
            events.push(PlayerEvent::QueueChanged);
            events.push(PlayerEvent::TrackChanged(None));
        }

        self.position_ms = 0;
        self.duration_ms = 0;
        self.remote_confirmed = false;

        // Provider switch NEVER auto-starts playback: always transition to Idle.
        self.set_state(PlayerState::Idle, events);
    }

    fn handle_reconcile_remote(
        &mut self,
        generation: GenerationId,
        state: PlayerState,
        position_ms: u64,
        events: &mut Vec<PlayerEvent>,
    ) {
        // Strictly reject stale or mismatched generations.
        if generation != self.generation {
            return;
        }
        // Reject non-idle remote confirmations when no exclusive lease is held.
        if self.lease.is_none() && state != PlayerState::Idle {
            return;
        }

        self.remote_confirmed = true;
        self.position_ms = if self.duration_ms > 0 {
            position_ms.min(self.duration_ms)
        } else {
            position_ms
        };

        let error_msg = match &state {
            PlayerState::Error(msg) => Some(msg.clone()),
            _ => None,
        };

        self.set_state(state, events);
        events.push(PlayerEvent::PositionUpdated {
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
        });

        if let Some(msg) = error_msg {
            events.push(PlayerEvent::Error(msg));
        }
    }

    fn start_loading_track(
        &mut self,
        track: Track,
        gate: &PolicyGate,
        events: &mut Vec<PlayerEvent>,
    ) {
        self.generation = self.generation.next();
        self.active_provider = track.id.provider;
        self.active_account = track.id.account_scope.clone();

        let lease = PlaybackLease {
            provider: track.id.provider,
            account: track.id.account_scope.clone(),
            generation: self.generation,
            backend: backend_for_gate(gate),
        };
        self.lease = Some(lease.clone());
        self.position_ms = 0;
        self.duration_ms = track.duration_ms;
        self.remote_confirmed = false;

        events.push(PlayerEvent::LeaseChanged(Some(lease)));
        events.push(PlayerEvent::TrackChanged(Some(track)));
        events.push(PlayerEvent::PositionUpdated {
            position_ms: 0,
            duration_ms: self.duration_ms,
        });
        // Transition to Loading (never optimistically Playing before confirmation).
        self.set_state(PlayerState::Loading, events);
    }

    fn set_state(&mut self, next: PlayerState, events: &mut Vec<PlayerEvent>) {
        if self.state != next {
            self.state = next.clone();
            events.push(PlayerEvent::StateChanged(next));
        }
    }
}

fn backend_for_gate(gate: &PolicyGate) -> PlaybackBackend {
    match gate.status {
        PolicyStatus::ApprovedNative | PolicyStatus::UserAuthorizedServer => {
            PlaybackBackend::NativeAuthorized
        }
        PolicyStatus::ExternalOnly => PlaybackBackend::ExternalLink,
        PolicyStatus::RequiresApproval => PlaybackBackend::RemoteControl,
        PolicyStatus::Blocked => PlaybackBackend::Unavailable,
    }
}

fn validate_playable_gate(track: &Track, gate: &PolicyGate) -> Result<(), String> {
    if gate.provider != track.id.provider {
        return Err(format!(
            "policy gate provider {:?} does not match track provider {:?}",
            gate.provider, track.id.provider
        ));
    }
    match gate.status {
        PolicyStatus::Blocked => Err(format!(
            "provider {:?} is blocked by policy ({})",
            gate.provider, gate.adr_ref
        )),
        PolicyStatus::ExternalOnly => Err(format!(
            "provider {:?} only supports external browser playback ({})",
            gate.provider, gate.adr_ref
        )),
        PolicyStatus::ApprovedNative
        | PolicyStatus::UserAuthorizedServer
        | PolicyStatus::RequiresApproval => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ArtworkRef, TrackRef};

    fn track(provider: ProviderId, account: &str, id: &str, duration_ms: u64) -> Track {
        Track {
            id: TrackRef::new(provider, AccountId::new(account), id),
            title: format!("Title {id}"),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms,
            year: None,
            genre: None,
            artwork: ArtworkRef::None,
            codec: None,
            sample_rate_hz: None,
            bitrate_kbps: None,
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        }
    }

    #[test]
    fn rapid_skip_increments_generation_and_rejects_stale_remote_state() {
        let gate = PolicyGate::default_for(ProviderId::Local);
        let mut actor = PlayerActor::new();

        let t1 = track(ProviderId::Local, "local", "t1", 100_000);
        let t2 = track(ProviderId::Local, "local", "t2", 200_000);
        let t3 = track(ProviderId::Local, "local", "t3", 300_000);

        actor.queue_mut().push(t1.clone(), &gate).unwrap();
        actor.queue_mut().push(t2, &gate).unwrap();
        actor.queue_mut().push(t3, &gate).unwrap();

        // Play t1 -> generation 1, Loading (NOT optimistically Playing)
        let ev1 = actor.apply_command(PlayerCommand::PlayTrack(t1), &gate);
        assert_eq!(actor.generation(), GenerationId(1));
        assert_eq!(actor.state(), &PlayerState::Loading);
        assert!(!actor.is_remote_confirmed());
        assert!(ev1.contains(&PlayerEvent::StateChanged(PlayerState::Loading)));

        // Rapid skips -> generation 2, then generation 3
        actor.apply_command(PlayerCommand::Next, &gate);
        assert_eq!(actor.generation(), GenerationId(2));
        actor.apply_command(PlayerCommand::Next, &gate);
        assert_eq!(actor.generation(), GenerationId(3));
        assert_eq!(actor.state(), &PlayerState::Loading);
        assert_eq!(actor.lease().unwrap().generation, GenerationId(3));

        // Stale remote reconciliation for generation 1 and 2 MUST be rejected!
        let stale1 = actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: GenerationId(1),
                state: PlayerState::Playing,
                position_ms: 42_000,
            },
            &gate,
        );
        assert!(stale1.is_empty());
        assert_eq!(actor.state(), &PlayerState::Loading);
        assert_eq!(actor.position_ms(), 0);
        assert!(!actor.is_remote_confirmed());

        let stale2 = actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: GenerationId(2),
                state: PlayerState::Playing,
                position_ms: 55_000,
            },
            &gate,
        );
        assert!(stale2.is_empty());
        assert_eq!(actor.state(), &PlayerState::Loading);

        // Matching generation 3 confirmation succeeds!
        let ok_ev = actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: GenerationId(3),
                state: PlayerState::Playing,
                position_ms: 1_500,
            },
            &gate,
        );
        assert_eq!(actor.state(), &PlayerState::Playing);
        assert_eq!(actor.position_ms(), 1_500);
        assert!(actor.is_remote_confirmed());
        assert!(ok_ev.contains(&PlayerEvent::StateChanged(PlayerState::Playing)));
    }

    #[test]
    fn provider_switch_cancels_prior_lease_and_never_auto_starts_playback() {
        let local_gate = PolicyGate::default_for(ProviderId::Local);
        let spotify_gate = PolicyGate::default_for(ProviderId::Spotify);
        let mut actor = PlayerActor::new();

        let local_track = track(ProviderId::Local, "local", "l1", 120_000);
        actor.apply_command(PlayerCommand::PlayTrack(local_track), &local_gate);
        let gen1 = actor.generation();
        actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: gen1,
                state: PlayerState::Playing,
                position_ms: 5_000,
            },
            &local_gate,
        );
        assert_eq!(actor.state(), &PlayerState::Playing);
        assert_eq!(actor.lease().unwrap().provider, ProviderId::Local);

        // Switch provider to Spotify -> cancels local lease, clears queue, enters Idle.
        let switch_events = actor.apply_command(
            PlayerCommand::SwitchProvider {
                provider: ProviderId::Spotify,
                account: AccountId::new("spotify-user-1"),
            },
            &spotify_gate,
        );
        assert!(actor.lease().is_none(), "prior lease must be revoked");
        assert_eq!(
            actor.state(),
            &PlayerState::Idle,
            "provider switch must NEVER auto-start playback"
        );
        assert!(actor.generation().value() > gen1.value());
        assert!(actor.queue().is_empty());
        assert!(switch_events.contains(&PlayerEvent::LeaseChanged(None)));
        assert!(switch_events.contains(&PlayerEvent::StateChanged(PlayerState::Idle)));

        // Late callback from old local generation MUST be ignored!
        let late = actor.apply_command(
            PlayerCommand::ReconcileRemoteState {
                generation: gen1,
                state: PlayerState::Playing,
                position_ms: 6_000,
            },
            &local_gate,
        );
        assert!(late.is_empty());
        assert_eq!(actor.state(), &PlayerState::Idle);
        assert!(actor.lease().is_none());

        // Playing a Spotify track acquires an exclusive Spotify RemoteControl lease,
        // and does NOT claim Playing until confirmed via ReconcileRemoteState.
        let sp_track = track(ProviderId::Spotify, "spotify-user-1", "sp1", 210_000);
        actor.apply_command(PlayerCommand::PlayTrack(sp_track), &spotify_gate);
        let lease = actor.lease().expect("spotify lease acquired");
        assert_eq!(lease.provider, ProviderId::Spotify);
        assert_eq!(lease.backend, PlaybackBackend::RemoteControl);
        assert_eq!(actor.state(), &PlayerState::Loading);
        assert!(!actor.is_remote_confirmed());
    }

    #[test]
    fn blocked_and_cross_provider_playback_rejected_by_actor() {
        let local_gate = PolicyGate::default_for(ProviderId::Local);
        let spotify_gate = PolicyGate::default_for(ProviderId::Spotify);
        let yt_gate = PolicyGate::default_for(ProviderId::YouTubeMusic);
        let mut actor = PlayerActor::new();

        // Blocked provider rejected without acquiring lease
        let yt_track = track(ProviderId::YouTubeMusic, "yt", "v1", 90_000);
        let ev = actor.apply_command(PlayerCommand::PlayTrack(yt_track), &yt_gate);
        assert!(actor.lease().is_none());
        assert_eq!(actor.state(), &PlayerState::Idle);
        assert!(ev.iter().any(|e| matches!(e, PlayerEvent::Error(_))));

        // Play local track, then attempt to mix Spotify track without SwitchProvider
        let local_track = track(ProviderId::Local, "local", "l1", 100_000);
        actor.apply_command(PlayerCommand::PlayTrack(local_track), &local_gate);
        let sp_track = track(ProviderId::Spotify, "sp-u", "sp1", 180_000);
        let mix_ev = actor.apply_command(PlayerCommand::PlayTrack(sp_track), &spotify_gate);
        assert!(mix_ev.iter().any(|e| matches!(e, PlayerEvent::Error(_))));
        assert_eq!(actor.lease().unwrap().provider, ProviderId::Local);
    }
}
