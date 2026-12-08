//! Account-scoped and edition-scoped transactional offline manifest store.
//!
//! Guarantees:
//! - **Atomic durability**: writes to a `0o600` temporary file, `sync_all()`s, atomically
//!   renames into place, and syncs the parent directory.
//! - **Corruption detection**: embeds a SHA-256 digest over canonical entry JSON alongside
//!   `schema_version`, `edition`, `provider`, and `account_scope_hash`. Any silent bit-rot,
//!   truncation, or cross-account file swap returns [`OfflineError::ManifestCorrupted`].
//! - **Crash recovery**: [`OfflineManifestStore::recover_interrupted_writes`] cleans up
//!   orphaned `*.part*` / `*.tmp.*` files and reconciles interrupted `Downloading` items.
//! - **Zero-secret serialization**: stores only compact metadata and opaque IDs — never OAuth
//!   tokens, vault keys, raw account emails, or credentialed URLs.
//! - **Bounded paging for 100k+ entries**: compact entry layout, O(1) incremental state/byte
//!   counters, and paginated queries (`list_page`) avoid materializing entire libraries.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::OfflineError;
use crate::lifecycle::{EntitlementRecord, OfflineItemState};
use crate::redaction::redact_path;
use crate::vault::{
    create_private_new_file, reject_symlinks_under, sync_parent_dir, validate_safe_identifier,
    EncryptedVault, KeyScope,
};

/// Current on-disk manifest JSON envelope schema version.
pub const MANIFEST_SCHEMA_VERSION: u32 = 1;

/// Filename for the per-account transactional offline manifest.
pub const MANIFEST_FILENAME: &str = "manifest.json";

/// Compact per-item offline metadata record persisted inside an account-scoped manifest.
///
/// Deliberately omits encryption keys, OAuth tokens, signed URLs, and raw filesystem paths.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Catalog item identifier (validated traversal-safe).
    pub item_id: Box<str>,
    /// Optional bounded display title hint (never a URL or credential).
    pub title_hint: Option<Box<str>>,
    /// Current offline item lifecycle state.
    pub state: OfflineItemState,
    /// Logical object identifier inside [`EncryptedVault`], if stored.
    pub vault_object_id: Option<Box<str>>,
    /// On-disk encrypted container size in bytes (0 when not yet stored).
    pub byte_size: u64,
    /// Number of authenticated chunks stored in the container.
    pub chunk_count: u32,
    /// UTC epoch seconds when this record was created.
    pub created_utc: i64,
    /// UTC epoch seconds when this record was last updated.
    pub updated_utc: i64,
    /// UTC epoch seconds when entitlement was issued.
    pub issued_utc: i64,
    /// UTC epoch seconds when entitlement was last authoritatively verified.
    pub last_verified_utc: i64,
    /// Hard UTC expiry timestamp (never a hard-coded 30-day assumption).
    pub expires_utc: Option<i64>,
    /// Optional offline check-in grace timestamp before hard expiry.
    pub offline_grace_until_utc: Option<i64>,
    /// `true` strictly for local user-owned media or local synthetic fixtures.
    pub is_local_user_owned: bool,
    /// `true` only after authenticated AES-256-GCM verification passed.
    pub integrity_verified: bool,
    /// Sticky revocation flag.
    pub revoked: bool,
    /// Whether authorized offline playback must be reported when required.
    pub reporting_required: bool,
    /// Number of retry attempts consumed for the current transfer.
    pub retry_count: u16,
    /// Compact redacted error code from the last failure, if any.
    pub last_error_code: Option<Box<str>>,
}

impl ManifestEntry {
    /// Projects this manifest entry into an [`EntitlementRecord`] for lifecycle and
    /// playback authorization checks.
    #[must_use]
    pub fn to_entitlement_record(&self, scope: &KeyScope) -> EntitlementRecord {
        EntitlementRecord {
            provider: scope.provider.clone(),
            account_id: scope.account_id.clone(),
            item_id: self.item_id.to_string(),
            state: self.state,
            issued_utc: self.issued_utc,
            last_verified_utc: self.last_verified_utc,
            expires_utc: self.expires_utc,
            offline_grace_until_utc: self.offline_grace_until_utc,
            is_local_user_owned: self.is_local_user_owned,
            integrity_verified: self.integrity_verified,
            revoked: self.revoked,
            reporting_required: self.reporting_required,
        }
    }

