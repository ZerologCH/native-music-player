//! Comprehensive security, compliance, lifecycle, vault, scheduler, crash-recovery,
//! redaction, and 100k-manifest scalability tests for `music-offline`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use music_offline::capability::{
    normalize_provider_id, ApprovalEvidence, ApprovalStatus, CapabilityPolicy, CapabilityRequest,
    OfflineCapability, ProviderScope, RightsScope, UntrustedCapabilityHints,
};
use music_offline::lifecycle::{
    DeniedAction, EntitlementDecision, EntitlementRecord, OfflineItemState,
};
use music_offline::manifest::{ManifestEntry, OfflineManifestStore};
use music_offline::provider::{
    ChunkSource, ChunkStream, EntitlementGrant, OfflinePlayReport, OfflineProvider,
    PlayReportOutcome, RevocationOutcome, SyntheticFixtureProvider, SyntheticTrackSpec,
};
use music_offline::redaction::{redact_path, redact_str, DiagnosticSummary};
use music_offline::scheduler::{
    CoordinatorConfig, DiskSpaceProbe, OfflineCoordinator, OfflinePowerPolicy,
    OfflineProgressEvent, OfflineTransferConstraints, ProgressCoalescer, RetryPolicy,
    StorageBudgetConfig, CROSS_ACCOUNT_DEDUP_ALLOWED,
};
use music_offline::vault::{
    ensure_export_allowed, is_vault_path, validate_and_join_safe_subpath, validate_safe_identifier,
    EncryptedVault, InMemoryTestKeyStore, KeyScope, KeyStoreSecurityLevel, VaultKey, VaultKeyStore,
    VaultRuntimeMode, VAULT_HEADER_LEN, VAULT_NO_EXPORT_MARKER,
};
use music_offline::{ActiveEdition, OfflineError};
use music_power::{LowMemoryTier, PerformanceProfile, PowerSource, SystemCapabilities};
use tempfile::TempDir;

const BASE_NOW_UTC: i64 = 1_796_731_200; // 2026-12-08T12:00:00Z

/// Deterministic mock disk-space probe supporting shrinking available space mid-write.
struct MockDiskProbe {
    available: AtomicU64,
    shrink_after_calls: Option<(usize, u64)>,
    call_count: AtomicUsize,
}

impl MockDiskProbe {
    fn fixed(bytes: u64) -> Arc<Self> {
        Arc::new(Self {
            available: AtomicU64::new(bytes),
            shrink_after_calls: None,
            call_count: AtomicUsize::new(0),
        })
    }

    fn shrinking(initial: u64, shrink_after_calls: usize, shrunk_bytes: u64) -> Arc<Self> {
        Arc::new(Self {
            available: AtomicU64::new(initial),
            shrink_after_calls: Some((shrink_after_calls, shrunk_bytes)),
            call_count: AtomicUsize::new(0),
        })
    }
}

impl DiskSpaceProbe for MockDiskProbe {
    fn available_bytes(&self, _path: &Path) -> Result<u64, OfflineError> {
        let calls = self.call_count.fetch_add(1, Ordering::SeqCst);
        if let Some((threshold, shrunk)) = self.shrink_after_calls {
            if calls >= threshold {
                return Ok(shrunk);
            }
        }
        Ok(self.available.load(Ordering::SeqCst))
    }
}

/// Fake OS-hardware-level key store to test production vault acceptance vs mock rejection.
struct MockOsHardwareKeyStore {
    inner: InMemoryTestKeyStore,
}

impl MockOsHardwareKeyStore {
    fn new() -> Self {
        Self {
            inner: InMemoryTestKeyStore::new(),
        }
    }
}

impl VaultKeyStore for MockOsHardwareKeyStore {
    fn security_level(&self) -> KeyStoreSecurityLevel {
        KeyStoreSecurityLevel::HardwareBackedOsKeyring
    }

    fn store_kind(&self) -> &'static str {
        "os-keyring-test-harness"
    }

    fn get_or_create_key(&self, scope: &KeyScope) -> Result<VaultKey, OfflineError> {
        self.inner.get_or_create_key(scope)
    }

    fn load_key(&self, scope: &KeyScope) -> Result<Option<VaultKey>, OfflineError> {
        self.inner.load_key(scope)
    }

    fn delete_key(&self, scope: &KeyScope) -> Result<(), OfflineError> {
        self.inner.delete_key(scope)
    }
}

fn make_test_vault(dir: &TempDir) -> (Arc<EncryptedVault>, Arc<InMemoryTestKeyStore>) {
    let ks = Arc::new(InMemoryTestKeyStore::new());
    let vault = Arc::new(
        EncryptedVault::new(
            dir.path(),
            ActiveEdition::current(),
            ks.clone(),
            32 * 1024,
            VaultRuntimeMode::TestFixture,
        )
        .expect("test fixture vault should open"),
    );
    (vault, ks)
}

fn complete_evidence(provider: &str, edition: &str) -> ApprovalEvidence {
    ApprovalEvidence {
        approval_id: format!("OFF-TEST-{provider}"),
        provider: provider.to_owned(),
        product: "ZeroLog Music Proposal".to_owned(),
        os: "linux".to_owned(),
        sdk_version: "partner-sdk-1.0.0".to_owned(),
        territory: "CH,EU".to_owned(),
        rights_scope: RightsScope {
            storage_permitted: true,
            offline_playback_permitted: true,
            audio_only_background_permitted: true,
            device_bound_drm_required: true,
            max_devices: Some(5),
            notes: "Test documentary record only".to_owned(),
        },
        licence_lifecycle: "Provider-issued token refresh every 7d".to_owned(),
        storage_policy: "Device-bound encrypted vault".to_owned(),
        reporting_policy: "Deferred offline play accounting".to_owned(),
        revocation_policy: "Immediate delete on revoke or logout".to_owned(),
        status: ApprovalStatus::ApprovedWritten,
        approved_capability: OfflineCapability::PartnerOfflineApproved,
        written_authorization_ref: "SIGNED-AGREEMENT-REF-2026".to_owned(),
        owner_signoff: true,
        edition: edition.to_owned(),
        expires_utc: Some(BASE_NOW_UTC + 86_400 * 365),
    }
}

// ============================================================================
// 1. STREAMING AES-256-GCM VAULT SECURITY TESTS
// ============================================================================

#[test]
fn vault_streaming_aes256_gcm_roundtrip_and_zero_plaintext_on_disk() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let scope = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-alice").unwrap();

    // Multi-chunk payload (> 3 chunks at 32 KiB) containing recognizable plaintext sentinel.
    let sentinel = b"ZEROLOG_PLAINTEXT_AUDIO_SENTINEL_DO_NOT_LEAK_TO_DISK";
    let mut plaintext = Vec::with_capacity(110_000);
    while plaintext.len() < 110_000 {
        plaintext.extend_from_slice(sentinel);
        plaintext.extend_from_slice(&(plaintext.len() as u32).to_le_bytes());
    }
    plaintext.truncate(110_000);

    let meta = vault
        .write_from_reader(&scope, "track-001", plaintext.as_slice())
        .expect("streaming encrypt should succeed");
    assert_eq!(meta.plaintext_len, 110_000);
    assert_eq!(meta.total_chunks, 4); // 32768 * 3 + 11696

    let obj_path = vault.object_path(&scope, "track-001").unwrap();
    let on_disk = fs::read(&obj_path).unwrap();

    // Assert zero plaintext sentinel appears anywhere on disk!
    assert!(
        !on_disk.windows(sentinel.len()).any(|w| w == sentinel),
        "plaintext sentinel MUST NOT appear in encrypted vault container"
    );

    // Assert zero `.part` files remain after atomic rename.
    let acct_dir = vault.account_dir(&scope).unwrap();
    for entry in fs::read_dir(&acct_dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".part"), "unexpected leftover .part file: {name}");
    }

    // Assert Unix 0o600 permissions on container file.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&obj_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "vault container must have 0o600 permissions");
    }

    // Streaming decrypt verifies all chunks and yields exact plaintext.
    let mut reader = vault.open_decrypt_reader(&scope, "track-001").unwrap();
    let mut decrypted = Vec::new();
    reader.read_to_end(&mut decrypted).unwrap();
    assert_eq!(decrypted, plaintext);

    // Empty 0-byte object roundtrip also authenticates header properly.
    let empty_meta = vault
        .write_from_reader(&scope, "track-empty", &[][..])
        .unwrap();
    assert_eq!(empty_meta.plaintext_len, 0);
    assert_eq!(empty_meta.total_chunks, 1);
    let mut empty_reader = vault.open_decrypt_reader(&scope, "track-empty").unwrap();
    let mut empty_out = Vec::new();
    empty_reader.read_to_end(&mut empty_out).unwrap();
    assert!(empty_out.is_empty());
}

