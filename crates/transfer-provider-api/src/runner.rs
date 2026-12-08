//! End-to-end resumable transfer runner connecting [`TransferJob`], [`TransferJournal`],
//! [`RateLimitScheduler`], [`MatchEngine`], and [`TransferProvider`].
//!
//! Guarantees:
//! - Checkpoints to local atomic journal BEFORE and AFTER every write batch.
//! - Reconciles destination snapshot BEFORE retrying any uncertain/lost write response,
//!   preventing duplicate track insertions.
//! - Detects concurrent external destination modifications and pauses cleanly for user review.
//! - Enforces `429 Retry-After`, single `401` token refresh, immediate `403` abort, and clean
//!   `AwaitingQuota` pause without fabricating unknown reset times.

use std::time::Duration;

use transfer_core::{
    CandidateIndex, ItemTransferStatus, JobPhase, MatchEngine, MatchOutcome, RateLimitScheduler,
    SchedulerAction, TransferError, TransferJob, TransferJournal, TransferTrack, WriteMode,
};

use crate::error::ProviderApiError;
use crate::traits::{CreatePlaylistRequest, TransferProvider};

/// Execution parameters for [`TransferRunner`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunnerConfig {
    /// When `true` (production default), actually awaits `tokio::time::sleep` on backoff delays.
    /// Set to `false` in deterministic unit tests to avoid real wall-clock waits while still
    /// verifying exact scheduled wait telemetry on [`RateLimitScheduler`].
    pub real_sleep: bool,
}

impl Default for RunnerConfig {
    fn default() -> Self {
        Self { real_sleep: true }
    }
}

/// Orchestrates resumable, checkpointed, reconcile-before-retry playlist transfers.
pub struct TransferRunner<'a, P: TransferProvider> {
    destination: &'a P,
    journal: &'a TransferJournal,
    scheduler: RateLimitScheduler,
    matcher: MatchEngine,
    config: RunnerConfig,
}

impl<'a, P: TransferProvider> TransferRunner<'a, P> {
    pub fn new(
        destination: &'a P,
        journal: &'a TransferJournal,
        scheduler: RateLimitScheduler,
        matcher: MatchEngine,
        config: RunnerConfig,
    ) -> Self {
        Self {
            destination,
            journal,
            scheduler,
            matcher,
            config,
        }
    }

    pub fn scheduler(&self) -> &RateLimitScheduler {
        &self.scheduler
    }

    /// Runs matching (against a preloaded [`CandidateIndex`]) and checkpointed batched writes
    /// for `tracks` into `destination`, persisting every state transition to `self.journal`.
    pub async fn run_with_index(
        &mut self,
        job: &mut TransferJob,
        tracks: &[TransferTrack],
        index: &CandidateIndex,
    ) -> Result<(), TransferError> {
        job.options.validate()?;

        // 1. Reading -> Matching (skip if resuming a job that already loaded & matched items)
        if job.phase == JobPhase::Reading {
            job.load_tracks(0, tracks);
            job.transition(JobPhase::Matching)?;
            self.journal.save_checkpoint(job)?;
        }

        if job.phase == JobPhase::Matching {
            for (idx, track) in tracks.iter().enumerate() {
                if let Some(item) = job.items.get_mut(idx) {
                    if !matches!(item.status, ItemTransferStatus::Pending) {
                        continue;
                    }
                    match self.matcher.match_track(track, index) {
                        MatchOutcome::AutoAccepted(score) => {
                            if let Some(pref) = &score.candidate.provider_ref {
                                item.destination_id = Some(pref.id.clone());
                                item.status = ItemTransferStatus::Matched {
                                    destination_id: pref.id.clone(),
                                    confidence: score.confidence,
                                };
                            } else {
                                item.status = ItemTransferStatus::Unmatched;
                            }
                        }
                        MatchOutcome::NeedsReview(_) => {
                            item.status = ItemTransferStatus::NeedsReview;
                        }
                        MatchOutcome::Unmatched { .. } => {
                            item.status = ItemTransferStatus::Unmatched;
                        }
                    }
                }
            }
            job.transition(JobPhase::Writing)?;
            self.journal.save_checkpoint(job)?;
        }

        // 2. Writing phase (also entry point when resuming paused/quota/retry-failed jobs!)
        if job.phase == JobPhase::Writing {
            self.execute_writing_phase(job).await?;
        }

        // 3. Verifying phase
        if job.phase == JobPhase::Verifying {
            if let Some(pl_id) = job.destination_playlist_id.clone() {
                let snap = self
                    .call_with_retry(job, || self.destination.read_destination_snapshot(&pl_id))
                    .await?;
                job.verify_against_snapshot(&snap)?;
            }
            job.transition(JobPhase::Completed)?;
            self.journal.save_checkpoint(job)?;
        }

        Ok(())
    }