    /// Validates that no free-form field contains embedded URL credentials, bearer tokens,
    /// or raw 256-bit hex key material.
    pub fn validate_no_secrets(&self) -> Result<(), OfflineError> {
        validate_safe_identifier("item_id", &self.item_id)?;
        if let Some(ref obj_id) = self.vault_object_id {
            validate_safe_identifier("vault_object_id", obj_id)?;
        }
        let fields: [(&str, Option<&str>); 4] = [
            ("item_id", Some(self.item_id.as_ref())),
            ("title_hint", self.title_hint.as_deref()),
            ("vault_object_id", self.vault_object_id.as_deref()),
            ("last_error_code", self.last_error_code.as_deref()),
        ];
        for (name, val) in fields {
            if let Some(text) = val {
                if contains_forbidden_secret_pattern(text) {
                    return Err(OfflineError::Serialization {
                        message: format!(
                            "manifest field `{name}` rejected: potential credential, URL, or raw key material detected"
                        ),
                    });
                }
            }
        }
        Ok(())
    }
}

fn contains_forbidden_secret_pattern(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    for needle in [
        "://",
        "bearer ",
        "basic ",
        "access_token=",
        "refresh_token=",
        "client_secret=",
        "api_key=",
        "apikey=",
        "password=",
        "passwd=",
        "vault_key=",
    ] {
        if lower.contains(needle) {
            return true;
        }
    }
    // Reject 64+ contiguous hex characters (raw 256-bit key material).
    let mut hex_run = 0usize;
    for ch in text.chars() {
        if ch.is_ascii_hexdigit() {
            hex_run += 1;
            if hex_run >= 64 {
                return true;
            }
        } else {
            hex_run = 0;
        }
    }
    false
}

/// Paginated slice of [`ManifestEntry`] items returned by [`OfflineManifestStore::list_page`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestPage {
    /// Items in this page (length `<= limit`).
    pub items: Vec<ManifestEntry>,
    /// Total number of items matching the requested filter.
    pub total_matching: usize,
    /// Offset applied to this page.
    pub offset: usize,
    /// Maximum items requested per page.
    pub limit: usize,
}

/// O(1) aggregate counters maintained incrementally by [`OfflineManifestStore`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestStats {
    /// Total entries currently indexed in this account manifest.
    pub total_entries: usize,
    /// Sum of encrypted container `byte_size` across active entries.
    pub total_bytes_used: u64,
    /// Per-state item counts keyed by [`OfflineItemState::as_str`].
    pub counts_by_state: BTreeMap<String, u64>,
}

/// Report returned by [`OfflineManifestStore::recover_interrupted_writes`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashRecoveryReport {
    /// Number of orphaned `*.part*` and `*.tmp.*` files deleted.
    pub removed_temp_files: usize,
    /// Item IDs transitioned from interrupted `Downloading` -> `Paused`.
    pub reconciled_interrupted_items: Vec<String>,
    /// Item IDs marked `Failed` because their expected `.zlof` vault file was missing.
    pub missing_vault_objects: Vec<String>,
}

/// Integrity-checked on-disk JSON envelope for an account-scoped offline manifest.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ManifestEnvelope {
    schema_version: u32,
    edition: String,
    provider: String,
    /// Domain-separated SHA-256 hex digest of the account scope (never raw email/username).
    account_scope_hash: String,
    revision: u64,
    updated_utc: i64,
    /// SHA-256 hex digest of the canonical serialized `entries` array.
    payload_sha256: String,
    entries: Vec<ManifestEntry>,
}

/// Transactional, account-scoped and edition-scoped manifest index backed by atomic
/// `0o600` JSON snapshots inside the isolated vault directory.
pub struct OfflineManifestStore {
    vault: Arc<EncryptedVault>,
    scope: KeyScope,
    manifest_path: PathBuf,
    revision: u64,
    entries: HashMap<Box<str>, ManifestEntry>,
    total_bytes_used: u64,
    state_counts: [u64; 13],
}

impl OfflineManifestStore {
    /// Opens or initializes an account-scoped [`OfflineManifestStore`], verifying manifest
    /// integrity if a persisted manifest already exists.
    pub fn open(vault: Arc<EncryptedVault>, scope: KeyScope) -> Result<Self, OfflineError> {
        let dir = vault.ensure_account_dir(&scope)?;
        let manifest_path = dir.join(MANIFEST_FILENAME);
        let mut store = Self {
            vault,
            scope,
            manifest_path,
            revision: 0,
            entries: HashMap::new(),
            total_bytes_used: 0,
            state_counts: [0u64; 13],
        };
        if store.manifest_path.exists() {
            store.load_from_disk()?;
        }
        Ok(store)
    }

