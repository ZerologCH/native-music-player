//! High-precision, deterministic, local track matching engine.
//!
//! # Design Principles
//! - **100% local, deterministic, auditable**: zero AI/ML black boxes, zero external matching APIs.
//! - **3-stage cascade**:
//!   1. Exact known destination provider ID.
//!   2. Exact normalized ISRC with mandatory artist, title, duration, and musical-qualifier sanity checks.
//!   3. Indexed normalized metadata (title + primary/multi artists + optional album + duration)
//!      with explicit musical qualifier preservation and mismatch rejection.
//! - **Conservative precision-first thresholds**: never silently substitutes live, acoustic,
//!   remix, instrumental, sped-up, slowed, karaoke, cover, clean/explicit mismatch, or music video
//!   recordings for studio audio.
//! - **Sub-5-second 100k performance**: compact `u64`-hashed posting lists (`Vec<u32>`) and
//!   exact-key fast paths keep memory bounded and match 100,000 tracks well under the 5s budget.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::schema::{ProviderKind, TransferTrack};

/// Bitmask of musical edition/version qualifiers extracted from track metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct QualifierMask(u16);

impl QualifierMask {
    pub const NONE: Self = Self(0);
    pub const LIVE: Self = Self(1 << 0);
    pub const ACOUSTIC: Self = Self(1 << 1);
    pub const REMIX: Self = Self(1 << 2);
    pub const INSTRUMENTAL: Self = Self(1 << 3);
    pub const CLEAN: Self = Self(1 << 4);
    pub const EXPLICIT: Self = Self(1 << 5);
    pub const SPED_UP: Self = Self(1 << 6);
    pub const SLOWED: Self = Self(1 << 7);
    pub const REMASTERED: Self = Self(1 << 8);
    pub const RADIO_EDIT: Self = Self(1 << 9);
    pub const KARAOKE: Self = Self(1 << 10);
    pub const COVER: Self = Self(1 << 11);
    pub const MUSIC_VIDEO: Self = Self(1 << 12);
    pub const DEMO: Self = Self(1 << 13);

    /// Hard qualifiers that MUST NEVER be silently substituted between source and destination.
    pub const HARD_MASK: u16 = Self::LIVE.0
        | Self::ACOUSTIC.0
        | Self::REMIX.0
        | Self::INSTRUMENTAL.0
        | Self::CLEAN.0
        | Self::EXPLICIT.0
        | Self::SPED_UP.0
        | Self::SLOWED.0
        | Self::KARAOKE.0
        | Self::COVER.0
        | Self::MUSIC_VIDEO.0
        | Self::DEMO.0;

    pub const fn bits(self) -> u16 {
        self.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn insert(&mut self, other: Self) {
        self.0 |= other.0;
    }

    pub const fn hard_bits(self) -> u16 {
        self.0 & Self::HARD_MASK
    }

    /// Returns human-readable labels for all set qualifier bits.
    pub fn labels(self) -> Vec<&'static str> {
        let pairs = [
            (Self::LIVE, "live"),
            (Self::ACOUSTIC, "acoustic"),
            (Self::REMIX, "remix"),
            (Self::INSTRUMENTAL, "instrumental"),
            (Self::CLEAN, "clean"),
            (Self::EXPLICIT, "explicit"),
            (Self::SPED_UP, "sped_up"),
            (Self::SLOWED, "slowed"),
            (Self::REMASTERED, "remastered"),
            (Self::RADIO_EDIT, "radio_edit"),
            (Self::KARAOKE, "karaoke"),
            (Self::COVER, "cover"),
            (Self::MUSIC_VIDEO, "music_video"),
            (Self::DEMO, "demo"),
        ];
        pairs
            .iter()
            .filter_map(|(flag, name)| self.contains(*flag).then_some(*name))
            .collect()
    }
}

/// Strategy that produced a candidate match score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchStrategy {
    ExactDestinationId,
    ExactIsrc,
    NormalizedMetadata,
}

/// Auditable reason code for unmatched or downgraded tracks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    ExactDestinationId,
    ExactIsrcVerified,
    MetadataHighConfidence,
    QualifierMismatch(String),
    IsrcConflict(String),
    ArtistMismatch,
    DurationMismatch,
    AmbiguousCandidates,
    NoCandidates,
}

/// Transparent component-level score breakdown for auditability and UI review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub title_score: f64,
    pub artist_score: f64,
    pub album_score: Option<f64>,
    pub duration_score: Option<f64>,
    pub duration_diff_ms: Option<u64>,
    pub qualifier_compatible: bool,
    pub source_qualifiers: Vec<String>,
    pub candidate_qualifiers: Vec<String>,
    pub notes: Vec<String>,
}

/// Scored candidate produced by the matching engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CandidateScore {
    pub candidate_index: usize,
    pub candidate: TransferTrack,
    pub confidence: f64,
    pub strategy: MatchStrategy,
    pub breakdown: ScoreBreakdown,
}

/// Conservative 3-way match outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchOutcome {
    /// High-precision verified match safe for automated transfer.
    AutoAccepted(Box<CandidateScore>),
    /// Plausible candidates that require explicit user review (sorted descending by confidence).
    NeedsReview(Vec<CandidateScore>),
    /// No acceptable candidate found.
    Unmatched { reason: MatchReason },
}

/// Occurrence-preserving result for a single track inside a playlist/library batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackMatchResult {
    pub occurrence_index: usize,
    pub outcome: MatchOutcome,
}

/// Configurable conservative matching thresholds and bounded-work parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatcherConfig {
    /// Minimum overall confidence required for `AutoAccepted` via metadata (default `0.90`).
    pub auto_accept_threshold: f64,
    /// Minimum overall confidence required to surface a candidate in `NeedsReview` (default `0.52`).
    pub review_threshold: f64,
    /// Minimum normalized title score required for metadata `AutoAccepted` (default `0.92`).
    pub min_auto_title_score: f64,
    /// Minimum normalized artist score required for metadata `AutoAccepted` (default `0.85`).
    pub min_auto_artist_score: f64,
    /// Maximum duration delta (ms) for metadata `AutoAccepted` when both durations exist (default `10_000`).
    pub max_metadata_duration_diff_ms: u64,
    /// Maximum duration delta (ms) for ISRC `AutoAccepted` sanity check (default `20_000`).
    pub max_isrc_duration_diff_ms: u64,
    /// Minimum confidence lead over a distinct runner-up candidate to avoid ambiguity downgrade.
    pub ambiguity_margin: f64,
    /// Maximum number of candidates retained in `NeedsReview`.
    pub max_review_candidates: usize,
    /// Maximum number of candidates scored per query from posting lists (bounds worst-case CPU).
    pub max_candidates_per_query: usize,
    /// Posting lists longer than this threshold are skipped in union mode (intersected instead).
    pub max_posting_list_scan: usize,
}

impl Default for MatcherConfig {
    fn default() -> Self {
        Self {
            auto_accept_threshold: 0.90,
            review_threshold: 0.52,
            min_auto_title_score: 0.92,
            min_auto_artist_score: 0.85,
            max_metadata_duration_diff_ms: 10_000,
            max_isrc_duration_diff_ms: 20_000,
            ambiguity_margin: 0.03,
            max_review_candidates: 5,
            max_candidates_per_query: 64,
            max_posting_list_scan: 512,
        }
    }
}

/// Pre-normalized representation of a track used both for indexing and querying.
#[derive(Debug, Clone)]
pub struct NormalizedTrackMeta {
    pub base_title: String,
    pub title_tokens: Vec<String>,
    pub title_token_hashes: Vec<u64>,
    pub primary_artist: String,
    pub artists: Vec<String>,
    pub artist_tokens: Vec<String>,
    pub artist_token_hashes: Vec<u64>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub isrc: Option<String>,
    pub qualifiers: QualifierMask,
    pub remix_tokens: Vec<String>,
    pub exact_key_hash: u64,
}

/// Indexed candidate catalog supporting fast, bounded-memory matching at 100k+ scale.
#[derive(Debug, Clone)]
pub struct CandidateIndex {
    destination_provider: Option<ProviderKind>,
    tracks: Vec<TransferTrack>,
    metas: Vec<NormalizedTrackMeta>,
    by_provider_id: HashMap<String, usize>,
    by_isrc: HashMap<String, Vec<u32>>,
    by_exact_key: HashMap<u64, Vec<u32>>,
    by_title_token: HashMap<u64, Vec<u32>>,
    by_artist_token: HashMap<u64, Vec<u32>>,
}