    async fn execute_writing_phase(&mut self, job: &mut TransferJob) -> Result<(), TransferError> {
        // Ensure destination playlist exists and initial snapshot is captured.
        if job.destination_playlist_id.is_none() {
            let is_public = match job.options.write_mode {
                WriteMode::CreatePrivate => false,
                _ => !job.options.create_private_by_default,
            };
            let req = CreatePlaylistRequest {
                name: job.playlist_name.clone(),
                description: Some("Transferred locally via ZeroLog Music".to_string()),
                is_public,
            };
            let created = self
                .call_with_retry(job, || self.destination.create_playlist(req.clone()))
                .await?;
            job.destination_playlist_id = Some(created.id.clone());
            job.last_known_snapshot = Some(transfer_core::DestinationSnapshot::new(
                created.id,
                created.snapshot_id,
                Vec::new(),
            ));
            self.journal.save_checkpoint(job)?;
        }

        let pl_id = job
            .destination_playlist_id
            .clone()
            .ok_or_else(|| TransferError::Provider("missing destination playlist ID".into()))?;
        let provider_batch_cap = self.destination.capabilities().max_write_batch_size.max(1);

        // If resuming with an unresolved in-flight batch (e.g. crash/timeout before response),
        // reconcile against a fresh destination snapshot FIRST!
        if !job.in_flight_batch_indices.is_empty() {
            let snap = self
                .call_with_retry(job, || self.destination.read_destination_snapshot(&pl_id))
                .await?;
            let reconciliation = job.reconcile_with_snapshot(&snap);
            self.journal.save_checkpoint(job)?;
            reconciliation?;
        }

        loop {
            let batch_indices = if !job.in_flight_batch_indices.is_empty() {
                job.in_flight_batch_indices.clone()
            } else {
                job.next_writable_batch(provider_batch_cap)
            };

            if batch_indices.is_empty() {
                break;
            }

            // Checkpoint BEFORE sending batch so crash/lost-response recovery knows exact items!
            job.begin_write_batch(batch_indices.clone());
            self.journal.save_checkpoint(job)?;

            self.write_batch_with_reconcile(job, &pl_id).await?;
            if job.phase != JobPhase::Writing {
                return Ok(());
            }
        }

        if job.options.verify_after_write {
            job.transition(JobPhase::Verifying)?;
        } else {
            job.transition(JobPhase::Completed)?;
        }
        self.journal.save_checkpoint(job)?;
        Ok(())
    }

