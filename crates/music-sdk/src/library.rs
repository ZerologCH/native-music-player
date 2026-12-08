//! Provider-neutral local library maintenance:
//! - Deterministic local duplicate detection by normalized title, artist, duration, and ISRC.
//! - Deterministic playlist diffing (`PlaylistDiff { added, removed, reordered }`).
//! - Bounded local revision history stack with `undo()` and `redo()` for user-owned playlists.

use std::collections::{BTreeMap, HashMap, VecDeque};

use nmp_core::{Playlist, Track, TrackRef};
use serde::{Deserialize, Serialize};

use crate::error::SdkError;

/// Default duration tolerance (in milliseconds) for normalized metadata duplicate matching.
pub const DEFAULT_DUPLICATE_DURATION_TOLERANCE_MS: u64 = 2_000;

/// Default maximum number of revisions retained in [`PlaylistHistory`].
pub const DEFAULT_PLAYLIST_HISTORY_CAPACITY: usize = 64;

/// Local library entry combining canonical [`Track`] metadata with an optional ISO 3901 ISRC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryTrackEntry {
    /// Canonical track metadata (retaining provider-scoped [`TrackRef`] identity).
    pub track: Track,
    /// Optional International Standard Recording Code (e.g., `"US-RC1-76-07839"`).
    pub isrc: Option<String>,
}

impl LibraryTrackEntry {
    /// Wraps a [`Track`] with no ISRC attached.
    #[must_use]
    pub fn new(track: Track) -> Self {
        Self { track, isrc: None }
    }

    /// Attaches an optional ISRC string to this entry.
    #[must_use]
    pub fn with_isrc(mut self, isrc: impl Into<String>) -> Self {
        self.isrc = Some(isrc.into());
        self
    }
}

impl From<Track> for LibraryTrackEntry {
    fn from(track: Track) -> Self {
        Self::new(track)
    }
}

/// Configuration controlling local duplicate detection heuristics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateDetectorConfig {
    /// Maximum allowed absolute duration difference (ms) for metadata-based duplicate matches.
    pub duration_tolerance_ms: u64,
    /// Match tracks sharing the same valid normalized 12-character ISRC.
    pub match_by_isrc: bool,
    /// Match tracks sharing normalized `(artist, title)` within `duration_tolerance_ms`.
    pub match_by_normalized_metadata: bool,
}

impl Default for DuplicateDetectorConfig {
    fn default() -> Self {
        Self {
            duration_tolerance_ms: DEFAULT_DUPLICATE_DURATION_TOLERANCE_MS,
            match_by_isrc: true,
            match_by_normalized_metadata: true,
        }
    }
}

/// Reason why a set of local tracks was grouped as duplicates.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DuplicateMatchReason {
    /// Matched via identical normalized ISO 3901 ISRC.
    ExactIsrc,
    /// Matched via identical normalized `(artist, title)` and duration within tolerance.
    NormalizedMetadataAndDuration,
    /// Matched via both exact ISRC and normalized metadata/duration criteria.
    IsrcAndMetadata,
}

/// Read-only report of two or more local library entries identified as likely duplicates.
///
/// Reporting duplicates never mutates user files or merges distinct [`TrackRef`] identities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateGroup {
    /// Heuristic reason explaining the match.
    pub reason: DuplicateMatchReason,
    /// Deterministic canonical key for grouping diagnostics.
    pub canonical_key: String,
    /// Ascending indices into the input track slice.
    pub track_indices: Vec<usize>,
    /// Preserved provider-scoped [`TrackRef`] identities corresponding to `track_indices`.
    pub track_ids: Vec<TrackRef>,
}

/// Position of an added or removed track inside a playlist diff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistItemPlacement {
    /// Provider-scoped track reference.
    pub track_id: TrackRef,
    /// Zero-based position in the source (`removed`) or destination (`added`) playlist.
    pub index: usize,
}