impl CandidateIndex {
    /// Builds an indexed catalog from `candidates`. If `destination_provider` is set, exact
    /// provider ID matches only fire when the source track's `provider_ref.provider` matches it.
    pub fn build(
        candidates: Vec<TransferTrack>,
        destination_provider: Option<ProviderKind>,
    ) -> Self {
        let n = candidates.len();
        let mut metas = Vec::with_capacity(n);
        let mut by_provider_id = HashMap::with_capacity(n);
        let mut by_isrc: HashMap<String, Vec<u32>> = HashMap::with_capacity(n / 2 + 1);
        let mut by_exact_key: HashMap<u64, Vec<u32>> = HashMap::with_capacity(n);
        let mut by_title_token: HashMap<u64, Vec<u32>> = HashMap::with_capacity(n);
        let mut by_artist_token: HashMap<u64, Vec<u32>> = HashMap::with_capacity(n / 2 + 1);

        for (idx, track) in candidates.iter().enumerate() {
            let idx_u32 = idx as u32;
            let meta = normalize_track(track);

            if let Some(pref) = &track.provider_ref {
                if !pref.id.is_empty() {
                    by_provider_id.entry(pref.id.clone()).or_insert(idx);
                }
            }
            if let Some(isrc) = &meta.isrc {
                by_isrc.entry(isrc.clone()).or_default().push(idx_u32);
            }
            if !meta.base_title.is_empty() && !meta.primary_artist.is_empty() {
                by_exact_key
                    .entry(meta.exact_key_hash)
                    .or_default()
                    .push(idx_u32);
            }

            // Deduplicate per-track token insertions so repeated words don't bloat posting lists.
            for &th in &meta.title_token_hashes {
                let list = by_title_token.entry(th).or_default();
                if list.last().copied() != Some(idx_u32) {
                    list.push(idx_u32);
                }
            }
            for &ah in &meta.artist_token_hashes {
                let list = by_artist_token.entry(ah).or_default();
                if list.last().copied() != Some(idx_u32) {
                    list.push(idx_u32);
                }
            }

            metas.push(meta);
        }

        Self {
            destination_provider,
            tracks: candidates,
            metas,
            by_provider_id,
            by_isrc,
            by_exact_key,
            by_title_token,
            by_artist_token,
        }
    }

    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }
}

/// Deterministic, auditable track matcher operating against a [`CandidateIndex`].
#[derive(Debug, Clone)]
pub struct MatchEngine {
    config: MatcherConfig,
}

impl Default for MatchEngine {
    fn default() -> Self {
        Self::new(MatcherConfig::default())
    }
}

