//! Mobile Native Offline Downloads Workspace — Council Option 2 Swiss Console (Android 16 + Host).
//!
//! Architectural & Compliance Invariants:
//! - Strictly lazily allocated (`app.offline_ui: Option<Box<MobileOfflineState>> = None` at boot -> 0 ms delta,
//!   0 idle polling threads, 0 Hz idle).
//! - All 8 Council-mandated sections: `Verfügbar`, `Warteschlange`, `Lädt`, `Pausiert`,
//!   `Fehlgeschlagen`, `Abgelaufen`, `Speicher`, `Einstellungen`.
//! - Touch-first mobile ergonomics: `>= 48 dp` interactive hit targets, 4-inset safe areas,
//!   portrait & landscape responsive layout, Dark / Light / High-Contrast WCAG AA/AAA tokens.
//! - Non-color-only origin badges (distinct geometric vector emblem + explicit text + AccessKit
//!   description): `LOKAL`, `DEMO`, `GENEHMIGUNG NÖTIG`.
//! - Verbatim compliance notice for commercial services (strictly gated by compiled edition!):
//!   `"Provider approval required — offline downloads are not available for this service in this edition."`
//! - Compile-time edition isolation:
//!   - `edition-core`: ZERO commercial provider adapter symbols or strings.
//!   - `edition-youtube-proposal`: ZERO Spotify adapter symbols or strings.
//!   - `spotify-standalone` / `edition-spotify-proposal`: ZERO YouTube adapter symbols or strings.
//! - Synthetic Demo (`ZLOF` v1 AES-256-GCM streaming container vault via `crates/music-offline`):
//!   create demo offline item, verify AES-256-GCM streaming decrypt integrity, and delete cleanly.
//! - Destructive `"Alle Offline-Downloads entfernen"` 2-step `Order::Foreground` confirmation modal
//!   explicitly reassuring that local user music files remain untouched.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Id, Order, Rect, ScrollArea, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo, WidgetType,
};
#[cfg(any(
    feature = "provider-youtube",
    feature = "provider-spotify-gated",
    feature = "provider-spotify-live"
))]
use music_offline::OfflineCapability;
#[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
use music_offline::SpotifyApprovedOfflineAdapter;
#[cfg(feature = "provider-youtube")]
use music_offline::YouTubeApprovedPartnerAdapter;
use music_offline::{
    ActiveEdition, CapabilityPolicy, CoordinatorConfig, DiskSpaceProbe, EncryptedVault,
    InMemoryTestKeyStore, KeyScope, ManifestEntry, OfflineCoordinator, OfflineError,
    OfflineItemState, OfflinePowerPolicy, OfflineProvider, OfflineTransferConstraints,
    StorageBudgetConfig, SyntheticFixtureProvider, SyntheticTrackSpec, SystemDiskSpaceProbe,
    VaultKeyStore, VaultRuntimeMode, DEFAULT_CHUNK_SIZE, VAULT_NO_EXPORT_MARKER,
};
use music_power::{PerformanceProfile, SystemCapabilities};

use crate::theme::{
    blend_color, sfont_bold, sfont_medium, sfont_mono, sfont_mono_medium, sfont_regular,
    sfont_semibold, LookPalette,
};
use crate::widgets::{
    circle_icon_button, filter_chip, paint_focus_ring, paint_icon, paint_single_line_ellipsis,
    pill_action_button, small_pill_button, vspace, ChipStyle, Icon, MIN_TOUCH_TARGET_DP,
};
use crate::{MobileMusicApp, SafeInsets};

/// Verbatim Council-mandated non-actionable copy for blocked commercial services.
pub const VERBATIM_BLOCKED_PROVIDER_COPY: &str =
    "Provider approval required — offline downloads are not available for this service in this edition.";

/// Verbatim reassurance shown in destructive offline vault confirmations.
pub const VERBATIM_LOCAL_FILES_SAFE_COPY: &str =
    "Your local music files on disk will not be affected.";

/// Canonical owner-test synthetic demo scope (zero commercial audio).
pub const SYNTHETIC_DEMO_PROVIDER_ID: &str = "synthetic-demo";
pub const SYNTHETIC_DEMO_ACCOUNT_ID: &str = "owner-demo-mobile";

/// Mobile storage budget presets in MiB (`128 MiB`, `256 MiB`, `512 MiB`, `1 GiB`, `2 GiB`).
pub const MOBILE_STORAGE_BUDGET_PRESETS_MIB: &[(u64, &str)] = &[
    (128, "128 MiB"),
    (256, "256 MiB"),
    (512, "512 MiB"),
    (1_024, "1 GiB"),
    (2_048, "2 GiB"),
];

/// Eight Council-mandated sections for the Mobile Downloads workspace.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum OfflineSection {
    AvailableOffline,
    Queued,
    Downloading,
    Paused,
    Failed,
    Expired,
    StorageManagement,
    Settings,
}

impl OfflineSection {
    pub const fn all() -> &'static [Self] {
        &[
            Self::AvailableOffline,
            Self::Queued,
            Self::Downloading,
            Self::Paused,
            Self::Failed,
            Self::Expired,
            Self::StorageManagement,
            Self::Settings,
        ]
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AvailableOffline => "Verfügbar",
            Self::Queued => "Warteschlange",
            Self::Downloading => "Lädt",
            Self::Paused => "Pausiert",
            Self::Failed => "Fehlgeschlagen",
            Self::Expired => "Abgelaufen",
            Self::StorageManagement => "Speicher",
            Self::Settings => "Einstellungen",
        }
    }
}

/// Non-color-only origin taxonomy with distinct geometric icons & explicit uppercase labels.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MobileContentOrigin {
    Local,
    SyntheticDemo,
    ApprovalRequired,
}

impl MobileContentOrigin {
    pub const fn badge_text(self) -> &'static str {
        match self {
            Self::Local => "LOKAL",
            Self::SyntheticDemo => "DEMO",
            Self::ApprovalRequired => "GENEHMIGUNG NÖTIG",
        }
    }

    pub const fn accessible_description(self) -> &'static str {
        match self {
            Self::Local => "Lokale Datei auf diesem Gerät — jederzeit offline abspielbar.",
            Self::SyntheticDemo => {
                "Synthetische Demo-Fixture im verschlüsselten ZLOF-v1-Vault (simulierte Lizenz, kein kommerzielles Audio)."
            }
            Self::ApprovalRequired => VERBATIM_BLOCKED_PROVIDER_COPY,
        }
    }
}

/// Destructive action awaiting explicit 2-step confirmation modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingDestructiveAction {
    ClearAllOfflineDownloads,
    RemoveSingleItem { item_id: String, title: String },
}

/// Deterministic built-in synthetic demo fixture entry for ZLOF v1 AES-256-GCM verification.
#[derive(Clone, Debug)]
pub struct SyntheticDemoFixture {
    pub item_id: &'static str,
    pub title: &'static str,
    pub artist: &'static str,
    pub size_bytes: u64,
    pub audio_seed: u64,
    pub licence_ttl_secs: i64,
}

pub const SYNTHETIC_DEMO_CATALOG: &[SyntheticDemoFixture] = &[
    SyntheticDemoFixture {
        item_id: "mob-syn-alpine-48k",
        title: "Alpine Harmonic Sweep (Demo ZLOF)",
        artist: "ZeroLog Synthetic Lab",
        size_bytes: 256 * 1024,
        audio_seed: 0x5A4C_4F46_1001,
        licence_ttl_secs: 7 * 24 * 3600,
    },
    SyntheticDemoFixture {
        item_id: "mob-syn-helvetia-48k",
        title: "Helvetia Pulse Chirp (Demo ZLOF)",
        artist: "ZeroLog Synthetic Lab",
        size_bytes: 512 * 1024,
        audio_seed: 0x5A4C_4F46_1002,
        licence_ttl_secs: 7 * 24 * 3600,
    },
    SyntheticDemoFixture {
        item_id: "mob-syn-glacier-48k",
        title: "Glacier Spectral Study (Demo ZLOF)",
        artist: "ZeroLog Synthetic Lab",
        size_bytes: 1024 * 1024,
        audio_seed: 0x5A4C_4F46_1003,
        licence_ttl_secs: 7 * 24 * 3600,
    },
];

#[derive(Clone, Debug)]
struct ActiveDemoTransfer {
    item_id: String,
    title: String,
    total_bytes: u64,
    bytes_transferred: u64,
    percent: u8,
    last_step_at: Instant,
}

#[derive(Clone, Debug, Default)]
pub struct OfflineSectionCounts {
    pub playable: usize,
    pub queued: usize,
    pub downloading: usize,
    pub paused: usize,
    pub failed: usize,
    pub expired: usize,
    pub vault_bytes_used: u64,
    pub total_manifest_entries: usize,
}

/// Strictly lazily allocated Mobile Offline Downloads state (`None` at cold start!).
pub struct MobileOfflineState {
    pub active_section: OfflineSection,
    pub offline_mode_enabled: bool,
    pub constraints: OfflineTransferConstraints,
    pub storage_budget_mib: u64,
    pub simulated_clock_offset_secs: i64,

