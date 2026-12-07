use std::collections::BTreeMap;

use rand::{rngs::StdRng, Rng, SeedableRng};

use crate::error::CoreError;
use crate::policy::{MultiServicePolicy, PolicyGate};
use crate::types::{ProviderId, RepeatMode, Track, TrackRef};

const DEFAULT_SHUFFLE_SEED: u64 = 0x5EED_CAFE_0000_0001;

/// Policy-enforced playback queue supporting deterministic Fisher-Yates shuffle,
/// repeat modes (`Off`, `One`, `All`), reordering, `play_next`, and provider isolation.
#[derive(Clone, Debug)]
pub struct Queue {
    items: Vec<Track>,
    order: Vec<usize>,
    current_pos: Option<usize>,
    repeat_mode: RepeatMode,
    shuffled: bool,
    shuffle_seed: u64,
    active_gates: BTreeMap<ProviderId, PolicyGate>,
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

impl Queue {
    /// Creates an empty queue with the default deterministic shuffle seed.
    pub fn new() -> Self {
        Self::with_seed(DEFAULT_SHUFFLE_SEED)
    }

    /// Creates an empty queue with a caller-specified deterministic shuffle seed.
    pub fn with_seed(seed: u64) -> Self {
        Self {
            items: Vec::new(),
            order: Vec::new(),
            current_pos: None,
            repeat_mode: RepeatMode::Off,
            shuffled: false,
            shuffle_seed: seed,
            active_gates: BTreeMap::new(),
        }
    }

    /// Number of tracks currently in the queue.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns `true` if the queue contains no tracks.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns all tracks in their canonical (unshuffled) insertion order.
    pub fn items(&self) -> &[Track] {
        &self.items
    }

    /// Returns references to all tracks in current playback order (respecting shuffle).
    pub fn ordered_tracks(&self) -> Vec<&Track> {
        self.order.iter().map(|&idx| &self.items[idx]).collect()
    }

    /// Current index within the active playback order (`ordered_tracks()`).
    pub fn current_index(&self) -> Option<usize> {
        self.current_pos
    }

    /// Currently selected track, if any.
    pub fn current_track(&self) -> Option<&Track> {
        self.current_pos
            .and_then(|pos| self.order.get(pos))
            .and_then(|&idx| self.items.get(idx))
    }

    /// Active repeat mode.
    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat_mode
    }