impl MatchEngine {
    pub fn new(config: MatcherConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &MatcherConfig {
        &self.config
    }

    /// Matches a slice of tracks preserving exact order and `occurrence_index` (never deduplicates).
    pub fn match_batch(
        &self,
        sources: &[TransferTrack],
        index: &CandidateIndex,
    ) -> Vec<TrackMatchResult> {
        sources
            .iter()
            .enumerate()
            .map(|(i, track)| TrackMatchResult {
                occurrence_index: if track.occurrence_index == 0 {
                    i
                } else {
                    track.occurrence_index
                },
                outcome: self.match_track(track, index),
            })
            .collect()
    }

    /// Matches a single source track against `index` using the 3-stage deterministic cascade.
    pub fn match_track(&self, source: &TransferTrack, index: &CandidateIndex) -> MatchOutcome {
        if index.is_empty() {
            return MatchOutcome::Unmatched {
                reason: MatchReason::NoCandidates,
            };
        }

        // Stage 1: Exact known destination ID.
        if let Some(pref) = &source.provider_ref {
            let provider_matches = match &index.destination_provider {
                Some(dest) => &pref.provider == dest,
                None => true,
            };
            if provider_matches {
                if let Some(&cand_idx) = index.by_provider_id.get(&pref.id) {
                    let src_meta = normalize_track(source);
                    let cand_meta = &index.metas[cand_idx];
                    return MatchOutcome::AutoAccepted(Box::new(CandidateScore {
                        candidate_index: cand_idx,
                        candidate: index.tracks[cand_idx].clone(),
                        confidence: 1.0,
                        strategy: MatchStrategy::ExactDestinationId,
                        breakdown: ScoreBreakdown {
                            title_score: 1.0,
                            artist_score: 1.0,
                            album_score: Some(1.0),
                            duration_score: Some(1.0),
                            duration_diff_ms: duration_diff(
                                src_meta.duration_ms,
                                cand_meta.duration_ms,
                            ),
                            qualifier_compatible: true,
                            source_qualifiers: to_owned_labels(src_meta.qualifiers),
                            candidate_qualifiers: to_owned_labels(cand_meta.qualifiers),
                            notes: vec!["matched by exact destination provider ID".to_string()],
                        },
                    }));
                }
            }
        }

        let src_meta = normalize_track(source);

        // Stage 2: Exact ISRC with mandatory artist, title, duration, and qualifier sanity checks.
        let mut isrc_review_candidates: Vec<CandidateScore> = Vec::new();
        if let Some(isrc) = &src_meta.isrc {
            if let Some(cand_indices) = index.by_isrc.get(isrc) {
                let mut verified_isrc_hits = Vec::new();
                for &idx_u32 in cand_indices {
                    let cand_idx = idx_u32 as usize;
                    let cand_meta = &index.metas[cand_idx];
                    let (score, passes_sanity) =
                        self.evaluate_isrc_candidate(&src_meta, cand_idx, cand_meta, index);
                    if passes_sanity {
                        verified_isrc_hits.push(score);
                    } else {
                        isrc_review_candidates.push(score);
                    }
                }
                if !verified_isrc_hits.is_empty() {
                    verified_isrc_hits.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
                    // If multiple distinct verified ISRC hits exist with identical top score
                    // and conflicting qualifiers or metadata, disambiguate via top score.
                    let best = verified_isrc_hits.remove(0);
                    return MatchOutcome::AutoAccepted(Box::new(best));
                }
            }
        }

        // Stage 3: Indexed normalized metadata lookup.
        let candidate_ids = self.collect_metadata_candidates(&src_meta, index);
        if candidate_ids.is_empty() && isrc_review_candidates.is_empty() {
            return MatchOutcome::Unmatched {
                reason: MatchReason::NoCandidates,
            };
        }

        let mut scored: Vec<(CandidateScore, bool)> = Vec::with_capacity(candidate_ids.len());
        let mut saw_qualifier_mismatch = false;
        let mut saw_artist_mismatch = false;
        let mut saw_duration_mismatch = false;

        for cand_idx in candidate_ids {
            let cand_meta = &index.metas[cand_idx];
            let (cand_score, eligible_auto, fail_reason) =
                self.evaluate_metadata_candidate(&src_meta, cand_idx, cand_meta, index);
            match fail_reason {
                Some(MatchReason::QualifierMismatch(_)) => saw_qualifier_mismatch = true,
                Some(MatchReason::ArtistMismatch) => saw_artist_mismatch = true,
                Some(MatchReason::DurationMismatch) => saw_duration_mismatch = true,
                _ => {}
            }
            if eligible_auto || cand_score.confidence >= self.config.review_threshold {
                scored.push((cand_score, eligible_auto));
            }
        }

        // Merge any ISRC conflict candidates into review pool (avoiding duplicate candidate_index).
        for isrc_cand in isrc_review_candidates {
            if !scored
                .iter()
                .any(|(s, _)| s.candidate_index == isrc_cand.candidate_index)
            {
                scored.push((isrc_cand, false));
            }
        }

        if scored.is_empty() {
            let reason = if saw_qualifier_mismatch {
                MatchReason::QualifierMismatch(
                    "all candidates differed on hard musical qualifiers".to_string(),
                )
            } else if saw_duration_mismatch {
                MatchReason::DurationMismatch
            } else if saw_artist_mismatch {
                MatchReason::ArtistMismatch
            } else {
                MatchReason::NoCandidates
            };
            return MatchOutcome::Unmatched { reason };
        }

        scored.sort_by(|a, b| {
            b.0.confidence
                .total_cmp(&a.0.confidence)
                .then_with(|| b.1.cmp(&a.1))
        });

        let (best_score, best_auto_eligible) = &scored[0];
        if *best_auto_eligible && best_score.confidence >= self.config.auto_accept_threshold {
            // Ambiguity guard: check if runner-up is a distinct track within ambiguity margin.
            let ambiguous = scored.get(1).is_some_and(|(second, second_eligible)| {
                let distinct_id = candidate_id(&best_score.candidate)
                    != candidate_id(&second.candidate);
                distinct_id
                    && *second_eligible
                    && (best_score.confidence - second.confidence) < self.config.ambiguity_margin
            });
            if !ambiguous {
                return MatchOutcome::AutoAccepted(Box::new(scored.remove(0).0));
            }
        }

        let review: Vec<CandidateScore> = scored
            .into_iter()
            .take(self.config.max_review_candidates)
            .map(|(s, _)| s)
            .collect();
        MatchOutcome::NeedsReview(review)
    }

    /// Evaluates a candidate matched by exact ISRC against strict sanity checks.
    fn evaluate_isrc_candidate(
        &self,
        src: &NormalizedTrackMeta,
        cand_idx: usize,
        cand: &NormalizedTrackMeta,
        index: &CandidateIndex,
    ) -> (CandidateScore, bool) {
        let title_score = compute_title_similarity(src, cand);
        let artist_score = compute_artist_similarity(src, cand);
        let album_score = compute_album_similarity(src.album.as_deref(), cand.album.as_deref());
        let dur_diff = duration_diff(src.duration_ms, cand.duration_ms);
        let dur_score = dur_diff.map(duration_diff_to_score);
        let (qual_ok, qual_note) = check_qualifier_compatibility(src, cand);

        let mut notes = vec!["exact ISRC match".to_string()];
        let mut passes = true;

        if !qual_ok {
            passes = false;
            if let Some(n) = qual_note {
                notes.push(format!("ISRC qualifier conflict: {n}"));
            }
        }
        if !src.artists.is_empty() && !cand.artists.is_empty() && artist_score < 0.35 {
            passes = false;
            notes.push(format!(
                "ISRC artist conflict (artist_score={artist_score:.2})"
            ));
        }
        if !src.base_title.is_empty() && !cand.base_title.is_empty() && title_score < 0.35 {
            passes = false;
            notes.push(format!(
                "ISRC title conflict (title_score={title_score:.2})"
            ));
        }
        if let Some(diff) = dur_diff {
            if diff > self.config.max_isrc_duration_diff_ms {
                passes = false;
                notes.push(format!(
                    "ISRC duration sanity mismatch ({diff}ms > {}ms)",
                    self.config.max_isrc_duration_diff_ms
                ));
            }
        }

        let confidence = if passes {
            // High verified confidence; tie-break multiple exact ISRCs by title/artist/duration.
            (0.97 + 0.015 * title_score + 0.01 * artist_score + 0.004 * dur_score.unwrap_or(0.5))
                .min(0.999)
        } else {
            // Downgrade conflicting ISRC firmly below auto-accept threshold into NeedsReview.
            (0.55 + 0.20 * title_score * artist_score).min(0.75)
        };

        (
            CandidateScore {
                candidate_index: cand_idx,
                candidate: index.tracks[cand_idx].clone(),
                confidence,
                strategy: MatchStrategy::ExactIsrc,
                breakdown: ScoreBreakdown {
                    title_score,
                    artist_score,
                    album_score,
                    duration_score: dur_score,
                    duration_diff_ms: dur_diff,
                    qualifier_compatible: qual_ok,
                    source_qualifiers: to_owned_labels(src.qualifiers),
                    candidate_qualifiers: to_owned_labels(cand.qualifiers),
                    notes,
                },
            },
            passes,
        )
    }

    /// Evaluates a candidate found via normalized metadata lookup.
    fn evaluate_metadata_candidate(
        &self,
        src: &NormalizedTrackMeta,
        cand_idx: usize,
        cand: &NormalizedTrackMeta,
        index: &CandidateIndex,
    ) -> (CandidateScore, bool, Option<MatchReason>) {
        let title_score = compute_title_similarity(src, cand);
        let artist_score = compute_artist_similarity(src, cand);
        let album_score = compute_album_similarity(src.album.as_deref(), cand.album.as_deref());
        let dur_diff = duration_diff(src.duration_ms, cand.duration_ms);
        let dur_score = dur_diff.map(duration_diff_to_score);
        let (qual_ok, qual_note) = check_qualifier_compatibility(src, cand);

        let mut notes = Vec::new();
        let mut auto_eligible = true;
        let mut fail_reason = None;

        // Weighted base confidence
        let dur_component = dur_score.unwrap_or(0.78);
        let album_bonus = album_score.map(|a| (a - 0.5) * 0.06).unwrap_or(0.0);
        let mut confidence =
            (0.46 * title_score + 0.40 * artist_score + 0.14 * dur_component + album_bonus)
                .clamp(0.0, 0.985);

        // Soft qualifier handling: Remastered / RadioEdit
        let remaster_diff =
            src.qualifiers.contains(QualifierMask::REMASTERED)
                != cand.qualifiers.contains(QualifierMask::REMASTERED);
        if remaster_diff {
            confidence = (confidence - 0.025).max(0.0);
            notes.push("remastered edition differs (soft penalty)".to_string());
        }
        let radio_diff = src.qualifiers.contains(QualifierMask::RADIO_EDIT)
            != cand.qualifiers.contains(QualifierMask::RADIO_EDIT);
        if radio_diff {
            confidence = (confidence - 0.12).max(0.0);
            auto_eligible = false;
            notes.push("radio edit vs full edition differs (requires review)".to_string());
        }

        // Hard qualifier mismatch strictly blocks auto-accept!
        if !qual_ok {
            auto_eligible = false;
            confidence = (confidence * 0.72).min(0.79);
            let msg = qual_note.unwrap_or_else(|| "hard musical qualifier mismatch".to_string());
            notes.push(msg.clone());
            fail_reason = Some(MatchReason::QualifierMismatch(msg));
        }

        // Strict artist & title floors (prevents same-title / different-artist false positives!)
        if artist_score < self.config.min_auto_artist_score {
            auto_eligible = false;
            if artist_score < 0.35 {
                confidence = (confidence * 0.45).min(0.49);
            }
            if fail_reason.is_none() {
                fail_reason = Some(MatchReason::ArtistMismatch);
            }
            notes.push(format!(
                "artist score {artist_score:.2} below auto-accept floor {:.2}",
                self.config.min_auto_artist_score
            ));
        }

        if title_score < self.config.min_auto_title_score {
            auto_eligible = false;
            notes.push(format!(
                "title score {title_score:.2} below auto-accept floor {:.2}",
                self.config.min_auto_title_score
            ));
        }

        // Duration guard when both sides provide duration
        if let Some(diff) = dur_diff {
            if diff > self.config.max_metadata_duration_diff_ms {
                auto_eligible = false;
                if diff > 30_000 {
                    confidence = (confidence * 0.75).min(0.74);
                } else {
                    confidence = confidence.min(0.84);
                }
                if fail_reason.is_none() {
                    fail_reason = Some(MatchReason::DurationMismatch);
                }
                notes.push(format!(
                    "duration differs by {diff}ms (max auto-accept {}ms)",
                    self.config.max_metadata_duration_diff_ms
                ));
            }
        }

        // If source has NO artist metadata at all, never auto-accept on title alone!
        if src.artists.is_empty() || cand.artists.is_empty() {
            auto_eligible = false;
            confidence = confidence.min(0.78);
            notes.push("missing artist metadata; auto-accept disabled".to_string());
        }

        (
            CandidateScore {
                candidate_index: cand_idx,
                candidate: index.tracks[cand_idx].clone(),
                confidence,
                strategy: MatchStrategy::NormalizedMetadata,
                breakdown: ScoreBreakdown {
                    title_score,
                    artist_score,
                    album_score,
                    duration_score: dur_score,
                    duration_diff_ms: dur_diff,
                    qualifier_compatible: qual_ok,
                    source_qualifiers: to_owned_labels(src.qualifiers),
                    candidate_qualifiers: to_owned_labels(cand.qualifiers),
                    notes,
                },
            },
            auto_eligible,
            fail_reason,
        )
    }

    /// Retrieves a bounded set of candidate indices from `CandidateIndex` for `src`.
    fn collect_metadata_candidates(
        &self,
        src: &NormalizedTrackMeta,
        index: &CandidateIndex,
    ) -> Vec<usize> {
        // Fast path: exact (base_title, primary_artist) hash bucket!
        if !src.base_title.is_empty() && !src.primary_artist.is_empty() {
            if let Some(exact_list) = index.by_exact_key.get(&src.exact_key_hash) {
                let mut exact_hits: Vec<usize> = Vec::with_capacity(exact_list.len());
                for &idx_u32 in exact_list {
                    let idx = idx_u32 as usize;
                    let cm = &index.metas[idx];
                    if cm.base_title == src.base_title && cm.primary_artist == src.primary_artist {
                        exact_hits.push(idx);
                    }
                }
                if !exact_hits.is_empty() {
                    // Check if any exact hit is qualifier-compatible; if so, fast-return!
                    let has_compatible = exact_hits.iter().any(|&idx| {
                        check_qualifier_compatibility(src, &index.metas[idx]).0
                    });
                    if has_compatible || exact_hits.len() >= self.config.max_candidates_per_query {
                        exact_hits.truncate(self.config.max_candidates_per_query);
                        return exact_hits;
                    }
                    // Otherwise fall through and include exact hits plus posting-list hits
                    // so e.g. a matching remix/live candidate with slightly different primary artist
                    // can still be surfaced.
                    return self.collect_via_postings(src, index, exact_hits);
                }
            }
        }

        self.collect_via_postings(src, index, Vec::new())
    }

    fn collect_via_postings(
        &self,
        src: &NormalizedTrackMeta,
        index: &CandidateIndex,
        seed: Vec<usize>,
    ) -> Vec<usize> {
        let mut hit_counts: HashMap<u32, u16> = HashMap::with_capacity(64);
        for idx in seed {
            hit_counts.insert(idx as u32, 100);
        }

        // Gather title posting lists sorted rarest-first.
        let mut title_lists: Vec<&[u32]> = src
            .title_token_hashes
            .iter()
            .filter_map(|h| index.by_title_token.get(h).map(Vec::as_slice))
            .collect();
        title_lists.sort_by_key(|l| l.len());

        // Gather artist posting lists sorted rarest-first.
        let mut artist_lists: Vec<&[u32]> = src
            .artist_token_hashes
            .iter()
            .filter_map(|h| index.by_artist_token.get(h).map(Vec::as_slice))
            .collect();
        artist_lists.sort_by_key(|l| l.len());

        // Preferred path: intersect rarest artist posting list with rarest title posting list
        // when posting lists are large, keeping work tightly bounded even on 100k catalogs!
        if let (Some(rarest_title), Some(rarest_artist)) =
            (title_lists.first().copied(), artist_lists.first().copied())
        {
            if rarest_title.len() > self.config.max_posting_list_scan
                || rarest_artist.len() > self.config.max_posting_list_scan
            {
                let (smaller, larger) = if rarest_title.len() <= rarest_artist.len() {
                    (rarest_title, rarest_artist)
                } else {
                    (rarest_artist, rarest_title)
                };
                for &cand in smaller.iter().take(self.config.max_posting_list_scan * 4) {
                    if larger.binary_search(&cand).is_ok() {
                        *hit_counts.entry(cand).or_insert(0) += 6;
                    }
                }
            }
        }

        // Accumulate from rarest bounded title lists (weight 3)
        for list in title_lists.iter().take(4) {
            if list.len() <= self.config.max_posting_list_scan {
                for &cand in *list {
                    *hit_counts.entry(cand).or_insert(0) += 3;
                }
            }
        }

        // Accumulate from rarest bounded artist lists (weight 2)
        for list in artist_lists.iter().take(3) {
            if list.len() <= self.config.max_posting_list_scan {
                for &cand in *list {
                    *hit_counts.entry(cand).or_insert(0) += 2;
                }
            }
        }

        if hit_counts.is_empty() {
            return Vec::new();
        }

        let mut ranked: Vec<(u32, u16)> = hit_counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranked.truncate(self.config.max_candidates_per_query);
        ranked.into_iter().map(|(id, _)| id as usize).collect()
    }
}

/// Normalizes a [`TransferTrack`] into canonical tokens, extracted featured artists,
/// musical qualifiers, remixer tokens, and compact hash keys.
pub fn normalize_track(track: &TransferTrack) -> NormalizedTrackMeta {
    let (base_title, qualifiers, extracted_feats, remix_tokens) =
        parse_title_and_qualifiers(&track.title);

    let mut artists: Vec<String> = Vec::with_capacity(track.artists.len() + extracted_feats.len());
    for raw in &track.artists {
        for part in split_artist_credit(raw) {
            let norm = normalize_artist_name(&part);
            if !norm.is_empty() && !artists.contains(&norm) {
                artists.push(norm);
            }
        }
    }
    for feat in extracted_feats {
        let norm = normalize_artist_name(&feat);
        if !norm.is_empty() && !artists.contains(&norm) {
            artists.push(norm);
        }
    }

    // Also inspect album name for explicit Karaoke/Tribute/Live markers if title lacked them
    // ONLY for unmistakable signals like "karaoke" or "live at/in/from".
    let mut final_qualifiers = qualifiers;
    if let Some(album) = &track.album {
        let folded_album = fold_text(album);
        if folded_album.contains("karaoke") {
            final_qualifiers.insert(QualifierMask::KARAOKE);
        }
    }

    let primary_artist = artists.first().cloned().unwrap_or_default();
    let title_tokens = tokenize(&base_title);
    let title_token_hashes = title_tokens.iter().map(|t| fnv1a64(t.as_bytes())).collect();

    let mut artist_tokens = Vec::new();
    let mut seen_at = HashSet::new();
    for a in &artists {
        for tok in tokenize(a) {
            if seen_at.insert(tok.clone()) {
                artist_tokens.push(tok);
            }
        }
    }
    let artist_token_hashes = artist_tokens
        .iter()
        .map(|t| fnv1a64(t.as_bytes()))
        .collect();

    let album = track
        .album
        .as_deref()
        .map(fold_text)
        .filter(|s| !s.is_empty());

    let exact_key_hash = hash_pair(&base_title, &primary_artist);

    NormalizedTrackMeta {
        base_title,
        title_tokens,
        title_token_hashes,
        primary_artist,
        artists,
        artist_tokens,
        artist_token_hashes,
        album,
        duration_ms: track.duration_ms,
        isrc: track.normalized_isrc(),
        qualifiers: final_qualifiers,
        remix_tokens,
        exact_key_hash,
    }
}

/// Parses a raw track title into `(normalized_base_title, qualifiers, featured_artists, remix_tokens)`.
pub fn parse_title_and_qualifiers(
    raw_title: &str,
) -> (String, QualifierMask, Vec<String>, Vec<String>) {
    let mut qualifiers = QualifierMask::NONE;
    let mut featured_artists = Vec::new();
    let mut remix_tokens = Vec::new();

    // 1. Extract parenthetical (...) and bracketed [...] segments.
    let mut main_buf = String::with_capacity(raw_title.len());
    let mut segments: Vec<String> = Vec::new();
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    let mut current_seg = String::new();

    for ch in raw_title.chars() {
        match ch {
            '(' if depth_brack == 0 => {
                if depth_paren == 0 {
                    current_seg.clear();
                } else {
                    current_seg.push(ch);
                }
                depth_paren += 1;
            }
            ')' if depth_brack == 0 && depth_paren > 0 => {
                depth_paren -= 1;
                if depth_paren == 0 {
                    segments.push(current_seg.trim().to_string());
                    current_seg.clear();
                    main_buf.push(' ');
                } else {
                    current_seg.push(ch);
                }
            }
            '[' if depth_paren == 0 => {
                if depth_brack == 0 {
                    current_seg.clear();
                } else {
                    current_seg.push(ch);
                }
                depth_brack += 1;
            }
            ']' if depth_paren == 0 && depth_brack > 0 => {
                depth_brack -= 1;
                if depth_brack == 0 {
                    segments.push(current_seg.trim().to_string());
                    current_seg.clear();
                    main_buf.push(' ');
                } else {
                    current_seg.push(ch);
                }
            }
            _ => {
                if depth_paren > 0 || depth_brack > 0 {
                    current_seg.push(ch);
                } else {
                    main_buf.push(ch);
                }
            }
        }
    }
    if !current_seg.trim().is_empty() {
        main_buf.push(' ');
        main_buf.push_str(&current_seg);
    }

    // 2. Inspect parenthetical/bracketed segments: extract qualifiers, featured artists, or keep
    //    substantive subtitle parts if neither qualifier nor feat nor benign noise.
    let mut retained_subtitles = Vec::new();
    for seg in segments {
        let folded = fold_text(&seg);
        if folded.is_empty() {
            continue;
        }
        if let Some(feats) = extract_featured_clause(&folded) {
            featured_artists.extend(feats);
            continue;
        }
        let (seg_quals, seg_remix_toks, is_noise_only) = detect_qualifiers_in_segment(&folded);
        if !seg_quals.is_empty() || is_noise_only {
            qualifiers.insert(seg_quals);
            remix_tokens.extend(seg_remix_toks);
        } else {
            retained_subtitles.push(folded);
        }
    }

    // 3. Split hyphen/em-dash/pipe suffix segments on main title (e.g., "Song - Live 1994",
    //    "Song - 2011 Remaster", "Song - Sped Up").
    let mut main_parts = split_dash_segments(&main_buf);
    let mut base_raw = if main_parts.is_empty() {
        String::new()
    } else {
        main_parts.remove(0)
    };
    for suffix in main_parts {
        let folded = fold_text(&suffix);
        if folded.is_empty() {
            continue;
        }
        if let Some(feats) = extract_featured_clause(&folded) {
            featured_artists.extend(feats);
            continue;
        }
        let (seg_quals, seg_remix_toks, is_noise_only) = detect_qualifiers_in_segment(&folded);
        if !seg_quals.is_empty() || is_noise_only {
            qualifiers.insert(seg_quals);
            remix_tokens.extend(seg_remix_toks);
        } else {
            base_raw.push(' ');
            base_raw.push_str(&suffix);
        }
    }

    // 4. Extract inline "feat. X" / "ft. X" / "featuring X" from base title.
    let folded_main = fold_text(&base_raw);
    let (mut base_title, inline_feats) = strip_inline_featured(&folded_main);
    featured_artists.extend(inline_feats);

    // 5. Detect trailing unqualified suffixes directly at the end of title (e.g., "Song Sped Up",
    //    "Song Remix", "Song Acoustic", "Song Instrumental", "Song Official Music Video")
    //    WITHOUT falsely stripping leading words like "Live Forever" or "Cover Me".
    let (stripped_base, trailing_quals) = strip_trailing_qualifiers(&base_title);
    base_title = stripped_base;
    qualifiers.insert(trailing_quals);

    for sub in retained_subtitles {
        if !sub.is_empty() {
            if !base_title.is_empty() {
                base_title.push(' ');
            }
            base_title.push_str(&sub);
        }
    }

    base_title = collapse_spaces(&base_title);
    remix_tokens.sort();
    remix_tokens.dedup();
    (base_title, qualifiers, featured_artists, remix_tokens)
}

/// Checks whether two tracks are compatible on hard musical qualifiers (and remixers).
pub fn check_qualifier_compatibility(
    src: &NormalizedTrackMeta,
    cand: &NormalizedTrackMeta,
) -> (bool, Option<String>) {
    let src_hard = src.qualifiers.hard_bits();
    let cand_hard = cand.qualifiers.hard_bits();
    if src_hard != cand_hard {
        let s_lbl = src.qualifiers.labels().join(",");
        let c_lbl = cand.qualifiers.labels().join(",");
        return (
            false,
            Some(format!(
                "qualifier mismatch: source=[{s_lbl}] vs candidate=[{c_lbl}]"
            )),
        );
    }

    // If BOTH are remixes and both identify a remixer, require remixer overlap!
    if src.qualifiers.contains(QualifierMask::REMIX)
        && !src.remix_tokens.is_empty()
        && !cand.remix_tokens.is_empty()
    {
        let overlap = token_jaccard(&src.remix_tokens, &cand.remix_tokens);
        if overlap < 0.5 {
            return (
                false,
                Some(format!(
                    "different remixer: source={:?} vs candidate={:?}",
                    src.remix_tokens, cand.remix_tokens
                )),
            );
        }
    }

    (true, None)
}

fn detect_qualifiers_in_segment(folded: &str) -> (QualifierMask, Vec<String>, bool) {
    let mut mask = QualifierMask::NONE;
    let mut remix_tokens = Vec::new();
    let padded = format!(" {folded} ");

    // Benign streaming upload markers (stripped without marking MusicVideo)
    let is_benign_audio = folded == "official audio"
        || folded == "audio"
        || folded == "hq"
        || folded == "hd"
        || folded == "lyrics"
        || folded == "with lyrics"
        || folded == "album version"
        || folded == "original mix"
        || folded == "original version";

    // Music Video / Lyric Video / Visualizer
    if contains_any(
        &padded,
        &[
            " music video ",
            " official video ",
            " official music video ",
            " lyric video ",
            " official lyric video ",
            " visualizer ",
            " official visualizer ",
            " mv ",
            " m v ",
            " video clip ",
        ],
    ) {
        mask.insert(QualifierMask::MUSIC_VIDEO);
    }

    // Live
    if contains_any(
        &padded,
        &[
            " live ",
            " live at ",
            " live in ",
            " live from ",
            " live on ",
            " unplugged ",
            " in concert ",
            " bbc session ",
            " tiny desk ",
            " session ",
        ],
    ) {
        mask.insert(QualifierMask::LIVE);
    }

    // Acoustic
    if contains_any(&padded, &[" acoustic ", " stripped "]) {
        mask.insert(QualifierMask::ACOUSTIC);
    }

    // Remix / Club Mix / Dub / Rework / Bootleg / Mashup / Extended Mix
    if contains_any(
        &padded,
        &[
            " remix ",
            " rmx ",
            " club mix ",
            " dub mix ",
            " vip mix ",
            " rework ",
            " bootleg ",
            " mashup ",
            " extended mix ",
            " flip ",
        ],
    ) {
        mask.insert(QualifierMask::REMIX);
        for tok in tokenize(folded) {
            if !matches!(
                tok.as_str(),
                "remix"
                    | "rmx"
                    | "club"
                    | "dub"
                    | "vip"
                    | "mix"
                    | "rework"
                    | "bootleg"
                    | "mashup"
                    | "extended"
                    | "flip"
                    | "edit"
                    | "version"
                    | "the"
                    | "by"
                    | "official"
                    | "radio"
            ) {
                remix_tokens.push(tok);
            }
        }
    }

    // Instrumental
    if contains_any(&padded, &[" instrumental ", " inst "]) {
        mask.insert(QualifierMask::INSTRUMENTAL);
    }

    // Clean / Explicit
    if contains_any(&padded, &[" clean ", " clean version ", " clean edit ", " edited "]) {
        mask.insert(QualifierMask::CLEAN);
    }
    if contains_any(&padded, &[" explicit ", " explicit version "]) {
        mask.insert(QualifierMask::EXPLICIT);
    }

    // Sped Up / Nightcore
    if contains_any(
        &padded,
        &[" sped up ", " speed up ", " nightcore ", " fast version ", " spedup "],
    ) {
        mask.insert(QualifierMask::SPED_UP);
    }

    // Slowed / Slowed + Reverb
    if contains_any(
        &padded,
        &[" slowed ", " slowed reverb ", " slowed and reverb ", " chopped and screwed "],
    ) {
        mask.insert(QualifierMask::SLOWED);
    }

    // Remastered
    if contains_any(&padded, &[" remaster ", " remastered "]) {
        mask.insert(QualifierMask::REMASTERED);
    }

    // Radio Edit / Single Edit
    if contains_any(&padded, &[" radio edit ", " single edit ", " single version "]) {
        mask.insert(QualifierMask::RADIO_EDIT);
    }

    // Karaoke
    if contains_any(&padded, &[" karaoke ", " backing track ", " in the style of "]) {
        mask.insert(QualifierMask::KARAOKE);
    }

    // Cover / Tribute
    if contains_any(
        &padded,
        &[
            " cover ",
            " tribute ",
            " originally performed by ",
            " piano cover ",
            " guitar cover ",
            " metal cover ",
            " violin cover ",
        ],
    ) {
        mask.insert(QualifierMask::COVER);
    }

    // Demo
    if contains_any(&padded, &[" demo ", " demo version "]) {
        mask.insert(QualifierMask::DEMO);
    }

    (mask, remix_tokens, is_benign_audio && mask.is_empty())
}

fn strip_trailing_qualifiers(base: &str) -> (String, QualifierMask) {
    let mut current = base.trim().to_string();
    let mut mask = QualifierMask::NONE;

    // Multi-word or unmistakable trailing qualifier phrases (only matched when title has a
    // non-empty prefix before the phrase, preventing stripping of "Live Forever", "Cover Me", etc.)
    let rules: &[(&str, QualifierMask)] = &[
        (" official music video", QualifierMask::MUSIC_VIDEO),
        (" official lyric video", QualifierMask::MUSIC_VIDEO),
        (" official video", QualifierMask::MUSIC_VIDEO),
        (" music video", QualifierMask::MUSIC_VIDEO),
        (" lyric video", QualifierMask::MUSIC_VIDEO),
        (" slowed and reverb", QualifierMask::SLOWED),
        (" slowed reverb", QualifierMask::SLOWED),
        (" sped up version", QualifierMask::SPED_UP),
        (" sped up", QualifierMask::SPED_UP),
        (" speed up", QualifierMask::SPED_UP),
        (" nightcore", QualifierMask::SPED_UP),
        (" slowed", QualifierMask::SLOWED),
        (" instrumental", QualifierMask::INSTRUMENTAL),
        (" karaoke", QualifierMask::KARAOKE),
        (" radio edit", QualifierMask::RADIO_EDIT),
        (" acoustic version", QualifierMask::ACOUSTIC),
        (" acoustic", QualifierMask::ACOUSTIC),
        (" unplugged", QualifierMask::LIVE),
        (" remastered", QualifierMask::REMASTERED),
        (" remaster", QualifierMask::REMASTERED),
        (" remix", QualifierMask::REMIX),
        (" clean version", QualifierMask::CLEAN),
        (" explicit version", QualifierMask::EXPLICIT),
        (" official audio", QualifierMask::NONE),
    ];

    loop {
        let mut changed = false;
        for &(suffix, q) in rules {
            if let Some(prefix) = current.strip_suffix(suffix) {
                let trimmed = prefix.trim();
                if !trimmed.is_empty() {
                    current = trimmed.to_string();
                    mask.insert(q);
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }

    (current, mask)
}

fn extract_featured_clause(folded: &str) -> Option<Vec<String>> {
    for prefix in ["feat ", "ft ", "featuring ", "with "] {
        if let Some(rest) = folded.strip_prefix(prefix) {
            let parts = split_artist_credit(rest);
            if !parts.is_empty() {
                return Some(parts);
            }
        }
    }
    None
}

fn strip_inline_featured(folded: &str) -> (String, Vec<String>) {
    for marker in [" feat ", " ft ", " featuring "] {
        if let Some(pos) = folded.find(marker) {
            let left = folded[..pos].trim().to_string();
            let right = folded[pos + marker.len()..].trim();
            if !left.is_empty() && !right.is_empty() {
                return (left, split_artist_credit(right));
            }
        }
    }
    (folded.to_string(), Vec::new())
}

fn split_dash_segments(raw: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let is_sep = i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_whitespace()
            && chars[i + 1].is_whitespace()
            && matches!(chars[i], '-' | '–' | '—' | '|');
        if is_sep {
            parts.push(current.trim().to_string());
            current.clear();
            i += 1;
            continue;
        }
        current.push(chars[i]);
        i += 1;
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

fn split_artist_credit(raw: &str) -> Vec<String> {
    let folded = fold_text(raw);
    if folded.is_empty() {
        return Vec::new();
    }
    let mut result = Vec::new();
    let mut current = String::new();
    let tokens: Vec<&str> = folded.split_whitespace().collect();
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        if matches!(tok, "feat" | "ft" | "featuring" | "and" | "x" | "vs")
            && !current.trim().is_empty()
            && i + 1 < tokens.len()
        {
            result.push(current.trim().to_string());
            current.clear();
            i += 1;
            continue;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(tok);
        i += 1;
    }
    if !current.trim().is_empty() {
        result.push(current.trim().to_string());
    }
    if result.is_empty() {
        vec![folded]
    } else {
        result
    }
}

fn normalize_artist_name(raw: &str) -> String {
    let folded = fold_text(raw);
    // Strip YouTube " - Topic" auto-generated channel suffix and leading "the " for artist parity.
    let without_topic = folded.strip_suffix(" topic").unwrap_or(&folded).trim();
    let without_the = without_topic
        .strip_prefix("the ")
        .filter(|rest| !rest.is_empty())
        .unwrap_or(without_topic);
    without_the.to_string()
}

/// Unicode-aware casefold, Latin diacritic & ligature folding, Cyrillic/Greek transliteration,
/// and punctuation normalization into clean lowercase alphanumeric tokens separated by single spaces.
pub fn fold_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;

    for raw_ch in input.chars() {
        // Strip Unicode combining diacritical marks (handles NFD decomposed input cleanly!)
        if matches!(
            raw_ch as u32,
            0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0xFE20..=0xFE2F
        ) {
            continue;
        }
        // Strip apostrophes inside contractions (don't -> dont)
        if matches!(raw_ch, '\'' | '\u{2018}' | '\u{2019}' | '`') {
            continue;
        }
        // Turn `&` and `+` into space so `"A & B"` and `"A + B"` tokenize consistently
        if matches!(raw_ch, '&' | '+') {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }

        for lower in raw_ch.to_lowercase() {
            if let Some(mapped) = fold_char(lower) {
                out.push_str(mapped);
                prev_space = false;
            } else if lower.is_alphanumeric() {
                out.push(lower);
                prev_space = false;
            } else if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        }
    }

    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn fold_char(c: char) -> Option<&'static str> {
    match c {
        // Latin diacritics & ligatures
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' => Some("a"),
        'æ' => Some("ae"),
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
        'ď' | 'đ' | 'ð' => Some("d"),
        'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => Some("e"),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => Some("g"),
        'ĥ' | 'ħ' => Some("h"),
        'í' | 'ì' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => Some("i"),
        'ĵ' => Some("j"),
        'ķ' => Some("k"),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => Some("l"),
        'ñ' | 'ń' | 'ņ' | 'ň' => Some("n"),
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ŏ' | 'ő' => Some("o"),
        'œ' => Some("oe"),
        'ŕ' | 'ŗ' | 'ř' => Some("r"),
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => Some("s"),
        'ß' => Some("ss"),
        'ţ' | 'ť' | 'ŧ' | 'ț' => Some("t"),
        'þ' => Some("th"),
        'ú' | 'ù' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => Some("u"),
        'ŵ' => Some("w"),
        'ý' | 'ÿ' | 'ŷ' => Some("y"),
        'ź' | 'ż' | 'ž' => Some("z"),
        // Cyrillic -> Latin transliteration
        'а' => Some("a"),
        'б' => Some("b"),
        'в' => Some("v"),
        'г' => Some("g"),
        'д' => Some("d"),
        'е' | 'ё' | 'є' => Some("e"),
        'ж' => Some("zh"),
        'з' => Some("z"),
        'и' | 'і' | 'ї' => Some("i"),
        'й' => Some("y"),
        'к' => Some("k"),
        'л' => Some("l"),
        'м' => Some("m"),
        'н' => Some("n"),
        'о' => Some("o"),
        'п' => Some("p"),
        'р' => Some("r"),
        'с' => Some("s"),
        'т' => Some("t"),
        'у' => Some("u"),
        'ф' => Some("f"),
        'х' => Some("kh"),
        'ц' => Some("ts"),
        'ч' => Some("ch"),
        'ш' => Some("sh"),
        'щ' => Some("shch"),
        'ъ' | 'ь' => Some(""),
        'ы' => Some("y"),
        'э' => Some("e"),
        'ю' => Some("yu"),
        'я' => Some("ya"),
        // Greek -> Latin transliteration
        'α' | 'ά' => Some("a"),
        'β' => Some("b"),
        'γ' => Some("g"),
        'δ' => Some("d"),
        'ε' | 'έ' => Some("e"),
        'ζ' => Some("z"),
        'η' | 'ή' => Some("i"),
        'θ' => Some("th"),
        'ι' | 'ί' | 'ϊ' | 'ΐ' => Some("i"),
        'κ' => Some("k"),
        'λ' => Some("l"),
        'μ' => Some("m"),
        'ν' => Some("n"),
        'ξ' => Some("x"),
        'ο' | 'ό' => Some("o"),
        'π' => Some("p"),
        'ρ' => Some("r"),
        'σ' | 'ς' => Some("s"),
        'τ' => Some("t"),
        'υ' | 'ύ' | 'ϋ' | 'ΰ' => Some("y"),
        'φ' => Some("f"),
        'χ' => Some("ch"),
        'ψ' => Some("ps"),
        'ω' | 'ώ' => Some("o"),
        _ => None,
    }
}

fn tokenize(folded: &str) -> Vec<String> {
    folded
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn compute_title_similarity(src: &NormalizedTrackMeta, cand: &NormalizedTrackMeta) -> f64 {
    if src.base_title.is_empty() || cand.base_title.is_empty() {
        return 0.0;
    }
    if src.base_title == cand.base_title {
        return 1.0;
    }
    let jaccard = token_jaccard(&src.title_tokens, &cand.title_tokens);
    let edit = normalized_levenshtein(&src.base_title, &cand.base_title);
    // Conservative blend: penalizes extra/missing words (like "Part 2") while tolerating tiny typos
    0.55 * jaccard + 0.45 * edit
}

fn compute_artist_similarity(src: &NormalizedTrackMeta, cand: &NormalizedTrackMeta) -> f64 {
    if src.artists.is_empty() || cand.artists.is_empty() {
        return 0.0;
    }
    // Exact primary artist match + multi-artist set overlap
    let exact_primary = src.primary_artist == cand.primary_artist;
    if exact_primary && src.artists.len() == 1 && cand.artists.len() == 1 {
        return 1.0;
    }

    // Count how many artists match across lists (order-insensitive for multi-artist collabs)
    let mut matched_src = 0usize;
    for sa in &src.artists {
        if cand
            .artists
            .iter()
            .any(|ca| ca == sa || normalized_levenshtein(sa, ca) >= 0.90)
        {
            matched_src += 1;
        }
    }
    let artist_coverage = matched_src as f64 / src.artists.len().max(cand.artists.len()) as f64;
    let tok_jaccard = token_jaccard(&src.artist_tokens, &cand.artist_tokens);
    let primary_edit = normalized_levenshtein(&src.primary_artist, &cand.primary_artist);

    if exact_primary {
        // Primary artist matches exactly; e.g. missing or added featured credit gets ~0.88..1.0
        (0.75 + 0.25 * artist_coverage.max(tok_jaccard)).min(1.0)
    } else if matched_src == src.artists.len() && matched_src == cand.artists.len() {
        // Same exact set of artists in reversed order (e.g. ["B", "A"] vs ["A", "B"])
        0.96
    } else if matched_src > 0 {
        // Shared artist in multi-artist track: check whether primary artist is also present in other
        let src_primary_present = cand.artists.iter().any(|c| c == &src.primary_artist);
        let cand_primary_present = src.artists.iter().any(|s| s == &cand.primary_artist);
        if src_primary_present && cand_primary_present {
            (0.82 + 0.16 * artist_coverage).min(0.98)
        } else {
            (0.55 * artist_coverage + 0.45 * tok_jaccard).min(0.82)
        }
    } else {
        (0.5 * primary_edit + 0.5 * tok_jaccard).min(0.84)
    }
}

fn compute_album_similarity(src_album: Option<&str>, cand_album: Option<&str>) -> Option<f64> {
    let (a, b) = (src_album?, cand_album?);
    if a == b {
        return Some(1.0);
    }
    let ta = tokenize(a);
    let tb = tokenize(b);
    Some(0.6 * token_jaccard(&ta, &tb) + 0.4 * normalized_levenshtein(a, b))
}

fn duration_diff(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    Some(a?.abs_diff(b?))
}

fn duration_diff_to_score(diff_ms: u64) -> f64 {
    match diff_ms {
        0..=2_000 => 1.0,
        2_001..=5_000 => 0.94,
        5_001..=10_000 => 0.82,
        10_001..=15_000 => 0.58,
        15_001..=30_000 => 0.30,
        _ => 0.0,
    }
}

fn token_jaccard(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() && b.is_empty() {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let set_a: HashSet<&str> = a.iter().map(String::as_str).collect();
    let set_b: HashSet<&str> = b.iter().map(String::as_str).collect();
    let inter = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    if union == 0 {
        0.0
    } else {
        inter as f64 / union as f64
    }
}

fn normalized_levenshtein(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let max_len = a_chars.len().max(b_chars.len());
    if max_len == 0 {
        return 1.0;
    }
    // Fast length-ratio early exit
    let len_diff = a_chars.len().abs_diff(b_chars.len());
    if len_diff * 2 > max_len {
        return 1.0 - (len_diff as f64 / max_len as f64);
    }

    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];

    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    1.0 - (prev[b_chars.len()] as f64 / max_len as f64)
}

fn candidate_id(track: &TransferTrack) -> Option<&str> {
    track.provider_ref.as_ref().map(|p| p.id.as_str())
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

fn collapse_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn to_owned_labels(mask: QualifierMask) -> Vec<String> {
    mask.labels().into_iter().map(ToString::to_string).collect()
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn hash_pair(a: &str, b: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &byte in a.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^= 0x1f;
    hash = hash.wrapping_mul(0x100000001b3);
    for &byte in b.as_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::schema::ProviderTrackRef;

    fn mk_track(
        id: &str,
        title: &str,
        artists: &[&str],
        album: Option<&str>,
        dur_ms: Option<u64>,
        isrc: Option<&str>,
    ) -> TransferTrack {
        let mut t = TransferTrack::new(
            title,
            artists.iter().map(|s| (*s).to_string()).collect(),
        )
        .with_provider_ref(ProviderTrackRef::new(ProviderKind::YouTubeMusic, id));
        if let Some(al) = album {
            t = t.with_album(al);
        }
        if let Some(d) = dur_ms {
            t = t.with_duration_ms(d);
        }
        if let Some(i) = isrc {
            t = t.with_isrc(i);
        }
        t
    }

    #[test]
    fn exact_destination_id_and_verified_isrc_cascade() {
        let cand = mk_track(
            "yt_abc123456",
            "Bohemian Rhapsody",
            &["Queen"],
            Some("A Night at the Opera"),
            Some(354_000),
            Some("GBUM71029604"),
        );
        let index = CandidateIndex::build(vec![cand], Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        // 1. Exact destination ID
        let by_id = TransferTrack::new("Unrelated Local Name", vec!["Other".into()])
            .with_provider_ref(ProviderTrackRef::new(
                ProviderKind::YouTubeMusic,
                "yt_abc123456",
            ));
        match engine.match_track(&by_id, &index) {
            MatchOutcome::AutoAccepted(s) => {
                assert_eq!(s.strategy, MatchStrategy::ExactDestinationId);
                assert_eq!(s.confidence, 1.0);
            }
            other => panic!("expected ExactDestinationId, got {other:?}"),
        }

        // 2. Exact ISRC passing sanity check
        let by_isrc = TransferTrack::new("Bohemian Rhapsody", vec!["Queen".into()])
            .with_duration_ms(355_000)
            .with_isrc("GB-UM7-10-29604");
        match engine.match_track(&by_isrc, &index) {
            MatchOutcome::AutoAccepted(s) => {
                assert_eq!(s.strategy, MatchStrategy::ExactIsrc);
                assert!(s.confidence >= 0.97);
            }
            other => panic!("expected ExactIsrc AutoAccepted, got {other:?}"),
        }
    }

    #[test]
    fn conflicting_isrc_is_never_auto_accepted() {
        let cand = mk_track(
            "yt_conflict1",
            "Completely Different Song",
            &["Wrong Artist"],
            None,
            Some(200_000),
            Some("USRC17607839"),
        );
        let index = CandidateIndex::build(vec![cand], Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        let src = TransferTrack::new("Hotel California", vec!["Eagles".into()])
            .with_duration_ms(391_000)
            .with_isrc("USRC17607839");
        let outcome = engine.match_track(&src, &index);
        assert!(
            !matches!(outcome, MatchOutcome::AutoAccepted(_)),
            "conflicting ISRC MUST NOT auto-accept, got {outcome:?}"
        );
    }

    #[test]
    fn unicode_diacritics_nfd_and_cyrillic_transliteration() {
        let candidates = vec![
            mk_track(
                "c1",
                "Deja Vu",
                &["Beyonce"],
                None,
                Some(240_000),
                None,
            ),
            mk_track(
                "c2",
                "Gruppa Krovi",
                &["Kino"],
                None,
                Some(285_000),
                None,
            ),
            mk_track(
                "c3",
                "Uber den Wolken",
                &["Reinhard Mey"],
                None,
                Some(228_000),
                None,
            ),
        ];
        let index = CandidateIndex::build(candidates, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        // NFC accented + NFD decomposed accented
        let q1 = TransferTrack::new("De\u{0301}ja\u{0300} Vu", vec!["Beyoncé".into()])
            .with_duration_ms(240_500);
        assert!(matches!(
            engine.match_track(&q1, &index),
            MatchOutcome::AutoAccepted(s) if s.candidate.provider_ref.as_ref().unwrap().id == "c1"
        ));

        // Cyrillic -> Latin
        let q2 = TransferTrack::new("Группа Крови", vec!["Кино".into()])
            .with_duration_ms(285_000);
        assert!(matches!(
            engine.match_track(&q2, &index),
            MatchOutcome::AutoAccepted(s) if s.candidate.provider_ref.as_ref().unwrap().id == "c2"
        ));

        // German umlaut
        let q3 = TransferTrack::new("Über den Wolken", vec!["Reinhard Mey".into()])
            .with_duration_ms(228_000);
        assert!(matches!(
            engine.match_track(&q3, &index),
            MatchOutcome::AutoAccepted(s) if s.candidate.provider_ref.as_ref().unwrap().id == "c3"
        ));
    }

    #[test]
    fn rejects_same_title_different_artist_and_common_names() {
        let candidates = vec![
            mk_track("c1", "Hello", &["Lionel Richie"], None, Some(249_000), None),
            mk_track("c2", "Hello", &["Martin Solveig"], None, Some(191_000), None),
            mk_track("c3", "Love", &["John Lennon"], None, Some(201_000), None),
        ];
        let index = CandidateIndex::build(candidates, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        let adele = TransferTrack::new("Hello", vec!["Adele".into()]).with_duration_ms(295_000);
        assert!(
            !matches!(engine.match_track(&adele, &index), MatchOutcome::AutoAccepted(_)),
            "must never match Adele's Hello to Lionel Richie's Hello"
        );

        let lana = TransferTrack::new("Love", vec!["Lana Del Rey".into()]).with_duration_ms(272_000);
        assert!(
            !matches!(engine.match_track(&lana, &index), MatchOutcome::AutoAccepted(_)),
            "common title with different artist must never auto-accept"
        );
    }

    #[test]
    fn preserves_and_enforces_all_musical_qualifiers() {
        let variant_titles = [
            ("v_live", "Everlong (Live at Wembley)"),
            ("v_acoustic", "Everlong (Acoustic)"),
            ("v_remix", "Everlong (Tiesto Remix)"),
            ("v_inst", "Everlong (Instrumental)"),
            ("v_sped", "Everlong (Sped Up)"),
            ("v_slow", "Everlong (Slowed + Reverb)"),
            ("v_karaoke", "Everlong (Karaoke Version)"),
            ("v_cover", "Everlong (Piano Cover)"),
            ("v_mv", "Everlong (Official Music Video)"),
            ("v_clean", "Everlong (Clean Version)"),
            ("v_explicit", "Everlong (Explicit)"),
        ];
        let candidates: Vec<TransferTrack> = variant_titles
            .iter()
            .map(|(id, title)| {
                mk_track(id, title, &["Foo Fighters"], None, Some(250_000), None)
            })
            .collect();
        let index = CandidateIndex::build(candidates, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        // Studio query MUST NOT auto-accept ANY live/acoustic/remix/instrumental/sped-up/etc. variant!
        let studio =
            TransferTrack::new("Everlong", vec!["Foo Fighters".into()]).with_duration_ms(250_000);
        let outcome = engine.match_track(&studio, &index);
        assert!(
            !matches!(outcome, MatchOutcome::AutoAccepted(_)),
            "studio audio must never auto-accept a qualified variant: {outcome:?}"
        );

        // Matching Live -> Live and Acoustic -> Acoustic SHOULD auto-accept!
        let live_query = TransferTrack::new("Everlong - Live", vec!["Foo Fighters".into()])
            .with_duration_ms(250_000);
        assert!(matches!(
            engine.match_track(&live_query, &index),
            MatchOutcome::AutoAccepted(s) if s.candidate.provider_ref.as_ref().unwrap().id == "v_live"
        ));

        let acoustic_query = TransferTrack::new("Everlong (Acoustic)", vec!["Foo Fighters".into()])
            .with_duration_ms(250_000);
        assert!(matches!(
            engine.match_track(&acoustic_query, &index),
            MatchOutcome::AutoAccepted(s) if s.candidate.provider_ref.as_ref().unwrap().id == "v_acoustic"
        ));

        // Different remixer MUST NOT auto-accept!
        let other_remix =
            TransferTrack::new("Everlong (Skrillex Remix)", vec!["Foo Fighters".into()])
                .with_duration_ms(250_000);
        assert!(!matches!(
            engine.match_track(&other_remix, &index),
            MatchOutcome::AutoAccepted(_)
        ));

        // Title starting with "Live" ("Live Forever") is NOT tagged as live qualifier!
        let (_, q, _, _) = parse_title_and_qualifiers("Live Forever");
        assert!(!q.contains(QualifierMask::LIVE));
    }

    #[test]
    fn multi_artist_repeated_tracks_and_empty_playlist() {
        let candidates = vec![
            mk_track(
                "m1",
                "Starboy",
                &["The Weeknd", "Daft Punk"],
                Some("Starboy"),
                Some(230_000),
                None,
            ),
            mk_track(
                "m2",
                "Under Pressure",
                &["Queen", "David Bowie"],
                None,
                Some(248_000),
                None,
            ),
        ];
        let index = CandidateIndex::build(candidates, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        // Empty playlist
        assert!(engine.match_batch(&[], &index).is_empty());

        // Featured credit inside title + reversed multi-artist + repeated occurrence
        let q1 = TransferTrack::new("Starboy (feat. Daft Punk)", vec!["Weeknd".into()])
            .with_duration_ms(230_200)
            .with_occurrence_index(0);
        let q2 = TransferTrack::new("Under Pressure", vec!["David Bowie".into(), "Queen".into()])
            .with_duration_ms(248_000)
            .with_occurrence_index(1);
        let q3 = q1.clone().with_occurrence_index(2);

        let results = engine.match_batch(&[q1, q2, q3], &index);
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].occurrence_index, 0);
        assert_eq!(results[1].occurrence_index, 1);
        assert_eq!(results[2].occurrence_index, 2);
        assert!(matches!(results[0].outcome, MatchOutcome::AutoAccepted(_)));
        assert!(matches!(results[1].outcome, MatchOutcome::AutoAccepted(_)));
        assert!(matches!(results[2].outcome, MatchOutcome::AutoAccepted(_)));
    }

    #[test]
    fn labelled_fixture_achieves_at_least_99_percent_precision_on_auto_accepted() {
        // Build a challenging 250-track labelled evaluation fixture mixing:
        // - 120 true studio matches (diacritics, multi-artist, ISRC, remaster, punctuation variants)
        // - 130 adversarial hard negatives (same title/different artist, live/remix/acoustic/
        //   sped-up/slowed/karaoke/cover/instrumental/music-video traps, conflicting ISRCs,
        //   wrong-duration edits, absent tracks).
        let mut catalog = Vec::new();
        let mut queries: Vec<(TransferTrack, Option<String>)> = Vec::new();

        for i in 0..120 {
            let id = format!("true_{i:04}");
            let title = format!("Midnight Horizon {i}");
            let artist = format!("Synth Collective {i}");
            let dur = 180_000 + (i as u64) * 500;
            let isrc = format!("USZL26{i:06}");
            catalog.push(mk_track(
                &id,
                &title,
                &[&artist],
                Some("Nocturne"),
                Some(dur),
                Some(&isrc),
            ));
            // Also add distractor variants by same artist so precision is genuinely tested!
            catalog.push(mk_track(
                &format!("trap_live_{i:04}"),
                &format!("{title} (Live at Berlin)"),
                &[&artist],
                Some("Live Album"),
                Some(dur + 2_000),
                None,
            ));
            catalog.push(mk_track(
                &format!("trap_remix_{i:04}"),
                &format!("{title} (Club Remix)"),
                &[&artist],
                None,
                Some(dur + 1_000),
                None,
            ));

            let query = if i % 4 == 0 {
                // ISRC match
                TransferTrack::new(&title, vec![artist.clone()])
                    .with_duration_ms(dur + 1_000)
                    .with_isrc(&isrc)
            } else if i % 4 == 1 {
                // Diacritic / punctuation variant
                TransferTrack::new(format!("Mídnïght Horîzon {i}"), vec![artist.clone()])
                    .with_duration_ms(dur + 800)
            } else if i % 4 == 2 {
                // Official audio benign tag
                TransferTrack::new(format!("{title} (Official Audio)"), vec![artist.clone()])
                    .with_duration_ms(dur)
            } else {
                // Clean metadata match
                TransferTrack::new(&title, vec![artist.clone()]).with_duration_ms(dur + 1_500)
            };
            queries.push((query, Some(id)));
        }

        // 130 adversarial negative queries where expected match is NONE (must NOT auto-accept!)
        let trap_suffixes = [
            "(Live)",
            "(Acoustic)",
            "(DJ Phantom Remix)",
            "(Instrumental)",
            "(Sped Up)",
            "(Slowed + Reverb)",
            "(Karaoke)",
            "(Piano Cover)",
            "(Official Music Video)",
            "(Clean Version)",
        ];
        for j in 0..130 {
            let base_title = format!("Adversarial Song {j}");
            let base_artist = format!("Target Band {j}");
            let dur = 210_000;
            if j < 50 {
                // Only qualified variant exists in catalog; query asks for studio audio!
                let suffix = trap_suffixes[j % trap_suffixes.len()];
                catalog.push(mk_track(
                    &format!("neg_qual_{j}"),
                    &format!("{base_title} {suffix}"),
                    &[&base_artist],
                    None,
                    Some(dur),
                    None,
                ));
                queries.push((
                    TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                    None,
                ));
            } else if j < 90 {
                // Same title, different artist
                catalog.push(mk_track(
                    &format!("neg_artist_{j}"),
                    &base_title,
                    &[&format!("Other Artist {j}")],
                    None,
                    Some(dur),
                    None,
                ));
                queries.push((
                    TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                    None,
                ));
            } else if j < 110 {
                // Conflicting ISRC (same ISRC, totally wrong artist/title)
                let bad_isrc = format!("GBZZ26{j:06}");
                catalog.push(mk_track(
                    &format!("neg_isrc_{j}"),
                    &format!("Unrelated Catalog Track {j}"),
                    &[&format!("Totally Different {j}")],
                    None,
                    Some(dur),
                    Some(&bad_isrc),
                ));
                queries.push((
                    TransferTrack::new(&base_title, vec![base_artist])
                        .with_duration_ms(dur)
                        .with_isrc(&bad_isrc),
                    None,
                ));
            } else {
                // Severe duration mismatch (same title+artist, 90s longer extended cut)
                catalog.push(mk_track(
                    &format!("neg_dur_{j}"),
                    &base_title,
                    &[&base_artist],
                    None,
                    Some(dur + 90_000),
                    None,
                ));
                queries.push((
                    TransferTrack::new(&base_title, vec![base_artist]).with_duration_ms(dur),
                    None,
                ));
            }
        }

        let index = CandidateIndex::build(catalog, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        let mut auto_accepted_total = 0usize;
        let mut true_positives = 0usize;
        let mut false_positives = 0usize;

        for (query, expected_id) in &queries {
            if let MatchOutcome::AutoAccepted(score) = engine.match_track(query, &index) {
                auto_accepted_total += 1;
                let got_id = score
                    .candidate
                    .provider_ref
                    .as_ref()
                    .map(|p| p.id.as_str());
                if expected_id.as_deref() == got_id {
                    true_positives += 1;
                } else {
                    false_positives += 1;
                }
            }
        }

        let precision = true_positives as f64 / auto_accepted_total.max(1) as f64;
        let recall = true_positives as f64 / 120.0;
        assert_eq!(false_positives, 0, "expected 0 false positives");
        assert!(
            precision >= 0.99,
            "precision {precision:.4} fell below 0.99 requirement (TP={true_positives}, FP={false_positives})"
        );
        assert!(
            recall >= 0.98,
            "recall {recall:.4} unexpectedly low (TP={true_positives}/120)"
        );
    }

    #[test]
    fn performance_100k_tracks_completes_under_5_seconds() {
        const COUNT: usize = 100_000;
        let mut catalog = Vec::with_capacity(COUNT);
        let mut queries = Vec::with_capacity(COUNT);

        for i in 0..COUNT {
            let title = format!("Synthetic Track Number {i}");
            let artist = format!("Artist Group {}", i % 10_000);
            let dur = 180_000 + (i as u64 % 120) * 1_000;
            let isrc = if i % 3 == 0 {
                Some(format!("USZ{:09}", i))
            } else {
                None
            };
            catalog.push(mk_track(
                &format!("cat_{i}"),
                &title,
                &[&artist],
                None,
                Some(dur),
                isrc.as_deref(),
            ));
            let mut q = TransferTrack::new(title, vec![artist])
                .with_duration_ms(dur + 500)
                .with_occurrence_index(i);
            if let Some(code) = isrc {
                q = q.with_isrc(code);
            }
            queries.push(q);
        }

        let index = CandidateIndex::build(catalog, Some(ProviderKind::YouTubeMusic));
        let engine = MatchEngine::default();

        let start = Instant::now();
        let mut matched = 0usize;
        for q in &queries {
            if matches!(engine.match_track(q, &index), MatchOutcome::AutoAccepted(_)) {
                matched += 1;
            }
        }
        let elapsed = start.elapsed();
        assert_eq!(matched, COUNT);
        let budget_s = if cfg!(debug_assertions) { 25.0 } else { 5.0 };
        assert!(
            elapsed.as_secs_f64() <= budget_s,
            "100k matching took {:.3}s, exceeding {budget_s:.1}s budget",
            elapsed.as_secs_f64()
        );
    }
}