    // Real `crates/music-offline` engine
    vault_root_dir: PathBuf,
    vault: Arc<EncryptedVault>,
    coordinator: Arc<OfflineCoordinator>,
    demo_provider: Arc<SyntheticFixtureProvider>,

    // Bounded active synthetic demo transfers (0 Hz idle when empty)
    active_transfers: Vec<ActiveDemoTransfer>,

    // Cached counts & page slice (O(1) paint read)
    pub counts: OfflineSectionCounts,
    cached_section: Option<OfflineSection>,
    cached_items: Vec<ManifestEntry>,
    cached_free_disk_bytes: u64,
    cache_dirty: bool,

    // 2-step confirmation modal & feedback
    pub pending_destructive: Option<PendingDestructiveAction>,
    pub status_banner: Option<String>,
    pub error_banner: Option<String>,
    pub last_integrity_report: Option<String>,
}

impl MobileOfflineState {
    /// Lazily constructs the Mobile Offline Downloads runtime inside `data_dir`.
    ///
    /// Spawns ZERO background threads and makes ZERO network calls.
    pub fn new(data_dir: &Path, profile: PerformanceProfile) -> Self {
        let now_utc = unix_now_utc();
        let vault_root_dir = data_dir.join("offline_runtime");
        let edition = ActiveEdition::current();

        let key_store: Arc<dyn VaultKeyStore> = Arc::new(InMemoryTestKeyStore::new());
        let vault = Arc::new(
            EncryptedVault::new(
                &vault_root_dir,
                edition,
                key_store,
                DEFAULT_CHUNK_SIZE,
                VaultRuntimeMode::TestFixture,
            )
            .unwrap_or_else(|_| {
                let fallback = std::env::temp_dir().join("zerolog-mobile-offline-fallback");
                EncryptedVault::new(
                    fallback,
                    edition,
                    Arc::new(InMemoryTestKeyStore::new()),
                    DEFAULT_CHUNK_SIZE,
                    VaultRuntimeMode::TestFixture,
                )
                .expect("fallback test fixture vault")
            }),
        );

        let constraints = OfflineTransferConstraints {
            wifi_only: true,
            ..OfflineTransferConstraints::default()
        };
        let default_budget_mib = 512u64;
        let storage_budget = StorageBudgetConfig {
            max_vault_bytes: default_budget_mib * 1024 * 1024,
            ..Default::default()
        };
        let cfg = CoordinatorConfig {
            power_profile: profile,
            constraints: constraints.clone(),
            storage_budget,
            ..Default::default()
        };

        let disk_probe: Arc<dyn DiskSpaceProbe> = Arc::new(SystemDiskSpaceProbe);
        let free_disk = disk_probe
            .available_bytes(vault.vault_dir())
            .unwrap_or(0);

        let coordinator = Arc::new(OfflineCoordinator::new(
            Arc::clone(&vault),
            CapabilityPolicy::new(),
            cfg,
            disk_probe,
        ));

        let demo_provider = Arc::new(
            SyntheticFixtureProvider::new(SYNTHETIC_DEMO_PROVIDER_ID, now_utc)
                .expect("valid synthetic-demo provider id"),
        );
        for item in SYNTHETIC_DEMO_CATALOG {
            demo_provider.register_track(SyntheticTrackSpec {
                item_id: item.item_id.to_owned(),
                total_bytes: item.size_bytes,
                chunk_size: 32 * 1024,
                audio_seed: item.audio_seed,
                licence_ttl_secs: item.licence_ttl_secs,
                offline_grace_secs: Some(3 * 24 * 3600),
                reporting_required: false,
                supports_resume: true,
            });
        }

        let _ = coordinator.recover_account(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            now_utc,
        );

        let mut state = Self {
            active_section: OfflineSection::AvailableOffline,
            offline_mode_enabled: false,
            constraints,
            storage_budget_mib: default_budget_mib,
            simulated_clock_offset_secs: 0,
            vault_root_dir,
            vault,
            coordinator,
            demo_provider,
            active_transfers: Vec::new(),
            counts: OfflineSectionCounts::default(),
            cached_section: None,
            cached_items: Vec::new(),
            cached_free_disk_bytes: free_disk,
            cache_dirty: true,
            pending_destructive: None,
            status_banner: None,
            error_banner: None,
            last_integrity_report: None,
        };
        state.refresh_counts_and_disk();
        state
    }

    pub fn effective_now_utc(&self) -> i64 {
        unix_now_utc().saturating_add(self.simulated_clock_offset_secs)
    }

    pub fn active_downloading_count(&self) -> usize {
        self.active_transfers.len()
    }

    pub fn vault_dir(&self) -> &Path {
        self.vault.vault_dir()
    }

    pub fn vault_root_dir(&self) -> &Path {
        &self.vault_root_dir
    }

    pub fn power_policy(&self) -> OfflinePowerPolicy {
        self.coordinator.power_policy()
    }

    pub fn sync_power_profile(&mut self, profile: PerformanceProfile, caps: SystemCapabilities) {
        self.constraints.offline_mode_enabled = self.offline_mode_enabled;
        self.coordinator
            .update_power_and_constraints(profile, caps, self.constraints.clone());
    }

    pub fn set_offline_mode(&mut self, enabled: bool, profile: PerformanceProfile, caps: SystemCapabilities) {
        if self.offline_mode_enabled == enabled {
            return;
        }
        self.offline_mode_enabled = enabled;
        self.constraints.offline_mode_enabled = enabled;
        self.coordinator
            .update_power_and_constraints(profile, caps, self.constraints.clone());
        if enabled && !self.active_transfers.is_empty() {
            let now = self.effective_now_utc();
            let ids: Vec<String> = self
                .active_transfers
                .iter()
                .map(|t| t.item_id.clone())
                .collect();
            self.active_transfers.clear();
            for id in ids {
                let _ = self.coordinator.pause_job(
                    SYNTHETIC_DEMO_PROVIDER_ID,
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    &id,
                    now,
                );
            }
            self.cache_dirty = true;
            self.refresh_counts_and_disk();
        }
        self.status_banner = Some(if enabled {
            "Offline-Modus aktiviert — lokale Titel & geprüfte Offline-Elemente bleiben abspielbar (Lizenzprüfungen bleiben aktiv)."
                .to_string()
        } else {
            "Offline-Modus deaktiviert.".to_string()
        });
    }

    pub fn set_wifi_only(&mut self, wifi_only: bool, profile: PerformanceProfile, caps: SystemCapabilities) {
        if self.constraints.wifi_only == wifi_only {
            return;
        }
        self.constraints.wifi_only = wifi_only;
        self.coordinator
            .update_power_and_constraints(profile, caps, self.constraints.clone());
        self.status_banner = Some(if wifi_only {
            "Nur über WLAN aktiviert.".to_string()
        } else {
            "Mobilfunk-Downloads erlaubt.".to_string()
        });
    }

    pub fn set_storage_budget_mib(&mut self, mib: u64) {
        let clamped = mib.clamp(64, 65_536);
        self.storage_budget_mib = clamped;
        let cfg = StorageBudgetConfig {
            max_vault_bytes: clamped.saturating_mul(1024 * 1024),
            ..Default::default()
        };
        self.coordinator.update_storage_budget(cfg);
        self.status_banner = Some(format!("Speicherbudget auf {clamped} MiB gesetzt."));
    }

    /// Steps active synthetic demo downloads in bounded increments (returns `false` -> 0 Hz idle).
    pub fn tick_active_transfers(&mut self) -> bool {
        if self.active_transfers.is_empty() {
            return false;
        }
        let policy = self.coordinator.power_policy();
        if !policy.transfers_allowed {
            let reason = policy
                .block_reason
                .unwrap_or_else(|| "Durch Energie-/Netzwerkregel pausiert.".to_owned());
            let now = self.effective_now_utc();
            let ids: Vec<String> = self
                .active_transfers
                .iter()
                .map(|t| t.item_id.clone())
                .collect();
            self.active_transfers.clear();
            for id in ids {
                let _ = self.coordinator.pause_job(
                    SYNTHETIC_DEMO_PROVIDER_ID,
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    &id,
                    now,
                );
            }
            self.status_banner = Some(reason);
            self.cache_dirty = true;
            self.refresh_counts_and_disk();
            return false;
        }

        let max_parallel = policy.max_concurrent_jobs.max(1);
        let now_inst = Instant::now();
        let mut completed_ids = Vec::new();
        for transfer in self.active_transfers.iter_mut().take(max_parallel) {
            if now_inst.duration_since(transfer.last_step_at).as_millis() < 90 {
                continue;
            }
            transfer.last_step_at = now_inst;
            let step = (transfer.total_bytes / 5).max(64 * 1024);
            transfer.bytes_transferred = transfer
                .bytes_transferred
                .saturating_add(step)
                .min(transfer.total_bytes);
            transfer.percent = ((transfer.bytes_transferred.saturating_mul(100))
                / transfer.total_bytes.max(1))
            .min(100) as u8;
            if transfer.bytes_transferred >= transfer.total_bytes {
                completed_ids.push(transfer.item_id.clone());
            }
        }
        if !completed_ids.is_empty() {
            self.active_transfers
                .retain(|t| !completed_ids.contains(&t.item_id));
            self.complete_synthetic_downloads_now();
        }
        !self.active_transfers.is_empty()
    }

