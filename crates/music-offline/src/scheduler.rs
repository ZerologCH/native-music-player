//! Bounded asynchronous offline download scheduler, power-budget integration, disk-space
//! enforcement, and coalesced event-driven progress notifications.
//!
//! # Core Invariants
//! - **Zero idle polling threads**: progress notifications are emitted strictly on state
//!   transitions and coalesced chunk milestones via bounded `tokio::sync::broadcast`.
//! - **`music-power` integration**: maps [`PerformanceProfile`] and [`SystemCapabilities`]
//!   (`Eco` / `1 GiB` -> concurrency `1`, 32 KiB chunks; `Balanced` -> `2`; `Automatic` ->
//!   adaptive via `ResourceBudget::compute`; `ExtremePerformance` -> bounded `<= 4`).
//! - **Mobile & offline constraints**: respects Wi-Fi-only / metered network, low battery,
//!   and offline-mode toggles (without ever disabling required entitlement checks).
//! - **Storage budget & disk safety**: generous user-configurable storage budget (zero
//!   artificial track-count limits), pre-write AND mid-write disk-space checks (`DiskFull`),
//!   atomic `.part` cleanup on failure or cancellation, and **never** cross-account or
//!   cross-provider deduplication of protected objects ([`CROSS_ACCOUNT_DEDUP_ALLOWED`] `== false`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use music_power::{LowMemoryTier, PerformanceProfile, ResourceBudget, SystemCapabilities};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Semaphore};
use tokio::task::JoinSet;

use crate::capability::{CapabilityPolicy, CapabilityRequest};
use crate::error::OfflineError;
use crate::lifecycle::{EntitlementDecision, OfflineItemState};
use crate::manifest::{
    CrashRecoveryReport, ManifestEntry, ManifestPage, OfflineManifestStore,
};
use crate::provider::OfflineProvider;
#[cfg(unix)]
use crate::redaction::redact_path;
use crate::redaction::DiagnosticSummary;
use crate::vault::{EncryptedVault, KeyScope, VaultDecryptReader, MAX_CHUNK_SIZE};
use crate::ActiveEdition;

/// Hard compile-time invariant: protected provider content is NEVER deduplicated across
/// accounts or providers.
pub const CROSS_ACCOUNT_DEDUP_ALLOWED: bool = false;

/// Default generous user-configurable local vault storage budget (8 GiB; zero track-count cap).
pub const DEFAULT_MAX_VAULT_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// Default minimum free filesystem headroom retained during pre-write and mid-write checks (256 MiB).
pub const DEFAULT_MIN_FREE_DISK_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum bounded concurrent jobs even under `ExtremePerformance`.
pub const MAX_BOUNDED_CONCURRENCY: usize = 4;

/// Control signal stored in an atomic for an in-flight download job.
const SIGNAL_RUNNING: u8 = 0;
const SIGNAL_PAUSED: u8 = 1;
const SIGNAL_CANCELLED: u8 = 2;

/// Mobile, metered-network, battery, and offline-mode transfer constraints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineTransferConstraints {
    /// Require Wi-Fi (block transfers when `on_metered_network == true`).
    pub wifi_only: bool,
    /// Current network metered status reported by the OS.
    pub on_metered_network: bool,
    /// Automatically defer downloads when running on low battery.
    pub pause_on_low_battery: bool,
    /// Battery percentage threshold below which downloads pause when `pause_on_low_battery` is set.
    pub min_battery_percent: u8,
    /// User-toggled offline mode: suppresses new downloads / network fetches while keeping
    /// local playback and mandatory entitlement checks active.
    pub offline_mode_enabled: bool,
}

impl Default for OfflineTransferConstraints {
    fn default() -> Self {
        Self {
            wifi_only: false,
            on_metered_network: false,
            pause_on_low_battery: true,
            min_battery_percent: 20,
            offline_mode_enabled: false,
        }
    }
}

/// Concrete concurrency, chunk-buffer, and transfer-gate policy derived from `music-power`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflinePowerPolicy {
    /// Concrete effective [`PerformanceProfile`] after resolving `Automatic`.
    pub effective_profile: PerformanceProfile,
    /// Host memory tier classified by `music-power`.
    pub memory_tier: LowMemoryTier,
    /// Bounded maximum concurrent offline download jobs (`1..=4`).
    pub max_concurrent_jobs: usize,
    /// Bounded streaming chunk buffer size in bytes (`<= 64 KiB`).
    pub chunk_buffer_bytes: usize,
    /// Whether initiating or continuing network transfers is currently allowed.
    pub transfers_allowed: bool,
    /// Human-readable reason if `transfers_allowed` is `false`.
    pub block_reason: Option<String>,
}

impl OfflinePowerPolicy {
    /// Computes bounded offline transfer parameters directly from `music-power`
    /// [`ResourceBudget::compute`] and mobile/battery [`OfflineTransferConstraints`].
    #[must_use]
    pub fn derive(
        profile: PerformanceProfile,
        caps: &SystemCapabilities,
        constraints: &OfflineTransferConstraints,
    ) -> Self {
        let budget = ResourceBudget::compute(profile, caps);
        let tier = budget.memory_tier;
        let effective = budget.effective_profile;

        let (mut max_concurrent_jobs, chunk_buffer_bytes) = if tier == LowMemoryTier::UltraLow1GiB
            || effective == PerformanceProfile::Eco
        {
            (1usize, 32 * 1024)
        } else {
            match effective {
                PerformanceProfile::Eco => (1, 32 * 1024),
                PerformanceProfile::Balanced | PerformanceProfile::Automatic => {
                    if tier == LowMemoryTier::Low2GiB {
                        (1, 48 * 1024)
                    } else {
                        (2, MAX_CHUNK_SIZE)
                    }
                }
                PerformanceProfile::ExtremePerformance => {
                    if tier == LowMemoryTier::Low2GiB {
                        (2, 48 * 1024)
                    } else {
                        (MAX_BOUNDED_CONCURRENCY, MAX_CHUNK_SIZE)
                    }
                }
            }
        };

        // Never exceed 2 concurrent transfers on battery power to preserve thermals and battery life.
        if caps.is_on_battery() {
            max_concurrent_jobs = max_concurrent_jobs.min(2);
            if caps.battery_percent.is_some_and(|pct| pct <= 30) {
                max_concurrent_jobs = 1;
            }
        }
        max_concurrent_jobs = max_concurrent_jobs.clamp(1, MAX_BOUNDED_CONCURRENCY);

        let block_reason = if constraints.offline_mode_enabled {
            Some("Offline mode is enabled; new downloads are paused.".to_owned())
        } else if constraints.wifi_only && constraints.on_metered_network {
            Some("Blocked by Wi-Fi-only policy while on a metered network.".to_owned())
        } else if constraints.pause_on_low_battery
            && caps.is_on_battery()
            && caps
                .battery_percent
                .is_some_and(|pct| pct < constraints.min_battery_percent)
        {
            Some(format!(
                "Paused due to low battery (below {}% threshold).",
                constraints.min_battery_percent
            ))
        } else {
            None
        };

        Self {
            effective_profile: effective,
            memory_tier: tier,
            max_concurrent_jobs,
            chunk_buffer_bytes: chunk_buffer_bytes.min(MAX_CHUNK_SIZE),
            transfers_allowed: block_reason.is_none(),
            block_reason,
        }
    }
}