/// Movement record for a surviving track whose relative order changed in a playlist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistReorder {
    /// Provider-scoped track reference.
    pub track_id: TrackRef,
    /// Original zero-based index in the `before` playlist.
    pub old_index: usize,
    /// New zero-based index in the `after` playlist.
    pub new_index: usize,
}

/// Deterministic structural difference between two playlist snapshots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistDiff {
    /// Tracks newly added in `after`, ordered by destination index.
    pub added: Vec<PlaylistItemPlacement>,
    /// Tracks removed from `before`, ordered by original index.
    pub removed: Vec<PlaylistItemPlacement>,
    /// Surviving tracks whose relative order changed between `before` and `after`.
    pub reordered: Vec<PlaylistReorder>,
}

impl PlaylistDiff {
    /// Returns `true` if no tracks were added, removed, or reordered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.reordered.is_empty()
    }
}

/// Single revision entry stored inside [`PlaylistHistory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistRevision {
    /// Strictly monotonic revision identifier.
    pub revision_id: u64,
    /// Short human-readable label describing the user edit.
    pub label: String,
    /// Full user-owned [`Playlist`] metadata snapshot at this revision.
    pub playlist: Playlist,
}

/// Bounded local revision history stack supporting `undo()` and `redo()` for user-owned
/// playlist metadata.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaylistHistory {
    max_revisions: usize,
    next_revision_id: u64,
    cursor: usize,
    revisions: VecDeque<PlaylistRevision>,
}

impl PlaylistHistory {
    /// Creates a new bounded [`PlaylistHistory`] initialized with `initial` as revision 1.
    pub fn new(initial: Playlist, max_revisions: usize) -> Result<Self, SdkError> {
        if max_revisions == 0 {
            return Err(SdkError::InvalidHistoryCapacity);
        }
        let mut revisions = VecDeque::with_capacity(max_revisions.min(64));
        revisions.push_back(PlaylistRevision {
            revision_id: 1,
            label: "Initial".to_string(),
            playlist: initial,
        });
        Ok(Self {
            max_revisions,
            next_revision_id: 2,
            cursor: 0,
            revisions,
        })
    }

    /// Records a new user edit on top of the current revision, truncating any abandoned redo
    /// branch and enforcing `max_revisions` bounds. Returns the deterministic [`PlaylistDiff`].
    pub fn push(&mut self, updated: Playlist, label: impl Into<String>) -> PlaylistDiff {
        let diff = LibraryMaintenance::diff_playlists(&self.current().playlist, &updated);

        // Discard any redo tail ahead of the current cursor.
        while self.revisions.len() > self.cursor + 1 {
            let _ = self.revisions.pop_back();
        }

        let rev_id = self.next_revision_id;
        self.next_revision_id = self.next_revision_id.saturating_add(1);
        self.revisions.push_back(PlaylistRevision {
            revision_id: rev_id,
            label: label.into(),
            playlist: updated,
        });
        self.cursor = self.revisions.len() - 1;

        while self.revisions.len() > self.max_revisions {
            let _ = self.revisions.pop_front();
            self.cursor = self.cursor.saturating_sub(1);
        }

        diff
    }

    /// Returns the currently active [`PlaylistRevision`].
    #[must_use]
    pub fn current(&self) -> &PlaylistRevision {
        &self.revisions[self.cursor]
    }