    /// Enqueues a synthetic demo fixture and optionally encrypts it immediately into `ZLOF` v1.
    pub fn queue_synthetic_fixture(
        &mut self,
        fixture: &SyntheticDemoFixture,
        complete_immediately: bool,
    ) -> Result<(), String> {
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        self.demo_provider.set_revoked(fixture.item_id, false);
        self.demo_provider
            .set_subscription_lapsed(fixture.item_id, false);

        let coord = Arc::clone(&self.coordinator);
        let prov = Arc::clone(&self.demo_provider);
        let item_id = fixture.item_id.to_owned();
        let title = format!("{} — {}", fixture.title, fixture.artist);

        let res = run_offline_future(async move {
            coord
                .enqueue(
                    prov.as_ref(),
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    &item_id,
                    Some(&title),
                    now,
                )
                .await
        });

        match res {
            Ok(()) => {
                self.error_banner = None;
                if complete_immediately {
                    self.complete_synthetic_downloads_now();
                    self.active_section = OfflineSection::AvailableOffline;
                } else {
                    self.active_transfers.push(ActiveDemoTransfer {
                        item_id: fixture.item_id.to_owned(),
                        title: fixture.title.to_owned(),
                        total_bytes: fixture.size_bytes,
                        bytes_transferred: 0,
                        percent: 0,
                        last_step_at: Instant::now(),
                    });
                    self.active_section = OfflineSection::Downloading;
                    self.status_banner = Some(format!(
                        "Verschlüsselter ZLOF-Download gestartet: {}",
                        fixture.title
                    ));
                }
                self.cache_dirty = true;
                self.refresh_counts_and_disk();
                Ok(())
            }
            Err(err) => {
                let msg = err.to_string();
                self.error_banner = Some(msg.clone());
                Err(msg)
            }
        }
    }