/// User-configurable storage budget for local encrypted offline content.
///
/// Enforces zero artificial track-count limits; users control only their byte budget and
/// filesystem free-space headroom.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageBudgetConfig {
    /// Maximum total bytes the user permits the offline vault to consume.
    pub max_vault_bytes: u64,
    /// Minimum free disk headroom required before and during writes.
    pub min_free_disk_bytes: u64,
}

impl Default for StorageBudgetConfig {
    fn default() -> Self {
        Self {
            max_vault_bytes: DEFAULT_MAX_VAULT_BYTES,
            min_free_disk_bytes: DEFAULT_MIN_FREE_DISK_BYTES,
        }
    }
}

impl StorageBudgetConfig {
    /// Verifies both the user storage budget and available disk space against `additional_bytes`.
    pub fn check_space(
        &self,
        current_used_bytes: u64,
        additional_bytes: u64,
        available_disk_bytes: u64,
    ) -> Result<(), OfflineError> {
        let projected_used = current_used_bytes.saturating_add(additional_bytes);
        if projected_used > self.max_vault_bytes {
            return Err(OfflineError::StorageBudgetExceeded {
                used_bytes: current_used_bytes,
                additional_bytes,
                budget_bytes: self.max_vault_bytes,
            });
        }
        let required_disk = additional_bytes.saturating_add(self.min_free_disk_bytes);
        if available_disk_bytes < required_disk {
            return Err(OfflineError::DiskFull {
                required_bytes: required_disk,
                available_bytes: available_disk_bytes,
            });
        }
        Ok(())
    }
}

/// Platform-injectable filesystem free-space probe for pre-write and mid-write checks.
pub trait DiskSpaceProbe: Send + Sync {
    /// Returns currently available bytes for unprivileged writes on the volume containing `path`.
    fn available_bytes(&self, path: &Path) -> Result<u64, OfflineError>;
}

/// Safe OS filesystem free-space probe (`rustix::fs::statvfs` on Unix; zero `unsafe` code).
#[derive(Clone, Debug, Default)]
pub struct SystemDiskSpaceProbe;

impl DiskSpaceProbe for SystemDiskSpaceProbe {
    fn available_bytes(&self, path: &Path) -> Result<u64, OfflineError> {
        #[cfg(unix)]
        {
            let probe_path = if path.exists() {
                path
            } else {
                path.parent().unwrap_or(path)
            };
            let stats = rustix::fs::statvfs(probe_path).map_err(|e| OfflineError::Io {
                operation: "statvfs_disk_space".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            let block_size = if stats.f_frsize > 0 {
                stats.f_frsize
            } else {
                stats.f_bsize
            };
            Ok(stats.f_bavail.saturating_mul(block_size))
        }
        #[cfg(not(unix))]
        {
            // Non-Unix targets (e.g. Windows) may inject a platform GetDiskFreeSpaceExW probe;
            // default fallback permits write attempts while OS ENOSPC errors remain handled.
            let _ = path;
            Ok(u64::MAX / 2)
        }
    }
}

/// Exponential backoff, `Retry-After`, and bounded timeout policy for offline jobs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    /// Maximum retries for transient or rate-limited failures.
    pub max_retries: u32,
    /// Base backoff delay in milliseconds when `Retry-After` is absent.
    pub base_backoff_ms: u64,
    /// Maximum exponential backoff cap in milliseconds.
    pub max_backoff_ms: u64,
    /// Maximum `Retry-After` wait executed inline before pausing the job cleanly.
    pub max_inline_retry_after_secs: u64,
    /// Bounded timeout per provider fetch/chunk operation in milliseconds.
    pub operation_timeout_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 4,
            base_backoff_ms: 250,
            max_backoff_ms: 30_000,
            max_inline_retry_after_secs: 120,
            operation_timeout_ms: 30_000,
        }
    }
}

impl RetryPolicy {
    /// Computes the deterministic retry wait duration.
    ///
    /// When `retry_after_secs` is provided by a rate-limiting server, it is strictly honored
    /// (never shortened below the requested wait). Returns `None` if `retry_after_secs`
    /// exceeds `max_inline_retry_after_secs` (signalling that the job should pause cleanly).
    #[must_use]
    pub fn compute_delay(&self, attempt: u32, retry_after_secs: Option<u64>) -> Option<Duration> {
        if let Some(secs) = retry_after_secs {
            if secs > self.max_inline_retry_after_secs {
                return None;
            }
            return Some(Duration::from_secs(secs));
        }
        let shift = attempt.min(16);
        let exp = self.base_backoff_ms.saturating_mul(1u64 << shift);
        // Deterministic small jitter (0..63 ms) to avoid synchronized retry bursts without flakiness.
        let jitter = ((attempt as u64).wrapping_mul(37)) % 64;
        let bounded = exp.saturating_add(jitter).min(self.max_backoff_ms);
        Some(Duration::from_millis(bounded))
    }
}

/// Coalesced event-driven progress notification emitted to UI and observers.
///
/// Contains only non-sensitive metadata and hashed account fingerprints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineProgressEvent {
    /// Canonical provider identifier.
    pub provider: String,
    /// Short non-reversible account scope fingerprint (never raw account PII).
    pub account_scope_fingerprint: String,
    /// Catalog item identifier.
    pub item_id: String,
    /// Current offline item lifecycle state.
    pub state: OfflineItemState,
    /// Plaintext bytes transferred so far.
    pub bytes_downloaded: u64,
    /// Optional total expected plaintext bytes.
    pub total_bytes_hint: Option<u64>,
    /// Coalesced percentage `0..=100`.
    pub percent: u8,
    /// Compact redacted error code if state is `Failed` / `Paused` after error.
    pub error_code: Option<String>,
}

/// Coalesces high-frequency chunk progress updates to prevent UI invalidation storms.
#[derive(Debug)]
pub struct ProgressCoalescer {
    min_interval: Duration,
    min_percent_delta: u8,
    last_emit: HashMap<String, (OfflineItemState, u8, Instant)>,
}

impl ProgressCoalescer {
    /// Creates a coalescer emitting at most once per `min_interval` or `min_percent_delta`
    /// percentage change while ALWAYS emitting state transitions and 100% completion immediately.
    #[must_use]
    pub fn new(min_interval: Duration, min_percent_delta: u8) -> Self {
        Self {
            min_interval,
            min_percent_delta: min_percent_delta.max(1),
            last_emit: HashMap::new(),
        }
    }

