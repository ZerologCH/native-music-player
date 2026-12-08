//! Transfer job state machine, atomic resumable JSON journal, and reconcile-before-retry
//! idempotency engine.
//!
//! # Safety Guarantees
//! - Default write mode is [`WriteMode::CreatePrivate`].
//! - [`WriteMode::Replace`] is rejected unless `replace_confirmed: true` is explicitly set.
//! - Duplicate tracks are preserved by default (`deduplicate: false`).
//! - Journal checkpoints write atomically (sibling temp file + `sync_all()` + `rename()`).
//! - Serialized journal payloads are scanned to guarantee zero OAuth tokens, cookies, or secrets.
//! - Reconcile-before-retry inspects a fresh destination snapshot before resending any batch,
//!   preventing duplicates after lost HTTP responses and pausing cleanly if the destination
//!   playlist was concurrently modified outside this job.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::TransferError;
use crate::schema::{assert_no_secrets_in_text, ProviderKind, TransferTrack};

/// Lifecycle phases of a [`TransferJob`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobPhase {
    Reading,
    Matching,
    AwaitingQuota,
    Writing,
    Verifying,
    Paused,
    Cancelled,
    Completed,
    Failed,
}

impl JobPhase {
    /// Returns `true` if the job is in a terminal state (`Completed` or `Cancelled`).
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled)
    }

    /// Checks whether transitioning from `self` to `next` is legal in the state machine.
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        use JobPhase::*;
        match (self, next) {
            // Terminal states cannot leave except Failed -> retry path into Writing/Matching
            (Completed, _) | (Cancelled, _) => false,
            // Reading can progress to Matching, wait on quota, pause, cancel, or fail
            (Reading, Matching | AwaitingQuota | Paused | Cancelled | Failed) => true,
            // Matching can progress to Writing, wait on quota, pause, cancel, fail, or complete (empty)
            (Matching, Writing | AwaitingQuota | Paused | Cancelled | Failed | Completed) => true,
            // Writing can progress to Verifying, complete directly, wait on quota, pause, cancel, fail
            (Writing, Verifying | Completed | AwaitingQuota | Paused | Cancelled | Failed) => true,
            // Verifying can complete, return to Writing (on retry-failed), pause, cancel, or fail
            (Verifying, Completed | Writing | AwaitingQuota | Paused | Cancelled | Failed) => true,
            // AwaitingQuota can resume into active work, pause, cancel, or fail
            (AwaitingQuota, Reading | Matching | Writing | Verifying | Paused | Cancelled | Failed) => {
                true
            }
            // Paused can resume into any active phase, cancel, or fail
            (Paused, Reading | Matching | Writing | Verifying | AwaitingQuota | Cancelled | Failed) => {
                true
            }
            // Failed jobs support retry-only-failed-entries back into active phases or cancel
            (Failed, Reading | Matching | Writing | Verifying | Paused | Cancelled) => true,
            _ => false,
        }
    }
}

/// Destination write strategy. Defaults strictly to [`WriteMode::CreatePrivate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteMode {
    /// Create a brand-new private playlist on the destination (safest default).
    #[default]
    CreatePrivate,
    /// Append transferred items into an existing destination playlist without deleting existing items.
    Merge,
    /// Create a new copy playlist even if a playlist with the same name already exists.
    NewCopy,
    /// Replace destination playlist contents — REQUIRES `replace_confirmed: true`.
    Replace,
}

/// User-configurable transfer execution options with safe defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferOptions {
    pub write_mode: WriteMode,
    /// Must be explicitly `true` when `write_mode == WriteMode::Replace`.
    pub replace_confirmed: bool,
    /// Preserve repeated tracks by default (`false`). Opt-in `true` collapses duplicates.
    pub deduplicate: bool,
    /// Maximum items per write batch (clamped by provider capability manifest).
    pub batch_size: usize,
    /// Create newly written playlists as private by default (`true`).
    pub create_private_by_default: bool,
    /// Verify destination snapshot after completing writes (`true`).
    pub verify_after_write: bool,
}

impl Default for TransferOptions {
    fn default() -> Self {
        Self {
            write_mode: WriteMode::CreatePrivate,
            replace_confirmed: false,
            deduplicate: false,
            batch_size: 50,
            create_private_by_default: true,
            verify_after_write: true,
        }
    }
}