    /// Returns `true` if [`Self::undo`] can step back to an earlier revision.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    /// Returns `true` if [`Self::redo`] can step forward to a newer revision.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.revisions.len()
    }

    /// Steps backward one revision and returns the newly active [`PlaylistRevision`], or `None`
    /// if already at the oldest retained revision.
    pub fn undo(&mut self) -> Option<&PlaylistRevision> {
        if !self.can_undo() {
            return None;
        }
        self.cursor -= 1;
        Some(self.current())
    }

    /// Steps forward one revision and returns the newly active [`PlaylistRevision`], or `None`
    /// if already at the latest revision.
    pub fn redo(&mut self) -> Option<&PlaylistRevision> {
        if !self.can_redo() {
            return None;
        }
        self.cursor += 1;
        Some(self.current())
    }

    /// Computes the [`PlaylistDiff`] between the immediately preceding revision and current.
    #[must_use]
    pub fn diff_from_previous(&self) -> Option<PlaylistDiff> {
        if self.cursor == 0 {
            return None;
        }
        let prev = &self.revisions[self.cursor - 1].playlist;
        let curr = &self.revisions[self.cursor].playlist;
        Some(LibraryMaintenance::diff_playlists(prev, curr))
    }

    /// Number of revisions currently retained in the bounded history stack.
    #[must_use]
    pub fn len(&self) -> usize {
        self.revisions.len()
    }

    /// Returns `false` because a [`PlaylistHistory`] always contains at least its current revision.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.revisions.is_empty()
    }

    /// Configured upper bound on retained revisions.
    #[must_use]
    pub const fn max_revisions(&self) -> usize {
        self.max_revisions
    }
}

/// Namespace facade for provider-neutral local library maintenance utilities.
#[derive(Clone, Copy, Debug, Default)]
pub struct LibraryMaintenance;

impl LibraryMaintenance {
    /// Normalizes a track title or artist string for deterministic local duplicate detection:
    /// folds common Latin diacritics, lowercases, strips punctuation, and collapses whitespace.
    #[must_use]
    pub fn normalize_metadata_text(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut last_was_space = true;

        for ch in input.chars() {
            let folded = fold_basic_latin(ch);
            for lower in folded.to_lowercase() {
                if lower.is_alphanumeric() {
                    out.push(lower);
                    last_was_space = false;
                } else if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
            }
        }

        if out.ends_with(' ') {
            out.pop();
        }
        out
    }

    /// Normalizes and validates an ISO 3901 ISRC (12 ASCII alphanumeric characters after
    /// removing hyphens and whitespace). Returns `None` if malformed.
    #[must_use]
    pub fn normalize_isrc(raw: &str) -> Option<String> {
        let cleaned: String = raw
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if cleaned.len() == 12 && cleaned.chars().all(|c| c.is_ascii_alphanumeric()) {
            Some(cleaned)
        } else {
            None
        }
    }