    /// Returns `true` if `event` should be emitted now, updating internal coalescing state.
    pub fn should_emit(&mut self, event: &OfflineProgressEvent, now: Instant) -> bool {
        let key = format!(
            "{}:{}:{}",
            event.provider, event.account_scope_fingerprint, event.item_id
        );
        let emit = match self.last_emit.get(&key) {
            None => true,
            Some((prev_state, prev_pct, prev_time)) => {
                *prev_state != event.state
                    || event.percent == 100
                    || event.percent.saturating_sub(*prev_pct) >= self.min_percent_delta
                    || now.duration_since(*prev_time) >= self.min_interval
            }
        };
        if emit {
            self.last_emit.insert(key, (event.state, event.percent, now));
        }
        emit
    }
}

/// Configuration for [`OfflineCoordinator`].
#[derive(Clone, Debug)]
pub struct CoordinatorConfig {
    /// Maximum bounded pending queue capacity.
    pub max_queue_capacity: usize,
    /// Requested `music-power` performance profile.
    pub power_profile: PerformanceProfile,
    /// Detected or simulated `music-power` host capabilities.
    pub system_capabilities: SystemCapabilities,
    /// Mobile Wi-Fi-only, battery, and offline-mode transfer constraints.
    pub constraints: OfflineTransferConstraints,
    /// User-configurable storage budget and disk-space headroom.
    pub storage_budget: StorageBudgetConfig,
    /// Retry, `Retry-After`, and timeout policy.
    pub retry_policy: RetryPolicy,
    /// Minimum progress notification interval for coalescing (milliseconds).
    pub progress_min_interval_ms: u64,
    /// Minimum progress percentage delta for coalescing.
    pub progress_min_percent_delta: u8,
    /// Bounded broadcast channel capacity for progress events.
    pub event_channel_capacity: usize,
    /// Product name passed into [`CapabilityRequest`].
    pub product_name: String,
    /// Operating system identifier passed into [`CapabilityRequest`].
    pub os_name: String,
    /// Territory code passed into [`CapabilityRequest`].
    pub territory: String,
}