impl TransferOptions {
    /// Validates safety invariants (such as explicit Replace confirmation and non-zero batch size).
    pub fn validate(&self) -> Result<(), TransferError> {
        if self.write_mode == WriteMode::Replace && !self.replace_confirmed {
            return Err(TransferError::ReplaceConfirmationRequired);
        }
        if self.batch_size == 0 {
            return Err(TransferError::Validation(
                "batch_size must be at least 1".to_string(),
            ));
        }
        Ok(())
    }
}

/// Per-item execution state inside a [`TransferJob`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemTransferStatus {
    Pending,
    Matched {
        destination_id: String,
        confidence: f64,
    },
    NeedsReview,
    Unmatched,
    Written {
        destination_id: String,
        batch_index: usize,
    },
    Verified,
    SkippedDuplicate,
    Failed {
        reason: String,
        retryable: bool,
        attempts: u32,
    },
}

impl ItemTransferStatus {
    pub fn is_writable(&self) -> bool {
        matches!(self, Self::Matched { .. })
    }

    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    pub fn is_written_or_verified(&self) -> bool {
        matches!(self, Self::Written { .. } | Self::Verified)
    }
}

/// Minimal per-occurrence transfer journal record (zero tokens, cookies, or media payloads).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JournalItem {
    pub playlist_index: usize,
    pub occurrence_index: usize,
    pub track_fingerprint: String,
    pub source_title: String,
    pub source_artists: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_id: Option<String>,
    pub status: ItemTransferStatus,
}

impl JournalItem {
    pub fn from_track(playlist_index: usize, track: &TransferTrack) -> Self {
        Self {
            playlist_index,
            occurrence_index: track.occurrence_index,
            track_fingerprint: track.content_fingerprint(),
            source_title: track.title.clone(),
            source_artists: track.artists.clone(),
            destination_id: None,
            status: ItemTransferStatus::Pending,
        }
    }
}

/// Point-in-time snapshot of a destination playlist used for idempotent reconcile-before-retry
/// and concurrent modification detection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DestinationSnapshot {
    pub playlist_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_id: Option<String>,
    /// Ordered list of destination item IDs currently present in the playlist.
    pub item_ids: Vec<String>,
    pub captured_at: String,
}

impl DestinationSnapshot {
    pub fn new(
        playlist_id: impl Into<String>,
        snapshot_id: Option<String>,
        item_ids: Vec<String>,
    ) -> Self {
        Self {
            playlist_id: playlist_id.into(),
            snapshot_id,
            item_ids,
            captured_at: now_rfc3339(),
        }
    }
}

/// Outcome of reconciling an in-flight batch against a fresh [`DestinationSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconciliationReport {
    /// Number of pending items discovered already written on destination (avoided duplicates!).
    pub already_present_count: usize,
    /// Indices into `TransferJob::items` that genuinely still need to be written.
    pub remaining_item_indices: Vec<usize>,
    /// Whether `last_known_snapshot` was advanced to the freshly observed snapshot.
    pub snapshot_updated: bool,
}

/// Serializable, resumable transfer job state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferJob {
    pub job_id: Uuid,
    pub created_at: String,
    pub updated_at: String,
    pub source_provider: ProviderKind,
    pub destination_provider: ProviderKind,
    pub playlist_name: String,
    pub phase: JobPhase,
    /// Phase to return to when [`TransferJob::resume`] is called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_phase: Option<JobPhase>,
    pub options: TransferOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination_playlist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_known_snapshot: Option<DestinationSnapshot>,
    /// Item indices in the currently in-flight write batch (for reconcile-before-retry).
    #[serde(default)]
    pub in_flight_batch_indices: Vec<usize>,
    pub items: Vec<JournalItem>,
    pub next_batch_index: usize,
    /// Explicitly `None` when quota reset time is unknown (never guessed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_reset_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pause_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    pub checkpoints_saved: u64,
}