    /// Detects duplicate tracks among [`LibraryTrackEntry`] items using normalized ISRC and/or
    /// normalized `(artist, title)` plus duration tolerance.
    ///
    /// Output groups and track indices are strictly deterministic and non-destructive.
    #[must_use]
    pub fn find_duplicates(
        entries: &[LibraryTrackEntry],
        config: DuplicateDetectorConfig,
    ) -> Vec<DuplicateGroup> {
        let n = entries.len();
        if n < 2 {
            return Vec::new();
        }

        let mut dsu = DisjointSet::new(n);
        let mut has_isrc_edge = vec![false; n];
        let mut has_meta_edge = vec![false; n];
        let mut group_isrc_key: HashMap<usize, String> = HashMap::new();
        let mut group_meta_key: HashMap<usize, String> = HashMap::new();

        // 1. Exact normalized ISRC grouping.
        if config.match_by_isrc {
            let mut by_isrc: BTreeMap<String, Vec<usize>> = BTreeMap::new();
            for (idx, entry) in entries.iter().enumerate() {
                if let Some(norm) = entry.isrc.as_deref().and_then(Self::normalize_isrc) {
                    by_isrc.entry(norm).or_default().push(idx);
                }
            }
            for (isrc, indices) in by_isrc {
                if indices.len() >= 2 {
                    let first = indices[0];
                    has_isrc_edge[first] = true;
                    group_isrc_key.insert(first, format!("isrc:{isrc}"));
                    for &other in &indices[1..] {
                        has_isrc_edge[other] = true;
                        dsu.union(first, other);
                    }
                }
            }
        }

        // 2. Normalized (artist, title) + duration within tolerance (anchored to prevent drift).
        if config.match_by_normalized_metadata {
            let mut by_meta: BTreeMap<(String, String), Vec<(u64, usize)>> = BTreeMap::new();
            for (idx, entry) in entries.iter().enumerate() {
                let norm_artist = Self::normalize_metadata_text(&entry.track.artist);
                let norm_title = Self::normalize_metadata_text(&entry.track.title);
                if norm_artist.is_empty() || norm_title.is_empty() {
                    continue;
                }
                by_meta
                    .entry((norm_artist, norm_title))
                    .or_default()
                    .push((entry.track.duration_ms, idx));
            }

            for ((artist, title), mut bucket) in by_meta {
                if bucket.len() < 2 {
                    continue;
                }
                bucket.sort_unstable();
                let mut cluster_start = 0usize;
                while cluster_start < bucket.len() {
                    let anchor_dur = bucket[cluster_start].0;
                    let mut cluster_end = cluster_start + 1;
                    while cluster_end < bucket.len()
                        && bucket[cluster_end].0.saturating_sub(anchor_dur)
                            <= config.duration_tolerance_ms
                    {
                        cluster_end += 1;
                    }
                    if cluster_end - cluster_start >= 2 {
                        let first = bucket[cluster_start].1;
                        has_meta_edge[first] = true;
                        group_meta_key
                            .entry(first)
                            .or_insert_with(|| format!("meta:{artist}|{title}"));
                        for &(_, idx) in &bucket[cluster_start + 1..cluster_end] {
                            has_meta_edge[idx] = true;
                            dsu.union(first, idx);
                        }
                    }
                    cluster_start = cluster_end;
                }
            }
        }

        // 3. Collect merged clusters deterministically.
        let mut clusters: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for idx in 0..n {
            if has_isrc_edge[idx] || has_meta_edge[idx] {
                let root = dsu.find(idx);
                clusters.entry(root).or_default().push(idx);
            }
        }

        let mut groups = Vec::new();
        for (_, mut indices) in clusters {
            if indices.len() < 2 {
                continue;
            }
            indices.sort_unstable();
            let any_isrc = indices.iter().any(|&i| has_isrc_edge[i]);
            let any_meta = indices.iter().any(|&i| has_meta_edge[i]);
            let reason = match (any_isrc, any_meta) {
                (true, true) => DuplicateMatchReason::IsrcAndMetadata,
                (true, false) => DuplicateMatchReason::ExactIsrc,
                (false, true) => DuplicateMatchReason::NormalizedMetadataAndDuration,
                (false, false) => continue,
            };

            let canonical_key = indices
                .iter()
                .find_map(|i| group_isrc_key.get(i).cloned())
                .or_else(|| indices.iter().find_map(|i| group_meta_key.get(i).cloned()))
                .unwrap_or_else(|| format!("cluster:{}", indices[0]));

            let track_ids = indices
                .iter()
                .map(|&i| entries[i].track.id.clone())
                .collect();

            groups.push(DuplicateGroup {
                reason,
                canonical_key,
                track_indices: indices,
                track_ids,
            });
        }

        groups.sort_by_key(|g| g.track_indices[0]);
        groups
    }

    /// Convenience helper detecting duplicates directly on `&[Track]` (without ISRC metadata).
    #[must_use]
    pub fn find_duplicates_in_tracks(
        tracks: &[Track],
        config: DuplicateDetectorConfig,
    ) -> Vec<DuplicateGroup> {
        let entries: Vec<LibraryTrackEntry> = tracks
            .iter()
            .cloned()
            .map(LibraryTrackEntry::from)
            .collect();
        Self::find_duplicates(&entries, config)
    }

    /// Computes a deterministic [`PlaylistDiff`] between two [`Playlist`] snapshots.
    #[must_use]
    pub fn diff_playlists(before: &Playlist, after: &Playlist) -> PlaylistDiff {
        let before_ids: Vec<TrackRef> = before.tracks.iter().map(|t| t.id.clone()).collect();
        let after_ids: Vec<TrackRef> = after.tracks.iter().map(|t| t.id.clone()).collect();
        Self::diff_track_refs(&before_ids, &after_ids)
    }