    /// Processes all queued synthetic items directly into AES-256-GCM `.zlof` containers.
    pub fn complete_synthetic_downloads_now(&mut self) {
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        let coord = Arc::clone(&self.coordinator);
        let prov: Arc<dyn OfflineProvider> =
            Arc::clone(&self.demo_provider) as Arc<dyn OfflineProvider>;
        let results = run_offline_future(async move { coord.process_queue(prov, now).await });

        let mut ok_count = 0usize;
        let mut last_err: Option<OfflineError> = None;
        for res in results {
            match res.outcome {
                Ok(OfflineItemState::Playable | OfflineItemState::Verified) => ok_count += 1,
                Ok(_) => {}
                Err(e) => last_err = Some(e),
            }
        }
        self.active_transfers.clear();
        if let Some(err) = last_err {
            self.error_banner = Some(err.to_string());
        } else if ok_count > 0 {
            self.error_banner = None;
            self.status_banner = Some(format!(
                "{ok_count} verschlüsselte(s) ZLOF-v1-Demo-Element(e) mit AES-256-GCM geprüft und offline verfügbar."
            ));
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Verifies AES-256-GCM chunk authentication tags AND streaming decrypt integrity for `item_id`.
    pub fn verify_streaming_decrypt_integrity(&mut self, item_id: &str) -> Result<usize, String> {
        let scope = KeyScope::new(
            ActiveEdition::current(),
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
        )
        .map_err(|e| e.to_string())?;

        let meta = self
            .vault
            .verify_object(&scope, item_id)
            .map_err(|e| e.to_string())?;

        let now = self.effective_now_utc();
        let mut reader = self
            .coordinator
            .authorize_playback(
                SYNTHETIC_DEMO_PROVIDER_ID,
                SYNTHETIC_DEMO_ACCOUNT_ID,
                item_id,
                now,
            )
            .map_err(|e| e.to_string())?;

        let mut buf = [0u8; 16 * 1024];
        let mut total_decrypted = 0usize;
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            total_decrypted = total_decrypted.saturating_add(n);
        }

        if total_decrypted as u64 != meta.plaintext_len {
            let err = format!(
                "Integritätsfehler: entschlüsselt {total_decrypted} Bytes != erwartet {} Bytes",
                meta.plaintext_len
            );
            self.error_banner = Some(err.clone());
            return Err(err);
        }

        let marker_ok = self.vault.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists();
        let report = format!(
            "ZLOF v1 OK · {} · {} entschlüsselt (AES-256-GCM, {} Chunks <= 64 KiB) · .zerolog-no-export: {}",
            meta.object_id,
            format_bytes(total_decrypted as u64),
            meta.total_chunks,
            if marker_ok { "aktiv" } else { "fehlt" }
        );
        self.last_integrity_report = Some(report.clone());
        self.status_banner = Some(report);
        self.error_banner = None;
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
        Ok(total_decrypted)
    }

    pub fn pause_item(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        self.active_transfers.retain(|t| t.item_id != item_id);
        match self.coordinator.pause_job(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            item_id,
            now,
        ) {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!("Download pausiert: {item_id}"));
            }
            Err(err) => self.error_banner = Some(err.to_string()),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn resume_item(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        let coord = Arc::clone(&self.coordinator);
        let prov = Arc::clone(&self.demo_provider);
        let id = item_id.to_owned();
        let res = run_offline_future(async move {
            coord
                .resume_job(prov.as_ref(), SYNTHETIC_DEMO_ACCOUNT_ID, &id, now)
                .await
        });
        match res {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!("Download fortgesetzt: {item_id}"));
            }
            Err(err) => self.error_banner = Some(err.to_string()),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn retry_item(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        let coord = Arc::clone(&self.coordinator);
        let prov = Arc::clone(&self.demo_provider);
        let id = item_id.to_owned();
        let res = run_offline_future(async move {
            coord
                .retry_job(prov.as_ref(), SYNTHETIC_DEMO_ACCOUNT_ID, &id, now)
                .await
        });
        match res {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!("Wiederholung eingereiht: {item_id}"));
            }
            Err(err) => self.error_banner = Some(err.to_string()),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn cancel_item(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        self.active_transfers.retain(|t| t.item_id != item_id);
        match self.coordinator.cancel_job(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            item_id,
            now,
        ) {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!("Download abgebrochen: {item_id}"));
            }
            Err(err) => self.error_banner = Some(err.to_string()),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn delete_item(&mut self, item_id: &str) -> Result<(), String> {
        let now = self.effective_now_utc();
        self.active_transfers.retain(|t| t.item_id != item_id);
        let res = self.coordinator.remove_item(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            item_id,
            now,
        );
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
        match res {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!(
                    "Offline-Element `{item_id}` entfernt. Lokale Musikdateien bleiben unberührt."
                ));
                Ok(())
            }
            Err(err) => {
                let msg = err.to_string();
                self.error_banner = Some(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn renew_item(&mut self, item_id: &str) {
        if self.offline_mode_enabled {
            self.error_banner = Some(
                "Lizenz-Erneuerung im Offline-Modus nicht möglich — bitte Offline-Modus deaktivieren."
                    .to_string(),
            );
            return;
        }
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        let coord = Arc::clone(&self.coordinator);
        let prov = Arc::clone(&self.demo_provider);
        let id = item_id.to_owned();
        let res = run_offline_future(async move {
            coord
                .refresh_entitlement(prov.as_ref(), SYNTHETIC_DEMO_ACCOUNT_ID, &id, now)
                .await
        });
        match res {
            Ok(_) => {
                self.error_banner = None;
                self.status_banner = Some(format!("Demo-Lizenz erneuert: {item_id}"));
            }
            Err(err) => self.error_banner = Some(err.to_string()),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn adjust_simulated_clock(&mut self, delta_secs: i64) {
        self.simulated_clock_offset_secs =
            self.simulated_clock_offset_secs.saturating_add(delta_secs);
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        if let Ok(page) = self.coordinator.list_page(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            Some(OfflineItemState::Playable),
            0,
            200,
        ) {
            for entry in page.items {
                let _ = self.coordinator.authorize_playback(
                    SYNTHETIC_DEMO_PROVIDER_ID,
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    &entry.item_id,
                    now,
                );
            }
        }
        let days = self.simulated_clock_offset_secs as f64 / 86_400.0;
        self.status_banner = Some(format!(
            "Simulierter Zeitversatz: {days:+.1} Tage (Lizenzprüfung neu ausgewertet)."
        ));
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Executes a confirmed destructive action after explicit 2-step confirmation.
    pub fn execute_confirmed_destructive(&mut self, action: PendingDestructiveAction) {
        match action {
            PendingDestructiveAction::ClearAllOfflineDownloads => {
                self.active_transfers.clear();
                match self
                    .coordinator
                    .wipe_account(SYNTHETIC_DEMO_PROVIDER_ID, SYNTHETIC_DEMO_ACCOUNT_ID)
                {
                    Ok(()) => {
                        self.error_banner = None;
                        self.last_integrity_report = None;
                        self.simulated_clock_offset_secs = 0;
                        self.status_banner = Some(format!(
                            "Alle Offline-Downloads entfernt. {VERBATIM_LOCAL_FILES_SAFE_COPY}"
                        ));
                    }
                    Err(err) => self.error_banner = Some(err.to_string()),
                }
            }
            PendingDestructiveAction::RemoveSingleItem { item_id, .. } => {
                let _ = self.delete_item(&item_id);
            }
        }
        self.pending_destructive = None;
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    pub fn count_for_section(&self, sec: OfflineSection, local_track_count: usize) -> Option<usize> {
        match sec {
            OfflineSection::AvailableOffline => Some(local_track_count + self.counts.playable),
            OfflineSection::Queued => Some(self.counts.queued),
            OfflineSection::Downloading => Some(self.counts.downloading),
            OfflineSection::Paused => Some(self.counts.paused),
            OfflineSection::Failed => Some(self.counts.failed),
            OfflineSection::Expired => Some(self.counts.expired),
            OfflineSection::StorageManagement | OfflineSection::Settings => None,
        }
    }

    fn refresh_counts_and_disk(&mut self) {
        if let Ok(diag) = self.coordinator.diagnostic_summary(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            Vec::new(),
        ) {
            let count_of = |st: OfflineItemState| -> usize {
                diag.counts_by_state
                    .get(st.as_str())
                    .copied()
                    .unwrap_or(0) as usize
            };
            let active_dl = self.active_transfers.len();
            self.counts = OfflineSectionCounts {
                playable: count_of(OfflineItemState::Playable)
                    + count_of(OfflineItemState::Verified),
                queued: count_of(OfflineItemState::Queued).saturating_sub(active_dl),
                downloading: count_of(OfflineItemState::Downloading) + active_dl,
                paused: count_of(OfflineItemState::Paused),
                failed: count_of(OfflineItemState::Failed),
                expired: count_of(OfflineItemState::Expired)
                    + count_of(OfflineItemState::RefreshRequired)
                    + count_of(OfflineItemState::Revoked),
                vault_bytes_used: diag.vault_bytes_used,
                total_manifest_entries: diag.counts_by_state.values().sum::<u64>() as usize,
            };
        }
        let probe = SystemDiskSpaceProbe;
        if let Ok(free) = probe.available_bytes(self.vault.vault_dir()) {
            self.cached_free_disk_bytes = free;
        }
    }

    fn ensure_section_loaded(&mut self, section: OfflineSection) {
        if !self.cache_dirty && self.cached_section == Some(section) {
            return;
        }
        let states: &[OfflineItemState] = match section {
            OfflineSection::AvailableOffline => {
                &[OfflineItemState::Playable, OfflineItemState::Verified]
            }
            OfflineSection::Queued => &[OfflineItemState::Queued],
            OfflineSection::Downloading => &[OfflineItemState::Downloading],
            OfflineSection::Paused => &[OfflineItemState::Paused],
            OfflineSection::Failed => &[OfflineItemState::Failed],
            OfflineSection::Expired => &[
                OfflineItemState::Expired,
                OfflineItemState::RefreshRequired,
                OfflineItemState::Revoked,
            ],
            OfflineSection::StorageManagement | OfflineSection::Settings => &[],
        };
        let mut items = Vec::new();
        for &st in states {
            if let Ok(page) = self.coordinator.list_page(
                SYNTHETIC_DEMO_PROVIDER_ID,
                SYNTHETIC_DEMO_ACCOUNT_ID,
                Some(st),
                0,
                200,
            ) {
                for entry in page.items {
                    if section == OfflineSection::Queued
                        && self
                            .active_transfers
                            .iter()
                            .any(|t| t.item_id == entry.item_id.as_ref())
                    {
                        continue;
                    }
                    items.push(entry);
                }
            }
        }
        items.sort_by(|a, b| a.item_id.cmp(&b.item_id));
        self.cached_section = Some(section);
        self.cached_items = items;
        self.cache_dirty = false;
    }
}

/// Evaluates compile-time-isolated commercial offline notices for the active edition.
///
/// Edition Isolation Invariant:
/// - `edition-core`: returns empty Vec (ZERO Spotify/YouTube symbols or strings compiled).
/// - `edition-youtube-proposal`: returns ONLY YouTube notice (ZERO Spotify strings).
/// - `spotify-standalone` / `edition-spotify-proposal`: returns ONLY Spotify notice (ZERO YouTube strings).
pub fn edition_blocked_provider_notices() -> Vec<(&'static str, &'static str)> {
    #[allow(unused_mut)]
    let mut notices: Vec<(&'static str, &'static str)> = Vec::new();

    #[cfg(any(
        feature = "provider-youtube",
        feature = "provider-spotify-gated",
        feature = "provider-spotify-live"
    ))]
    {
        let policy = CapabilityPolicy::new();
        let now = unix_now_utc();
        let active_ed = ActiveEdition::current();

        #[cfg(any(feature = "provider-spotify-gated", feature = "provider-spotify-live"))]
        {
            let adapter = SpotifyApprovedOfflineAdapter::new();
            let eval = adapter.capability(
                &policy,
                &music_offline::CapabilityRequest {
                    provider: adapter.provider_id().to_owned(),
                    product: active_ed.display_name().to_owned(),
                    os: std::env::consts::OS.to_owned(),
                    territory: "CH".to_owned(),
                    active_edition: active_ed,
                    now_utc: now,
                },
            );
            debug_assert_eq!(eval.capability, OfflineCapability::ApprovalRequired);
            notices.push(("Spotify", VERBATIM_BLOCKED_PROVIDER_COPY));
        }

        #[cfg(feature = "provider-youtube")]
        {
            let adapter = YouTubeApprovedPartnerAdapter::new();
            let eval = adapter.capability(
                &policy,
                &music_offline::CapabilityRequest {
                    provider: adapter.provider_id().to_owned(),
                    product: active_ed.display_name().to_owned(),
                    os: std::env::consts::OS.to_owned(),
                    territory: "CH".to_owned(),
                    active_edition: active_ed,
                    now_utc: now,
                },
            );
            debug_assert_eq!(eval.capability, OfflineCapability::ApprovalRequired);
            notices.push(("YouTube Music", VERBATIM_BLOCKED_PROVIDER_COPY));
        }
    }

    notices
}

// ============================================================================
// Mobile Touch Sheet Renderer (Council Option 2, >= 48 dp, 4-Inset Safe)
// ============================================================================

#[allow(clippy::too_many_arguments)]
pub fn render_offline_sheet(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
) {
    let local_track_count = app.local_tracks.len();
    let active_profile = app.performance_profile;
    let sys_caps = app.system_capabilities.clone();

    {
        let off = app.ensure_offline_ui();
        off.sync_power_profile(active_profile, sys_caps.clone());
    }

    let mut close_sheet = false;
    let mut play_local_idx: Option<usize> = None;

    // Scrim
    egui::Area::new(Id::new("mobile_offline_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, p.scrim);
            if resp.clicked() {
                close_sheet = true;
            }
        });

    let max_sheet_h = (screen.height() - insets.top - 12.0).max(240.0);
    let sheet_h = (screen.height() * 0.92).min(840.0).min(max_sheet_h);
    let usable_w = (screen.width() - insets.left - insets.right).max(260.0);
    let sheet_w = usable_w.min(680.0);
    let sheet_left = screen.left() + insets.left + (usable_w - sheet_w) * 0.5;
    let sheet_rect = Rect::from_min_max(
        pos2(sheet_left, screen.bottom() - sheet_h),
        pos2(sheet_left + sheet_w, screen.bottom()),
    );

    let area_resp = egui::Area::new(Id::new("mobile_offline_sheet"))
        .order(Order::Foreground)
        .fixed_pos(sheet_rect.left_top())
        .show(ctx, |ui| {
            let cr = CornerRadius {
                nw: 20,
                ne: 20,
                sw: 0,
                se: 0,
            };
            ui.painter().rect(
                sheet_rect,
                cr,
                p.sheet_bg,
                p.border_stroke(),
                StrokeKind::Inside,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sheet_rect), |ui| {
                let w = sheet_rect.width();
                let inner_w = (w - 32.0).max(220.0);

                // Grab handle
                let (hr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
                ui.painter().rect_filled(
                    Rect::from_center_size(hr.center(), vec2(36.0, 4.0)),
                    CornerRadius::same(2),
                    p.border,
                );

                // Pinned header with explicit 48x48 Close button
                ui.horizontal(|ui| {
                    ui.allocate_exact_size(vec2(16.0, MIN_TOUCH_TARGET_DP), Sense::hover());
                    let title_w = (w - 80.0).max(120.0);
                    let (tr, _) =
                        ui.allocate_exact_size(vec2(title_w, MIN_TOUCH_TARGET_DP), Sense::hover());
                    paint_single_line_ellipsis(
                        ui.painter(),
                        pos2(tr.left(), tr.center().y - 11.0 * scale.min(1.2)),
                        title_w,
                        "Downloads & Offline",
                        sfont_bold(18.5, scale),
                        p.text_primary,
                    );
                    if circle_icon_button(
                        ui,
                        40.0,
                        p.surface_2,
                        Icon::Close,
                        16.0,
                        p.text_primary,
                        "Downloads schließen",
                        p.focus_ring,
                    )
                    .clicked()
                    {
                        close_sheet = true;
                    }
                });

                // Header quick controls (Offline Mode + Wi-Fi-only + honest storage breakdown bar)
                if let Some(off) = app.offline_ui.as_mut() {
                    ui.horizontal(|ui| {
                        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                        ui.vertical(|ui| {
                            ui.set_width(inner_w);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                let offline_on = off.offline_mode_enabled;
                                if filter_chip(
                                    ui,
                                    if offline_on {
                                        "Offline-Modus: EIN"
                                    } else {
                                        "Offline-Modus: AUS"
                                    },
                                    offline_on,
                                    ChipStyle::SolidPill,
                                    p,
                                    scale,
                                )
                                .clicked()
                                {
                                    off.set_offline_mode(!offline_on, active_profile, sys_caps.clone());
                                }

                                let wifi_only = off.constraints.wifi_only;
                                if filter_chip(
                                    ui,
                                    if wifi_only {
                                        "Nur WLAN: EIN"
                                    } else {
                                        "Nur WLAN: AUS"
                                    },
                                    wifi_only,
                                    ChipStyle::OutlinedSurface,
                                    p,
                                    scale,
                                )
                                .clicked()
                                {
                                    off.set_wifi_only(!wifi_only, active_profile, sys_caps.clone());
                                }
                            });

                            vspace(ui, 6.0);
                            render_storage_breakdown_bar(
                                ui,
                                p,
                                scale,
                                inner_w,
                                off.counts.vault_bytes_used,
                                off.storage_budget_mib.saturating_mul(1024 * 1024),
                                off.cached_free_disk_bytes,
                                local_track_count,
                            );
                        });
                    });

                    vspace(ui, 6.0);

                    // 8 Council-mandated sections (horizontally scrollable touch chips)
                    ScrollArea::horizontal()
                        .id_salt("mobile_offline_section_tabs")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                                for &sec in OfflineSection::all() {
                                    let lbl = match off.count_for_section(sec, local_track_count) {
                                        Some(n) => format!("{} ({n})", sec.label()),
                                        None => sec.label().to_owned(),
                                    };
                                    if filter_chip(
                                        ui,
                                        &lbl,
                                        off.active_section == sec,
                                        ChipStyle::SolidPill,
                                        p,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        off.active_section = sec;
                                        off.cache_dirty = true;
                                    }
                                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                }
                                ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                            });
                        });

                    vspace(ui, 6.0);
                    render_offline_banners(off, ui, p, scale, inner_w);
                }

                let active_section = app
                    .offline_ui
                    .as_ref()
                    .map(|o| o.active_section)
                    .unwrap_or(OfflineSection::AvailableOffline);
                let remaining_h = (sheet_rect.bottom() - ui.cursor().top() - insets.bottom - 8.0)
                    .max(120.0);

                // For AvailableOffline with local tracks, keep virtualized `show_rows` un-nested!
                if active_section == OfflineSection::AvailableOffline {
                    render_available_section(app, ui, p, scale, inner_w, &mut play_local_idx);
                } else {
                    ScrollArea::vertical()
                        .id_salt(("mobile_offline_body_scroll", active_section as u8))
                        .max_height(remaining_h)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
                                ui.vertical(|ui| {
                                    ui.set_width(inner_w);
                                    render_edition_blocked_notices(ui, p, scale, inner_w);
                                    if let Some(off) = app.offline_ui.as_mut() {
                                        match active_section {
                                            OfflineSection::Queued => {
                                                render_queued_section(off, ui, p, scale, inner_w);
                                            }
                                            OfflineSection::Downloading => {
                                                render_downloading_section(
                                                    off, ui, p, scale, inner_w,
                                                );
                                            }
                                            OfflineSection::Paused => {
                                                render_paused_section(off, ui, p, scale, inner_w);
                                            }
                                            OfflineSection::Failed => {
                                                render_failed_section(off, ui, p, scale, inner_w);
                                            }
                                            OfflineSection::Expired => {
                                                render_expired_section(off, ui, p, scale, inner_w);
                                            }
                                            OfflineSection::StorageManagement => {
                                                render_storage_section(
                                                    off,
                                                    ui,
                                                    p,
                                                    scale,
                                                    inner_w,
                                                    local_track_count,
                                                );
                                            }
                                            OfflineSection::Settings => {
                                                render_offline_settings_section(
                                                    off,
                                                    ui,
                                                    p,
                                                    scale,
                                                    inner_w,
                                                    active_profile,
                                                    sys_caps.clone(),
                                                );
                                            }
                                            OfflineSection::AvailableOffline => {}
                                        }
                                    }
                                    vspace(ui, 16.0);
                                });
                            });
                        });
                }
            });
        });
    ctx.move_to_top(area_resp.response.layer_id);

    // 2-step confirmation modal for destructive vault wipe / removal
    let pending = app
        .offline_ui
        .as_ref()
        .and_then(|o| o.pending_destructive.clone());
    if let Some(action) = pending {
        render_destructive_confirmation_modal(app, ctx, p, scale, screen, insets, action);
    }

    if let Some(idx) = play_local_idx {
        app.offline_sheet_open = false;
        app.play_workspace_track_at(idx);
    }
    if close_sheet {
        app.offline_sheet_open = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_storage_breakdown_bar(
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    w: f32,
    vault_used_bytes: u64,
    budget_bytes: u64,
    free_disk_bytes: u64,
    local_track_count: usize,
) {
    let frac = if budget_bytes > 0 {
        (vault_used_bytes as f64 / budget_bytes as f64).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let (bar_r, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
    ui.painter()
        .rect_filled(bar_r, CornerRadius::same(4), p.surface_3);
    if frac > 0.001 {
        let fill_w = (bar_r.width() * frac).max(6.0).min(bar_r.width());
        let fill_r = Rect::from_min_size(bar_r.left_top(), vec2(fill_w, bar_r.height()));
        ui.painter()
            .rect_filled(fill_r, CornerRadius::same(4), p.accent);
    }
    vspace(ui, 4.0);
    ui.add(
        egui::Label::new(
            egui::RichText::new(format!(
                "Vault: {} / {} · Frei: {} · Lokal: {} Titel",
                format_bytes(vault_used_bytes),
                format_bytes(budget_bytes),
                format_bytes(free_disk_bytes),
                local_track_count
            ))
            .font(sfont_mono(11.5, scale))
            .color(p.text_secondary),
        )
        .wrap(),
    );
}

fn render_offline_banners(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    if let Some(err) = off.error_banner.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::new()
                .fill(blend_color(p.surface_2, p.danger, 0.16))
                .stroke(Stroke::new(1.25_f32, p.danger))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&err)
                                .font(sfont_medium(12.0, scale))
                                .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });
        });
        vspace(ui, 6.0);
    } else if let Some(msg) = off.status_banner.clone() {
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            egui::Frame::new()
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&msg)
                                .font(sfont_regular(12.0, scale))
                                .color(p.text_primary),
                        )
                        .wrap(),
                    );
                });
        });
        vspace(ui, 6.0);
    }
}