impl TransferJob {
    /// Creates a new job starting in [`JobPhase::Reading`] after validating [`TransferOptions`].
    pub fn new(
        source_provider: ProviderKind,
        destination_provider: ProviderKind,
        playlist_name: impl Into<String>,
        options: TransferOptions,
    ) -> Result<Self, TransferError> {
        options.validate()?;
        let now = now_rfc3339();
        Ok(Self {
            job_id: Uuid::new_v4(),
            created_at: now.clone(),
            updated_at: now,
            source_provider,
            destination_provider,
            playlist_name: playlist_name.into(),
            phase: JobPhase::Reading,
            resume_phase: None,
            options,
            destination_playlist_id: None,
            last_known_snapshot: None,
            in_flight_batch_indices: Vec::new(),
            items: Vec::new(),
            next_batch_index: 0,
            quota_reset_hint: None,
            pause_reason: None,
            failure_reason: None,
            checkpoints_saved: 0,
        })
    }

    /// Transitions the job to `next` if permitted by the state machine.
    pub fn transition(&mut self, next: JobPhase) -> Result<(), TransferError> {
        if !self.phase.can_transition_to(next) {
            return Err(TransferError::InvalidStateTransition {
                from: format!("{:?}", self.phase),
                to: format!("{:?}", next),
            });
        }
        self.phase = next;
        self.updated_at = now_rfc3339();
        Ok(())
    }

    /// Pauses the job while preserving the phase to resume into later.
    pub fn pause(&mut self, reason: impl Into<String>) -> Result<(), TransferError> {
        if matches!(
            self.phase,
            JobPhase::Reading | JobPhase::Matching | JobPhase::Writing | JobPhase::Verifying
        ) {
            self.resume_phase = Some(self.phase);
        }
        self.transition(JobPhase::Paused)?;
        self.pause_reason = Some(reason.into());
        Ok(())
    }

    /// Transitions the job into `AwaitingQuota`, preserving resume phase and optional known reset.
    pub fn await_quota(
        &mut self,
        reset_at: Option<String>,
        reason: impl Into<String>,
    ) -> Result<(), TransferError> {
        if matches!(
            self.phase,
            JobPhase::Reading | JobPhase::Matching | JobPhase::Writing | JobPhase::Verifying
        ) {
            self.resume_phase = Some(self.phase);
        }
        self.transition(JobPhase::AwaitingQuota)?;
        self.quota_reset_hint = reset_at.filter(|s| !s.trim().is_empty());
        self.pause_reason = Some(reason.into());
        Ok(())
    }

    /// Resumes a `Paused` or `AwaitingQuota` job back to its saved active phase.
    pub fn resume(&mut self) -> Result<JobPhase, TransferError> {
        if !matches!(self.phase, JobPhase::Paused | JobPhase::AwaitingQuota) {
            return Err(TransferError::InvalidStateTransition {
                from: format!("{:?}", self.phase),
                to: "resumed active phase".to_string(),
            });
        }
        let target = self.resume_phase.unwrap_or(JobPhase::Writing);
        self.transition(target)?;
        self.pause_reason = None;
        self.quota_reset_hint = None;
        Ok(target)
    }

    /// Cancels the job permanently.
    pub fn cancel(&mut self) -> Result<(), TransferError> {
        self.transition(JobPhase::Cancelled)?;
        self.in_flight_batch_indices.clear();
        Ok(())
    }

    /// Marks the job permanently failed with a diagnostic reason.
    pub fn fail(&mut self, reason: impl Into<String>) -> Result<(), TransferError> {
        self.transition(JobPhase::Failed)?;
        self.failure_reason = Some(reason.into());
        Ok(())
    }

    /// Loads source tracks into the journal, applying opt-in deduplication ONLY when
    /// `options.deduplicate == true` (otherwise preserves every occurrence and order).
    pub fn load_tracks(&mut self, playlist_index: usize, tracks: &[TransferTrack]) {
        let mut seen = HashMap::<String, usize>::new();
        for (idx, track) in tracks.iter().enumerate() {
            let mut item = JournalItem::from_track(playlist_index, track);
            item.occurrence_index = idx;
            if self.options.deduplicate {
                let count = seen.entry(item.track_fingerprint.clone()).or_insert(0);
                *count += 1;
                if *count > 1 {
                    item.status = ItemTransferStatus::SkippedDuplicate;
                }
            }
            self.items.push(item);
        }
        self.updated_at = now_rfc3339();
    }

    /// Records the start of an in-flight write batch BEFORE making the network call
    /// so a crash or lost response can be reconciled safely on resume/retry.
    pub fn begin_write_batch(&mut self, item_indices: Vec<usize>) {
        self.in_flight_batch_indices = item_indices;
        self.updated_at = now_rfc3339();
    }