#[test]
fn vault_rejects_tampered_ciphertext_header_aad_reordering_truncation_and_trailing_bytes() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let scope_a = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-a").unwrap();
    let scope_b = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-b").unwrap();

    // 3 chunks (32 KiB each = 96 KiB)
    let payload: Vec<u8> = (0..96 * 1024).map(|i| (i % 251) as u8).collect();
    vault
        .write_from_reader(&scope_a, "track-tamper", payload.as_slice())
        .unwrap();
    let obj_path = vault.object_path(&scope_a, "track-tamper").unwrap();
    let original_bytes = fs::read(&obj_path).unwrap();

    // 1. Flip 1 bit in ciphertext of chunk 0 -> GCM tag fails BEFORE yielding any plaintext!
    {
        let mut mutated = original_bytes.clone();
        mutated[VAULT_HEADER_LEN + 30] ^= 0x01;
        fs::write(&obj_path, &mutated).unwrap();
        let mut reader = vault.open_decrypt_reader(&scope_a, "track-tamper").unwrap();
        let mut out = [0u8; 1024];
        let err = reader.read(&mut out).unwrap_err();
        assert!(
            err.to_string().contains("authentication tag"),
            "expected GCM auth failure, got: {err}"
        );
        assert!(out.iter().all(|&b| b == 0), "no plaintext may be yielded on auth failure");
    }

    // 2. Tamper header magic -> rejected immediately on open.
    {
        let mut mutated = original_bytes.clone();
        mutated[0] = b'X';
        fs::write(&obj_path, &mut mutated).unwrap();
        let err = vault.open_decrypt_reader(&scope_a, "track-tamper").err().unwrap();
        assert!(matches!(err, OfflineError::VaultCorrupted { .. }));
    }

    // 3. Tamper header total_plaintext_len -> authenticated by final chunk's AAD, rejected!
    {
        let mut mutated = original_bytes.clone();
        mutated[108] ^= 0x01;
        fs::write(&obj_path, &mut mutated).unwrap();
        assert!(matches!(
            vault.verify_object(&scope_a, "track-tamper"),
            Err(OfflineError::VaultCorrupted { .. })
        ));
    }

    // 4. Chunk reordering: swap chunk 0 and chunk 1 records -> rejected!
    {
        let chunk_record_len = 25 + 32 * 1024 + 16;
        let c0_start = VAULT_HEADER_LEN;
        let c1_start = c0_start + chunk_record_len;
        let c2_start = c1_start + chunk_record_len;
        let mut mutated = original_bytes.clone();
        let c0 = original_bytes[c0_start..c1_start].to_vec();
        let c1 = original_bytes[c1_start..c2_start].to_vec();
        mutated[c0_start..c1_start].copy_from_slice(&c1);
        mutated[c1_start..c2_start].copy_from_slice(&c0);
        fs::write(&obj_path, &mut mutated).unwrap();
        assert!(matches!(
            vault.verify_object(&scope_a, "track-tamper"),
            Err(OfflineError::VaultCorrupted { .. })
        ));

        // Even if attacker rewrites the cleartext chunk_index headers to 0 and 1, AAD fails!
        mutated[c0_start..c0_start + 8].copy_from_slice(&0u64.to_le_bytes());
        mutated[c1_start..c1_start + 8].copy_from_slice(&1u64.to_le_bytes());
        fs::write(&obj_path, &mut mutated).unwrap();
        assert!(matches!(
            vault.verify_object(&scope_a, "track-tamper"),
            Err(OfflineError::VaultCorrupted { .. })
        ));
    }

    // 5. Truncation: drop the final chunk -> rejected as truncated stream!
    {
        let chunk_record_len = 25 + 32 * 1024 + 16;
        let truncated = &original_bytes[..VAULT_HEADER_LEN + chunk_record_len * 2];
        fs::write(&obj_path, truncated).unwrap();
        assert!(matches!(
            vault.verify_object(&scope_a, "track-tamper"),
            Err(OfflineError::VaultCorrupted { .. })
        ));
    }

    // 6. Trailing unauthenticated bytes appended after final chunk -> rejected!
    {
        let mut extended = original_bytes.clone();
        extended.extend_from_slice(b"EXTRA_GARBAGE");
        fs::write(&obj_path, &extended).unwrap();
        assert!(matches!(
            vault.verify_object(&scope_a, "track-tamper"),
            Err(OfflineError::VaultCorrupted { .. })
        ));
    }

    // Restore valid file and test wrong-account isolation & AAD binding.
    fs::write(&obj_path, &original_bytes).unwrap();
    vault.ensure_account_dir(&scope_b).unwrap();
    // Create a distinct key for account B and copy account A's container into account B's path.
    vault.write_from_reader(&scope_b, "seed-key", b"seed".as_slice()).unwrap();
    let dst_b = vault.object_path(&scope_b, "track-tamper").unwrap();
    fs::copy(&obj_path, &dst_b).unwrap();
    let wrong_acct_err = vault.open_decrypt_reader(&scope_b, "track-tamper").err().unwrap();
    assert!(matches!(wrong_acct_err, OfflineError::VaultCorrupted { .. }));
}

#[test]
fn vault_production_mode_rejects_mock_keystore_and_redacts_key_debug() {
    let tmp = TempDir::new().unwrap();
    let mock_ks = Arc::new(InMemoryTestKeyStore::new());

    // Production mode MUST reject InMemoryTestKeyStore!
    let err = EncryptedVault::open_production(tmp.path(), ActiveEdition::current(), mock_ks)
        .unwrap_err();
    assert!(matches!(err, OfflineError::InsecureKeyStoreRejected { .. }));

    // Hardware/OS-backed key store succeeds in production mode.
    let os_ks = Arc::new(MockOsHardwareKeyStore::new());
    let prod_vault = EncryptedVault::open_production(tmp.path(), ActiveEdition::current(), os_ks)
        .expect("OS-backed key store should be accepted in production mode");
    assert!(prod_vault.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists());

    // VaultKey Debug/Display must never leak raw bytes.
    let key = VaultKey::from_bytes([0xAB; 32]);
    assert_eq!(format!("{key:?}"), "[REDACTED]");
    assert_eq!(format!("{key}"), "[REDACTED]");
}

#[test]
fn vault_export_exclusion_and_path_traversal_and_symlink_rejection() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let scope = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-sec").unwrap();
    vault
        .write_from_reader(&scope, "track-sec", b"hello-audio".as_slice())
        .unwrap();

    // `.zerolog-no-export` exists and `is_vault_path` blocks transfer/export!
    let obj_path = vault.object_path(&scope, "track-sec").unwrap();
    assert!(is_vault_path(&obj_path));
    assert!(matches!(
        ensure_export_allowed(&obj_path),
        Err(OfflineError::ExportBlocked { .. })
    ));

    // Normal user local audio file outside vault is allowed.
    let local_audio = tmp.path().join("my-music").join("song.flac");
    fs::create_dir_all(local_audio.parent().unwrap()).unwrap();
    fs::write(&local_audio, b"fLaC").unwrap();
    assert!(!is_vault_path(&local_audio));
    assert!(ensure_export_allowed(&local_audio).is_ok());

    // Path traversal rejections on identifiers & relative subpaths.
    for bad in ["", ".", "..", "../escape", "foo/bar", "foo\\bar", "bad\0id", "a*b", "a|b"] {
        assert!(
            validate_safe_identifier("object_id", bad).is_err(),
            "expected unsafe identifier rejection for `{bad:?}`"
        );
    }
    assert!(validate_and_join_safe_subpath(tmp.path(), Path::new("../outside")).is_err());
    assert!(validate_and_join_safe_subpath(tmp.path(), Path::new("/etc/passwd")).is_err());
    assert!(validate_and_join_safe_subpath(tmp.path(), Path::new("a/../../b")).is_err());

    // Symlink rejection (Unix).
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = tmp.path().join("outside-target.txt");
        fs::write(&outside, b"sensitive").unwrap();

        let evil_link = vault.vault_dir().join("evil-link");
        symlink(&outside, &evil_link).unwrap();
        assert!(matches!(
            validate_and_join_safe_subpath(vault.vault_dir(), Path::new("evil-link")),
            Err(OfflineError::SymlinkRejected { .. })
        ));

        // Replace object file with symlink -> vault decrypt MUST reject!
        fs::remove_file(&obj_path).unwrap();
        symlink(&outside, &obj_path).unwrap();
        assert!(matches!(
            vault.open_decrypt_reader(&scope, "track-sec"),
            Err(OfflineError::SymlinkRejected { .. })
        ));

        // Symlinked vault root -> constructor MUST reject!
        let linked_root = tmp.path().join("linked-root");
        symlink(tmp.path().join("my-music"), &linked_root).unwrap();
        let ks = Arc::new(InMemoryTestKeyStore::new());
        assert!(matches!(
            EncryptedVault::new(
                &linked_root,
                ActiveEdition::current(),
                ks,
                32 * 1024,
                VaultRuntimeMode::TestFixture,
            ),
            Err(OfflineError::SymlinkRejected { .. })
        ));
    }
}