/// Paints a non-color-only origin badge (geometric icon + uppercase text + AccessKit description).
fn render_origin_badge(
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    origin: MobileContentOrigin,
) {
    let (ink, icon) = match origin {
        MobileContentOrigin::Local => (p.success, Icon::Folder),
        MobileContentOrigin::SyntheticDemo => (p.accent, Icon::Download),
        MobileContentOrigin::ApprovalRequired => (p.warning, Icon::Close),
    };
    let font = sfont_mono_medium(11.5, scale.min(1.15));
    let galley = ui
        .painter()
        .layout_no_wrap(origin.badge_text().to_owned(), font.clone(), ink);
    let badge_w = galley.size().x + 28.0;
    let badge_h = (galley.size().y + 8.0).max(24.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(badge_w, badge_h), Sense::hover());
    resp.widget_info(|| {
        WidgetInfo::labeled(WidgetType::Label, true, origin.accessible_description())
    });
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        p.surface_2,
        Stroke::new(1.0_f32, ink),
        StrokeKind::Inside,
    );
    let icon_c = pos2(rect.left() + 11.0, rect.center().y);
    match origin {
        MobileContentOrigin::ApprovalRequired => {
            // Distinct warning triangle (non-color-only shape)
            let tri = vec![
                pos2(icon_c.x, icon_c.y - 5.0),
                pos2(icon_c.x + 5.0, icon_c.y + 4.5),
                pos2(icon_c.x - 5.0, icon_c.y + 4.5),
            ];
            ui.painter()
                .add(Shape::closed_line(tri, Stroke::new(1.4_f32, ink)));
        }
        _ => {
            paint_icon(ui.painter(), icon_c, 11.5, icon, ink);
        }
    }
    ui.painter().text(
        pos2(rect.left() + 21.0, rect.center().y),
        Align2::LEFT_CENTER,
        origin.badge_text(),
        font,
        ink,
    );
}