impl Default for CoordinatorConfig {
    fn default() -> Self {
        Self {
            max_queue_capacity: 128,
            power_profile: PerformanceProfile::Automatic,
            system_capabilities: SystemCapabilities::detect(),
            constraints: OfflineTransferConstraints::default(),
            storage_budget: StorageBudgetConfig::default(),
            retry_policy: RetryPolicy::default(),
            progress_min_interval_ms: 100,
            progress_min_percent_delta: 2,
            event_channel_capacity: 64,
            product_name: ActiveEdition::current().display_name().to_owned(),
            os_name: std::env::consts::OS.to_owned(),
            territory: "CH".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct JobKey {
    scope: KeyScope,
    item_id: String,
}

#[derive(Clone, Debug)]
struct QueuedJob {
    key: JobKey,
    estimated_size_bytes: u64,
}

/// Per-job execution outcome returned by [`OfflineCoordinator::process_queue`].
#[derive(Debug)]
pub struct JobExecutionResult {
    /// Item identifier executed.
    pub item_id: String,
    /// Final resulting state or error.
    pub outcome: Result<OfflineItemState, OfflineError>,
    /// Number of retry attempts executed for this job.
    pub retries_performed: u32,
}

/// Bounded, power-aware, event-driven offline download and lifecycle coordinator.
///
/// Spawns zero idle background polling threads.
pub struct OfflineCoordinator {
    vault: Arc<EncryptedVault>,
    policy: CapabilityPolicy,
    config: RwLock<CoordinatorConfig>,
    disk_probe: Arc<dyn DiskSpaceProbe>,
    manifests: Mutex<HashMap<KeyScope, OfflineManifestStore>>,
    queue: Mutex<VecDeque<QueuedJob>>,
    active_or_queued: Mutex<HashSet<JobKey>>,
    signals: Mutex<HashMap<JobKey, Arc<AtomicU8>>>,
    coalescer: Mutex<ProgressCoalescer>,
    events: broadcast::Sender<OfflineProgressEvent>,
}

impl OfflineCoordinator {
    /// Creates a new [`OfflineCoordinator`] with explicit vault, capability policy, config,
    /// and disk-space probe.
    #[must_use]
    pub fn new(
        vault: Arc<EncryptedVault>,
        policy: CapabilityPolicy,
        config: CoordinatorConfig,
        disk_probe: Arc<dyn DiskSpaceProbe>,
    ) -> Self {
        let cap = config.event_channel_capacity.max(16);
        let (tx, _) = broadcast::channel(cap);
        let coalescer = ProgressCoalescer::new(
            Duration::from_millis(config.progress_min_interval_ms),
            config.progress_min_percent_delta,
        );
        Self {
            vault,
            policy,
            config: RwLock::new(config),
            disk_probe,
            manifests: Mutex::new(HashMap::new()),
            queue: Mutex::new(VecDeque::new()),
            active_or_queued: Mutex::new(HashSet::new()),
            signals: Mutex::new(HashMap::new()),
            coalescer: Mutex::new(coalescer),
            events: tx,
        }
    }

    /// Subscribes to coalesced event-driven [`OfflineProgressEvent`] notifications.
    #[must_use]
    pub fn subscribe_events(&self) -> broadcast::Receiver<OfflineProgressEvent> {
        self.events.subscribe()
    }

    /// Computes the current [`OfflinePowerPolicy`] from `music-power` settings and constraints.
    #[must_use]
    pub fn power_policy(&self) -> OfflinePowerPolicy {
        let cfg = self.config.read();
        OfflinePowerPolicy::derive(cfg.power_profile, &cfg.system_capabilities, &cfg.constraints)
    }

    /// Updates power profile, host capabilities, and mobile/offline transfer constraints.
    pub fn update_power_and_constraints(
        &self,
        profile: PerformanceProfile,
        caps: SystemCapabilities,
        constraints: OfflineTransferConstraints,
    ) {
        let mut cfg = self.config.write();
        cfg.power_profile = profile;
        cfg.system_capabilities = caps;
        cfg.constraints = constraints;
    }

    /// Updates the user-configurable storage budget.
    pub fn update_storage_budget(&self, budget: StorageBudgetConfig) {
        self.config.write().storage_budget = budget;
    }

    /// Returns the number of jobs currently pending in the bounded queue.
    #[must_use]
    pub fn queued_len(&self) -> usize {
        self.queue.lock().len()
    }

    /// Enqueues an item for offline download after verifying:
    /// 1. Fail-closed [`CapabilityPolicy`] + provider capability check (zero network calls if blocked).
    /// 2. Duplicate-job prevention and bounded queue capacity.
    /// 3. Power/mobile/offline transfer constraints.
    /// 4. Provider entitlement check.
    /// 5. Pre-write storage budget and disk-space headroom check.
    pub async fn enqueue(
        &self,
        provider: &dyn OfflineProvider,
        account_id: &str,
        item_id: &str,
        title_hint: Option<&str>,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider.provider_id(), account_id)?;
        let cap_req = self.build_capability_request(provider.provider_id(), now_utc);

        // 1. Fail-closed capability evaluation BEFORE any entitlement or stream call!
        let cap_eval = provider.capability(&self.policy, &cap_req);
        if !cap_eval.permitted || !cap_eval.capability.allows_offline_download() {
            return Err(OfflineError::ProviderApprovalRequired {
                provider: provider.provider_id().to_owned(),
                reason: cap_eval.reason,
                policy_ref: cap_eval.policy_ref,
            });
        }

        // 2. Runtime power/mobile/offline constraint check.
        let power = self.power_policy();
        if !power.transfers_allowed {
            return Err(OfflineError::ConstraintBlocked {
                reason: power
                    .block_reason
                    .unwrap_or_else(|| "transfers blocked by runtime constraint".to_owned()),
            });
        }

        let job_key = JobKey {
            scope: scope.clone(),
            item_id: item_id.to_owned(),
        };

        // 3. Duplicate-job prevention and bounded queue check (before touching provider).
        let max_queue_cap = self.config.read().max_queue_capacity;
        {
            let active = self.active_or_queued.lock();
            if active.contains(&job_key) {
                return Err(OfflineError::DuplicateJob {
                    item_id: item_id.to_owned(),
                });
            }
            if self.queue.lock().len() >= max_queue_cap {
                return Err(OfflineError::QueueFull {
                    capacity: max_queue_cap,
                });
            }
        }

        // 4. Entitlement check via provider with bounded timeout.
        let timeout_ms = self.config.read().retry_policy.operation_timeout_ms;
        let grant = tokio::time::timeout(
            Duration::from_millis(timeout_ms),
            provider.check_entitlement(account_id, item_id, now_utc),
        )
        .await
        .map_err(|_| OfflineError::Timeout {
            operation: "check_entitlement".to_owned(),
            timeout_ms,
        })??;

        // 5. Pre-write storage budget and disk-space check.
        let used_bytes = self.with_manifest(&scope, |m| Ok(m.total_bytes_used()))?;
        let avail_disk = self.disk_probe.available_bytes(self.vault.vault_dir())?;
        self.config.read().storage_budget.check_space(
            used_bytes,
            grant.estimated_size_bytes,
            avail_disk,
        )?;

        // 6. Atomically reserve queue slot & persist `Eligible -> Queued` in manifest.
        {
            let mut active = self.active_or_queued.lock();
            if !active.insert(job_key.clone()) {
                return Err(OfflineError::DuplicateJob {
                    item_id: item_id.to_owned(),
                });
            }
            let mut q = self.queue.lock();
            if q.len() >= max_queue_cap {
                active.remove(&job_key);
                return Err(OfflineError::QueueFull {
                    capacity: max_queue_cap,
                });
            }
            q.push_back(QueuedJob {
                key: job_key.clone(),
                estimated_size_bytes: grant.estimated_size_bytes,
            });
            self.signals
                .lock()
                .insert(job_key, Arc::new(AtomicU8::new(SIGNAL_RUNNING)));
        }

        let entry = ManifestEntry {
            item_id: item_id.into(),
            title_hint: title_hint.map(Into::into),
            state: OfflineItemState::Queued,
            vault_object_id: Some(item_id.into()),
            byte_size: 0,
            chunk_count: 0,
            created_utc: now_utc,
            updated_utc: now_utc,
            issued_utc: grant.issued_utc,
            last_verified_utc: now_utc,
            expires_utc: grant.expires_utc,
            offline_grace_until_utc: grant.offline_grace_until_utc,
            is_local_user_owned: grant.is_local_user_owned,
            integrity_verified: false,
            revoked: false,
            reporting_required: grant.reporting_required,
            retry_count: 0,
            last_error_code: None,
        };

        self.with_manifest(&scope, |m| m.upsert_and_flush(entry, now_utc))?;
        self.emit_progress(
            &scope,
            item_id,
            OfflineItemState::Queued,
            0,
            Some(grant.estimated_size_bytes),
            0,
            None,
        );
        Ok(())
    }

    /// Pauses a queued or in-flight download job.
    pub fn pause_job(
        &self,
        provider_id: &str,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        let key = JobKey {
            scope: scope.clone(),
            item_id: item_id.to_owned(),
        };

        if let Some(sig) = self.signals.lock().get(&key) {
            sig.store(SIGNAL_PAUSED, Ordering::SeqCst);
        }

        // If still sitting in pending queue (not yet started), pull it out and mark Paused immediately.
        let mut removed_from_queue = false;
        {
            let mut q = self.queue.lock();
            if let Some(pos) = q.iter().position(|j| j.key == key) {
                q.remove(pos);
                removed_from_queue = true;
            }
        }
        if removed_from_queue {
            self.active_or_queued.lock().remove(&key);
            self.signals.lock().remove(&key);
            self.transition_manifest_entry(
                &scope,
                item_id,
                OfflineItemState::Paused,
                now_utc,
                None,
            )?;
            self.emit_progress(&scope, item_id, OfflineItemState::Paused, 0, None, 0, None);
        }
        Ok(())
    }

    /// Resumes a `Paused` item by re-checking constraints/entitlement and re-queuing it cleanly.
    pub async fn resume_job(
        &self,
        provider: &dyn OfflineProvider,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider.provider_id(), account_id)?;
        let current = self
            .with_manifest(&scope, |m| Ok(m.get(item_id).cloned()))?
            .ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
        current
            .state
            .validate_transition(OfflineItemState::Queued)?;
        let title_hint = current.title_hint.as_deref().map(str::to_owned);
        self.enqueue(provider, account_id, item_id, title_hint.as_deref(), now_utc)
            .await
    }

    /// Retries a `Failed` item by re-validating capability/entitlement and re-queuing it.
    pub async fn retry_job(
        &self,
        provider: &dyn OfflineProvider,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider.provider_id(), account_id)?;
        let current = self
            .with_manifest(&scope, |m| Ok(m.get(item_id).cloned()))?
            .ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
        if current.state != OfflineItemState::Failed {
            current
                .state
                .validate_transition(OfflineItemState::Queued)?;
        }
        let title_hint = current.title_hint.as_deref().map(str::to_owned);
        self.enqueue(provider, account_id, item_id, title_hint.as_deref(), now_utc)
            .await
    }