    async fn write_batch_with_reconcile(
        &mut self,
        job: &mut TransferJob,
        playlist_id: &str,
    ) -> Result<(), TransferError> {
        loop {
            let batch_indices = job.in_flight_batch_indices.clone();
            if batch_indices.is_empty() {
                return Ok(());
            }
            let track_ids: Vec<String> = batch_indices
                .iter()
                .filter_map(|&idx| job.items.get(idx).and_then(|i| i.destination_id.clone()))
                .collect();

            match self
                .destination
                .add_playlist_items(playlist_id, &track_ids)
                .await
            {
                Ok(res) => {
                    self.scheduler.on_success();
                    job.complete_write_batch(&batch_indices, res.snapshot_id);
                    // Checkpoint AFTER successful batch!
                    self.journal.save_checkpoint(job)?;
                    return Ok(());
                }
                Err(err) => {
                    // Reconcile-before-retry whenever the write outcome is uncertain (e.g. timeout)!
                    if err.requires_reconciliation() {
                        let snap = self
                            .call_with_retry(job, || {
                                self.destination.read_destination_snapshot(playlist_id)
                            })
                            .await?;
                        match job.reconcile_with_snapshot(&snap) {
                            Ok(report) => {
                                self.journal.save_checkpoint(job)?;
                                if report.remaining_item_indices.is_empty() {
                                    // All items from the lost response actually landed!
                                    self.scheduler.on_success();
                                    return Ok(());
                                }
                                // Fall through to retry ONLY remaining items after scheduler decision
                            }
                            Err(concurrent_err) => {
                                // Job has been transitioned to Paused; checkpoint and return!
                                self.journal.save_checkpoint(job)?;
                                return Err(concurrent_err);
                            }
                        }
                    }

                    // Delegate retry / refresh / quota-pause / permanent-abort decision to scheduler
                    let should_continue = self.handle_provider_error(job, err).await?;
                    if !should_continue {
                        return Ok(());
                    }
                }
            }
        }
    }

    async fn call_with_retry<T, F, Fut>(
        &mut self,
        job: &mut TransferJob,
        mut op: F,
    ) -> Result<T, TransferError>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<T, ProviderApiError>>,
    {
        loop {
            match op().await {
                Ok(val) => {
                    self.scheduler.on_success();
                    return Ok(val);
                }
                Err(err) => {
                    let keep_going = self.handle_provider_error(job, err).await?;
                    if !keep_going {
                        return Err(TransferError::Paused(
                            job.pause_reason
                                .clone()
                                .unwrap_or_else(|| "paused by scheduler".to_string()),
                        ));
                    }
                }
            }
        }
    }

    /// Applies [`RateLimitScheduler`] to a [`ProviderApiError`].
    /// Returns `Ok(true)` if the caller should retry, `Ok(false)` if the job cleanly paused
    /// (`AwaitingQuota` or `Paused`), or `Err(...)` on permanent failure.
    async fn handle_provider_error(
        &mut self,
        job: &mut TransferJob,
        err: ProviderApiError,
    ) -> Result<bool, TransferError> {
        let Some(signal) = err.to_rate_limit_signal() else {
            let reason = err.to_string();
            job.fail(reason.clone())?;
            self.journal.save_checkpoint(job)?;
            return Err(TransferError::Provider(reason));
        };

        match self.scheduler.handle_signal(signal) {
            SchedulerAction::RetryAfter(wait) => {
                self.maybe_sleep(wait).await;
                Ok(true)
            }
            SchedulerAction::RefreshTokenOnce => match self.destination.refresh_auth().await {
                Ok(()) => Ok(true),
                Err(refresh_err) => {
                    let msg = format!("token refresh failed: {refresh_err}");
                    job.fail(msg)?;
                    self.journal.save_checkpoint(job)?;
                    Err(TransferError::Unauthorized)
                }
            },
            SchedulerAction::PauseForQuota { reset_at, message } => {
                job.await_quota(reset_at, message)?;
                self.journal.save_checkpoint(job)?;
                Ok(false)
            }
            SchedulerAction::PauseForLongBackoff { wait } => {
                job.pause(format!(
                    "provider requested long Retry-After ({}s); checkpointed for later resume",
                    wait.as_secs()
                ))?;
                self.journal.save_checkpoint(job)?;
                Ok(false)
            }
            SchedulerAction::AbortPermanent(core_err) => {
                job.fail(core_err.to_string())?;
                self.journal.save_checkpoint(job)?;
                Err(core_err)
            }
        }
    }