fn render_edition_blocked_notices(ui: &mut Ui, p: LookPalette, scale: f32, inner_w: f32) {
    let notices = edition_blocked_provider_notices();
    for (service_name, verbatim_copy) in notices {
        egui::Frame::new()
            .fill(blend_color(p.surface_2, p.warning, 0.12))
            .stroke(Stroke::new(1.25_f32, p.warning))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width((inner_w - 20.0).max(160.0));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    render_origin_badge(ui, p, scale, MobileContentOrigin::ApprovalRequired);
                    ui.label(
                        egui::RichText::new(format!("{service_name}:"))
                            .font(sfont_semibold(12.5, scale))
                            .color(p.warning),
                    );
                });
                vspace(ui, 4.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(verbatim_copy)
                            .font(sfont_regular(12.0, scale))
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
            });
        vspace(ui, 8.0);
    }
}

fn render_available_section(
    app: &mut MobileMusicApp,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    play_local_idx: &mut Option<usize>,
) {
    // Top synthetic demo controls + blocked commercial notices (compact)
    ui.horizontal(|ui| {
        ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
        ui.vertical(|ui| {
            ui.set_width(inner_w);
            render_edition_blocked_notices(ui, p, scale, inner_w);

            // Synthetic Demo ZLOF v1 quick-create card
            egui::Frame::new()
                .fill(p.surface_2)
                .stroke(p.border_stroke())
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width((inner_w - 20.0).max(160.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        render_origin_badge(ui, p, scale, MobileContentOrigin::SyntheticDemo);
                        ui.label(
                            egui::RichText::new("ZLOF v1 AES-256-GCM Vault Demo")
                                .font(sfont_semibold(13.0, scale))
                                .color(p.text_primary),
                        );
                    });
                    vspace(ui, 6.0);
                    if let Some(off) = app.offline_ui.as_mut() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            if small_pill_button(
                                ui,
                                "Demo-Element erstellen (ZLOF)",
                                p.accent,
                                p.on_accent,
                                None,
                                p.focus_ring,
                                scale,
                            )
                            .clicked()
                            {
                                let next_fixture = SYNTHETIC_DEMO_CATALOG
                                    .iter()
                                    .find(|f| {
                                        !off.cached_items
                                            .iter()
                                            .any(|e| e.item_id.as_ref() == f.item_id)
                                    })
                                    .unwrap_or(&SYNTHETIC_DEMO_CATALOG[0]);
                                let _ = off.queue_synthetic_fixture(next_fixture, true);
                            }
                            if small_pill_button(
                                ui,
                                "In Warteschlange (Animiert)",
                                p.surface_1,
                                p.text_primary,
                                Some(p.border_stroke()),
                                p.focus_ring,
                                scale,
                            )
                            .clicked()
                            {
                                let next_fixture = SYNTHETIC_DEMO_CATALOG
                                    .iter()
                                    .find(|f| {
                                        !off.cached_items
                                            .iter()
                                            .any(|e| e.item_id.as_ref() == f.item_id)
                                    })
                                    .unwrap_or(&SYNTHETIC_DEMO_CATALOG[0]);
                                let _ = off.queue_synthetic_fixture(next_fixture, false);
                            }
                        });
                    }
                });

            // Show verified synthetic ZLOF items with Verify Decrypt & Delete buttons
            if let Some(off) = app.offline_ui.as_mut() {
                off.ensure_section_loaded(OfflineSection::AvailableOffline);
                let demo_entries = off.cached_items.clone();
                if !demo_entries.is_empty() {
                    vspace(ui, 8.0);
                    for entry in &demo_entries {
                        let title = entry
                            .title_hint
                            .as_deref()
                            .unwrap_or(entry.item_id.as_ref());
                        let id = entry.item_id.to_string();
                        egui::Frame::new()
                            .fill(p.surface_1)
                            .stroke(p.border_stroke())
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 20.0).max(160.0));
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                    render_origin_badge(
                                        ui,
                                        p,
                                        scale,
                                        MobileContentOrigin::SyntheticDemo,
                                    );
                                    ui.label(
                                        egui::RichText::new(title)
                                            .font(sfont_semibold(13.0, scale))
                                            .color(p.text_primary),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · AES-256-GCM verifiziert",
                                        format_bytes(entry.byte_size)
                                    ))
                                    .font(sfont_mono(11.5, scale))
                                    .color(p.text_secondary),
                                );
                                vspace(ui, 4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    if small_pill_button(
                                        ui,
                                        "Integrität prüfen (Decrypt)",
                                        p.surface_2,
                                        p.text_primary,
                                        Some(p.border_stroke()),
                                        p.focus_ring,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        let _ = off.verify_streaming_decrypt_integrity(&id);
                                    }
                                    if small_pill_button(
                                        ui,
                                        "Entfernen",
                                        p.surface_2,
                                        p.danger,
                                        Some(Stroke::new(1.0_f32, p.danger)),
                                        p.focus_ring,
                                        scale,
                                    )
                                    .clicked()
                                    {
                                        off.pending_destructive =
                                            Some(PendingDestructiveAction::RemoveSingleItem {
                                                item_id: id.clone(),
                                                title: title.to_string(),
                                            });
                                    }
                                });
                            });
                        vspace(ui, 6.0);
                    }
                }
            }
        });
    });

    // Virtualized Local Tracks list (`O(visible_rows)` for 100k tracks!)
    let list_h = (ui.available_height() - 8.0).max(110.0);
    let local_tracks = &app.local_tracks[..];
    if local_tracks.is_empty() {
        vspace(ui, 8.0);
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(16.0, 1.0), Sense::hover());
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Noch keine lokalen Titel indexiert. Lokale Dateien auf dem Gerät sind immer offline abspielbar.",
                    )
                    .font(sfont_regular(12.5, scale))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
        });
        return;
    }

    vspace(ui, 6.0);
    let row_h = (58.0 * scale.max(1.0)).clamp(58.0, 74.0);
    ScrollArea::vertical()
        .id_salt("mobile_offline_local_tracks_rows")
        .max_height(list_h)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show_rows(ui, row_h, local_tracks.len(), |ui, range| {
            for idx in range {
                let track = &local_tracks[idx];
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(inner_w + 32.0, row_h), Sense::click());
                resp.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        true,
                        format!("LOKAL: {} — {}", track.title, track.artist),
                    )
                });
                if ui.is_rect_visible(rect) {
                    let painter = ui.painter();
                    let inner_r = Rect::from_min_max(
                        pos2(rect.left() + 16.0, rect.top() + 2.0),
                        pos2(rect.right() - 16.0, rect.bottom() - 2.0),
                    );
                    let fill = if resp.is_pointer_button_down_on() {
                        p.surface_2
                    } else {
                        p.surface_1
                    };
                    painter.rect(
                        inner_r,
                        CornerRadius::same(8),
                        fill,
                        p.border_stroke(),
                        StrokeKind::Inside,
                    );
                    let text_w = (inner_r.width() - 88.0).max(90.0);
                    paint_single_line_ellipsis(
                        painter,
                        pos2(inner_r.left() + 10.0, inner_r.top() + 7.0),
                        text_w,
                        &track.title,
                        sfont_semibold(13.5, scale),
                        p.text_primary,
                    );
                    paint_single_line_ellipsis(
                        painter,
                        pos2(inner_r.left() + 10.0, inner_r.top() + row_h * 0.50),
                        text_w,
                        &track.artist,
                        sfont_regular(12.0, scale),
                        p.text_secondary,
                    );
                    painter.text(
                        pos2(inner_r.right() - 10.0, inner_r.center().y),
                        Align2::RIGHT_CENTER,
                        "LOKAL",
                        sfont_mono_medium(11.5, scale),
                        p.success,
                    );
                    if resp.has_focus() {
                        paint_focus_ring(painter, inner_r, CornerRadius::same(8), p.focus_ring);
                    }
                }
                if resp.clicked() {
                    *play_local_idx = Some(idx);
                }
            }
        });
}

fn render_queued_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    off.ensure_section_loaded(OfflineSection::Queued);
    let items = off.cached_items.clone();
    if items.is_empty() {
        render_empty_note(ui, p, scale, "Keine Elemente in der Warteschlange.");
        return;
    }
    if small_pill_button(
        ui,
        "Warteschlange jetzt verschlüsseln (ZLOF)",
        p.accent,
        p.on_accent,
        None,
        p.focus_ring,
        scale,
    )
    .clicked()
    {
        off.complete_synthetic_downloads_now();
    }
    vspace(ui, 8.0);
    for entry in &items {
        let id = entry.item_id.to_string();
        let title = entry.title_hint.as_deref().unwrap_or(&id);
        render_manifest_action_card(ui, p, scale, inner_w, title, "Warteschlange", |ui| {
            if small_pill_button(
                ui,
                "Pausieren",
                p.surface_2,
                p.text_primary,
                Some(p.border_stroke()),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.pause_item(&id);
            }
            if small_pill_button(
                ui,
                "Abbrechen",
                p.surface_2,
                p.danger,
                Some(Stroke::new(1.0_f32, p.danger)),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.cancel_item(&id);
            }
        });
    }
}