    /// Cancels a queued or active job, cleans up partial files atomically, and marks it `Removed`.
    pub fn cancel_job(
        &self,
        provider_id: &str,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        let key = JobKey {
            scope: scope.clone(),
            item_id: item_id.to_owned(),
        };

        if let Some(sig) = self.signals.lock().get(&key) {
            sig.store(SIGNAL_CANCELLED, Ordering::SeqCst);
        }

        let mut removed_from_queue = false;
        {
            let mut q = self.queue.lock();
            if let Some(pos) = q.iter().position(|j| j.key == key) {
                q.remove(pos);
                removed_from_queue = true;
            }
        }
        if removed_from_queue {
            self.active_or_queued.lock().remove(&key);
            self.signals.lock().remove(&key);
            let _ = self.vault.delete_object(&scope, item_id);
            let _ = self.vault.cleanup_part_files(&scope);
            self.transition_manifest_entry(
                &scope,
                item_id,
                OfflineItemState::Removed,
                now_utc,
                Some("cancelled"),
            )?;
            self.emit_progress(
                &scope,
                item_id,
                OfflineItemState::Removed,
                0,
                None,
                0,
                Some("cancelled".to_owned()),
            );
        }
        Ok(())
    }

    /// Executes all currently queued jobs belonging to `provider` with bounded concurrency
    /// derived from `music-power` (`Eco`/`1 GiB` = 1, `Balanced` = 2, `Extreme` <= 4).
    ///
    /// Returns per-job outcomes once the drained batch finishes; spawns zero persistent idle tasks.
    pub async fn process_queue(
        self: &Arc<Self>,
        provider: Arc<dyn OfflineProvider>,
        now_utc: i64,
    ) -> Vec<JobExecutionResult> {
        let power = self.power_policy();
        let semaphore = Arc::new(Semaphore::new(power.max_concurrent_jobs));

        // Drain jobs matching this provider from the bounded queue.
        let mut jobs = Vec::new();
        {
            let mut q = self.queue.lock();
            let mut remaining = VecDeque::with_capacity(q.len());
            while let Some(job) = q.pop_front() {
                if job.key.scope.provider == provider.provider_id() {
                    jobs.push(job);
                } else {
                    remaining.push_back(job);
                }
            }
            *q = remaining;
        }

        let mut join_set = JoinSet::new();
        for job in jobs {
            let coord = Arc::clone(self);
            let prov = Arc::clone(&provider);
            let sem = Arc::clone(&semaphore);
            join_set.spawn(async move {
                let _permit = sem.acquire_owned().await;
                coord.execute_single_job(prov, job, now_utc).await
            });
        }

        let mut results = Vec::new();
        while let Some(joined) = join_set.join_next().await {
            if let Ok(res) = joined {
                results.push(res);
            }
        }
        results
    }