    /// Computes a deterministic [`PlaylistDiff`] between two ordered [`TrackRef`] sequences.
    ///
    /// Handles repeated occurrences of the same [`TrackRef`] cleanly by pairing occurrence
    /// ranks (`(TrackRef, occurrence_index)`), and classifies `reordered` strictly by relative
    /// order changes among surviving items so pure insertions/removals produce an empty
    /// `reordered` list.
    #[must_use]
    pub fn diff_track_refs(before: &[TrackRef], after: &[TrackRef]) -> PlaylistDiff {
        let before_keyed = assign_occurrence_keys(before);
        let after_keyed = assign_occurrence_keys(after);

        let before_index: HashMap<(&TrackRef, usize), usize> = before_keyed
            .iter()
            .enumerate()
            .map(|(idx, (id, occ))| ((*id, *occ), idx))
            .collect();
        let after_index: HashMap<(&TrackRef, usize), usize> = after_keyed
            .iter()
            .enumerate()
            .map(|(idx, (id, occ))| ((*id, *occ), idx))
            .collect();

        let mut removed = Vec::new();
        let mut surviving_before_rank: HashMap<(&TrackRef, usize), (usize, usize)> = HashMap::new();
        let mut before_rank = 0usize;

        for (old_idx, (id, occ)) in before_keyed.iter().enumerate() {
            if after_index.contains_key(&(*id, *occ)) {
                surviving_before_rank.insert((*id, *occ), (before_rank, old_idx));
                before_rank += 1;
            } else {
                removed.push(PlaylistItemPlacement {
                    track_id: (*id).clone(),
                    index: old_idx,
                });
            }
        }

        let mut added = Vec::new();
        let mut reordered = Vec::new();
        let mut after_rank = 0usize;

        for (new_idx, (id, occ)) in after_keyed.iter().enumerate() {
            if before_index.contains_key(&(*id, *occ)) {
                if let Some(&(old_rank, old_idx)) = surviving_before_rank.get(&(*id, *occ)) {
                    if old_rank != after_rank {
                        reordered.push(PlaylistReorder {
                            track_id: (*id).clone(),
                            old_index: old_idx,
                            new_index: new_idx,
                        });
                    }
                }
                after_rank += 1;
            } else {
                added.push(PlaylistItemPlacement {
                    track_id: (*id).clone(),
                    index: new_idx,
                });
            }
        }

        PlaylistDiff {
            added,
            removed,
            reordered,
        }
    }

    /// Creates a bounded [`PlaylistHistory`] stack for a user-owned playlist.
    pub fn create_history(
        initial: Playlist,
        max_revisions: usize,
    ) -> Result<PlaylistHistory, SdkError> {
        PlaylistHistory::new(initial, max_revisions)
    }
}

fn assign_occurrence_keys(ids: &[TrackRef]) -> Vec<(&TrackRef, usize)> {
    let mut counts: HashMap<&TrackRef, usize> = HashMap::new();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let occ = counts.entry(id).or_insert(0);
        out.push((id, *occ));
        *occ += 1;
    }
    out
}

fn fold_basic_latin(ch: char) -> char {
    match ch {
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
        'Ç' | 'ç' => 'c',
        'È' | 'É' | 'Ê' | 'Ë' | 'è' | 'é' | 'ê' | 'ë' => 'e',
        'Ì' | 'Í' | 'Î' | 'Ï' | 'ì' | 'í' | 'î' | 'ï' => 'i',
        'Ñ' | 'ñ' => 'n',
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => 'o',
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'ù' | 'ú' | 'û' | 'ü' => 'u',
        'Ý' | 'ý' | 'ÿ' => 'y',
        other => other,
    }
}

struct DisjointSet {
    parent: Vec<usize>,
}