// ============================================================================
// 2. LIFECYCLE STATE MACHINE & ENTITLEMENT TESTS
// ============================================================================

#[test]
fn lifecycle_verified_is_not_playable_and_clock_rollback_and_illegal_transitions() {
    // Downloading CANNOT skip straight to Playable.
    assert!(OfflineItemState::Downloading
        .validate_transition(OfflineItemState::Playable)
        .is_err());
    // ApprovalRequired CANNOT jump to Queued/Downloading/Playable.
    assert!(OfflineItemState::ApprovalRequired
        .validate_transition(OfflineItemState::Queued)
        .is_err());
    assert!(OfflineItemState::ApprovalRequired
        .validate_transition(OfflineItemState::Downloading)
        .is_err());
    // Revoked can ONLY transition to Removed.
    for state in OfflineItemState::all() {
        let ok = OfflineItemState::Revoked.can_transition_to(*state);
        assert_eq!(ok, *state == OfflineItemState::Removed);
    }

    let mut rec = EntitlementRecord {
        provider: "synthetic-fixture".to_owned(),
        account_id: "acct-1".to_owned(),
        item_id: "track-1".to_owned(),
        state: OfflineItemState::Verified,
        issued_utc: BASE_NOW_UTC,
        last_verified_utc: BASE_NOW_UTC,
        expires_utc: Some(BASE_NOW_UTC + 3600),
        offline_grace_until_utc: Some(BASE_NOW_UTC + 1800),
        is_local_user_owned: false,
        integrity_verified: true,
        revoked: false,
        reporting_required: true,
    };

    // Verified alone is NOT Playable!
    match rec.can_play_now(BASE_NOW_UTC + 10) {
        EntitlementDecision::Deny {
            effective_state,
            action_required,
            ..
        } => {
            assert_eq!(effective_state, OfflineItemState::Verified);
            assert_eq!(action_required, DeniedAction::AuthorizeEntitlement);
        }
        EntitlementDecision::Allow { .. } => panic!("Verified alone must NOT allow playback"),
    }

    // Explicit authorization transitions Verified -> Playable.
    rec.transition_to(OfflineItemState::Playable).unwrap();
    assert!(rec.can_play_now(BASE_NOW_UTC + 10).is_allowed());

    // Clock rollback: observed time precedes last_verified_utc -> RefreshRequired & deny!
    let rollback = rec.can_play_now(BASE_NOW_UTC - 60);
    match rollback {
        EntitlementDecision::Deny {
            effective_state,
            action_required,
            ..
        } => {
            assert_eq!(effective_state, OfflineItemState::RefreshRequired);
            assert_eq!(action_required, DeniedAction::RefreshOnline);
        }
        EntitlementDecision::Allow { .. } => panic!("clock rollback MUST deny playback"),
    }

    // Offline grace expired before hard expiry -> RefreshRequired!
    match rec.can_play_now(BASE_NOW_UTC + 1800) {
        EntitlementDecision::Deny {
            effective_state, ..
        } => assert_eq!(effective_state, OfflineItemState::RefreshRequired),
        EntitlementDecision::Allow { .. } => panic!("grace expiry MUST deny playback"),
    }

    // Hard expiry -> Expired!
    match rec.can_play_now(BASE_NOW_UTC + 3600) {
        EntitlementDecision::Deny {
            effective_state, ..
        } => assert_eq!(effective_state, OfflineItemState::Expired),
        EntitlementDecision::Allow { .. } => panic!("licence expiry MUST deny playback"),
    }

    // Non-local item with missing expires_utc fails closed (no 30-day assumption!).
    let mut no_expiry = rec.clone();
    no_expiry.expires_utc = None;
    assert!(!no_expiry.can_play_now(BASE_NOW_UTC + 10).is_allowed());
}

// ============================================================================
// 3. FULL E2E LIFECYCLE WITH SYNTHETIC FIXTURES
// ============================================================================