    async fn execute_single_job(
        &self,
        provider: Arc<dyn OfflineProvider>,
        job: QueuedJob,
        now_utc: i64,
    ) -> JobExecutionResult {
        let scope = job.key.scope.clone();
        let item_id = job.key.item_id.clone();
        let signal = self
            .signals
            .lock()
            .get(&job.key)
            .cloned()
            .unwrap_or_else(|| Arc::new(AtomicU8::new(SIGNAL_RUNNING)));

        let retry_policy = self.config.read().retry_policy.clone();
        let mut retries_performed = 0u32;

        let outcome = 'attempt_loop: loop {
            // Check pause/cancel before starting attempt.
            match signal.load(Ordering::SeqCst) {
                SIGNAL_PAUSED => {
                    let _ = self.transition_manifest_entry(
                        &scope,
                        &item_id,
                        OfflineItemState::Paused,
                        now_utc,
                        None,
                    );
                    self.emit_progress(&scope, &item_id, OfflineItemState::Paused, 0, None, 0, None);
                    break 'attempt_loop Ok(OfflineItemState::Paused);
                }
                SIGNAL_CANCELLED => {
                    let _ = self.vault.delete_object(&scope, &item_id);
                    let _ = self.transition_manifest_entry(
                        &scope,
                        &item_id,
                        OfflineItemState::Removed,
                        now_utc,
                        Some("cancelled"),
                    );
                    self.emit_progress(
                        &scope,
                        &item_id,
                        OfflineItemState::Removed,
                        0,
                        None,
                        0,
                        Some("cancelled".to_owned()),
                    );
                    break 'attempt_loop Err(OfflineError::Cancelled {
                        item_id: item_id.clone(),
                    });
                }
                _ => {}
            }

            // Re-check runtime constraints before fetching.
            let power = self.power_policy();
            if !power.transfers_allowed {
                let reason = power
                    .block_reason
                    .unwrap_or_else(|| "blocked by transfer constraints".to_owned());
                let _ = self.transition_manifest_entry(
                    &scope,
                    &item_id,
                    OfflineItemState::Paused,
                    now_utc,
                    Some("constraint_blocked"),
                );
                self.emit_progress(
                    &scope,
                    &item_id,
                    OfflineItemState::Paused,
                    0,
                    Some(job.estimated_size_bytes),
                    0,
                    Some("constraint_blocked".to_owned()),
                );
                break 'attempt_loop Err(OfflineError::ConstraintBlocked { reason });
            }

            // Mark Downloading in manifest before streaming chunks.
            if let Err(e) = self.transition_manifest_entry(
                &scope,
                &item_id,
                OfflineItemState::Downloading,
                now_utc,
                None,
            ) {
                break 'attempt_loop Err(e);
            }
            self.emit_progress(
                &scope,
                &item_id,
                OfflineItemState::Downloading,
                0,
                Some(job.estimated_size_bytes),
                0,
                None,
            );

            match self
                .stream_and_verify_once(
                    provider.as_ref(),
                    &scope,
                    &item_id,
                    job.estimated_size_bytes,
                    &signal,
                    &retry_policy,
                    now_utc,
                )
                .await
            {
                Ok(final_state) => break 'attempt_loop Ok(final_state),
                Err(OfflineError::RateLimited { retry_after_secs }) => {
                    if retries_performed >= retry_policy.max_retries {
                        let err = OfflineError::RateLimited { retry_after_secs };
                        let _ = self.mark_failed(&scope, &item_id, now_utc, retries_performed, &err);
                        break 'attempt_loop Err(err);
                    }
                    match retry_policy.compute_delay(retries_performed, Some(retry_after_secs)) {
                        Some(wait) => {
                            retries_performed += 1;
                            let _ = self.record_retry_count(&scope, &item_id, retries_performed, now_utc);
                            tokio::time::sleep(wait).await;
                            // Re-transition Paused/Downloading cleanly for next retry
                            let _ = self.transition_manifest_entry(
                                &scope,
                                &item_id,
                                OfflineItemState::Paused,
                                now_utc,
                                Some("rate_limited"),
                            );
                            continue 'attempt_loop;
                        }
                        None => {
                            // Server requested a Retry-After exceeding inline bound; pause cleanly.
                            let _ = self.transition_manifest_entry(
                                &scope,
                                &item_id,
                                OfflineItemState::Paused,
                                now_utc,
                                Some("rate_limited"),
                            );
                            break 'attempt_loop Err(OfflineError::RateLimited { retry_after_secs });
                        }
                    }
                }
                Err(err @ (OfflineError::Transient { .. } | OfflineError::Timeout { .. })) => {
                    if retries_performed >= retry_policy.max_retries {
                        let _ = self.mark_failed(&scope, &item_id, now_utc, retries_performed, &err);
                        break 'attempt_loop Err(err);
                    }
                    let wait = retry_policy
                        .compute_delay(retries_performed, None)
                        .unwrap_or_else(|| Duration::from_millis(retry_policy.base_backoff_ms));
                    retries_performed += 1;
                    let _ = self.record_retry_count(&scope, &item_id, retries_performed, now_utc);
                    tokio::time::sleep(wait).await;
                    let _ = self.transition_manifest_entry(
                        &scope,
                        &item_id,
                        OfflineItemState::Paused,
                        now_utc,
                        Some(err.error_code()),
                    );
                    continue 'attempt_loop;
                }
                Err(OfflineError::Cancelled { item_id: id }) => {
                    let _ = self.vault.delete_object(&scope, &id);
                    let _ = self.transition_manifest_entry(
                        &scope,
                        &id,
                        OfflineItemState::Removed,
                        now_utc,
                        Some("cancelled"),
                    );
                    self.emit_progress(
                        &scope,
                        &id,
                        OfflineItemState::Removed,
                        0,
                        None,
                        0,
                        Some("cancelled".to_owned()),
                    );
                    break 'attempt_loop Err(OfflineError::Cancelled { item_id: id });
                }
                Err(fatal) => {
                    let _ = self.mark_failed(&scope, &item_id, now_utc, retries_performed, &fatal);
                    break 'attempt_loop Err(fatal);
                }
            }
        };

        self.active_or_queued.lock().remove(&job.key);
        self.signals.lock().remove(&job.key);

        JobExecutionResult {
            item_id,
            outcome,
            retries_performed,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_and_verify_once(
        &self,
        provider: &dyn OfflineProvider,
        scope: &KeyScope,
        item_id: &str,
        estimated_size: u64,
        signal: &AtomicU8,
        retry_policy: &RetryPolicy,
        now_utc: i64,
    ) -> Result<OfflineItemState, OfflineError> {
        // Re-check capability right before pulling stream chunks (defense in depth).
        let cap_req = self.build_capability_request(provider.provider_id(), now_utc);
        let cap_eval = provider.capability(&self.policy, &cap_req);
        if !cap_eval.permitted || !cap_eval.capability.allows_local_vault_storage() {
            return Err(OfflineError::ProviderApprovalRequired {
                provider: provider.provider_id().to_owned(),
                reason: cap_eval.reason,
                policy_ref: cap_eval.policy_ref,
            });
        }

        let mut stream = tokio::time::timeout(
            Duration::from_millis(retry_policy.operation_timeout_ms),
            provider.fetch_stream_chunks(&scope.account_id, item_id, 0),
        )
        .await
        .map_err(|_| OfflineError::Timeout {
            operation: "fetch_stream_chunks".to_owned(),
            timeout_ms: retry_policy.operation_timeout_ms,
        })??;

        let total_hint = stream.total_size_hint().or(Some(estimated_size));
        let mut writer = self.vault.begin_write(scope, item_id)?;
        let base_used_bytes = self.with_manifest(scope, |m| Ok(m.total_bytes_used()))?;
        let mut bytes_written_this_item: u64 = 0;

        while let Some(chunk_res) = tokio::time::timeout(
            Duration::from_millis(retry_policy.operation_timeout_ms),
            stream.next_chunk(),
        )
        .await
        .map_err(|_| OfflineError::Timeout {
            operation: "read_stream_chunk".to_owned(),
            timeout_ms: retry_policy.operation_timeout_ms,
        })? {
            // Check cooperative pause/cancel before writing each chunk.
            match signal.load(Ordering::SeqCst) {
                SIGNAL_PAUSED => {
                    writer.abort();
                    self.transition_manifest_entry(
                        scope,
                        item_id,
                        OfflineItemState::Paused,
                        now_utc,
                        None,
                    )?;
                    self.emit_progress(
                        scope,
                        item_id,
                        OfflineItemState::Paused,
                        bytes_written_this_item,
                        total_hint,
                        compute_percent(bytes_written_this_item, total_hint),
                        None,
                    );
                    return Ok(OfflineItemState::Paused);
                }
                SIGNAL_CANCELLED => {
                    writer.abort();
                    return Err(OfflineError::Cancelled {
                        item_id: item_id.to_owned(),
                    });
                }
                _ => {}
            }

            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    writer.abort();
                    return Err(e);
                }
            };

            // Mid-write disk-space & storage budget check BEFORE encrypting/writing chunk!
            let avail_disk = self.disk_probe.available_bytes(self.vault.vault_dir())?;
            let chunk_overhead = (chunk.len() as u64).saturating_add(64);
            if let Err(e) = self.config.read().storage_budget.check_space(
                base_used_bytes.saturating_add(bytes_written_this_item),
                chunk_overhead,
                avail_disk,
            ) {
                writer.abort();
                return Err(e);
            }

            if let Err(e) = writer.write_plaintext(&chunk) {
                writer.abort();
                return Err(e);
            }
            bytes_written_this_item = bytes_written_this_item.saturating_add(chunk.len() as u64);

            self.emit_progress(
                scope,
                item_id,
                OfflineItemState::Downloading,
                bytes_written_this_item,
                total_hint,
                compute_percent(bytes_written_this_item, total_hint),
                None,
            );
        }

        // Atomic finalize (.part -> .zlof)
        let meta = writer.finish()?;

        // Streaming verification of every chunk's AES-256-GCM tag before transitioning to Verified!
        let verified_meta = match self.vault.verify_object(scope, item_id) {
            Ok(vm) => vm,
            Err(e) => {
                let _ = self.vault.delete_object(scope, item_id);
                return Err(e);
            }
        };

        // Step 1: Downloading -> Verified (authenticated bytes verified, NOT yet Playable).
        self.with_manifest(scope, |m| {
            let mut entry = m.get(item_id).cloned().ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
            entry.state.validate_transition(OfflineItemState::Verified)?;
            entry.state = OfflineItemState::Verified;
            entry.byte_size = meta.encrypted_file_len;
            entry.chunk_count = u32::try_from(verified_meta.total_chunks).unwrap_or(u32::MAX);
            entry.integrity_verified = true;
            entry.updated_utc = now_utc;
            entry.last_error_code = None;
            m.upsert_and_flush(entry, now_utc)
        })?;
        self.emit_progress(
            scope,
            item_id,
            OfflineItemState::Verified,
            verified_meta.plaintext_len,
            Some(verified_meta.plaintext_len),
            100,
            None,
        );

        // Step 2: Explicit entitlement authorization (`Verified -> Playable` only if valid at `now_utc`).
        let final_state = self.with_manifest(scope, |m| {
            let mut entry = m.get(item_id).cloned().ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
            let mut ent = entry.to_entitlement_record(scope);
            ent.transition_to(OfflineItemState::Playable)?;
            match ent.can_play_now(now_utc) {
                EntitlementDecision::Allow { .. } => {
                    entry.state = OfflineItemState::Playable;
                    entry.updated_utc = now_utc;
                    m.upsert_and_flush(entry, now_utc)?;
                    Ok(OfflineItemState::Playable)
                }
                EntitlementDecision::Deny {
                    effective_state, ..
                } => {
                    entry.state = effective_state;
                    entry.updated_utc = now_utc;
                    m.upsert_and_flush(entry, now_utc)?;
                    Ok(effective_state)
                }
            }
        })?;

        self.emit_progress(
            scope,
            item_id,
            final_state,
            verified_meta.plaintext_len,
            Some(verified_meta.plaintext_len),
            100,
            None,
        );
        Ok(final_state)
    }

    /// Authorizes offline playback at `now_utc` and opens a streaming AES-256-GCM decryptor.
    ///
    /// - Enforces that `Verified` alone is NOT `Playable`.
    /// - Detects clock rollback (`now_utc < last_verified_utc`) -> transitions manifest entry
    ///   to `RefreshRequired` and returns [`OfflineError::ClockRollbackDetected`].
    /// - Detects expiry -> transitions manifest entry to `Expired` and returns
    ///   [`OfflineError::EntitlementDenied`].
    /// - Verifies container header/AAD/keys before returning [`VaultDecryptReader`].
    pub fn authorize_playback(
        &self,
        provider_id: &str,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<VaultDecryptReader, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        let (decision, prev_last_verified) = self.with_manifest(&scope, |m| {
            let mut entry = m.get(item_id).cloned().ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
            let last_verified = entry.last_verified_utc;
            let mut ent = entry.to_entitlement_record(&scope);
            let decision = ent.evaluate_and_update(now_utc);
            if ent.state != entry.state {
                entry.state = ent.state;
                entry.updated_utc = now_utc;
                m.upsert_and_flush(entry, now_utc)?;
            }
            Ok((decision, last_verified))
        })?;

        match decision {
            EntitlementDecision::Allow { .. } => self.vault.open_decrypt_reader(&scope, item_id),
            EntitlementDecision::Deny {
                effective_state,
                reason,
                ..
            } => {
                if effective_state == OfflineItemState::RefreshRequired
                    && now_utc < prev_last_verified
                {
                    Err(OfflineError::ClockRollbackDetected {
                        last_verified_utc: prev_last_verified,
                        observed_now_utc: now_utc,
                    })
                } else {
                    Err(OfflineError::EntitlementDenied {
                        item_id: item_id.to_owned(),
                        state: effective_state,
                        reason,
                    })
                }
            }
        }
    }

    /// Refreshes an item's entitlement online via `provider`, restoring `Playable` status
    /// (or transitioning to `Revoked` and deleting content if revoked by the provider).
    pub async fn refresh_entitlement(
        &self,
        provider: &dyn OfflineProvider,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<ManifestEntry, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider.provider_id(), account_id)?;
        let cap_req = self.build_capability_request(provider.provider_id(), now_utc);
        let cap_eval = provider.capability(&self.policy, &cap_req);
        if !cap_eval.permitted {
            return Err(OfflineError::ProviderApprovalRequired {
                provider: provider.provider_id().to_owned(),
                reason: cap_eval.reason,
                policy_ref: cap_eval.policy_ref,
            });
        }

        match provider
            .refresh_entitlement(account_id, item_id, now_utc)
            .await
        {
            Ok(grant) => {
                let updated = self.with_manifest(&scope, |m| {
                    let mut entry =
                        m.get(item_id).cloned().ok_or_else(|| OfflineError::NotFound {
                            item_id: item_id.to_owned(),
                        })?;
                    if entry.state != OfflineItemState::Playable {
                        entry.state.validate_transition(OfflineItemState::Playable)?;
                        entry.state = OfflineItemState::Playable;
                    }
                    entry.issued_utc = grant.issued_utc;
                    entry.last_verified_utc = now_utc;
                    entry.expires_utc = grant.expires_utc;
                    entry.offline_grace_until_utc = grant.offline_grace_until_utc;
                    entry.updated_utc = now_utc;
                    entry.last_error_code = None;
                    m.upsert_and_flush(entry.clone(), now_utc)?;
                    Ok(entry)
                })?;
                self.emit_progress(
                    &scope,
                    item_id,
                    updated.state,
                    updated.byte_size,
                    Some(updated.byte_size),
                    100,
                    None,
                );
                Ok(updated)
            }
            Err(OfflineError::EntitlementDenied {
                state: OfflineItemState::Revoked,
                reason,
                ..
            }) => {
                self.revoke_item(provider, account_id, item_id, now_utc).await?;
                Err(OfflineError::EntitlementDenied {
                    item_id: item_id.to_owned(),
                    state: OfflineItemState::Revoked,
                    reason,
                })
            }
            Err(e) => Err(e),
        }
    }

    /// Revokes an item, deletes its encrypted vault container, invokes provider cleanup,
    /// and updates the manifest to `Revoked`.
    pub async fn revoke_item(
        &self,
        provider: &dyn OfflineProvider,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider.provider_id(), account_id)?;
        let _ = self.vault.delete_object(&scope, item_id)?;
        let _ = provider.revoke_and_cleanup(account_id, item_id).await?;
        self.with_manifest(&scope, |m| {
            if let Some(mut entry) = m.get(item_id).cloned() {
                if entry.state != OfflineItemState::Revoked {
                    entry.state.validate_transition(OfflineItemState::Revoked)?;
                }
                entry.state = OfflineItemState::Revoked;
                entry.revoked = true;
                entry.integrity_verified = false;
                entry.byte_size = 0;
                entry.chunk_count = 0;
                entry.updated_utc = now_utc;
                m.upsert_and_flush(entry, now_utc)?;
            }
            Ok(())
        })?;
        self.emit_progress(&scope, item_id, OfflineItemState::Revoked, 0, None, 0, None);
        Ok(())
    }

    /// Removes an item's encrypted container and transitions its manifest entry to `Removed`.
    pub fn remove_item(
        &self,
        provider_id: &str,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        let _ = self.vault.delete_object(&scope, item_id)?;
        self.with_manifest(&scope, |m| {
            if let Some(mut entry) = m.get(item_id).cloned() {
                if entry.state != OfflineItemState::Removed {
                    entry.state.validate_transition(OfflineItemState::Removed)?;
                }
                entry.state = OfflineItemState::Removed;
                entry.integrity_verified = false;
                entry.byte_size = 0;
                entry.chunk_count = 0;
                entry.updated_utc = now_utc;
                m.upsert_and_flush(entry, now_utc)?;
            }
            Ok(())
        })?;
        self.emit_progress(&scope, item_id, OfflineItemState::Removed, 0, None, 0, None);
        Ok(())
    }

    /// Wipes all offline content, manifests, and encryption keys for `(provider_id, account_id)`
    /// while preserving all other accounts, providers, and unrelated local user media.
    pub fn wipe_account(
        &self,
        provider_id: &str,
        account_id: &str,
    ) -> Result<(), OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;

        // Cancel any queued or in-flight jobs for this scope first.
        {
            let mut q = self.queue.lock();
            q.retain(|j| j.key.scope != scope);
            self.active_or_queued.lock().retain(|k| k.scope != scope);
            let mut sigs = self.signals.lock();
            for (k, sig) in sigs.iter() {
                if k.scope == scope {
                    sig.store(SIGNAL_CANCELLED, Ordering::SeqCst);
                }
            }
            sigs.retain(|k, _| k.scope != scope);
        }

        let mut manifests = self.manifests.lock();
        if let Some(mut store) = manifests.remove(&scope) {
            store.wipe_account()?;
        } else {
            self.vault.wipe_account_scope(&scope)?;
        }
        Ok(())
    }

    /// Runs crash recovery for an account scope (`*.part*` cleanup and manifest reconciliation).
    pub fn recover_account(
        &self,
        provider_id: &str,
        account_id: &str,
        now_utc: i64,
    ) -> Result<CrashRecoveryReport, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        self.with_manifest(&scope, |m| m.recover_interrupted_writes(now_utc))
    }

    /// Looks up a single manifest entry for `(provider_id, account_id, item_id)`.
    pub fn get_entry(
        &self,
        provider_id: &str,
        account_id: &str,
        item_id: &str,
    ) -> Result<Option<ManifestEntry>, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        self.with_manifest(&scope, |m| Ok(m.get(item_id).cloned()))
    }

    /// Returns a bounded page of manifest entries for UI rendering without loading all items.
    pub fn list_page(
        &self,
        provider_id: &str,
        account_id: &str,
        state_filter: Option<OfflineItemState>,
        offset: usize,
        limit: usize,
    ) -> Result<ManifestPage, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        self.with_manifest(&scope, |m| Ok(m.list_page(state_filter, offset, limit)))
    }

    /// Produces a secret-safe redacted [`DiagnosticSummary`] for support or inspection.
    pub fn diagnostic_summary(
        &self,
        provider_id: &str,
        account_id: &str,
        advisories: Vec<String>,
    ) -> Result<DiagnosticSummary, OfflineError> {
        let scope = KeyScope::new(self.vault.edition(), provider_id, account_id)?;
        let stats = self.with_manifest(&scope, |m| Ok(m.stats()))?;
        let power = self.power_policy();
        let budget_bytes = self.config.read().storage_budget.max_vault_bytes;
        let summary = DiagnosticSummary {
            edition: self.vault.edition(),
            provider: provider_id.to_owned(),
            account_scope_fingerprint: scope.account_fingerprint(),
            power_profile: power.effective_profile.as_str().to_owned(),
            max_concurrent_jobs: power.max_concurrent_jobs,
            queued_jobs: self.queued_len(),
            vault_bytes_used: stats.total_bytes_used,
            storage_budget_bytes: budget_bytes,
            counts_by_state: stats.counts_by_state,
            advisories,
        };
        Ok(summary.redacted())
    }

    fn build_capability_request(&self, provider_id: &str, now_utc: i64) -> CapabilityRequest {
        let cfg = self.config.read();
        CapabilityRequest {
            provider: provider_id.to_owned(),
            product: cfg.product_name.clone(),
            os: cfg.os_name.clone(),
            territory: cfg.territory.clone(),
            active_edition: self.vault.edition(),
            now_utc,
        }
    }

    fn with_manifest<T>(
        &self,
        scope: &KeyScope,
        f: impl FnOnce(&mut OfflineManifestStore) -> Result<T, OfflineError>,
    ) -> Result<T, OfflineError> {
        let mut guard = self.manifests.lock();
        if !guard.contains_key(scope) {
            let opened = OfflineManifestStore::open(Arc::clone(&self.vault), scope.clone())?;
            guard.insert(scope.clone(), opened);
        }
        let store = guard.get_mut(scope).expect("manifest inserted above");
        f(store)
    }

    fn transition_manifest_entry(
        &self,
        scope: &KeyScope,
        item_id: &str,
        target: OfflineItemState,
        now_utc: i64,
        error_code: Option<&str>,
    ) -> Result<(), OfflineError> {
        self.with_manifest(scope, |m| {
            let mut entry = m.get(item_id).cloned().ok_or_else(|| OfflineError::NotFound {
                item_id: item_id.to_owned(),
            })?;
            if entry.state != target {
                entry.state.validate_transition(target)?;
                entry.state = target;
            }
            entry.updated_utc = now_utc;
            entry.last_error_code = error_code.map(Into::into);
            m.upsert_and_flush(entry, now_utc)
        })
    }

    fn record_retry_count(
        &self,
        scope: &KeyScope,
        item_id: &str,
        retries: u32,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        self.with_manifest(scope, |m| {
            if let Some(mut entry) = m.get(item_id).cloned() {
                entry.retry_count = u16::try_from(retries).unwrap_or(u16::MAX);
                entry.updated_utc = now_utc;
                m.upsert_and_flush(entry, now_utc)?;
            }
            Ok(())
        })
    }

    fn mark_failed(
        &self,
        scope: &KeyScope,
        item_id: &str,
        now_utc: i64,
        retries: u32,
        err: &OfflineError,
    ) -> Result<(), OfflineError> {
        let code = err.error_code();
        self.with_manifest(scope, |m| {
            if let Some(mut entry) = m.get(item_id).cloned() {
                if entry.state != OfflineItemState::Failed
                    && entry.state.can_transition_to(OfflineItemState::Failed)
                {
                    entry.state = OfflineItemState::Failed;
                }
                entry.integrity_verified = false;
                entry.retry_count = u16::try_from(retries).unwrap_or(u16::MAX);
                entry.updated_utc = now_utc;
                entry.last_error_code = Some(code.into());
                m.upsert_and_flush(entry, now_utc)?;
            }
            Ok(())
        })?;
        self.emit_progress(
            scope,
            item_id,
            OfflineItemState::Failed,
            0,
            None,
            0,
            Some(code.to_owned()),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_progress(
        &self,
        scope: &KeyScope,
        item_id: &str,
        state: OfflineItemState,
        bytes_downloaded: u64,
        total_bytes_hint: Option<u64>,
        percent: u8,
        error_code: Option<String>,
    ) {
        let event = OfflineProgressEvent {
            provider: scope.provider.clone(),
            account_scope_fingerprint: scope.account_fingerprint(),
            item_id: item_id.to_owned(),
            state,
            bytes_downloaded,
            total_bytes_hint,
            percent,
            error_code,
        };
        if self.coalescer.lock().should_emit(&event, Instant::now()) {
            let _ = self.events.send(event);
        }
    }
}

fn compute_percent(done: u64, total_hint: Option<u64>) -> u8 {
    match total_hint {
        Some(total) if total > 0 => ((done.saturating_mul(100)) / total).min(100) as u8,
        _ => 0,
    }
}