    /// Marks a completed write batch as `Written`, advances `next_batch_index`, and updates
    /// `last_known_snapshot`.
    pub fn complete_write_batch(
        &mut self,
        item_indices: &[usize],
        new_snapshot_id: Option<String>,
    ) {
        let batch_idx = self.next_batch_index;
        let mut newly_added_ids = Vec::with_capacity(item_indices.len());
        for &idx in item_indices {
            if let Some(item) = self.items.get_mut(idx) {
                if let Some(dest_id) = item.destination_id.clone() {
                    newly_added_ids.push(dest_id.clone());
                    item.status = ItemTransferStatus::Written {
                        destination_id: dest_id,
                        batch_index: batch_idx,
                    };
                }
            }
        }
        if let Some(snap) = &mut self.last_known_snapshot {
            snap.item_ids.extend(newly_added_ids);
            if new_snapshot_id.is_some() {
                snap.snapshot_id = new_snapshot_id;
            }
            snap.captured_at = now_rfc3339();
        } else if let Some(pl_id) = &self.destination_playlist_id {
            self.last_known_snapshot = Some(DestinationSnapshot::new(
                pl_id.clone(),
                new_snapshot_id,
                newly_added_ids,
            ));
        }
        self.in_flight_batch_indices.clear();
        self.next_batch_index += 1;
        self.updated_at = now_rfc3339();
    }

    /// Reconciles the job against a fresh [`DestinationSnapshot`] BEFORE retrying any write.
    ///
    /// - Detects concurrent external edits (deletions, reorderings, or unexpected track IDs
    ///   outside our in-flight batch) and pauses the job for user review.
    /// - Detects items from `in_flight_batch_indices` that actually landed on the destination
    ///   before a lost response/timeout, marks them `Written`, and returns ONLY the remaining
    ///   unwritten indices (preserving exact duplicate occurrence counts!).
    pub fn reconcile_with_snapshot(
        &mut self,
        current: &DestinationSnapshot,
    ) -> Result<ReconciliationReport, TransferError> {
        let Some(previous) = self.last_known_snapshot.clone() else {
            self.last_known_snapshot = Some(current.clone());
            let remaining = self.in_flight_batch_indices.clone();
            return Ok(ReconciliationReport {
                already_present_count: 0,
                remaining_item_indices: remaining,
                snapshot_updated: true,
            });
        };

        if previous.playlist_id != current.playlist_id {
            let msg = format!(
                "snapshot playlist mismatch: expected '{}', observed '{}'",
                previous.playlist_id, current.playlist_id
            );
            let _ = self.pause(msg.clone());
            return Err(TransferError::ConcurrentDestinationEdit(msg));
        }

        // 1. Existing prefix must be intact — any deletion or reordering indicates external edit.
        if current.item_ids.len() < previous.item_ids.len()
            || current.item_ids[..previous.item_ids.len()] != previous.item_ids[..]
        {
            let msg = "destination playlist items were removed or reordered outside this transfer job"
                .to_string();
            let _ = self.pause(msg.clone());
            return Err(TransferError::ConcurrentDestinationEdit(msg));
        }

        let appended = &current.item_ids[previous.item_ids.len()..];

        // 2. If we had NO in-flight write batch, ANY change in items or snapshot_id is concurrent.
        if self.in_flight_batch_indices.is_empty() {
            let snap_changed = previous.snapshot_id.is_some()
                && current.snapshot_id.is_some()
                && previous.snapshot_id != current.snapshot_id;
            if !appended.is_empty() || snap_changed {
                let msg = "destination playlist was modified concurrently while no batch was in flight"
                    .to_string();
                let _ = self.pause(msg.clone());
                return Err(TransferError::ConcurrentDestinationEdit(msg));
            }
            return Ok(ReconciliationReport {
                already_present_count: 0,
                remaining_item_indices: Vec::new(),
                snapshot_updated: false,
            });
        }

        // 3. Build multiset of expected destination IDs in our in-flight batch.
        let mut expected_counts: HashMap<String, usize> = HashMap::new();
        for &idx in &self.in_flight_batch_indices {
            if let Some(dest_id) = self.items.get(idx).and_then(|i| i.destination_id.as_ref()) {
                *expected_counts.entry(dest_id.clone()).or_insert(0) += 1;
            }
        }

        // Verify every appended item belongs to our in-flight batch (within occurrence multiplicity).
        let mut observed_appended_counts: HashMap<String, usize> = HashMap::new();
        for id in appended {
            let allowed = expected_counts.get(id).copied().unwrap_or(0);
            let seen = observed_appended_counts.entry(id.clone()).or_insert(0);
            *seen += 1;
            if *seen > allowed {
                let msg = format!(
                    "unexpected track '{id}' appeared in destination playlist during batch write (concurrent edit detected)"
                );
                let _ = self.pause(msg.clone());
                return Err(TransferError::ConcurrentDestinationEdit(msg));
            }
        }

        // 4. Mark reconciled items as Written and collect only truly remaining indices.
        let batch_idx = self.next_batch_index;
        let mut already_present_count = 0usize;
        let mut remaining_item_indices = Vec::new();
        let pending = std::mem::take(&mut self.in_flight_batch_indices);

        for idx in pending {
            if let Some(item) = self.items.get_mut(idx) {
                if let Some(dest_id) = item.destination_id.clone() {
                    if let Some(rem) = observed_appended_counts.get_mut(&dest_id) {
                        if *rem > 0 {
                            *rem -= 1;
                            already_present_count += 1;
                            item.status = ItemTransferStatus::Written {
                                destination_id: dest_id,
                                batch_index: batch_idx,
                            };
                            continue;
                        }
                    }
                }
                remaining_item_indices.push(idx);
            }
        }

        if already_present_count > 0 && remaining_item_indices.is_empty() {
            self.next_batch_index += 1;
        } else {
            self.in_flight_batch_indices = remaining_item_indices.clone();
        }
        self.last_known_snapshot = Some(current.clone());
        self.updated_at = now_rfc3339();

        Ok(ReconciliationReport {
            already_present_count,
            remaining_item_indices,
            snapshot_updated: true,
        })
    }