    /// Updates the repeat mode.
    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat_mode = mode;
    }

    /// Returns `true` if shuffle mode is enabled.
    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    /// Returns the deterministic seed used for Fisher-Yates shuffling.
    pub fn shuffle_seed(&self) -> u64 {
        self.shuffle_seed
    }

    /// Enables or disables shuffle using the queue's configured seed.
    pub fn set_shuffle(&mut self, enabled: bool) {
        let seed = self.shuffle_seed;
        self.set_shuffle_with_seed(enabled, seed);
    }

    /// Enables or disables shuffle with an explicit deterministic seed.
    ///
    /// When enabling shuffle while a track is currently selected, the active track
    /// remains at position `0` of the playback order and the remaining tracks are
    /// shuffled deterministically via Fisher-Yates.
    pub fn set_shuffle_with_seed(&mut self, enabled: bool, seed: u64) {
        self.shuffle_seed = seed;
        let current_item_idx = self
            .current_pos
            .and_then(|pos| self.order.get(pos).copied());

        if enabled {
            let mut new_order: Vec<usize> = (0..self.items.len()).collect();
            if let Some(cur_idx) = current_item_idx {
                if !new_order.is_empty() {
                    new_order.swap(0, cur_idx);
                    fisher_yates_shuffle(&mut new_order[1..], seed);
                    self.current_pos = Some(0);
                }
            } else {
                fisher_yates_shuffle(&mut new_order, seed);
            }
            self.order = new_order;
            self.shuffled = true;
        } else {
            self.order = (0..self.items.len()).collect();
            self.current_pos = current_item_idx;
            self.shuffled = false;
        }
    }

    /// Appends a track to the end of the queue after enforcing [`MultiServicePolicy::can_combine_queue`].
    pub fn push(&mut self, track: Track, gate: &PolicyGate) -> Result<(), CoreError> {
        self.validate_incoming(&track, gate)?;
        let new_idx = self.items.len();
        self.active_gates.insert(gate.provider, gate.clone());
        self.items.push(track);
        self.order.push(new_idx);
        if self.current_pos.is_none() {
            self.current_pos = Some(0);
        }
        Ok(())
    }

    /// Inserts a track to play immediately after the currently selected track,
    /// enforcing [`MultiServicePolicy::can_combine_queue`].
    pub fn play_next(&mut self, track: Track, gate: &PolicyGate) -> Result<(), CoreError> {
        self.validate_incoming(&track, gate)?;
        self.active_gates.insert(gate.provider, gate.clone());

        if self.items.is_empty() {
            self.items.push(track);
            self.order.push(0);
            self.current_pos = Some(0);
            return Ok(());
        }

        if self.shuffled {
            let new_idx = self.items.len();
            self.items.push(track);
            let insert_at = self
                .current_pos
                .map_or(0, |pos| (pos + 1).min(self.order.len()));
            self.order.insert(insert_at, new_idx);
            if self.current_pos.is_none() {
                self.current_pos = Some(0);
            }
        } else {
            let insert_at = self
                .current_pos
                .map_or(0, |pos| (pos + 1).min(self.items.len()));
            self.items.insert(insert_at, track);
            self.order = (0..self.items.len()).collect();
            if self.current_pos.is_none() {
                self.current_pos = Some(0);
            }
        }
        Ok(())
    }

    /// Removes the track at `order_pos` in playback order and returns it.
    pub fn remove(&mut self, order_pos: usize) -> Result<Track, CoreError> {
        if order_pos >= self.order.len() {
            return Err(CoreError::QueueIndexOutOfBounds {
                index: order_pos,
                len: self.order.len(),
            });
        }

        let item_idx = self.order.remove(order_pos);
        let removed = self.items.remove(item_idx);

        for idx in &mut self.order {
            if *idx > item_idx {
                *idx -= 1;
            }
        }

        if self.order.is_empty() {
            self.current_pos = None;
        } else if let Some(cur) = self.current_pos {
            if order_pos < cur {
                self.current_pos = Some(cur - 1);
            } else if order_pos == cur && cur >= self.order.len() {
                self.current_pos = Some(self.order.len() - 1);
            }
        }

        let removed_provider = removed.id.provider;
        if !self.items.iter().any(|t| t.id.provider == removed_provider) {
            self.active_gates.remove(&removed_provider);
        }

        Ok(removed)
    }

    /// Moves a track from playback order position `from` to `to`, keeping the currently
    /// playing track pointer anchored to the same track.
    pub fn reorder(&mut self, from: usize, to: usize) -> Result<(), CoreError> {
        let len = self.order.len();
        if from >= len {
            return Err(CoreError::QueueIndexOutOfBounds { index: from, len });
        }
        if to >= len {
            return Err(CoreError::QueueIndexOutOfBounds { index: to, len });
        }
        if from == to {
            return Ok(());
        }

        if self.shuffled {
            let idx = self.order.remove(from);
            self.order.insert(to, idx);
        } else {
            let track = self.items.remove(from);
            self.items.insert(to, track);
            self.order = (0..self.items.len()).collect();
        }

        if let Some(cur) = self.current_pos {
            let new_cur = if cur == from {
                to
            } else if from < cur && cur <= to {
                cur - 1
            } else if to <= cur && cur < from {
                cur + 1
            } else {
                cur
            };
            self.current_pos = Some(new_cur);
        }

        Ok(())
    }

    /// Removes all tracks and clears provider policy state from the queue.
    pub fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
        self.current_pos = None;
        self.active_gates.clear();
    }

    /// Selects a specific position in playback order as the current track.
    pub fn set_current_index(&mut self, order_pos: usize) -> Result<&Track, CoreError> {
        if order_pos >= self.order.len() {
            return Err(CoreError::QueueIndexOutOfBounds {
                index: order_pos,
                len: self.order.len(),
            });
        }
        self.current_pos = Some(order_pos);
        Ok(&self.items[self.order[order_pos]])
    }

    /// Advances to the next track according to [`RepeatMode`].
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&Track> {
        if self.order.is_empty() {
            return None;
        }
        match self.current_pos {
            None => {
                self.current_pos = Some(0);
                self.current_track()
            }
            Some(pos) => match self.repeat_mode {
                RepeatMode::One => self.current_track(),
                RepeatMode::All => {
                    self.current_pos = Some((pos + 1) % self.order.len());
                    self.current_track()
                }
                RepeatMode::Off => {
                    if pos + 1 < self.order.len() {
                        self.current_pos = Some(pos + 1);
                        self.current_track()
                    } else {
                        None
                    }
                }
            },
        }
    }

    /// Moves to the previous track according to [`RepeatMode`].
    pub fn previous(&mut self) -> Option<&Track> {
        if self.order.is_empty() {
            return None;
        }
        match self.current_pos {
            None => {
                self.current_pos = Some(0);
                self.current_track()
            }
            Some(pos) => match self.repeat_mode {
                RepeatMode::One => self.current_track(),
                RepeatMode::All => {
                    let prev_pos = if pos == 0 {
                        self.order.len() - 1
                    } else {
                        pos - 1
                    };
                    self.current_pos = Some(prev_pos);
                    self.current_track()
                }
                RepeatMode::Off => {
                    if pos > 0 {
                        self.current_pos = Some(pos - 1);
                        self.current_track()
                    } else {
                        None
                    }
                }
            },
        }
    }

    /// Finds the playback order position of a track by exact [`TrackRef`] identity
    /// (`provider + account_scope + opaque_id`), never by title alone.
    pub fn find_by_ref(&self, track_ref: &TrackRef) -> Option<usize> {
        self.order
            .iter()
            .position(|&item_idx| self.items[item_idx].id == *track_ref)
    }

    /// Returns `true` if a track with the exact [`TrackRef`] is present in the queue.
    pub fn contains_track_ref(&self, track_ref: &TrackRef) -> bool {
        self.items.iter().any(|t| t.id == *track_ref)
    }

    /// Returns `true` if all existing queue items can coexist with `gate`.
    pub fn is_compatible_with(&self, gate: &PolicyGate) -> bool {
        self.active_gates
            .values()
            .all(|existing| MultiServicePolicy::can_combine_queue(existing, gate))
    }

    fn validate_incoming(&self, track: &Track, gate: &PolicyGate) -> Result<(), CoreError> {
        if gate.provider != track.id.provider {
            return Err(CoreError::PolicyDenied {
                provider: track.id.provider,
                reason: format!(
                    "policy gate provider {:?} does not match track provider {:?}",
                    gate.provider, track.id.provider
                ),
            });
        }
        if gate.is_blocked() {
            return Err(CoreError::PolicyDenied {
                provider: gate.provider,
                reason: format!(
                    "provider {:?} is blocked by policy ({})",
                    gate.provider, gate.adr_ref
                ),
            });
        }

        for existing_gate in self.active_gates.values() {
            if !MultiServicePolicy::can_combine_queue(existing_gate, gate) {
                return Err(CoreError::CrossProviderQueueNotAllowed {
                    existing: existing_gate.provider,
                    incoming: gate.provider,
                });
            }
        }
        Ok(())
    }
}