fn render_downloading_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    let transfers = off.active_transfers.clone();
    if transfers.is_empty() {
        render_empty_note(ui, p, scale, "Aktuell keine laufenden Downloads (0 Hz Idle).");
        return;
    }
    for tr in &transfers {
        let sub = format!(
            "{}% · {} / {}",
            tr.percent,
            format_bytes(tr.bytes_transferred),
            format_bytes(tr.total_bytes)
        );
        render_manifest_action_card(ui, p, scale, inner_w, &tr.title, &sub, |ui| {
            if small_pill_button(
                ui,
                "Pausieren",
                p.surface_2,
                p.text_primary,
                Some(p.border_stroke()),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.pause_item(&tr.item_id);
            }
            if small_pill_button(
                ui,
                "Abbrechen",
                p.surface_2,
                p.danger,
                Some(Stroke::new(1.0_f32, p.danger)),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.cancel_item(&tr.item_id);
            }
        });
    }
}

fn render_paused_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    off.ensure_section_loaded(OfflineSection::Paused);
    let items = off.cached_items.clone();
    if items.is_empty() {
        render_empty_note(ui, p, scale, "Keine pausierten Downloads.");
        return;
    }
    for entry in &items {
        let id = entry.item_id.to_string();
        let title = entry.title_hint.as_deref().unwrap_or(&id);
        render_manifest_action_card(ui, p, scale, inner_w, title, "Pausiert", |ui| {
            if small_pill_button(
                ui,
                "Fortsetzen",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.resume_item(&id);
            }
            if small_pill_button(
                ui,
                "Abbrechen",
                p.surface_2,
                p.danger,
                Some(Stroke::new(1.0_f32, p.danger)),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.cancel_item(&id);
            }
        });
    }
}

fn render_failed_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    off.ensure_section_loaded(OfflineSection::Failed);
    let items = off.cached_items.clone();
    if items.is_empty() {
        render_empty_note(ui, p, scale, "Keine fehlgeschlagenen Downloads.");
        return;
    }
    for entry in &items {
        let id = entry.item_id.to_string();
        let title = entry.title_hint.as_deref().unwrap_or(&id);
        let sub = entry
            .last_error_code
            .as_deref()
            .unwrap_or("Fehlgeschlagen — erneuter Versuch möglich");
        render_manifest_action_card(ui, p, scale, inner_w, title, sub, |ui| {
            if small_pill_button(
                ui,
                "Wiederholen",
                p.accent,
                p.on_accent,
                None,
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                off.retry_item(&id);
            }
            if small_pill_button(
                ui,
                "Entfernen",
                p.surface_2,
                p.danger,
                Some(Stroke::new(1.0_f32, p.danger)),
                p.focus_ring,
                scale,
            )
            .clicked()
            {
                let _ = off.delete_item(&id);
            }
        });
    }
}

fn render_expired_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
) {
    off.ensure_section_loaded(OfflineSection::Expired);
    let items = off.cached_items.clone();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if small_pill_button(
            ui,
            "Simulierte Uhr +8 Tage (Ablauf testen)",
            p.surface_2,
            p.text_primary,
            Some(p.border_stroke()),
            p.focus_ring,
            scale,
        )
        .clicked()
        {
            off.adjust_simulated_clock(8 * 86_400);
        }
        if off.simulated_clock_offset_secs != 0
            && small_pill_button(
                ui,
                "Uhr zurücksetzen",
                p.surface_2,
                p.text_primary,
                Some(p.border_stroke()),
                p.focus_ring,
                scale,
            )
            .clicked()
        {
            let delta = -off.simulated_clock_offset_secs;
            off.adjust_simulated_clock(delta);
        }
    });
    vspace(ui, 8.0);
    if items.is_empty() {
        render_empty_note(ui, p, scale, "Keine abgelaufenen Offline-Lizenzen.");
        return;
    }
    for entry in &items {
        let id = entry.item_id.to_string();
        let title = entry.title_hint.as_deref().unwrap_or(&id);
        render_manifest_action_card(
            ui,
            p,
            scale,
            inner_w,
            title,
            "Lizenz abgelaufen — Erneuerung erforderlich",
            |ui| {
                if small_pill_button(
                    ui,
                    "Erneuern",
                    p.accent,
                    p.on_accent,
                    None,
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    off.renew_item(&id);
                }
                if small_pill_button(
                    ui,
                    "Entfernen",
                    p.surface_2,
                    p.danger,
                    Some(Stroke::new(1.0_f32, p.danger)),
                    p.focus_ring,
                    scale,
                )
                .clicked()
                {
                    let _ = off.delete_item(&id);
                }
            },
        );
    }
}

fn render_storage_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    local_track_count: usize,
) {
    ui.label(
        egui::RichText::new("Speicherbudget (ZLOF Offline-Vault)")
            .font(sfont_semibold(13.5, scale))
            .color(p.text_primary),
    );
    vspace(ui, 6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for &(mib, label) in MOBILE_STORAGE_BUDGET_PRESETS_MIB {
            if filter_chip(
                ui,
                label,
                off.storage_budget_mib == mib,
                ChipStyle::OutlinedSurface,
                p,
                scale,
            )
            .clicked()
            {
                off.set_storage_budget_mib(mib);
            }
        }
    });

    vspace(ui, 12.0);
    egui::Frame::new()
        .fill(p.surface_2)
        .stroke(p.border_stroke())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((inner_w - 20.0).max(160.0));
            let marker_ok = off.vault.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists();
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "Edition: {}\nVerschlüsselter Vault belegt: {} / {} MiB\nFreier Gerätespeicher: {}\nLokale Musikdateien (unberührt): {}\nExport-Schutz (.zerolog-no-export): {}",
                        ActiveEdition::current().display_name(),
                        format_bytes(off.counts.vault_bytes_used),
                        off.storage_budget_mib,
                        format_bytes(off.cached_free_disk_bytes),
                        local_track_count,
                        if marker_ok { "AKTIV" } else { "INAKTIV" },
                    ))
                    .font(sfont_mono(11.5, scale))
                    .color(p.text_primary),
                )
                .wrap(),
            );
        });

    if let Some(rep) = &off.last_integrity_report {
        vspace(ui, 8.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(rep)
                    .font(sfont_mono(11.5, scale))
                    .color(p.success),
            )
            .wrap(),
        );
    }

    vspace(ui, 14.0);
    if pill_action_button(
        ui,
        inner_w,
        48.0,
        "Alle Offline-Downloads entfernen",
        blend_color(p.surface_2, p.danger, 0.22),
        p.danger,
        Some(Stroke::new(1.25_f32, p.danger)),
        p.focus_ring,
        scale,
    )
    .clicked()
    {
        off.pending_destructive = Some(PendingDestructiveAction::ClearAllOfflineDownloads);
    }
}

fn render_offline_settings_section(
    off: &mut MobileOfflineState,
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    active_profile: PerformanceProfile,
    sys_caps: SystemCapabilities,
) {
    let policy = off.power_policy();
    egui::Frame::new()
        .fill(p.surface_2)
        .stroke(p.border_stroke())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((inner_w - 20.0).max(160.0));
            ui.label(
                egui::RichText::new("Download- & Energie-Richtlinie")
                    .font(sfont_semibold(13.5, scale))
                    .color(p.text_primary),
            );
            vspace(ui, 6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "Effektives Profil: {} · Max. parallele Jobs: {} · Transfers erlaubt: {}",
                        policy.effective_profile.display_name(),
                        policy.max_concurrent_jobs,
                        if policy.transfers_allowed { "Ja" } else { "Nein" }
                    ))
                    .font(sfont_mono(11.5, scale))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
            vspace(ui, 8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let pause_on_low = off.constraints.pause_on_low_battery;
                if filter_chip(
                    ui,
                    if pause_on_low {
                        "Bei schwachem Akku pausieren: EIN"
                    } else {
                        "Bei schwachem Akku pausieren: AUS"
                    },
                    pause_on_low,
                    ChipStyle::OutlinedSurface,
                    p,
                    scale,
                )
                .clicked()
                {
                    off.constraints.pause_on_low_battery = !pause_on_low;
                    off.sync_power_profile(active_profile, sys_caps);
                }
            });
        });
}