    async fn maybe_sleep(&self, wait: Duration) {
        if self.config.real_sleep && !wait.is_zero() {
            tokio::time::sleep(wait).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;
    use transfer_core::{
        CandidateIndex, JobPhase, MatchEngine, ProviderKind, RateLimitConfig, RateLimitScheduler,
        TransferError, TransferJob, TransferJournal, TransferOptions,
    };

    use super::*;
    use crate::mock::{generate_synthetic_catalog, FaultAction, MockOp, MockTransferProvider};

    #[tokio::test]
    async fn lost_write_response_reconciles_without_duplicates() {
        let dir = tempdir().unwrap();
        let journal = TransferJournal::new(dir.path().join("lost-write.json"));
        let dest = MockTransferProvider::with_synthetic_catalog(ProviderKind::Spotify, 20);
        dest.set_max_write_batch_size(5);
        // Inject LostWriteResponse on the VERY FIRST batch write: mock writes 5 tracks then times out!
        dest.inject_fault(MockOp::AddPlaylistItems, FaultAction::LostWriteResponse);

        let catalog = dest.catalog_tracks();
        let index = CandidateIndex::build(catalog.clone(), Some(ProviderKind::Spotify));
        let source_tracks: Vec<_> = catalog.into_iter().take(12).collect();

        let mut job = TransferJob::new(
            ProviderKind::YouTubeMusic,
            ProviderKind::Spotify,
            "ZeroDupes",
            TransferOptions {
                batch_size: 5,
                ..Default::default()
            },
        )
        .unwrap();

        let mut runner = TransferRunner::new(
            &dest,
            &journal,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        runner
            .run_with_index(&mut job, &source_tracks, &index)
            .await
            .unwrap();

        assert_eq!(job.phase, JobPhase::Completed);
        let pl_id = job.destination_playlist_id.as_deref().unwrap();
        let written_ids = dest.playlist_item_ids(pl_id).unwrap();
        // Exactly 12 items — zero duplicates despite LostWriteResponse on batch 1!
        assert_eq!(written_ids.len(), 12);
        assert!(dest.metrics().read_snapshot_calls >= 2);
    }

    #[tokio::test]
    async fn handles_429_single_401_refresh_403_abort_quota_pause_and_concurrent_edit() {
        let dir = tempdir().unwrap();

        // 1. 429 Retry-After + single 401 refresh succeed!
        let journal1 = TransferJournal::new(dir.path().join("j1.json"));
        let dest1 = MockTransferProvider::with_synthetic_catalog(ProviderKind::Spotify, 10);
        dest1.inject_fault(
            MockOp::AddPlaylistItems,
            FaultAction::RateLimit429 {
                retry_after_s: Some(12),
            },
        );
        dest1.inject_fault(MockOp::AddPlaylistItems, FaultAction::Unauthorized401);

        let tracks = dest1.catalog_tracks();
        let index = CandidateIndex::build(tracks.clone(), Some(ProviderKind::Spotify));
        let mut job1 = TransferJob::new(
            ProviderKind::Local,
            ProviderKind::Spotify,
            "RetryTest",
            TransferOptions::default(),
        )
        .unwrap();
        let mut runner1 = TransferRunner::new(
            &dest1,
            &journal1,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        runner1.run_with_index(&mut job1, &tracks, &index).await.unwrap();
        assert_eq!(job1.phase, JobPhase::Completed);
        assert_eq!(dest1.metrics().refresh_auth_calls, 1);
        assert_eq!(runner1.scheduler().total_waited_ms(), 12_000);

        // 2. Permanent 403 stops immediately without retry!
        let journal2 = TransferJournal::new(dir.path().join("j2.json"));
        let dest2 = MockTransferProvider::with_synthetic_catalog(ProviderKind::Spotify, 5);
        dest2.inject_fault(
            MockOp::CreatePlaylist,
            FaultAction::Forbidden403 {
                reason: "revoked scope".into(),
            },
        );
        let mut job2 = TransferJob::new(
            ProviderKind::Local,
            ProviderKind::Spotify,
            "ForbiddenTest",
            TransferOptions::default(),
        )
        .unwrap();
        let mut runner2 = TransferRunner::new(
            &dest2,
            &journal2,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        let err = runner2
            .run_with_index(&mut job2, &tracks[..3], &index)
            .await
            .unwrap_err();
        assert!(matches!(err, TransferError::Forbidden(_)));
        assert_eq!(job2.phase, JobPhase::Failed);
        assert_eq!(dest2.metrics().create_playlist_calls, 1);

        // 3. Quota exhausted pauses cleanly in AwaitingQuota with reset_at=None (never guessed!)
        let journal3 = TransferJournal::new(dir.path().join("j3.json"));
        let dest3 = MockTransferProvider::with_synthetic_catalog(ProviderKind::YouTube, 10);
        dest3.inject_fault(
            MockOp::AddPlaylistItems,
            FaultAction::QuotaExhausted { reset_at: None },
        );
        let yt_tracks = generate_synthetic_catalog(&ProviderKind::YouTube, 5);
        let yt_index = CandidateIndex::build(yt_tracks.clone(), Some(ProviderKind::YouTube));
        let mut job3 = TransferJob::new(
            ProviderKind::Spotify,
            ProviderKind::YouTube,
            "QuotaPause",
            TransferOptions::default(),
        )
        .unwrap();
        let mut runner3 = TransferRunner::new(
            &dest3,
            &journal3,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        runner3
            .run_with_index(&mut job3, &yt_tracks, &yt_index)
            .await
            .unwrap();
        assert_eq!(job3.phase, JobPhase::AwaitingQuota);
        assert_eq!(job3.quota_reset_hint, None);

        // Resume after quota resets -> finishes cleanly!
        let mut resumed = journal3.load().unwrap();
        resumed.resume().unwrap();
        runner3
            .run_with_index(&mut resumed, &yt_tracks, &yt_index)
            .await
            .unwrap();
        assert_eq!(resumed.phase, JobPhase::Completed);

        // 4. Concurrent external edit pauses job for user review!
        let journal4 = TransferJournal::new(dir.path().join("j4.json"));
        let dest4 = MockTransferProvider::with_synthetic_catalog(ProviderKind::Spotify, 10);
        dest4.inject_fault(MockOp::AddPlaylistItems, FaultAction::LostWriteResponse);
        dest4.inject_fault(
            MockOp::ReadDestinationSnapshot,
            FaultAction::ConcurrentEdit {
                playlist_id: "mock_pl_1".into(),
                injected_track_id: "external_intruder_track".into(),
            },
        );
        let mut job4 = TransferJob::new(
            ProviderKind::Local,
            ProviderKind::Spotify,
            "ConcurrentTest",
            TransferOptions::default(),
        )
        .unwrap();
        let mut runner4 = TransferRunner::new(
            &dest4,
            &journal4,
            RateLimitScheduler::new(RateLimitConfig::default()),
            MatchEngine::default(),
            RunnerConfig { real_sleep: false },
        );
        let cerr = runner4
            .run_with_index(&mut job4, &tracks[..3], &index)
            .await
            .unwrap_err();
        assert!(matches!(cerr, TransferError::ConcurrentDestinationEdit(_)));
        assert_eq!(job4.phase, JobPhase::Paused);
    }

    #[test]
    fn synthetic_catalogs_support_1k_10k_100k_scales() {
        assert_eq!(
            generate_synthetic_catalog(&ProviderKind::Spotify, 1_000).len(),
            1_000
        );
        assert_eq!(
            generate_synthetic_catalog(&ProviderKind::Spotify, 10_000).len(),
            10_000
        );
        assert_eq!(
            generate_synthetic_catalog(&ProviderKind::Spotify, 100_000).len(),
            100_000
        );
    }
}