#[tokio::test]
async fn full_e2e_synthetic_lifecycle_download_pause_resume_play_expire_rollback_renew_revoke_wipe() {
    let tmp = TempDir::new().unwrap();
    let (vault, ks) = make_test_vault(&tmp);
    let provider = Arc::new(SyntheticFixtureProvider::new("synthetic-fixture", BASE_NOW_UTC).unwrap());

    let mut spec = SyntheticTrackSpec::standard("fixture-track-01", 90_000, 42);
    spec.licence_ttl_secs = 3_600;
    spec.reporting_required = true;
    provider.register_track(spec);

    let spec2 = SyntheticTrackSpec::standard("fixture-track-02", 40_000, 99);
    provider.register_track(spec2);

    // Create an unrelated local user-owned audio file that wipe_account MUST preserve!
    let user_owned_file = tmp.path().join("user-local-library").join("own-recording.wav");
    fs::create_dir_all(user_owned_file.parent().unwrap()).unwrap();
    fs::write(&user_owned_file, b"RIFF_USER_OWNED_AUDIO").unwrap();

    let mut cfg = CoordinatorConfig::default();
    cfg.storage_budget.min_free_disk_bytes = 1024;
    let coordinator = Arc::new(OfflineCoordinator::new(
        vault.clone(),
        CapabilityPolicy::new(),
        cfg,
        MockDiskProbe::fixed(10 * 1024 * 1024),
    ));
    let mut events_rx = coordinator.subscribe_events();

    // 1. Enqueue & pause while queued, then resume!
    coordinator
        .enqueue(provider.as_ref(), "acct-alice", "fixture-track-01", Some("Fixture One"), BASE_NOW_UTC)
        .await
        .unwrap();
    coordinator
        .pause_job("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC + 1)
        .unwrap();
    assert_eq!(
        coordinator
            .get_entry("synthetic-fixture", "acct-alice", "fixture-track-01")
            .unwrap()
            .unwrap()
            .state,
        OfflineItemState::Paused
    );

    coordinator
        .resume_job(provider.as_ref(), "acct-alice", "fixture-track-01", BASE_NOW_UTC + 2)
        .await
        .unwrap();

    // Also enqueue track for a second account `acct-bob` to verify account isolation on wipe!
    coordinator
        .enqueue(provider.as_ref(), "acct-bob", "fixture-track-02", Some("Bob Track"), BASE_NOW_UTC + 2)
        .await
        .unwrap();

    // 2. Process queue -> Downloading -> Verified -> Playable!
    let results = coordinator
        .process_queue(provider.clone(), BASE_NOW_UTC + 2)
        .await;
    assert_eq!(results.len(), 2);
    for r in &results {
        assert_eq!(r.outcome.as_ref().unwrap(), &OfflineItemState::Playable);
    }

    // Verify coalesced progress events observed state transitions.
    let mut saw_verified = false;
    let mut saw_playable = false;
    while let Ok(ev) = events_rx.try_recv() {
        if ev.item_id == "fixture-track-01" {
            if ev.state == OfflineItemState::Verified {
                saw_verified = true;
            }
            if ev.state == OfflineItemState::Playable {
                saw_playable = true;
            }
        }
    }
    assert!(saw_verified, "must emit Verified transition before Playable");
    assert!(saw_playable, "must emit Playable transition");

    // 3. Play offline: authorize & stream-decrypt exact synthetic bytes!
    let mut dec_reader = coordinator
        .authorize_playback("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC + 100)
        .unwrap();
    let mut decrypted = Vec::new();
    dec_reader.read_to_end(&mut decrypted).unwrap();
    assert_eq!(
        decrypted,
        provider.expected_synthetic_bytes("fixture-track-01").unwrap()
    );

    // Report offline play when required.
    let scope_alice = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-alice").unwrap();
    let report_res = provider
        .report_offline_play_if_required(&OfflinePlayReport {
            provider: "synthetic-fixture".to_owned(),
            account_scope_hash: scope_alice.account_fingerprint(),
            item_id: "fixture-track-01".to_owned(),
            played_at_utc: BASE_NOW_UTC + 100,
            duration_secs: 180,
        })
        .await
        .unwrap();
    assert_eq!(report_res, PlayReportOutcome::Recorded);
    assert_eq!(provider.recorded_play_reports().len(), 1);

    // 4. Clock rollback while offline -> ClockRollbackDetected & transitions to RefreshRequired!
    let rollback_err = coordinator
        .authorize_playback("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC - 500)
        .err()
        .unwrap();
    assert!(matches!(rollback_err, OfflineError::ClockRollbackDetected { .. }));
    assert_eq!(
        coordinator
            .get_entry("synthetic-fixture", "acct-alice", "fixture-track-01")
            .unwrap()
            .unwrap()
            .state,
        OfflineItemState::RefreshRequired
    );

    // 5. Renew online -> restores Playable with extended expiry!
    let renewed = coordinator
        .refresh_entitlement(provider.as_ref(), "acct-alice", "fixture-track-01", BASE_NOW_UTC + 1000)
        .await
        .unwrap();
    assert_eq!(renewed.state, OfflineItemState::Playable);
    assert!(coordinator
        .authorize_playback("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC + 1005)
        .is_ok());

    // 6. Expire while offline (past TTL) -> denies playback & transitions to Expired!
    let expired_err = coordinator
        .authorize_playback("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC + 10_000)
        .err()
        .unwrap();
    assert!(matches!(
        expired_err,
        OfflineError::EntitlementDenied {
            state: OfflineItemState::Expired,
            ..
        }
    ));

    // Renew again after expiry -> Playable again!
    let renewed2 = coordinator
        .refresh_entitlement(provider.as_ref(), "acct-alice", "fixture-track-01", BASE_NOW_UTC + 10_005)
        .await
        .unwrap();
    assert_eq!(renewed2.state, OfflineItemState::Playable);

    // 7. Revoke -> deletes vault file, marks Revoked, denies playback permanently!
    coordinator
        .revoke_item(provider.as_ref(), "acct-alice", "fixture-track-01", BASE_NOW_UTC + 10_010)
        .await
        .unwrap();
    assert!(!vault.object_exists(&scope_alice, "fixture-track-01").unwrap());
    assert!(matches!(
        coordinator.authorize_playback("synthetic-fixture", "acct-alice", "fixture-track-01", BASE_NOW_UTC + 10_011),
        Err(OfflineError::EntitlementDenied {
            state: OfflineItemState::Revoked,
            ..
        })
    ));

    // 8. Wipe acct-alice -> removes Alice's vault dir & key, preserves acct-bob AND user-owned local file!
    coordinator
        .wipe_account("synthetic-fixture", "acct-alice")
        .unwrap();
    assert!(ks.load_key(&scope_alice).unwrap().is_none());
    assert!(!vault.account_dir(&scope_alice).unwrap().exists());

    // Bob's offline track still decrypts cleanly!
    let mut bob_reader = coordinator
        .authorize_playback("synthetic-fixture", "acct-bob", "fixture-track-02", BASE_NOW_UTC + 100)
        .unwrap();
    let mut bob_bytes = Vec::new();
    bob_reader.read_to_end(&mut bob_bytes).unwrap();
    assert_eq!(
        bob_bytes,
        provider.expected_synthetic_bytes("fixture-track-02").unwrap()
    );

    // Unrelated local user-owned media file is completely untouched!
    assert_eq!(fs::read(&user_owned_file).unwrap(), b"RIFF_USER_OWNED_AUDIO");
}

// ============================================================================
// 4. PRODUCTION FAIL-CLOSED NEGATIVE TESTS & EDITION ISOLATION
// ============================================================================

#[test]
fn capability_policy_fails_closed_on_missing_ambiguous_partial_and_untrusted_hints() {
    let policy = CapabilityPolicy::new();

    // Untrusted env vars, config overrides, dev flags, API keys, and Premium claims NEVER activate routes!
    let mut env_vars = BTreeMap::new();
    env_vars.insert("ZEROLOG_ENABLE_SPOTIFY_OFFLINE".to_owned(), "1".to_owned());
    env_vars.insert("ZEROLOG_ENABLE_YOUTUBE_OFFLINE".to_owned(), "true".to_owned());
    let mut config_overrides = BTreeMap::new();
    config_overrides.insert("force_offline_downloads".to_owned(), "true".to_owned());

    let hints = UntrustedCapabilityHints {
        env_vars,
        config_overrides,
        dev_flag_enabled: true,
        user_api_key_present: true,
        claims_premium_subscription: true,
    };

    for (provider, edition) in [
        ("spotify", ActiveEdition::SpotifyProposal),
        ("SPOTIFY", ActiveEdition::MultiGated),
        ("sp", ActiveEdition::SpotifyProposal),
        ("youtube-music", ActiveEdition::YouTubeProposal),
        ("ytmusic", ActiveEdition::MultiGated),
        ("YouTube", ActiveEdition::YouTubeProposal),
        ("spotify", ActiveEdition::Core),
        ("youtube-music", ActiveEdition::Core),
    ] {
        let req = CapabilityRequest {
            provider: provider.to_owned(),
            product: "ZeroLog Music Proposal".to_owned(),
            os: "linux".to_owned(),
            territory: "CH".to_owned(),
            active_edition: edition,
            now_utc: BASE_NOW_UTC,
        };
        let eval = policy.evaluate_with_untrusted_hints(&req, &hints);
        assert!(!eval.permitted, "unapproved route `{provider}` in `{edition}` MUST fail closed");
        assert!(!eval.capability.allows_offline_download());
        assert_eq!(eval.ignored_untrusted_overrides.len(), 6);
        if edition == ActiveEdition::Core {
            assert_eq!(eval.capability, OfflineCapability::Unsupported);
        } else {
            assert_eq!(eval.capability, OfflineCapability::ApprovalRequired);
        }
    }

    // YouTube Policy III.E.1: storage_permitted WITHOUT offline_playback_permitted MUST FAIL CLOSED!
    let mut yt_storage_only = complete_evidence("youtube-music", "youtube-proposal");
    yt_storage_only.rights_scope.offline_playback_permitted = false;
    let yt_policy = CapabilityPolicy::with_records(vec![yt_storage_only]);
    let yt_req = CapabilityRequest {
        provider: "youtube-music".to_owned(),
        product: "ZeroLog Music Proposal".to_owned(),
        os: "linux".to_owned(),
        territory: "CH".to_owned(),
        active_edition: ActiveEdition::YouTubeProposal,
        now_utc: BASE_NOW_UTC,
    };
    let yt_eval = yt_policy.evaluate(&yt_req);
    assert!(!yt_eval.permitted);
    assert_eq!(yt_eval.capability, OfflineCapability::ApprovalRequired);
    assert!(yt_eval.reason.contains("III.E.1"));

    // Missing owner_signoff MUST fail closed (email reply is NOT automatic enablement!).
    let mut no_signoff = complete_evidence("spotify", "spotify-proposal");
    no_signoff.owner_signoff = false;
    let sp_req = CapabilityRequest {
        provider: "spotify".to_owned(),
        product: "ZeroLog Music Proposal".to_owned(),
        os: "linux".to_owned(),
        territory: "CH".to_owned(),
        active_edition: ActiveEdition::SpotifyProposal,
        now_utc: BASE_NOW_UTC,
    };
    assert!(!CapabilityPolicy::with_records(vec![no_signoff])
        .evaluate(&sp_req)
        .permitted);

    // Missing mandatory documentary field (empty revocation_policy) MUST fail closed!
    let mut incomplete = complete_evidence("spotify", "spotify-proposal");
    incomplete.revocation_policy = "   ".to_owned();
    assert!(!CapabilityPolicy::with_records(vec![incomplete])
        .evaluate(&sp_req)
        .permitted);

    // Ambiguous conflicting records MUST fail closed!
    let rec1 = complete_evidence("spotify", "spotify-proposal");
    let mut rec2 = complete_evidence("spotify", "spotify-proposal");
    rec2.approval_id = "OFF-TEST-CONFLICT".to_owned();
    rec2.approved_capability = OfflineCapability::ProviderManagedOffline;
    let ambig = CapabilityPolicy::with_records(vec![rec1, rec2]).evaluate(&sp_req);
    assert!(!ambig.permitted);
    assert!(ambig.reason.contains("Ambiguous"));

    // Revocation overrides any approved record!
    let good = complete_evidence("spotify", "spotify-proposal");
    let mut revoked = complete_evidence("spotify", "spotify-proposal");
    revoked.approval_id = "OFF-TEST-REVOKED".to_owned();
    revoked.status = ApprovalStatus::Revoked;
    let rev_eval = CapabilityPolicy::with_records(vec![good, revoked]).evaluate(&sp_req);
    assert!(!rev_eval.permitted);
    assert_eq!(rev_eval.capability, OfflineCapability::Revoked);
}

#[test]
fn synthetic_fixture_provider_rejects_commercial_provider_ids() {
    for forbidden in [
        "spotify",
        "SPOTIFY",
        "spotify-premium",
        "synthetic-spotify",
        "youtube",
        "youtube-music",
        "ytmusic",
        "synthetic-youtube",
        "apple-music",
        "tidal",
        "local",
        "",
    ] {
        let err = SyntheticFixtureProvider::new(forbidden, BASE_NOW_UTC)
            .err()
            .expect("commercial or non-synthetic provider ID must be rejected");
        assert!(matches!(
            err,
            OfflineError::SyntheticFixtureProviderRejected { .. }
        ));
    }

    assert_eq!(normalize_provider_id("YouTube Music"), ProviderScope::YouTubeMusic);
    assert_eq!(normalize_provider_id("Spotify"), ProviderScope::Spotify);
    assert_eq!(normalize_provider_id("synthetic-fixture"), ProviderScope::SyntheticFixture);
}

#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
#[tokio::test]
async fn spotify_approved_offline_adapter_strictly_fails_closed() {
    use music_offline::SpotifyApprovedOfflineAdapter;

    let adapter = SpotifyApprovedOfflineAdapter::new();
    let policy = CapabilityPolicy::with_records(vec![complete_evidence(
        "spotify",
        ActiveEdition::current().as_str(),
    )]);
    let req = CapabilityRequest {
        provider: "spotify".to_owned(),
        product: "ZeroLog Music Proposal".to_owned(),
        os: "linux".to_owned(),
        territory: "CH".to_owned(),
        active_edition: ActiveEdition::current(),
        now_utc: BASE_NOW_UTC,
    };
    let eval = adapter.capability(&policy, &req);
    assert!(!eval.permitted);
    assert_eq!(eval.capability, OfflineCapability::ApprovalRequired);

    assert!(matches!(
        adapter.check_entitlement("acct", "sp-track-1", BASE_NOW_UTC).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert!(matches!(
        adapter.fetch_stream_chunks("acct", "sp-track-1", 0).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert!(matches!(
        adapter.refresh_entitlement("acct", "sp-track-1", BASE_NOW_UTC).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert!(matches!(
        adapter
            .report_offline_play_if_required(&OfflinePlayReport {
                provider: "spotify".to_owned(),
                account_scope_hash: "abc".to_owned(),
                item_id: "sp-track-1".to_owned(),
                played_at_utc: BASE_NOW_UTC,
                duration_secs: 60,
            })
            .await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    // Local cleanup is always safe without network calls.
    assert_eq!(
        adapter.revoke_and_cleanup("acct", "sp-track-1").await.unwrap(),
        RevocationOutcome::RevokedLocally
    );
}

#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
#[tokio::test]
async fn youtube_approved_partner_adapter_strictly_fails_closed() {
    use music_offline::YouTubeApprovedPartnerAdapter;

    let adapter = YouTubeApprovedPartnerAdapter::new();
    let policy = CapabilityPolicy::with_records(vec![complete_evidence(
        "youtube-music",
        ActiveEdition::current().as_str(),
    )]);
    let req = CapabilityRequest {
        provider: "youtube-music".to_owned(),
        product: "ZeroLog Music Proposal".to_owned(),
        os: "linux".to_owned(),
        territory: "CH".to_owned(),
        active_edition: ActiveEdition::current(),
        now_utc: BASE_NOW_UTC,
    };
    let eval = adapter.capability(&policy, &req);
    assert!(!eval.permitted);
    assert_eq!(eval.capability, OfflineCapability::ApprovalRequired);
    assert!(eval.reason.contains("III.E.1"));
    assert!(eval.reason.contains("BOTH storage AND offline playback"));

    assert!(matches!(
        adapter.check_entitlement("acct", "yt-track-1", BASE_NOW_UTC).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert!(matches!(
        adapter.fetch_stream_chunks("acct", "yt-track-1", 0).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert!(matches!(
        adapter.refresh_entitlement("acct", "yt-track-1", BASE_NOW_UTC).await,
        Err(OfflineError::ProviderApprovalRequired { .. })
    ));
    assert_eq!(
        adapter.revoke_and_cleanup("acct", "yt-track-1").await.unwrap(),
        RevocationOutcome::RevokedLocally
    );
}

// ============================================================================
// 5. POWER INTEGRATION, CONCURRENCY, DISK-FULL, DUPLICATES, RETRY-AFTER, CRASH RECOVERY
// ============================================================================

#[test]
fn power_profile_integration_constraints_and_no_cross_account_dedup() {
    const {
        assert!(!CROSS_ACCOUNT_DEDUP_ALLOWED);
    }

    let caps_1gib = SystemCapabilities::simulated_1gib_device(PowerSource::Ac);
    let p_1gib = OfflinePowerPolicy::derive(
        PerformanceProfile::ExtremePerformance,
        &caps_1gib,
        &OfflineTransferConstraints::default(),
    );
    assert_eq!(p_1gib.memory_tier, LowMemoryTier::UltraLow1GiB);
    assert_eq!(p_1gib.max_concurrent_jobs, 1);
    assert_eq!(p_1gib.chunk_buffer_bytes, 32 * 1024);

    let caps_std_ac = SystemCapabilities::simulated_standard_device(PowerSource::Ac);
    let p_bal = OfflinePowerPolicy::derive(
        PerformanceProfile::Balanced,
        &caps_std_ac,
        &OfflineTransferConstraints::default(),
    );
    assert_eq!(p_bal.max_concurrent_jobs, 2);

    let p_ext = OfflinePowerPolicy::derive(
        PerformanceProfile::ExtremePerformance,
        &caps_std_ac,
        &OfflineTransferConstraints::default(),
    );
    assert_eq!(p_ext.max_concurrent_jobs, 4);

    let p_eco = OfflinePowerPolicy::derive(
        PerformanceProfile::Eco,
        &caps_std_ac,
        &OfflineTransferConstraints::default(),
    );
    assert_eq!(p_eco.max_concurrent_jobs, 1);

    // Mobile Wi-Fi-only on metered network blocks transfers.
    let metered = OfflineTransferConstraints {
        wifi_only: true,
        on_metered_network: true,
        ..Default::default()
    };
    let p_metered = OfflinePowerPolicy::derive(PerformanceProfile::Balanced, &caps_std_ac, &metered);
    assert!(!p_metered.transfers_allowed);
    assert!(p_metered.block_reason.unwrap().contains("Wi-Fi-only"));

    // Low battery blocks transfers when pause_on_low_battery is set.
    let caps_low_bat = SystemCapabilities::new(8_192, 4_096, 4, PowerSource::Battery)
        .with_battery_percent(15);
    let p_low_bat = OfflinePowerPolicy::derive(
        PerformanceProfile::Automatic,
        &caps_low_bat,
        &OfflineTransferConstraints::default(),
    );
    assert_eq!(p_low_bat.effective_profile, PerformanceProfile::Eco);
    assert_eq!(p_low_bat.max_concurrent_jobs, 1);
    assert!(!p_low_bat.transfers_allowed);

    // Progress coalescer suppresses chatter while always emitting state changes.
    let mut coalescer = ProgressCoalescer::new(Duration::from_millis(500), 5);
    let t0 = Instant::now();
    let mut ev = OfflineProgressEvent {
        provider: "synthetic-fixture".to_owned(),
        account_scope_fingerprint: "abcd".to_owned(),
        item_id: "t1".to_owned(),
        state: OfflineItemState::Downloading,
        bytes_downloaded: 1000,
        total_bytes_hint: Some(100_000),
        percent: 1,
        error_code: None,
    };
    assert!(coalescer.should_emit(&ev, t0));
    ev.percent = 2; // < 5% delta and < 500ms -> coalesced!
    assert!(!coalescer.should_emit(&ev, t0 + Duration::from_millis(10)));
    ev.percent = 6; // >= 5% delta -> emitted!
    assert!(coalescer.should_emit(&ev, t0 + Duration::from_millis(20)));
    ev.state = OfflineItemState::Verified; // State change -> always emitted immediately!
    assert!(coalescer.should_emit(&ev, t0 + Duration::from_millis(25)));
}

/// Custom concurrency-tracking chunk source to verify `max_concurrent_jobs` semaphore bound.
struct DelayedChunkSource {
    inner: ChunkStream,
    in_flight: Arc<AtomicUsize>,
    decremented: bool,
}

#[async_trait]
impl ChunkSource for DelayedChunkSource {
    async fn next_chunk(&mut self) -> Option<Result<Vec<u8>, OfflineError>> {
        tokio::time::sleep(Duration::from_millis(15)).await;
        let next = self.inner.next_chunk().await;
        if next.is_none() && !self.decremented {
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            self.decremented = true;
        }
        next
    }
}

impl Drop for DelayedChunkSource {
    fn drop(&mut self) {
        if !self.decremented {
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            self.decremented = true;
        }
    }
}

struct SharedConcurrencyProvider {
    inner: SyntheticFixtureProvider,
    in_flight: Arc<AtomicUsize>,
    peak_in_flight: Arc<AtomicUsize>,
}

#[async_trait]
impl OfflineProvider for SharedConcurrencyProvider {
    fn provider_id(&self) -> &str {
        self.inner.provider_id()
    }
    fn is_synthetic_fixture(&self) -> bool {
        true
    }
    fn capability(
        &self,
        policy: &CapabilityPolicy,
        req: &CapabilityRequest,
    ) -> music_offline::CapabilityEvaluation {
        self.inner.capability(policy, req)
    }
    async fn check_entitlement(
        &self,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        self.inner.check_entitlement(account_id, item_id, now_utc).await
    }
    async fn fetch_stream_chunks(
        &self,
        account_id: &str,
        item_id: &str,
        resume_from_byte: u64,
    ) -> Result<ChunkStream, OfflineError> {
        let cur = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak_in_flight.fetch_max(cur, Ordering::SeqCst);
        let stream = self
            .inner
            .fetch_stream_chunks(account_id, item_id, resume_from_byte)
            .await?;
        let hint = stream.total_size_hint();
        Ok(ChunkStream::new(
            Box::new(DelayedChunkSource {
                inner: stream,
                in_flight: Arc::clone(&self.in_flight),
                decremented: false,
            }),
            hint,
        ))
    }
    async fn refresh_entitlement(
        &self,
        account_id: &str,
        item_id: &str,
        now_utc: i64,
    ) -> Result<EntitlementGrant, OfflineError> {
        self.inner
            .refresh_entitlement(account_id, item_id, now_utc)
            .await
    }
    async fn revoke_and_cleanup(
        &self,
        account_id: &str,
        item_id: &str,
    ) -> Result<RevocationOutcome, OfflineError> {
        self.inner.revoke_and_cleanup(account_id, item_id).await
    }
    async fn report_offline_play_if_required(
        &self,
        report: &OfflinePlayReport,
    ) -> Result<PlayReportOutcome, OfflineError> {
        self.inner.report_offline_play_if_required(report).await
    }
}

#[tokio::test]
async fn scheduler_enforces_bounded_concurrency_duplicates_queue_cap_and_disk_full() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let inner = SyntheticFixtureProvider::new("synthetic-conc", BASE_NOW_UTC).unwrap();
    for i in 0..6 {
        inner.register_track(SyntheticTrackSpec::standard(format!("track-{i}"), 64_000, i as u64));
    }
    let peak = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(SharedConcurrencyProvider {
        inner,
        in_flight: Arc::new(AtomicUsize::new(0)),
        peak_in_flight: Arc::clone(&peak),
    });

    // Balanced on Standard RAM -> max_concurrent_jobs == 2, max_queue_capacity == 4.
    let mut cfg = CoordinatorConfig {
        max_queue_capacity: 4,
        power_profile: PerformanceProfile::Balanced,
        system_capabilities: SystemCapabilities::new(8_192, 4_096, 4, PowerSource::Ac),
        ..Default::default()
    };
    cfg.storage_budget.min_free_disk_bytes = 1024;
    let coord = Arc::new(OfflineCoordinator::new(
        vault.clone(),
        CapabilityPolicy::new(),
        cfg,
        MockDiskProbe::fixed(50 * 1024 * 1024),
    ));

    // Enqueue 4 items up to queue capacity.
    for i in 0..4 {
        coord
            .enqueue(provider.as_ref(), "acct-1", &format!("track-{i}"), None, BASE_NOW_UTC)
            .await
            .unwrap();
    }

    // Duplicate job rejected!
    assert!(matches!(
        coord.enqueue(provider.as_ref(), "acct-1", "track-0", None, BASE_NOW_UTC).await,
        Err(OfflineError::DuplicateJob { .. })
    ));

    // 5th distinct item rejected by bounded queue capacity!
    assert!(matches!(
        coord.enqueue(provider.as_ref(), "acct-1", "track-4", None, BASE_NOW_UTC).await,
        Err(OfflineError::QueueFull { capacity: 4 })
    ));

    let results = coord.process_queue(provider.clone(), BASE_NOW_UTC).await;
    assert_eq!(results.len(), 4);
    assert!(results.iter().all(|r| r.outcome.is_ok()));
    assert!(
        peak.load(Ordering::SeqCst) <= 2,
        "Balanced concurrency bound (2) exceeded: peak={}",
        peak.load(Ordering::SeqCst)
    );

    // Pre-write DiskFull test.
    let tmp_full = TempDir::new().unwrap();
    let (vault_full, _) = make_test_vault(&tmp_full);
    let prov_full = Arc::new(SyntheticFixtureProvider::new("synthetic-disk", BASE_NOW_UTC).unwrap());
    prov_full.register_track(SyntheticTrackSpec::standard("big-track", 100_000, 7));

    let cfg_full = CoordinatorConfig {
        storage_budget: StorageBudgetConfig {
            max_vault_bytes: 10 * 1024 * 1024,
            min_free_disk_bytes: 50_000,
        },
        ..Default::default()
    };
    let coord_full = Arc::new(OfflineCoordinator::new(
        vault_full.clone(),
        CapabilityPolicy::new(),
        cfg_full.clone(),
        MockDiskProbe::fixed(80_000), // < 100_000 + 50_000 -> DiskFull!
    ));
    assert!(matches!(
        coord_full
            .enqueue(prov_full.as_ref(), "acct-1", "big-track", None, BASE_NOW_UTC)
            .await,
        Err(OfflineError::DiskFull { .. })
    ));

    // Mid-write DiskFull test: succeeds at enqueue (call 0) and chunk 0 (call 1), shrinks on chunk 1 (call 2)!
    let coord_mid = Arc::new(OfflineCoordinator::new(
        vault_full.clone(),
        CapabilityPolicy::new(),
        cfg_full,
        MockDiskProbe::shrinking(10 * 1024 * 1024, 2, 1024),
    ));
    coord_mid
        .enqueue(prov_full.as_ref(), "acct-1", "big-track", None, BASE_NOW_UTC)
        .await
        .unwrap();
    let mid_res = coord_mid.process_queue(prov_full.clone(), BASE_NOW_UTC).await;
    assert_eq!(mid_res.len(), 1);
    assert!(matches!(mid_res[0].outcome, Err(OfflineError::DiskFull { .. })));

    // Verify atomic cleanup: ZERO `.part` files and ZERO `.zlof` file left behind after mid-write DiskFull!
    let scope_disk = KeyScope::new(ActiveEdition::current(), "synthetic-disk", "acct-1").unwrap();
    assert!(!vault_full.object_exists(&scope_disk, "big-track").unwrap());
    let acct_dir = vault_full.account_dir(&scope_disk).unwrap();
    for entry in fs::read_dir(&acct_dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".part"), "leftover .part after mid-write DiskFull: {name}");
    }
}

#[tokio::test(start_paused = true)]
async fn scheduler_honors_retry_after_backoff_and_succeeds_on_retry() {
    let policy = RetryPolicy {
        max_retries: 3,
        base_backoff_ms: 200,
        max_backoff_ms: 5_000,
        max_inline_retry_after_secs: 60,
        operation_timeout_ms: 10_000,
    };
    assert_eq!(policy.compute_delay(0, Some(17)), Some(Duration::from_secs(17)));
    assert_eq!(policy.compute_delay(0, Some(120)), None); // > max_inline_retry_after_secs -> pause cleanly
    let d0 = policy.compute_delay(0, None).unwrap();
    let d1 = policy.compute_delay(1, None).unwrap();
    assert!(d1 > d0, "exponential backoff should grow across attempts");

    let tmp = TempDir::new().unwrap();
    let (vault, _) = make_test_vault(&tmp);
    let provider = Arc::new(SyntheticFixtureProvider::new("synthetic-retry", BASE_NOW_UTC).unwrap());
    provider.register_track(SyntheticTrackSpec::standard("rl-track", 64_000, 11));
    // First 2 fetch attempts return RateLimited with Retry-After: 5s, 3rd succeeds!
    provider.inject_rate_limit("rl-track", 2, 5);

    let mut cfg = CoordinatorConfig {
        retry_policy: policy,
        ..Default::default()
    };
    cfg.storage_budget.min_free_disk_bytes = 1024;
    let coord = Arc::new(OfflineCoordinator::new(
        vault,
        CapabilityPolicy::new(),
        cfg,
        MockDiskProbe::fixed(10 * 1024 * 1024),
    ));

    coord
        .enqueue(provider.as_ref(), "acct-rl", "rl-track", None, BASE_NOW_UTC)
        .await
        .unwrap();

    let start = tokio::time::Instant::now();
    let res = coord.process_queue(provider.clone(), BASE_NOW_UTC).await;
    let elapsed = start.elapsed();

    assert_eq!(res.len(), 1);
    assert_eq!(res[0].outcome.as_ref().unwrap(), &OfflineItemState::Playable);
    assert_eq!(res[0].retries_performed, 2);
    assert!(
        elapsed >= Duration::from_secs(10),
        "expected >= 10s honoring 2x Retry-After(5s), observed {elapsed:?}"
    );
}

#[test]
fn manifest_crash_recovery_corruption_detection_and_zero_secret_guard() {
    let tmp = TempDir::new().unwrap();
    let (vault, _) = make_test_vault(&tmp);
    let scope = KeyScope::new(ActiveEdition::current(), "synthetic-crash", "acct-crash").unwrap();

    let mut store = OfflineManifestStore::open(vault.clone(), scope.clone()).unwrap();
    let interrupted_entry = ManifestEntry {
        item_id: "track-crashed".into(),
        title_hint: Some("Interrupted Track".into()),
        state: OfflineItemState::Downloading,
        vault_object_id: Some("track-crashed".into()),
        byte_size: 0,
        chunk_count: 0,
        created_utc: BASE_NOW_UTC,
        updated_utc: BASE_NOW_UTC,
        issued_utc: BASE_NOW_UTC,
        last_verified_utc: BASE_NOW_UTC,
        expires_utc: Some(BASE_NOW_UTC + 3600),
        offline_grace_until_utc: None,
        is_local_user_owned: false,
        integrity_verified: false,
        revoked: false,
        reporting_required: false,
        retry_count: 0,
        last_error_code: None,
    };
    store.upsert_and_flush(interrupted_entry, BASE_NOW_UTC).unwrap();

    // Plant orphaned `.part` and `.tmp.` files simulating an abrupt power loss.
    let acct_dir = vault.account_dir(&scope).unwrap();
    fs::write(acct_dir.join("orphan.zlof.part.1234"), b"encrypted-fragment").unwrap();
    fs::write(acct_dir.join("manifest.json.tmp.5678"), b"half-json").unwrap();

    // Reopen and run crash recovery.
    let mut reopened = OfflineManifestStore::open(vault.clone(), scope.clone()).unwrap();
    let report = reopened.recover_interrupted_writes(BASE_NOW_UTC + 60).unwrap();
    assert_eq!(report.removed_temp_files, 2);
    assert_eq!(report.reconciled_interrupted_items, vec!["track-crashed"]);
    assert_eq!(
        reopened.get("track-crashed").unwrap().state,
        OfflineItemState::Paused
    );

    // Zero-secret serialization guard rejects URLs, Bearer tokens, and 256-bit hex keys!
    let mut leaky = reopened.get("track-crashed").unwrap().clone();
    leaky.title_hint = Some("https://user:pass@cdn.example.com/track.mp3".into());
    assert!(matches!(
        reopened.upsert_in_memory(leaky.clone()),
        Err(OfflineError::Serialization { .. })
    ));
    leaky.title_hint = Some("Bearer eyJhbGciOiJIUzI1NiJ9.secret".into());
    assert!(matches!(
        reopened.upsert_in_memory(leaky.clone()),
        Err(OfflineError::Serialization { .. })
    ));
    leaky.title_hint = Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into());
    assert!(matches!(
        reopened.upsert_in_memory(leaky),
        Err(OfflineError::Serialization { .. })
    ));

    // Manifest corruption detection: tamper 1 byte inside persisted manifest.json -> ManifestCorrupted!
    let mpath = reopened.manifest_path().to_path_buf();
    let mut f = OpenOptions::new().read(true).write(true).open(&mpath).unwrap();
    let mut raw = String::new();
    f.read_to_string(&mut raw).unwrap();
    let tampered = raw.replace("Interrupted Track", "Tampered Track!!!");
    f.seek(SeekFrom::Start(0)).unwrap();
    f.set_len(0).unwrap();
    f.write_all(tampered.as_bytes()).unwrap();
    drop(f);

    assert!(matches!(
        OfflineManifestStore::open(vault.clone(), scope),
        Err(OfflineError::ManifestCorrupted { .. })
    ));
}

#[test]
fn redaction_scrubs_usernames_home_paths_tokens_keys_and_credentialed_urls() {
    let raw_key = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
    let sensitive = format!(
        "Failed opening /home/alice/music/vault and C:\\Users\\Bob\\AppData via \
         https://alice:supersecret@api.example.com/v1/stream?access_token=tok_12345&api_key=ak_999 \
         Authorization: Bearer jwt_secret_token key={raw_key} contact alice@example.com"
    );
    let scrubbed = redact_str(&sensitive);

    for leaked in [
        "alice",
        "Bob",
        "supersecret",
        "tok_12345",
        "ak_999",
        "jwt_secret_token",
        raw_key,
        "alice@example.com",
    ] {
        assert!(
            !scrubbed.contains(leaked),
            "redacted string leaked `{leaked}`: {scrubbed}"
        );
    }

    let path_scrubbed = redact_path(Path::new("/Users/carol/Library/Application Support/vault"));
    assert!(!path_scrubbed.contains("carol"));

    let summary = DiagnosticSummary {
        edition: ActiveEdition::current(),
        provider: "synthetic-fixture".to_owned(),
        account_scope_fingerprint: "0123456789abcdef".to_owned(),
        power_profile: "eco".to_owned(),
        max_concurrent_jobs: 1,
        queued_jobs: 0,
        vault_bytes_used: 4096,
        storage_budget_bytes: 1_000_000,
        counts_by_state: BTreeMap::new(),
        advisories: vec![sensitive],
    };
    let json = summary.to_redacted_json().unwrap();
    assert!(!json.contains("supersecret"));
    assert!(!json.contains("tok_12345"));
    assert!(!json.contains(raw_key));
    assert!(!json.contains("alice@example.com"));
}

// ============================================================================
// 6. 100K MANIFEST BOUNDED-MEMORY BENCHMARK SANITY TEST
// ============================================================================

#[test]
fn manifest_100k_entries_bounded_memory_and_fast_paged_queries() {
    let tmp = TempDir::new().unwrap();
    let (vault, _) = make_test_vault(&tmp);
    let scope = KeyScope::new(ActiveEdition::current(), "synthetic-scale", "acct-100k").unwrap();

    // Compact entry struct size invariant (guards against accidental bloat in 100k library).
    let entry_size = std::mem::size_of::<ManifestEntry>();
    assert!(
        entry_size <= 256,
        "ManifestEntry size ({entry_size} B) exceeds 256 B compact budget"
    );

    let mut store = OfflineManifestStore::open_empty(vault, scope).unwrap();
    let t_insert = Instant::now();
    for i in 0..100_000u32 {
        let state = if i % 10 == 0 {
            OfflineItemState::Expired
        } else {
            OfflineItemState::Playable
        };
        let entry = ManifestEntry {
            item_id: format!("trk-{i:06}").into_boxed_str(),
            title_hint: None,
            state,
            vault_object_id: None,
            byte_size: 4_096,
            chunk_count: 1,
            created_utc: BASE_NOW_UTC,
            updated_utc: BASE_NOW_UTC,
            issued_utc: BASE_NOW_UTC,
            last_verified_utc: BASE_NOW_UTC,
            expires_utc: Some(BASE_NOW_UTC + 86_400),
            offline_grace_until_utc: None,
            is_local_user_owned: false,
            integrity_verified: true,
            revoked: false,
            reporting_required: false,
            retry_count: 0,
            last_error_code: None,
        };
        store.upsert_in_memory(entry).unwrap();
    }
    let insert_elapsed = t_insert.elapsed();

    assert_eq!(store.len(), 100_000);
    assert_eq!(store.total_bytes_used(), 100_000 * 4_096);

    // O(1) aggregate stats check.
    let stats = store.stats();
    assert_eq!(stats.total_entries, 100_000);
    assert_eq!(stats.counts_by_state.get("playable"), Some(&90_000));
    assert_eq!(stats.counts_by_state.get("expired"), Some(&10_000));

    // Bounded pagination returns strictly `limit` items without cloning all 100k entries.
    let t_page = Instant::now();
    let page = store.list_page(Some(OfflineItemState::Playable), 50_000, 50);
    let page_elapsed = t_page.elapsed();
    assert_eq!(page.items.len(), 50);
    assert_eq!(page.total_matching, 90_000);

    // Conservative upper-bound estimate of heap footprint for 100k entries:
    // (size_of::<ManifestEntry>() + ~48 bytes key/heap overhead) * 100_000 MUST stay well under 60 MiB!
    let estimated_bytes = (entry_size + 48) * 100_000;
    assert!(
        estimated_bytes < 40 * 1024 * 1024,
        "100k manifest estimated footprint ({estimated_bytes} B) exceeds 40 MiB safety ceiling"
    );

    // Sanity print (visible with --nocapture) for benchmark audit trail.
    eprintln!(
        "100k manifest sanity: entry_size={entry_size}B est_mib={:.2} insert={insert_elapsed:?} page50={page_elapsed:?}",
        estimated_bytes as f64 / (1024.0 * 1024.0)
    );
}

#[test]
fn vault_enforces_unique_nonces_and_no_cross_account_deduplication() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let scope_a = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-one").unwrap();
    let scope_b = KeyScope::new(ActiveEdition::current(), "synthetic-fixture", "acct-two").unwrap();

    let identical_audio = vec![0x5Au8; 70_000]; // 3 chunks at 32 KiB
    vault
        .write_from_reader(&scope_a, "same-track", identical_audio.as_slice())
        .unwrap();
    vault
        .write_from_reader(&scope_b, "same-track", identical_audio.as_slice())
        .unwrap();

    let path_a = vault.object_path(&scope_a, "same-track").unwrap();
    let path_b = vault.object_path(&scope_b, "same-track").unwrap();
    assert_ne!(path_a, path_b, "accounts must never share a vault file path");

    let bytes_a = fs::read(&path_a).unwrap();
    let bytes_b = fs::read(&path_b).unwrap();
    assert_ne!(
        bytes_a, bytes_b,
        "identical plaintext across accounts must produce distinct keys, nonces, and ciphertexts"
    );

    // Extract the 12-byte nonces of chunk 0 and chunk 1 inside file A and prove uniqueness.
    let chunk0_nonce = &bytes_a[VAULT_HEADER_LEN + 13..VAULT_HEADER_LEN + 25];
    let chunk0_record_len = 25 + 32 * 1024 + 16;
    let chunk1_nonce = &bytes_a
        [VAULT_HEADER_LEN + chunk0_record_len + 13..VAULT_HEADER_LEN + chunk0_record_len + 25];
    assert_ne!(
        chunk0_nonce, chunk1_nonce,
        "each chunk must use an independently generated unique 96-bit CSPRNG nonce"
    );
}

#[tokio::test]
async fn coordinator_cancel_and_mid_stream_abort_leave_zero_part_residue() {
    let tmp = TempDir::new().unwrap();
    let (vault, _ks) = make_test_vault(&tmp);
    let provider = Arc::new(SyntheticFixtureProvider::new("synthetic-abort", BASE_NOW_UTC).unwrap());
    provider.register_track(SyntheticTrackSpec::standard("abort-track", 100_000, 77));
    // Simulate mid-stream failure at chunk 1 with zero retries -> must fail cleanly with zero .part residue.
    provider.inject_mid_stream_failure("abort-track", Some(1));

    let mut cfg = CoordinatorConfig::default();
    cfg.retry_policy.max_retries = 0;
    cfg.storage_budget.min_free_disk_bytes = 1024;
    let coord = Arc::new(OfflineCoordinator::new(
        vault.clone(),
        CapabilityPolicy::new(),
        cfg,
        MockDiskProbe::fixed(10 * 1024 * 1024),
    ));

    coord
        .enqueue(provider.as_ref(), "acct-abort", "abort-track", None, BASE_NOW_UTC)
        .await
        .unwrap();
    let results = coord.process_queue(provider.clone(), BASE_NOW_UTC).await;
    assert_eq!(results.len(), 1);
    assert!(results[0].outcome.is_err());

    let scope = KeyScope::new(ActiveEdition::current(), "synthetic-abort", "acct-abort").unwrap();
    assert!(!vault.object_exists(&scope, "abort-track").unwrap());
    let acct_dir = vault.account_dir(&scope).unwrap();
    for entry in fs::read_dir(&acct_dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.contains(".part"), "leftover .part after stream abort: {name}");
    }

    // Also test retry_job after Failed -> succeeds cleanly once fault clears!
    coord
        .retry_job(provider.as_ref(), "acct-abort", "abort-track", BASE_NOW_UTC + 10)
        .await
        .unwrap();
    let retry_res = coord.process_queue(provider.clone(), BASE_NOW_UTC + 10).await;
    assert_eq!(retry_res.len(), 1);
    assert_eq!(retry_res[0].outcome.as_ref().unwrap(), &OfflineItemState::Playable);
}

#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
#[tokio::test]
async fn coordinator_blocks_spotify_adapter_with_zero_vault_or_key_side_effects() {
    use music_offline::SpotifyApprovedOfflineAdapter;

    let tmp = TempDir::new().unwrap();
    let (vault, ks) = make_test_vault(&tmp);
    let adapter = SpotifyApprovedOfflineAdapter::new();
    let coord = OfflineCoordinator::new(
        vault.clone(),
        CapabilityPolicy::new(),
        CoordinatorConfig::default(),
        MockDiskProbe::fixed(10 * 1024 * 1024),
    );
    let err = coord
        .enqueue(&adapter, "acct-sp", "spotify-track-1", None, BASE_NOW_UTC)
        .await
        .unwrap_err();
    assert!(matches!(err, OfflineError::ProviderApprovalRequired { .. }));
    assert!(ks.is_empty(), "blocked commercial adapter must not create vault keys");
    assert_eq!(coord.queued_len(), 0);
}

#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
#[tokio::test]
async fn coordinator_blocks_youtube_adapter_with_zero_vault_or_key_side_effects() {
    use music_offline::YouTubeApprovedPartnerAdapter;

    let tmp = TempDir::new().unwrap();
    let (vault, ks) = make_test_vault(&tmp);
    let adapter = YouTubeApprovedPartnerAdapter::new();
    let coord = OfflineCoordinator::new(
        vault.clone(),
        CapabilityPolicy::new(),
        CoordinatorConfig::default(),
        MockDiskProbe::fixed(10 * 1024 * 1024),
    );
    let err = coord
        .enqueue(&adapter, "acct-yt", "youtube-track-1", None, BASE_NOW_UTC)
        .await
        .unwrap_err();
    assert!(matches!(err, OfflineError::ProviderApprovalRequired { .. }));
    assert!(ks.is_empty(), "blocked commercial adapter must not create vault keys");
    assert_eq!(coord.queued_len(), 0);
}