fn fisher_yates_shuffle(slice: &mut [usize], seed: u64) {
    if slice.len() <= 1 {
        return;
    }
    let mut rng = StdRng::seed_from_u64(seed);
    for i in (1..slice.len()).rev() {
        let j = rng.gen_range(0..=(i as u64)) as usize;
        slice.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{AccountId, ArtworkRef};

    fn make_track(provider: ProviderId, account: &str, opaque_id: &str, title: &str) -> Track {
        Track {
            id: TrackRef::new(provider, AccountId::new(account), opaque_id),
            title: title.to_string(),
            artist: "Artist".to_string(),
            album: "Album".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms: 180_000,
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
    fn deterministic_seeded_fisher_yates_shuffle() {
        let local_gate = PolicyGate::default_for(ProviderId::Local);
        let mut q1 = Queue::with_seed(42);
        let mut q2 = Queue::with_seed(42);

        for i in 0..10 {
            let t = make_track(
                ProviderId::Local,
                "local",
                &format!("track-{i}"),
                &format!("Song {i}"),
            );
            q1.push(t.clone(), &local_gate).unwrap();
            q2.push(t, &local_gate).unwrap();
        }

        q1.set_shuffle(true);
        q2.set_shuffle(true);

        let order1: Vec<&str> = q1
            .ordered_tracks()
            .iter()
            .map(|t| t.id.opaque_id.as_str())
            .collect();
        let order2: Vec<&str> = q2
            .ordered_tracks()
            .iter()
            .map(|t| t.id.opaque_id.as_str())
            .collect();

        assert_eq!(order1, order2, "same seed must yield identical shuffle");
        assert_eq!(
            order1[0], "track-0",
            "currently playing track remains pinned at position 0"
        );
        let canonical: Vec<String> = (0..10).map(|i| format!("track-{i}")).collect();
        let canonical_refs: Vec<&str> = canonical.iter().map(String::as_str).collect();
        assert_ne!(
            order1, canonical_refs,
            "shuffled order should differ from linear"
        );

        // Unshuffling restores canonical order and preserves current track.
        q1.next();
        let active_id = q1.current_track().unwrap().id.clone();
        q1.set_shuffle(false);
        assert_eq!(q1.current_track().unwrap().id, active_id);
        let restored: Vec<&str> = q1
            .ordered_tracks()
            .iter()
            .map(|t| t.id.opaque_id.as_str())
            .collect();
        assert_eq!(restored, canonical_refs);
    }

    #[test]
    fn repeat_modes_off_one_and_all() {
        let gate = PolicyGate::default_for(ProviderId::Local);
        let mut q = Queue::new();
        q.push(make_track(ProviderId::Local, "local", "a", "A"), &gate)
            .unwrap();
        q.push(make_track(ProviderId::Local, "local", "b", "B"), &gate)
            .unwrap();

        // RepeatMode::Off
        q.set_repeat_mode(RepeatMode::Off);
        assert_eq!(q.current_track().unwrap().id.opaque_id, "a");
        assert!(q.previous().is_none());
        assert_eq!(q.next().unwrap().id.opaque_id, "b");
        assert!(q.next().is_none());
        assert_eq!(q.previous().unwrap().id.opaque_id, "a");

        // RepeatMode::One
        q.set_repeat_mode(RepeatMode::One);
        assert_eq!(q.next().unwrap().id.opaque_id, "a");
        assert_eq!(q.previous().unwrap().id.opaque_id, "a");

        // RepeatMode::All
        q.set_repeat_mode(RepeatMode::All);
        assert_eq!(q.next().unwrap().id.opaque_id, "b");
        assert_eq!(q.next().unwrap().id.opaque_id, "a");
        assert_eq!(q.previous().unwrap().id.opaque_id, "b");
    }

    #[test]
    fn reorder_play_next_and_remove_preserve_current_track() {
        let gate = PolicyGate::default_for(ProviderId::Local);
        let mut q = Queue::new();
        q.push(make_track(ProviderId::Local, "local", "1", "One"), &gate)
            .unwrap();
        q.push(make_track(ProviderId::Local, "local", "2", "Two"), &gate)
            .unwrap();
        q.push(make_track(ProviderId::Local, "local", "3", "Three"), &gate)
            .unwrap();

        // Advance to "2"
        q.next();
        assert_eq!(q.current_track().unwrap().id.opaque_id, "2");

        // play_next inserts "next" right after "2"
        q.play_next(
            make_track(ProviderId::Local, "local", "next", "Next"),
            &gate,
        )
        .unwrap();
        let ids: Vec<&str> = q
            .ordered_tracks()
            .iter()
            .map(|t| t.id.opaque_id.as_str())
            .collect();
        assert_eq!(ids, vec!["1", "2", "next", "3"]);
        assert_eq!(q.current_track().unwrap().id.opaque_id, "2");

        // Reorder "1" (index 0) to index 3 -> current track must remain "2" (now index 0)
        q.reorder(0, 3).unwrap();
        let ids: Vec<&str> = q
            .ordered_tracks()
            .iter()
            .map(|t| t.id.opaque_id.as_str())
            .collect();
        assert_eq!(ids, vec!["2", "next", "3", "1"]);
        assert_eq!(q.current_index(), Some(0));
        assert_eq!(q.current_track().unwrap().id.opaque_id, "2");

        // Remove "next" (index 1)
        let removed = q.remove(1).unwrap();
        assert_eq!(removed.id.opaque_id, "next");
        assert_eq!(q.current_track().unwrap().id.opaque_id, "2");
        assert_eq!(q.len(), 3);
    }

    #[test]
    fn policy_rejects_cross_provider_mixing_and_blocked_providers() {
        let local_gate = PolicyGate::default_for(ProviderId::Local);
        let subsonic_gate = PolicyGate::default_for(ProviderId::Subsonic);
        let spotify_gate = PolicyGate::default_for(ProviderId::Spotify);
        let yt_gate = PolicyGate::default_for(ProviderId::YouTubeMusic);

        let mut q = Queue::new();
        q.push(
            make_track(ProviderId::Local, "local", "l1", "Shared Title"),
            &local_gate,
        )
        .unwrap();

        // Local + Subsonic are both multi-service queue allowed -> permitted.
        q.push(
            make_track(ProviderId::Subsonic, "srv1", "s1", "Shared Title"),
            &subsonic_gate,
        )
        .unwrap();
        assert_eq!(q.len(), 2);

        // Provider identities are NEVER merged by title alone!
        let local_ref = TrackRef::new(ProviderId::Local, AccountId::new("local"), "l1");
        let subsonic_ref = TrackRef::new(ProviderId::Subsonic, AccountId::new("srv1"), "s1");
        assert_ne!(local_ref, subsonic_ref);
        assert_eq!(q.find_by_ref(&local_ref), Some(0));
        assert_eq!(q.find_by_ref(&subsonic_ref), Some(1));

        // Mixing Spotify into Local/Subsonic queue MUST be rejected!
        let err = q
            .push(
                make_track(ProviderId::Spotify, "user1", "sp1", "Spotify Track"),
                &spotify_gate,
            )
            .unwrap_err();
        assert!(matches!(
            err,
            CoreError::CrossProviderQueueNotAllowed {
                incoming: ProviderId::Spotify,
                ..
            }
        ));

        // Blocked provider (YouTubeMusic) MUST be rejected even on an empty queue!
        q.clear();
        let yt_err = q
            .push(
                make_track(ProviderId::YouTubeMusic, "yt1", "vid1", "Blocked"),
                &yt_gate,
            )
            .unwrap_err();
        assert!(matches!(
            yt_err,
            CoreError::PolicyDenied {
                provider: ProviderId::YouTubeMusic,
                ..
            }
        ));
    }
}