    /// Resets ONLY [`ItemTransferStatus::Failed`] entries back to `Matched` (if a destination ID
    /// is already resolved) or `Pending`, leaving all `Written`/`Verified`/`SkippedDuplicate`
    /// items completely untouched. Returns the count of items queued for retry.
    pub fn prepare_retry_failed_only(&mut self) -> Result<usize, TransferError> {
        let mut requeued = 0usize;
        for item in &mut self.items {
            if matches!(item.status, ItemTransferStatus::Failed { .. }) {
                if let Some(dest_id) = item.destination_id.clone() {
                    item.status = ItemTransferStatus::Matched {
                        destination_id: dest_id,
                        confidence: 1.0,
                    };
                } else {
                    item.status = ItemTransferStatus::Pending;
                }
                requeued += 1;
            }
        }
        if requeued > 0 {
            if matches!(
                self.phase,
                JobPhase::Failed | JobPhase::Paused | JobPhase::AwaitingQuota
            ) {
                self.transition(JobPhase::Writing)?;
            }
            self.failure_reason = None;
            self.pause_reason = None;
            self.updated_at = now_rfc3339();
        }
        Ok(requeued)
    }

    /// Returns the next slice of writable (`Matched`) item indices up to `max_batch`.
    pub fn next_writable_batch(&self, max_batch: usize) -> Vec<usize> {
        let cap = max_batch.min(self.options.batch_size).max(1);
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.status.is_writable() && item.destination_id.is_some())
            .take(cap)
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Marks all `Written` items as `Verified` if their multiset count matches the final snapshot.
    pub fn verify_against_snapshot(
        &mut self,
        final_snapshot: &DestinationSnapshot,
    ) -> Result<usize, TransferError> {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for id in &final_snapshot.item_ids {
            *counts.entry(id.as_str()).or_insert(0) += 1;
        }
        let mut verified = 0usize;
        for item in &mut self.items {
            if let ItemTransferStatus::Written { destination_id, .. } = &item.status {
                if let Some(c) = counts.get_mut(destination_id.as_str()) {
                    if *c > 0 {
                        *c -= 1;
                        item.status = ItemTransferStatus::Verified;
                        verified += 1;
                    }
                }
            }
        }
        self.last_known_snapshot = Some(final_snapshot.clone());
        self.updated_at = now_rfc3339();
        Ok(verified)
    }
}

/// Local JSON journal writer/reader with atomic temp+rename checkpoints and strict
/// zero-secret verification.
#[derive(Debug, Clone)]
pub struct TransferJournal {
    path: PathBuf,
}