    /// Creates an in-memory manifest store bound to `vault` and `scope` without immediately
    /// loading from disk (used internally or for fast bounded-memory benchmarks).
    pub fn open_empty(vault: Arc<EncryptedVault>, scope: KeyScope) -> Result<Self, OfflineError> {
        let dir = vault.ensure_account_dir(&scope)?;
        let manifest_path = dir.join(MANIFEST_FILENAME);
        Ok(Self {
            vault,
            scope,
            manifest_path,
            revision: 0,
            entries: HashMap::new(),
            total_bytes_used: 0,
            state_counts: [0u64; 13],
        })
    }

    /// Returns the account isolation scope.
    #[must_use]
    pub fn scope(&self) -> &KeyScope {
        &self.scope
    }

    /// Returns the on-disk manifest file path.
    #[must_use]
    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    /// Returns the monotonic commit revision number.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns total number of indexed entries in O(1).
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no entries exist.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns total encrypted bytes tracked in this account scope in O(1).
    #[must_use]
    pub const fn total_bytes_used(&self) -> u64 {
        self.total_bytes_used
    }

    /// Returns O(1) aggregate stats across all states.
    #[must_use]
    pub fn stats(&self) -> ManifestStats {
        let mut counts_by_state = BTreeMap::new();
        for (idx, state) in OfflineItemState::all().iter().enumerate() {
            let count = self.state_counts[idx];
            if count > 0 {
                counts_by_state.insert(state.as_str().to_owned(), count);
            }
        }
        ManifestStats {
            total_entries: self.entries.len(),
            total_bytes_used: self.total_bytes_used,
            counts_by_state,
        }
    }

    /// Looks up a single entry by `item_id`.
    #[must_use]
    pub fn get(&self, item_id: &str) -> Option<&ManifestEntry> {
        self.entries.get(item_id)
    }

    /// Inserts or updates a [`ManifestEntry`] in memory (maintaining O(1) counters) and
    /// validates zero-secret invariants. Call [`Self::flush`] to commit atomically to disk.
    pub fn upsert_in_memory(&mut self, entry: ManifestEntry) -> Result<(), OfflineError> {
        entry.validate_no_secrets()?;
        let key = entry.item_id.clone();
        if let Some(prev) = self.entries.insert(key, entry.clone()) {
            self.dec_counters(&prev);
        }
        self.inc_counters(&entry);
        Ok(())
    }

    /// Inserts or updates a [`ManifestEntry`] and immediately commits atomically to disk.
    pub fn upsert_and_flush(
        &mut self,
        entry: ManifestEntry,
        now_utc: i64,
    ) -> Result<(), OfflineError> {
        self.upsert_in_memory(entry)?;
        self.flush(now_utc)
    }

    /// Removes an entry from memory (returning the removed entry if present).
    pub fn remove_in_memory(&mut self, item_id: &str) -> Option<ManifestEntry> {
        let removed = self.entries.remove(item_id);
        if let Some(ref prev) = removed {
            self.dec_counters(prev);
        }
        removed
    }

    /// Returns a bounded page of entries optionally filtered by [`OfflineItemState`].
    ///
    /// Never clones the entire index; scales cleanly to 100k+ entries with bounded allocations.
    #[must_use]
    pub fn list_page(
        &self,
        state_filter: Option<OfflineItemState>,
        offset: usize,
        limit: usize,
    ) -> ManifestPage {
        let capped_limit = limit.min(500);
        let mut total_matching = 0usize;
        let mut items = Vec::with_capacity(capped_limit.min(64));

        for entry in self.entries.values() {
            if let Some(req_state) = state_filter {
                if entry.state != req_state {
                    continue;
                }
            }
            if total_matching >= offset && items.len() < capped_limit {
                items.push(entry.clone());
            }
            total_matching += 1;
        }

        // Deterministic page ordering by item_id within the returned page.
        items.sort_by(|a, b| a.item_id.cmp(&b.item_id));

        ManifestPage {
            items,
            total_matching,
            offset,
            limit: capped_limit,
        }
    }