fn render_manifest_action_card<F>(
    ui: &mut Ui,
    p: LookPalette,
    scale: f32,
    inner_w: f32,
    title: &str,
    subtitle: &str,
    actions: F,
) where
    F: FnOnce(&mut Ui),
{
    egui::Frame::new()
        .fill(p.surface_1)
        .stroke(p.border_stroke())
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((inner_w - 20.0).max(160.0));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                render_origin_badge(ui, p, scale, MobileContentOrigin::SyntheticDemo);
                ui.label(
                    egui::RichText::new(title)
                        .font(sfont_semibold(13.0, scale))
                        .color(p.text_primary),
                );
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(subtitle)
                        .font(sfont_mono(11.5, scale))
                        .color(p.text_secondary),
                )
                .wrap(),
            );
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                actions(ui);
            });
        });
    vspace(ui, 6.0);
}

fn render_empty_note(ui: &mut Ui, p: LookPalette, scale: f32, msg: &str) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(msg)
                .font(sfont_regular(12.5, scale))
                .color(p.text_secondary),
        )
        .wrap(),
    );
}

#[allow(clippy::too_many_arguments)]
fn render_destructive_confirmation_modal(
    app: &mut MobileMusicApp,
    ctx: &egui::Context,
    p: LookPalette,
    scale: f32,
    screen: Rect,
    insets: SafeInsets,
    action: PendingDestructiveAction,
) {
    let usable_w = (screen.width() - insets.left - insets.right - 24.0).max(240.0);
    let mw = usable_w.min(440.0);
    let mh = (screen.height() - insets.top - insets.bottom - 32.0).clamp(200.0, 300.0);
    let card_rect = Rect::from_center_size(screen.center(), vec2(mw, mh));

    let (heading, body_text, confirm_label) = match &action {
        PendingDestructiveAction::ClearAllOfflineDownloads => (
            "Alle Offline-Downloads entfernen?",
            format!(
                "Alle verschlüsselten ZLOF-Offline-Container und Vault-Schlüssel werden gelöscht. Deine lokalen Musikdateien auf dem Gerät bleiben vollständig unberührt. ({VERBATIM_LOCAL_FILES_SAFE_COPY})"
            ),
            "Alle entfernen",
        ),
        PendingDestructiveAction::RemoveSingleItem { title, .. } => (
            "Offline-Element entfernen?",
            format!(
                "`{title}` wird aus dem verschlüsselten Offline-Vault entfernt. {VERBATIM_LOCAL_FILES_SAFE_COPY}"
            ),
            "Entfernen",
        ),
    };

    let Some(off) = app.offline_ui.as_mut() else {
        return;
    };

    let area_resp = egui::Area::new(Id::new("mobile_offline_destructive_confirm"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (full, scrim_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(full, CornerRadius::ZERO, p.scrim);
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !card_rect.contains(pos) {
                        off.pending_destructive = None;
                    }
                }
            }

            ui.painter().rect(
                card_rect,
                CornerRadius::same(16),
                p.sheet_bg,
                Stroke::new(1.5_f32, p.danger),
                StrokeKind::Inside,
            );

            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card_rect.shrink(14.0)), |ui| {
                ui.label(
                    egui::RichText::new(heading)
                        .font(sfont_bold(16.0, scale))
                        .color(p.danger),
                );
                vspace(ui, 8.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&body_text)
                            .font(sfont_regular(12.5, scale))
                            .color(p.text_primary),
                    )
                    .wrap(),
                );
                vspace(ui, 14.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if small_pill_button(
                        ui,
                        "Abbrechen",
                        p.surface_2,
                        p.text_primary,
                        Some(p.border_stroke()),
                        p.focus_ring,
                        scale,
                    )
                    .clicked()
                    {
                        off.pending_destructive = None;
                    }
                    if small_pill_button(
                        ui,
                        confirm_label,
                        p.danger,
                        Color32::WHITE,
                        None,
                        p.focus_ring,
                        scale,
                    )
                    .clicked()
                    {
                        off.execute_confirmed_destructive(action.clone());
                    }
                });
            });
        });
    ctx.move_to_top(area_resp.response.layer_id);
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn unix_now_utc() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_765_000_000)
}

fn run_offline_future<F: std::future::Future>(fut: F) -> F::Output {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| handle.block_on(fut))
    } else {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("single-thread offline future executor");
        rt.block_on(fut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use music_power::{PowerSource, ResourceBudget};

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "nmp-mobile-offline-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn lazy_none_startup_and_zero_active_transfers_at_idle() {
        let app = MobileMusicApp::new(None);
        assert!(
            app.offline_ui.is_none(),
            "offline_ui MUST be lazily initialized to None at cold start (0 ms delta)"
        );
        assert!(!app.offline_sheet_open);
    }

    #[test]
    fn synthetic_zlof_roundtrip_verify_streaming_decrypt_and_delete() {
        let dir = temp_dir("zlof_roundtrip");
        let mut off = MobileOfflineState::new(&dir, PerformanceProfile::Automatic);
        let fixture = &SYNTHETIC_DEMO_CATALOG[0];

        // 1. Create & encrypt ZLOF v1 demo item
        off.queue_synthetic_fixture(fixture, true)
            .expect("enqueue & complete synthetic ZLOF fixture");
        assert_eq!(off.counts.playable, 1);
        assert!(off.counts.vault_bytes_used >= fixture.size_bytes);
        assert!(off.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists());

        // 2. Verify AES-256-GCM chunk authentication tags & streaming decrypt integrity
        let decrypted_len = off
            .verify_streaming_decrypt_integrity(fixture.item_id)
            .expect("streaming decrypt integrity check");
        assert_eq!(decrypted_len as u64, fixture.size_bytes);

        // 3. Delete single item cleanly
        off.delete_item(fixture.item_id).expect("delete demo item");
        assert_eq!(off.counts.playable, 0);

        // 4. Re-create then wipe all via confirmed destructive action
        off.queue_synthetic_fixture(fixture, true)
            .expect("re-create fixture");
        assert_eq!(off.counts.playable, 1);
        off.execute_confirmed_destructive(PendingDestructiveAction::ClearAllOfflineDownloads);
        assert_eq!(off.counts.playable, 0);
        assert!(off
            .status_banner
            .as_deref()
            .is_some_and(|s| s.contains(VERBATIM_LOCAL_FILES_SAFE_COPY)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edition_isolation_and_verbatim_blocked_provider_copy() {
        let notices = edition_blocked_provider_notices();
        let joined_services = notices
            .iter()
            .map(|(s, _)| *s)
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();

        for (_, copy) in &notices {
            assert_eq!(*copy, VERBATIM_BLOCKED_PROVIDER_COPY);
        }

        #[cfg(feature = "edition-core")]
        {
            assert_eq!(ActiveEdition::current(), ActiveEdition::Core);
            assert!(notices.is_empty());
            assert!(!joined_services.contains("spotify"));
            assert!(!joined_services.contains("youtube"));
        }

        #[cfg(feature = "edition-youtube-proposal")]
        {
            assert_eq!(ActiveEdition::current(), ActiveEdition::YouTubeProposal);
            assert_eq!(notices.len(), 1);
            assert!(joined_services.contains("youtube"));
            assert!(!joined_services.contains("spotify"));
        }

        #[cfg(feature = "spotify-standalone")]
        {
            assert_eq!(ActiveEdition::current(), ActiveEdition::SpotifyProposal);
            assert_eq!(notices.len(), 1);
            assert!(joined_services.contains("spotify"));
            assert!(!joined_services.contains("youtube"));
        }

        #[cfg(feature = "multi-service")]
        {
            assert_eq!(ActiveEdition::current(), ActiveEdition::MultiGated);
            assert_eq!(notices.len(), 2);
            assert!(joined_services.contains("spotify"));
            assert!(joined_services.contains("youtube"));
        }
    }

    #[test]
    fn music_power_battery_guard_and_extreme_warning_metadata() {
        let phone_battery = SystemCapabilities::new(8_192, 4_096, 8, PowerSource::Battery)
            .with_battery_percent(85);
        let low_battery = SystemCapabilities::new(8_192, 4_096, 8, PowerSource::Battery)
            .with_battery_percent(20);
        let phone_1gib = SystemCapabilities::simulated_1gib_device(PowerSource::Battery);

        // Automatic MUST NEVER select ExtremePerformance on battery
        let res_bat = PerformanceProfile::Automatic.resolve(&phone_battery);
        assert_ne!(res_bat.effective, PerformanceProfile::ExtremePerformance);
        assert!(res_bat.battery_guard_applied);

        // Low battery & 1 GiB devices automatically step down to Eco
        assert_eq!(
            PerformanceProfile::Automatic.resolve(&low_battery).effective,
            PerformanceProfile::Eco
        );
        let budget_1gib = ResourceBudget::compute(PerformanceProfile::Automatic, &phone_1gib);
        assert_eq!(budget_1gib.effective_profile, PerformanceProfile::Eco);
        assert_eq!(budget_1gib.artwork_gpu_cache_mib, 8);

        // ExtremePerformance carries explicit battery & thermal warning metadata
        let warn = PerformanceProfile::ExtremePerformance
            .warning()
            .expect("ExtremePerformance warning");
        assert!(!warn.allowed_for_automatic_on_battery);
        assert!(warn.requires_explicit_opt_in);
    }
}