impl TransferJournal {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Atomically persists a checkpoint of `job` via sibling temp file + `sync_all()` + rename.
    ///
    /// Guarantees zero tokens/cookies/secrets are ever written to disk.
    pub fn save_checkpoint(&self, job: &mut TransferJob) -> Result<(), TransferError> {
        job.checkpoints_saved += 1;
        job.updated_at = now_rfc3339();

        let serialized = serde_json::to_string_pretty(job)?;
        assert_no_secrets_in_text(&serialized, "transfer journal checkpoint")?;

        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("transfer-journal.json");
        let tmp_name = format!(
            ".{file_name}.tmp-{}-{}",
            std::process::id(),
            Uuid::new_v4().simple()
        );
        let tmp_path = parent.join(tmp_name);

        let write_result = (|| -> Result<(), TransferError> {
            let mut file = open_private_new_file(&tmp_path)?;
            file.write_all(serialized.as_bytes())?;
            file.flush()?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &self.path)?;
            Ok(())
        })();

        if write_result.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result
    }

    /// Loads and validates a persisted [`TransferJob`] checkpoint from disk.
    pub fn load(&self) -> Result<TransferJob, TransferError> {
        let raw = fs::read_to_string(&self.path)?;
        assert_no_secrets_in_text(&raw, "transfer journal load")?;
        let job: TransferJob = serde_json::from_str(&raw)?;
        job.options.validate()?;
        Ok(job)
    }
}