    /// Atomically commits the current manifest index to disk (`0o600` temp file + `sync_all` +
    /// atomic `rename` + parent dir sync) with a SHA-256 integrity digest.
    pub fn flush(&mut self, now_utc: i64) -> Result<(), OfflineError> {
        let dir = self.vault.ensure_account_dir(&self.scope)?;
        reject_symlinks_under(self.vault.vault_dir(), &self.manifest_path)?;

        let mut entries: Vec<ManifestEntry> = self.entries.values().cloned().collect();
        entries.sort_by(|a, b| a.item_id.cmp(&b.item_id));
        for entry in &entries {
            entry.validate_no_secrets()?;
        }

        let payload_json = serde_json::to_vec(&entries).map_err(|e| OfflineError::Serialization {
            message: format!("failed to encode manifest entries: {e}"),
        })?;
        let payload_sha256 = sha256_hex(&payload_json);

        let next_revision = self.revision.saturating_add(1);
        let envelope = ManifestEnvelope {
            schema_version: MANIFEST_SCHEMA_VERSION,
            edition: self.scope.edition.clone(),
            provider: self.scope.provider.clone(),
            account_scope_hash: hex::encode(self.scope.account_scope_hash()),
            revision: next_revision,
            updated_utc: now_utc,
            payload_sha256,
            entries,
        };

        let encoded = serde_json::to_vec_pretty(&envelope).map_err(|e| {
            OfflineError::Serialization {
                message: format!("failed to encode manifest envelope: {e}"),
            }
        })?;

        let tmp_path = dir.join(format!(
            "{MANIFEST_FILENAME}.tmp.{}",
            Uuid::new_v4().simple()
        ));
        reject_symlinks_under(self.vault.vault_dir(), &tmp_path)?;

        let write_result = (|| -> Result<(), OfflineError> {
            let mut file = create_private_new_file(&tmp_path)?;
            file.write_all(&encoded).map_err(|e| OfflineError::Io {
                operation: "write_manifest_tmp".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            file.sync_all().map_err(|e| OfflineError::Io {
                operation: "sync_manifest_tmp".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            drop(file);

            fs::rename(&tmp_path, &self.manifest_path).map_err(|e| OfflineError::Io {
                operation: "atomic_rename_manifest".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            sync_parent_dir(&self.manifest_path);
            Ok(())
        })();

        if write_result.is_err() && tmp_path.exists() {
            let _ = fs::remove_file(&tmp_path);
        }
        write_result?;

        self.revision = next_revision;
        Ok(())
    }

    /// Loads and cryptographically integrity-checks the manifest from disk.
    pub fn load_from_disk(&mut self) -> Result<(), OfflineError> {
        reject_symlinks_under(self.vault.vault_dir(), &self.manifest_path)?;

        let mut file = File::open(&self.manifest_path).map_err(|e| OfflineError::Io {
            operation: "open_manifest".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        let mut raw = Vec::new();
        file.read_to_end(&mut raw).map_err(|e| OfflineError::Io {
            operation: "read_manifest".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;

        let envelope: ManifestEnvelope =
            serde_json::from_slice(&raw).map_err(|e| OfflineError::ManifestCorrupted {
                reason: format!("invalid manifest JSON: {e}"),
            })?;

        if envelope.schema_version != MANIFEST_SCHEMA_VERSION {
            return Err(OfflineError::ManifestCorrupted {
                reason: format!(
                    "unsupported manifest schema_version {}",
                    envelope.schema_version
                ),
            });
        }

        let expected_account_hash = hex::encode(self.scope.account_scope_hash());
        if envelope.edition != self.scope.edition
            || envelope.provider != self.scope.provider
            || envelope.account_scope_hash != expected_account_hash
        {
            return Err(OfflineError::ManifestCorrupted {
                reason: "manifest scope header mismatches requested (edition, provider, account)"
                    .to_owned(),
            });
        }

        let canonical_payload =
            serde_json::to_vec(&envelope.entries).map_err(|e| OfflineError::Serialization {
                message: format!("failed to canonicalize loaded entries: {e}"),
            })?;
        let actual_digest = sha256_hex(&canonical_payload);
        if actual_digest != envelope.payload_sha256 {
            return Err(OfflineError::ManifestCorrupted {
                reason: "manifest payload SHA-256 integrity digest mismatch".to_owned(),
            });
        }

        self.entries.clear();
        self.total_bytes_used = 0;
        self.state_counts = [0u64; 13];
        self.revision = envelope.revision;

        for entry in envelope.entries {
            entry.validate_no_secrets()?;
            self.inc_counters(&entry);
            self.entries.insert(entry.item_id.clone(), entry);
        }

        Ok(())
    }

    /// Performs startup crash recovery for this account scope:
    /// 1. Removes orphaned `*.part*` and `*.tmp.*` files (leaving zero plaintext residue).
    /// 2. Reconciles any entry stuck in `Downloading` whose `.zlof` file does not exist
    ///    cleanly back to `Paused`.
    /// 3. Flags any `Verified`/`Playable` entry whose `.zlof` file disappeared as `Failed`.
    /// 4. Commits the reconciled manifest atomically if any entry changed.
    pub fn recover_interrupted_writes(
        &mut self,
        now_utc: i64,
    ) -> Result<CrashRecoveryReport, OfflineError> {
        let removed_temp_files = self.vault.cleanup_part_files(&self.scope)?;
        let mut reconciled_interrupted_items = Vec::new();
        let mut missing_vault_objects = Vec::new();
        let mut dirty = false;

        let item_ids: Vec<Box<str>> = self.entries.keys().cloned().collect();
        for item_id in item_ids {
            let Some(current) = self.entries.get(&item_id).cloned() else {
                continue;
            };

            match current.state {
                OfflineItemState::Downloading => {
                    let obj_exists = current
                        .vault_object_id
                        .as_deref()
                        .map(|oid| self.vault.object_exists(&self.scope, oid))
                        .transpose()?
                        .unwrap_or(false);
                    if !obj_exists {
                        let mut updated = current.clone();
                        updated.state = OfflineItemState::Paused;
                        updated.integrity_verified = false;
                        updated.byte_size = 0;
                        updated.chunk_count = 0;
                        updated.updated_utc = now_utc;
                        updated.last_error_code = Some("interrupted_write_recovered".into());
                        self.dec_counters(&current);
                        self.inc_counters(&updated);
                        self.entries.insert(item_id.clone(), updated);
                        reconciled_interrupted_items.push(item_id.to_string());
                        dirty = true;
                    }
                }
                OfflineItemState::Verified | OfflineItemState::Playable => {
                    let obj_exists = current
                        .vault_object_id
                        .as_deref()
                        .map(|oid| self.vault.object_exists(&self.scope, oid))
                        .transpose()?
                        .unwrap_or(false);
                    if !obj_exists {
                        let mut updated = current.clone();
                        updated.state = OfflineItemState::Failed;
                        updated.integrity_verified = false;
                        updated.byte_size = 0;
                        updated.chunk_count = 0;
                        updated.updated_utc = now_utc;
                        updated.last_error_code = Some("missing_vault_object".into());
                        self.dec_counters(&current);
                        self.inc_counters(&updated);
                        self.entries.insert(item_id.clone(), updated);
                        missing_vault_objects.push(item_id.to_string());
                        dirty = true;
                    }
                }
                _ => {}
            }
        }

        if dirty {
            self.flush(now_utc)?;
        }

        Ok(CrashRecoveryReport {
            removed_temp_files,
            reconciled_interrupted_items,
            missing_vault_objects,
        })
    }

    /// Wipes all encrypted vault objects, manifest files, and vault keys for this account
    /// scope while preserving all other accounts, providers, and unrelated local user media.
    pub fn wipe_account(&mut self) -> Result<(), OfflineError> {
        self.vault.wipe_account_scope(&self.scope)?;
        self.entries.clear();
        self.total_bytes_used = 0;
        self.state_counts = [0u64; 13];
        self.revision = 0;
        Ok(())
    }

    fn inc_counters(&mut self, entry: &ManifestEntry) {
        self.total_bytes_used = self.total_bytes_used.saturating_add(entry.byte_size);
        self.state_counts[state_index(entry.state)] += 1;
    }

    fn dec_counters(&mut self, entry: &ManifestEntry) {
        self.total_bytes_used = self.total_bytes_used.saturating_sub(entry.byte_size);
        let idx = state_index(entry.state);
        self.state_counts[idx] = self.state_counts[idx].saturating_sub(1);
    }
}

fn state_index(state: OfflineItemState) -> usize {
    match state {
        OfflineItemState::NotSupported => 0,
        OfflineItemState::ApprovalRequired => 1,
        OfflineItemState::Eligible => 2,
        OfflineItemState::Queued => 3,
        OfflineItemState::Downloading => 4,
        OfflineItemState::Paused => 5,
        OfflineItemState::Verified => 6,
        OfflineItemState::Playable => 7,
        OfflineItemState::RefreshRequired => 8,
        OfflineItemState::Expired => 9,
        OfflineItemState::Revoked => 10,
        OfflineItemState::Failed => 11,
        OfflineItemState::Removed => 12,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}