impl DisjointSet {
    fn new(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let p = self.parent[x];
            self.parent[x] = self.parent[p];
            x = p;
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if ra < rb {
                self.parent[rb] = ra;
            } else {
                self.parent[ra] = rb;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nmp_core::ArtworkRef;

    fn sample_track(id: &str, title: &str, artist: &str, duration_ms: u64) -> Track {
        Track {
            id: TrackRef::local(id),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Local Sessions".to_string(),
            album_artist: None,
            track_number: None,
            disc_number: None,
            duration_ms,
            year: Some(2026),
            genre: Some("Ambient".to_string()),
            artwork: ArtworkRef::None,
            codec: Some("flac".to_string()),
            sample_rate_hz: Some(48_000),
            bitrate_kbps: Some(1_100),
            external_url: None,
            attribution: None,
            replay_gain_db: None,
        }
    }

    fn sample_playlist(tracks: Vec<Track>) -> Playlist {
        Playlist {
            id: TrackRef::local("pl-local-1"),
            name: "Focus Mix".to_string(),
            description: Some("Local user-owned playlist".to_string()),
            owner: Some("local".to_string()),
            track_count: tracks.len() as u32,
            tracks,
            editable: true,
        }
    }

    #[test]
    fn duplicate_detector_matches_by_isrc_and_normalized_metadata_with_duration_tolerance() {
        let entries = vec![
            // 0 & 1 match by normalized metadata + duration within 2s, and 0 & 2 match by ISRC.
            LibraryTrackEntry::new(sample_track(
                "t0",
                "Café   Nocturne!",
                "Alpine Consort",
                210_000,
            ))
            .with_isrc("US-RC1-76-07839"),
            LibraryTrackEntry::new(sample_track(
                "t1",
                "cafe nocturne",
                "alpine   consort",
                211_500,
            )),
            LibraryTrackEntry::new(sample_track(
                "t2",
                "Cafe Nocturne (2026 Remaster)",
                "Alpine Consort",
                214_000,
            ))
            .with_isrc("usrc17607839"),
            // 3 has same title/artist as 0/1 but 60s longer (extended mix) -> NOT a duplicate.
            LibraryTrackEntry::new(sample_track(
                "t3",
                "Cafe Nocturne",
                "Alpine Consort",
                270_000,
            )),
            // 4 & 5 match strictly by normalized metadata + duration.
            LibraryTrackEntry::new(sample_track("t4", "Solar Drift", "Helios", 180_000)),
            LibraryTrackEntry::new(sample_track("t5", "solar-drift", "HELIOS", 180_500)),
        ];

        let groups =
            LibraryMaintenance::find_duplicates(&entries, DuplicateDetectorConfig::default());
        assert_eq!(groups.len(), 2);

        assert_eq!(groups[0].reason, DuplicateMatchReason::IsrcAndMetadata);
        assert_eq!(groups[0].track_indices, vec![0, 1, 2]);
        assert_eq!(
            groups[0].track_ids,
            vec![
                TrackRef::local("t0"),
                TrackRef::local("t1"),
                TrackRef::local("t2")
            ]
        );

        assert_eq!(
            groups[1].reason,
            DuplicateMatchReason::NormalizedMetadataAndDuration
        );
        assert_eq!(groups[1].track_indices, vec![4, 5]);
        assert_eq!(
            groups[1].track_ids,
            vec![TrackRef::local("t4"), TrackRef::local("t5")]
        );
    }

    #[test]
    fn playlist_diff_accurately_separates_added_removed_and_reordered() {
        let a = sample_track("a", "A", "Art", 100_000);
        let b = sample_track("b", "B", "Art", 100_000);
        let c = sample_track("c", "C", "Art", 100_000);
        let d = sample_track("d", "D", "Art", 100_000);

        // Pure insert at front does NOT spuriously mark existing items as reordered.
        let before = sample_playlist(vec![a.clone(), b.clone(), c.clone()]);
        let inserted = sample_playlist(vec![d.clone(), a.clone(), b.clone(), c.clone()]);
        let insert_diff = LibraryMaintenance::diff_playlists(&before, &inserted);
        assert_eq!(
            insert_diff.added,
            vec![PlaylistItemPlacement {
                track_id: TrackRef::local("d"),
                index: 0,
            }]
        );
        assert!(insert_diff.removed.is_empty());
        assert!(insert_diff.reordered.is_empty());

        // Combined add, remove, and reorder: [a, b, c] -> [c, a, d].
        let mutated = sample_playlist(vec![c.clone(), a.clone(), d.clone()]);
        let diff = LibraryMaintenance::diff_playlists(&before, &mutated);
        assert_eq!(
            diff.added,
            vec![PlaylistItemPlacement {
                track_id: TrackRef::local("d"),
                index: 2,
            }]
        );
        assert_eq!(
            diff.removed,
            vec![PlaylistItemPlacement {
                track_id: TrackRef::local("b"),
                index: 1,
            }]
        );
        assert_eq!(
            diff.reordered,
            vec![
                PlaylistReorder {
                    track_id: TrackRef::local("c"),
                    old_index: 2,
                    new_index: 0,
                },
                PlaylistReorder {
                    track_id: TrackRef::local("a"),
                    old_index: 0,
                    new_index: 1,
                },
            ]
        );
    }

    #[test]
    fn playlist_history_supports_bounded_undo_redo_and_branch_truncation() {
        let t1 = sample_track("1", "One", "A", 120_000);
        let t2 = sample_track("2", "Two", "A", 120_000);
        let t3 = sample_track("3", "Three", "A", 120_000);
        let t4 = sample_track("4", "Four", "A", 120_000);

        assert!(matches!(
            LibraryMaintenance::create_history(sample_playlist(vec![t1.clone()]), 0),
            Err(SdkError::InvalidHistoryCapacity)
        ));

        let mut history =
            LibraryMaintenance::create_history(sample_playlist(vec![t1.clone()]), 3).unwrap();
        assert!(!history.can_undo());
        assert!(!history.can_redo());

        let d1 = history.push(sample_playlist(vec![t1.clone(), t2.clone()]), "Add Two");
        assert_eq!(d1.added.len(), 1);
        assert!(history.can_undo());

        let _ = history.push(
            sample_playlist(vec![t2.clone(), t1.clone()]),
            "Swap One and Two",
        );
        assert_eq!(history.len(), 3);

        // Undo back to [t1, t2].
        let prev = history.undo().expect("undo succeeds");
        assert_eq!(prev.label, "Add Two");
        assert_eq!(prev.playlist.tracks.len(), 2);
        assert_eq!(prev.playlist.tracks[0].id, TrackRef::local("1"));
        assert!(history.can_redo());

        // Redo returns to [t2, t1].
        let next = history.redo().expect("redo succeeds");
        assert_eq!(next.label, "Swap One and Two");
        assert_eq!(next.playlist.tracks[0].id, TrackRef::local("2"));

        // Push a 4th revision while capacity=3 drops oldest revision cleanly.
        let _ = history.push(
            sample_playlist(vec![t2.clone(), t1.clone(), t3.clone()]),
            "Add Three",
        );
        assert_eq!(history.len(), 3);

        // Undo once, then push new branch -> old redo tail is truncated.
        let _ = history.undo();
        let _ = history.push(sample_playlist(vec![t2, t1, t4]), "Branch Add Four");
        assert!(!history.can_redo());
        assert_eq!(history.current().label, "Branch Add Four");
    }

    #[test]
    fn playlist_diff_handles_repeated_track_occurrences_deterministically() {
        let a = TrackRef::local("a");
        let b = TrackRef::local("b");

        let before = vec![a.clone(), b.clone(), a.clone()];
        let after = vec![a.clone(), b.clone()];
        let diff = LibraryMaintenance::diff_track_refs(&before, &after);
        assert!(diff.added.is_empty());
        assert_eq!(
            diff.removed,
            vec![PlaylistItemPlacement {
                track_id: a,
                index: 2,
            }]
        );
        assert!(diff.reordered.is_empty());
    }
}