fn open_private_new_file(path: &Path) -> std::io::Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn safe_defaults_and_replace_requires_explicit_confirmation() {
        let opts = TransferOptions::default();
        assert_eq!(opts.write_mode, WriteMode::CreatePrivate);
        assert!(!opts.deduplicate);
        assert!(!opts.replace_confirmed);
        assert!(opts.create_private_by_default);
        assert!(opts.validate().is_ok());

        let unconfirmed = TransferOptions {
            write_mode: WriteMode::Replace,
            replace_confirmed: false,
            ..Default::default()
        };
        assert!(matches!(
            TransferJob::new(
                ProviderKind::Spotify,
                ProviderKind::YouTubeMusic,
                "Test",
                unconfirmed
            ),
            Err(TransferError::ReplaceConfirmationRequired)
        ));

        let confirmed = TransferOptions {
            write_mode: WriteMode::Replace,
            replace_confirmed: true,
            ..Default::default()
        };
        assert!(TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTubeMusic,
            "Test",
            confirmed
        )
        .is_ok());
    }

    #[test]
    fn preserves_duplicates_by_default_and_supports_opt_in_dedup() {
        let t1 = TransferTrack::new("Repeat Me", vec!["Artist".into()]);
        let t2 = t1.clone();

        let mut preserve_job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTube,
            "Dupes",
            TransferOptions::default(),
        )
        .unwrap();
        preserve_job.load_tracks(0, &[t1.clone(), t2.clone()]);
        assert_eq!(preserve_job.items.len(), 2);
        assert!(matches!(preserve_job.items[0].status, ItemTransferStatus::Pending));
        assert!(matches!(preserve_job.items[1].status, ItemTransferStatus::Pending));

        let mut dedup_job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTube,
            "Dedup",
            TransferOptions {
                deduplicate: true,
                ..Default::default()
            },
        )
        .unwrap();
        dedup_job.load_tracks(0, &[t1, t2]);
        assert!(matches!(dedup_job.items[0].status, ItemTransferStatus::Pending));
        assert!(matches!(
            dedup_job.items[1].status,
            ItemTransferStatus::SkippedDuplicate
        ));
    }

    #[test]
    fn reconcile_before_retry_prevents_duplicates_after_lost_response() {
        let mut job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::Spotify,
            "Playlist",
            TransferOptions::default(),
        )
        .unwrap();
        let tracks = vec![
            TransferTrack::new("A", vec!["X".into()]),
            TransferTrack::new("B", vec!["X".into()]),
            TransferTrack::new("B", vec!["X".into()]), // intentional duplicate!
        ];
        job.load_tracks(0, &tracks);
        job.transition(JobPhase::Matching).unwrap();
        for (i, id) in ["id_a", "id_b", "id_b"].iter().enumerate() {
            job.items[i].destination_id = Some((*id).to_string());
            job.items[i].status = ItemTransferStatus::Matched {
                destination_id: (*id).to_string(),
                confidence: 0.99,
            };
        }
        job.transition(JobPhase::Writing).unwrap();
        job.destination_playlist_id = Some("pl_1".into());
        job.last_known_snapshot = Some(DestinationSnapshot::new("pl_1", Some("s0".into()), vec![]));

        // Suppose we sent batch [0, 1, 2], server wrote "id_a" and ONE "id_b", then timed out!
        job.begin_write_batch(vec![0, 1, 2]);
        let fresh = DestinationSnapshot::new(
            "pl_1",
            Some("s1".into()),
            vec!["id_a".into(), "id_b".into()],
        );
        let report = job.reconcile_with_snapshot(&fresh).unwrap();
        assert_eq!(report.already_present_count, 2);
        // Only the second occurrence of id_b (index 2) remains!
        assert_eq!(report.remaining_item_indices, vec![2]);
        assert!(job.items[0].status.is_written_or_verified());
        assert!(job.items[1].status.is_written_or_verified());
        assert!(job.items[2].status.is_writable());
    }

    #[test]
    fn concurrent_destination_edit_pauses_job_for_review() {
        let mut job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::Spotify,
            "Playlist",
            TransferOptions::default(),
        )
        .unwrap();
        job.transition(JobPhase::Matching).unwrap();
        job.transition(JobPhase::Writing).unwrap();
        job.destination_playlist_id = Some("pl_1".into());
        job.last_known_snapshot = Some(DestinationSnapshot::new(
            "pl_1",
            Some("snap_1".into()),
            vec!["existing_1".into()],
        ));

        // Someone externally added "intruder_track" while no batch was in flight!
        let modified = DestinationSnapshot::new(
            "pl_1",
            Some("snap_2".into()),
            vec!["existing_1".into(), "intruder_track".into()],
        );
        let err = job.reconcile_with_snapshot(&modified).unwrap_err();
        assert!(matches!(err, TransferError::ConcurrentDestinationEdit(_)));
        assert_eq!(job.phase, JobPhase::Paused);
        assert!(job.pause_reason.is_some());
    }

    #[test]
    fn atomic_journal_checkpoint_resume_and_retry_failed_only() {
        let dir = tempdir().unwrap();
        let journal = TransferJournal::new(dir.path().join("job-checkpoint.json"));

        let mut job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTube,
            "Roadtrip",
            TransferOptions::default(),
        )
        .unwrap();
        job.load_tracks(
            0,
            &[
                TransferTrack::new("Good", vec!["Band".into()]),
                TransferTrack::new("BadOnce", vec!["Band".into()]),
            ],
        );
        job.transition(JobPhase::Matching).unwrap();
        job.transition(JobPhase::Writing).unwrap();
        job.items[0].destination_id = Some("vid1".into());
        job.items[0].status = ItemTransferStatus::Written {
            destination_id: "vid1".into(),
            batch_index: 0,
        };
        job.items[1].destination_id = Some("vid2".into());
        job.items[1].status = ItemTransferStatus::Failed {
            reason: "timeout".into(),
            retryable: true,
            attempts: 1,
        };
        job.pause("user requested pause").unwrap();

        journal.save_checkpoint(&mut job).unwrap();
        let mut loaded = journal.load().unwrap();
        assert_eq!(loaded.phase, JobPhase::Paused);
        assert_eq!(loaded.checkpoints_saved, 1);

        let resumed_phase = loaded.resume().unwrap();
        assert_eq!(resumed_phase, JobPhase::Writing);
        let requeued = loaded.prepare_retry_failed_only().unwrap();
        assert_eq!(requeued, 1);
        assert!(loaded.items[0].status.is_written_or_verified());
        assert!(loaded.items[1].status.is_writable());
    }

    #[test]
    fn journal_refuses_to_persist_leaked_secrets() {
        let dir = tempdir().unwrap();
        let journal = TransferJournal::new(dir.path().join("secret-check.json"));
        let mut job = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTube,
            "Bearer ya29.secret_token",
            TransferOptions::default(),
        )
        .unwrap();
        let err = journal.save_checkpoint(&mut job).unwrap_err();
        assert!(matches!(err, TransferError::SecretLeakDetected(_)));
        assert!(!journal.path().exists());
    }
}
