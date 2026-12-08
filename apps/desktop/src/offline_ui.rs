//! ZeroLog Swiss Console (Concept A) — Native Downloads Workspace & Active Status Pill.
//!
//! Honors `docs/offline/COUNCIL.md` (Option 2 Selected Architecture) invariants:
//! - Strictly lazily allocated (`Option<Box<OfflineUiState>> = None` at boot -> 0 ms delta,
//!   0 background polling threads, 0 Hz idle).
//! - Mounts directly inside `CentralPanel` (zero modal scrim) with `ScrollArea::show_rows`
//!   virtualization ready for 100,000+ manifest entries (`< 1 ms` CPU per frame).
//! - All 8 Council-mandated sections: `Available Offline`, `Queued`, `Downloading`, `Paused`,
//!   `Failed`, `Expired`, `Storage Management`, `Settings`.
//! - Responsive `224 dp` left Downloads Rail collapsing automatically into a wrapping
//!   segmented top bar below `1,080 dp` logical width (`1024x600`, `200%` scale, zero 2D overflow).
//! - WCAG 2.2 SC 1.4.11 (`>= 3.0:1` interactive borders in standard Dark/Light) and
//!   High-Contrast (`>= 7.0:1` borders & status inks) verified by automated contrast unit tests.
//! - Non-color-only origin badges (distinct geometric vector icon + explicit text + AccessKit
//!   description) for `Streaming`, `Local File`, `Synthetic Demo (Simulated Licence)`,
//!   `Available Offline`, and `Approval Required`.
//! - Compile-time edition isolation: ZERO Spotify/YouTube strings compiled in `edition-core`,
//!   ZERO Spotify strings in `edition-youtube-proposal`, ZERO YouTube strings in
//!   `edition-spotify-proposal`.
//! - Verbatim non-actionable blocked-provider copy and explicit destructive confirmation modal
//!   reassuring `"Your local music files on disk will not be affected."` with `Cancel` focused.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Id, Order, Pos2, Rect, ScrollArea,
    Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, WidgetType,
};
#[cfg(feature = "os-keyring")]
use music_offline::{KeyStoreSecurityLevel, VaultKey};
#[cfg(any(
    feature = "edition-spotify-proposal",
    feature = "edition-youtube-proposal",
    feature = "edition-multi-gated"
))]
use music_offline::OfflineCapability;
#[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
use music_offline::SpotifyApprovedOfflineAdapter;
#[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
use music_offline::YouTubeApprovedPartnerAdapter;
use music_offline::{
    ActiveEdition, CapabilityPolicy, CoordinatorConfig, DiskSpaceProbe, EncryptedVault,
    InMemoryTestKeyStore, KeyScope, ManifestEntry, OfflineCoordinator, OfflineError,
    OfflineItemState, OfflinePowerPolicy, OfflineProvider, OfflineTransferConstraints,
    StorageBudgetConfig, SyntheticFixtureProvider, SyntheticTrackSpec, SystemDiskSpaceProbe,
    VaultKeyStore, VaultRuntimeMode, DEFAULT_CHUNK_SIZE, VAULT_NO_EXPORT_MARKER,
};
use music_power::PerformanceProfile;

use crate::app::NativeMusicPlayerApp;
use crate::theme::{
    blend_color, font_bold, font_medium, font_mono, font_mono_medium, font_regular, font_semibold,
    LookPalette,
};
use crate::widgets::{paint_focus_ring, paint_icon, paint_single_line_ellipsis, vspace, Icon};

/// Logical viewport width below which the `224 dp` Downloads section rail collapses
/// into a single-column wrapping segmented top bar (`1024x600 @ 100%`, `1920x1080 @ 200%`).
pub const DOWNLOADS_RAIL_BREAKPOINT: f32 = 1_080.0;

/// Width of the wide-desktop Downloads left section rail (`COUNCIL.md §3.1`).
pub const DOWNLOADS_RAIL_WIDTH: f32 = 224.0;

/// Content width below which download list rows stack into crisp 2-line cards for `200%` zoom.
pub const DOWNLOADS_ROW_STACK_BREAKPOINT: f32 = 660.0;

/// Verbatim Council-mandated non-actionable copy for blocked commercial providers.
pub const VERBATIM_BLOCKED_PROVIDER_COPY: &str =
    "Provider approval required — offline downloads are not available for this service in this edition.";

/// Verbatim Council-mandated reassurance shown in destructive vault confirmation modals.
pub const VERBATIM_LOCAL_FILES_SAFE_COPY: &str =
    "Your local music files on disk will not be affected.";

/// Verbatim Council-mandated banner heading for the owner-test synthetic fixture panel.
pub const SYNTHETIC_DEMO_PANEL_LABEL: &str =
    "Synthetic Demo — Simulated Licence (Owner Test Only; No Commercial Audio)";

/// Canonical provider/account scope used strictly for local owner-test synthetic fixtures.
pub const SYNTHETIC_DEMO_PROVIDER_ID: &str = "synthetic-demo";
pub const SYNTHETIC_DEMO_ACCOUNT_ID: &str = "owner-demo-local";

/// Storage budget presets (in MiB; zero artificial track-count caps!).
const STORAGE_BUDGET_PRESETS_MIB: &[u64] = &[256, 512, 1_024, 2_048, 4_096, 8_192, 16_384, 32_768];

/// Eight Council-mandated sections of the Native Downloads workspace.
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
            Self::AvailableOffline => "Available Offline",
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Paused => "Paused",
            Self::Failed => "Failed",
            Self::Expired => "Expired",
            Self::StorageManagement => "Storage Management",
            Self::Settings => "Settings",
        }
    }

    pub const fn compact_label(self) -> &'static str {
        match self {
            Self::AvailableOffline => "Available",
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Paused => "Paused",
            Self::Failed => "Failed",
            Self::Expired => "Expired",
            Self::StorageManagement => "Storage",
            Self::Settings => "Settings",
        }
    }
}

/// Filter chips for the `Available Offline` section.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AvailableFilter {
    All,
    LocalFiles,
    SyntheticDemo,
}

impl AvailableFilter {
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::LocalFiles => "Local Files",
            Self::SyntheticDemo => "Synthetic Demo",
        }
    }
}

/// Non-color-only content origin taxonomy (`COUNCIL.md §4`).
#[allow(dead_code)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ContentOrigin {
    Streaming,
    LocalFile,
    SyntheticDemo,
    AvailableOffline,
    ApprovalRequired,
}

impl ContentOrigin {
    pub const fn badge_text(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming",
            Self::LocalFile => "Local File",
            Self::SyntheticDemo => "Synthetic Demo (Simulated Licence)",
            Self::AvailableOffline => "Available Offline",
            Self::ApprovalRequired => "Approval Required",
        }
    }

    pub const fn short_badge_text(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming",
            Self::LocalFile => "Local File",
            Self::SyntheticDemo => "Synthetic Demo",
            Self::AvailableOffline => "Available Offline",
            Self::ApprovalRequired => "Approval Required",
        }
    }

    pub const fn accessible_description(self) -> &'static str {
        match self {
            Self::Streaming => "Streaming — requires internet connection",
            Self::LocalFile => "Local file on this device — always playable offline",
            Self::SyntheticDemo => {
                "Synthetic demo fixture with simulated licence — not a live provider download"
            }
            Self::AvailableOffline => "Available offline — verified licence",
            Self::ApprovalRequired => VERBATIM_BLOCKED_PROVIDER_COPY,
        }
    }
}

/// Destructive action awaiting explicit confirmation in the `Order::Foreground` modal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingDestructiveAction {
    ClearOfflineVault,
    RemoveAllExpired,
    CancelAllQueued,
    RemoveSingleItem {
        item_id: String,
        title: String,
        bytes: u64,
    },
}

/// WCAG 2.2 SC 1.4.11 (`>= 3.0:1` standard) & High-Contrast (`>= 7.0:1`) colors for Downloads.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OfflineContrastTokens {
    pub interactive_border: Color32,
    pub interactive_border_strong: Color32,
    pub success_ink: Color32,
    pub warning_ink: Color32,
    pub danger_ink: Color32,
    pub demo_ink: Color32,
    pub streaming_ink: Color32,
    pub badge_surface: Color32,
}

/// Computes SC 1.4.11 (`>= 3.0:1`) and HC (`>= 7.0:1`) tokens derived from `LookPalette`.
#[must_use]
pub fn contrast_tokens_for(p: LookPalette) -> OfflineContrastTokens {
    match (p.is_light, p.high_contrast) {
        // Standard Dark (`surface_1 #15181F`, `surface_2 #1C2029`)
        (false, false) => OfflineContrastTokens {
            interactive_border: Color32::from_rgb(0x66, 0x73, 0x8A),
            interactive_border_strong: Color32::from_rgb(0x88, 0x98, 0xB4),
            success_ink: Color32::from_rgb(0x4A, 0xDF, 0xC2),
            warning_ink: Color32::from_rgb(0xF5, 0xC4, 0x69),
            danger_ink: Color32::from_rgb(0xFF, 0x85, 0x85),
            demo_ink: Color32::from_rgb(0xF2, 0xB8, 0x5C),
            streaming_ink: Color32::from_rgb(0xB8, 0xC0, 0xCC),
            badge_surface: p.surface_2,
        },
        // High-Contrast Dark (`surface_1 #0E1117`, `surface_2 #181E29`) -> >= 7.0:1
        (false, true) => OfflineContrastTokens {
            interactive_border: Color32::from_rgb(0xB4, 0xC4, 0xE0),
            interactive_border_strong: Color32::WHITE,
            success_ink: Color32::from_rgb(0x70, 0xF5, 0xD8),
            warning_ink: Color32::from_rgb(0xFF, 0xDC, 0x85),
            danger_ink: Color32::from_rgb(0xFF, 0xA8, 0xA8),
            demo_ink: Color32::from_rgb(0xFF, 0xD4, 0x78),
            streaming_ink: Color32::from_rgb(0xE8, 0xEE, 0xF7),
            badge_surface: p.surface_2,
        },
        // Standard Light (`surface_1 #FFFFFF`, `surface_2 #EBEEF3`) -> >= 3.0:1 borders, >= 4.5:1 text
        (true, false) => OfflineContrastTokens {
            interactive_border: Color32::from_rgb(0x5E, 0x68, 0x77),
            interactive_border_strong: Color32::from_rgb(0x3B, 0x45, 0x56),
            success_ink: Color32::from_rgb(0x0A, 0x6A, 0x58),
            warning_ink: Color32::from_rgb(0x82, 0x46, 0x00),
            danger_ink: Color32::from_rgb(0xA8, 0x16, 0x16),
            demo_ink: Color32::from_rgb(0x7E, 0x45, 0x00),
            streaming_ink: Color32::from_rgb(0x3C, 0x46, 0x56),
            badge_surface: p.surface_2,
        },
        // High-Contrast Light (`surface_1 #FFFFFF`, `surface_2 #E2E7F0`) -> >= 7.0:1 borders & inks
        (true, true) => OfflineContrastTokens {
            interactive_border: Color32::from_rgb(0x1C, 0x23, 0x30),
            interactive_border_strong: Color32::BLACK,
            success_ink: Color32::from_rgb(0x04, 0x4C, 0x3E),
            warning_ink: Color32::from_rgb(0x5E, 0x31, 0x00),
            danger_ink: Color32::from_rgb(0x7C, 0x0B, 0x0B),
            demo_ink: Color32::from_rgb(0x5A, 0x2E, 0x00),
            streaming_ink: Color32::from_rgb(0x14, 0x1A, 0x24),
            badge_surface: p.surface_2,
        },
    }
}

/// Optional real OS keyring vault key store backed by `keyring` under the dedicated
/// `VAULT_KEYRING_SERVICE` namespace (strictly separate from OAuth provider tokens).
#[cfg(feature = "os-keyring")]
#[allow(dead_code)]
pub struct DesktopOsKeyringVaultKeyStore;

#[cfg(feature = "os-keyring")]
#[allow(dead_code)]
impl DesktopOsKeyringVaultKeyStore {
    #[allow(dead_code)]
    pub const fn new() -> Self {
        Self
    }

    fn encode_hex(bytes: &[u8; 32]) -> String {
        const LUT: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(64);
        for &b in bytes {
            out.push(LUT[(b >> 4) as usize] as char);
            out.push(LUT[(b & 0x0f) as usize] as char);
        }
        out
    }

    fn decode_hex(raw: &str) -> Result<[u8; 32], OfflineError> {
        let trimmed = raw.trim();
        if trimmed.len() != 64 {
            return Err(OfflineError::KeyStoreError {
                message: "stored vault key had unexpected length".to_owned(),
            });
        }
        let mut out = [0u8; 32];
        let bytes = trimmed.as_bytes();
        for (i, slot) in out.iter_mut().enumerate() {
            let hi = hex_nibble(bytes[i * 2]).ok_or_else(|| OfflineError::KeyStoreError {
                message: "stored vault key contained invalid hex nibble".to_owned(),
            })?;
            let lo = hex_nibble(bytes[i * 2 + 1]).ok_or_else(|| OfflineError::KeyStoreError {
                message: "stored vault key contained invalid hex nibble".to_owned(),
            })?;
            *slot = (hi << 4) | lo;
        }
        Ok(out)
    }
}

#[cfg(feature = "os-keyring")]
#[allow(dead_code)]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(feature = "os-keyring")]
impl VaultKeyStore for DesktopOsKeyringVaultKeyStore {
    fn security_level(&self) -> KeyStoreSecurityLevel {
        KeyStoreSecurityLevel::HardwareBackedOsKeyring
    }

    fn store_kind(&self) -> &'static str {
        "os-keyring-offline-vault"
    }

    fn get_or_create_key(&self, scope: &KeyScope) -> Result<VaultKey, OfflineError> {
        if let Some(existing) = self.load_key(scope)? {
            return Ok(existing);
        }
        let entry = keyring::Entry::new(
            music_offline::VAULT_KEYRING_SERVICE,
            &scope.keyring_account_label(),
        )
        .map_err(|e| OfflineError::KeyStoreError {
            message: format!("keyring entry init failed: {e}"),
        })?;
        // Generate a fresh 256-bit key directly via OS CSPRNG.
        use rand::RngCore;
        let mut raw = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut raw);
        let encoded = Self::encode_hex(&raw);
        entry
            .set_password(&encoded)
            .map_err(|e| OfflineError::KeyStoreError {
                message: format!("keyring store failed: {e}"),
            })?;
        Ok(VaultKey::from_bytes(raw))
    }

    fn load_key(&self, scope: &KeyScope) -> Result<Option<VaultKey>, OfflineError> {
        let entry = keyring::Entry::new(
            music_offline::VAULT_KEYRING_SERVICE,
            &scope.keyring_account_label(),
        )
        .map_err(|e| OfflineError::KeyStoreError {
            message: format!("keyring entry init failed: {e}"),
        })?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(VaultKey::from_bytes(Self::decode_hex(&secret)?))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(OfflineError::KeyStoreError {
                message: format!("keyring load failed: {e}"),
            }),
        }
    }

    fn delete_key(&self, scope: &KeyScope) -> Result<(), OfflineError> {
        let entry = keyring::Entry::new(
            music_offline::VAULT_KEYRING_SERVICE,
            &scope.keyring_account_label(),
        )
        .map_err(|e| OfflineError::KeyStoreError {
            message: format!("keyring entry init failed: {e}"),
        })?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(OfflineError::KeyStoreError {
                message: format!("keyring delete failed: {e}"),
            }),
        }
    }
}

/// Built-in deterministic owner-test synthetic fixture catalog entry.
#[derive(Clone, Debug)]
pub struct SyntheticCatalogFixture {
    pub item_id: &'static str,
    pub title: &'static str,
    pub artist: &'static str,
    pub format_label: &'static str,
    pub size_bytes: u64,
    pub audio_seed: u64,
    pub licence_ttl_secs: i64,
}

const SYNTHETIC_DEMO_CATALOG: &[SyntheticCatalogFixture] = &[
    SyntheticCatalogFixture {
        item_id: "syn-fixture-alpine-48k",
        title: "Alpine Harmonic Sweep (48 kHz Synthetic Fixture)",
        artist: "ZeroLog Synthetic Lab",
        format_label: "Synthetic PCM · 256 KiB",
        size_bytes: 256 * 1024,
        audio_seed: 0x5A4C_4F46_0001,
        licence_ttl_secs: 7 * 24 * 3600,
    },
    SyntheticCatalogFixture {
        item_id: "syn-fixture-nocturne-48k",
        title: "Helvetia Pulse Chirp (48 kHz Synthetic Fixture)",
        artist: "ZeroLog Synthetic Lab",
        format_label: "Synthetic PCM · 512 KiB",
        size_bytes: 512 * 1024,
        audio_seed: 0x5A4C_4F46_0002,
        licence_ttl_secs: 7 * 24 * 3600,
    },
    SyntheticCatalogFixture {
        item_id: "syn-fixture-glacier-48k",
        title: "Glacier Spectral Study (48 kHz Synthetic Fixture)",
        artist: "ZeroLog Synthetic Lab",
        format_label: "Synthetic PCM · 1.0 MiB",
        size_bytes: 1024 * 1024,
        audio_seed: 0x5A4C_4F46_0003,
        licence_ttl_secs: 7 * 24 * 3600,
    },
    SyntheticCatalogFixture {
        item_id: "syn-fixture-summit-48k",
        title: "Summit Endurance Fixture (48 kHz Synthetic Fixture)",
        artist: "ZeroLog Synthetic Lab",
        format_label: "Synthetic PCM · 2.0 MiB",
        size_bytes: 2 * 1024 * 1024,
        audio_seed: 0x5A4C_4F46_0004,
        licence_ttl_secs: 7 * 24 * 3600,
    },
];

/// Represents an in-flight chunked demo transfer so users can observe active `Downloading`
/// progress, top-strip status pill, Pause, Resume, and Cancel without background polling threads.
#[derive(Clone, Debug)]
struct ActiveDemoTransfer {
    item_id: String,
    title: String,
    total_bytes: u64,
    bytes_transferred: u64,
    percent: u8,
    last_announced_milestone: u8,
    last_step_at: Instant,
}

/// Cached per-section counts updated strictly on manifest mutations (O(1) read during paint!).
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

/// Strictly lazy-initialized state for the Native Downloads Swiss Console workspace.
///
/// Allocated ONLY when the user opens `Downloads` (`app.offline_ui: Option<Box<OfflineUiState>> = None`
/// at startup -> 0 ms startup delta, 0 idle wakeups, 0 idle polling threads).
pub struct OfflineUiState {
    pub active_section: OfflineSection,
    pub available_filter: AvailableFilter,
    pub search_query: String,
    pub offline_mode_enabled: bool,
    pub constraints: OfflineTransferConstraints,
    pub storage_budget_mib: u64,
    pub simulated_clock_offset_secs: i64,
    pub selected_row_index: Option<usize>,

    // Real `music-offline` engine (strictly scoped to local/synthetic demo fixtures)
    vault_root_dir: PathBuf,
    vault: Arc<EncryptedVault>,
    coordinator: Arc<OfflineCoordinator>,
    demo_provider: Arc<SyntheticFixtureProvider>,
    key_store_label: &'static str,

    // Bounded in-flight demo transfer state (0 Hz idle when empty!)
    active_transfers: Vec<ActiveDemoTransfer>,

    // Paged UI cache (never clones 100k rows per frame!)
    pub counts: OfflineSectionCounts,
    cached_page_section: Option<OfflineSection>,
    cached_page_query: String,
    cached_page_offset: usize,
    cached_page_items: Vec<ManifestEntry>,
    cached_page_total: usize,
    cached_free_disk_bytes: u64,
    cache_dirty: bool,

    // Confirmation modal + focus restoration
    pub pending_destructive: Option<PendingDestructiveAction>,
    destructive_focus_initialized: bool,

    // Status, recoverable error, vault inspection, and coalesced AccessKit live announcement
    pub status_banner: Option<String>,
    pub error_banner: Option<(String, String)>,
    pub inspected_vault_report: Option<String>,
    pub last_sr_announcement: Option<String>,
    last_sr_announced_at: Option<Instant>,
}

impl OfflineUiState {
    /// Lazily constructs the Native Downloads workspace rooted inside `data_dir`.
    ///
    /// Spawns ZERO background threads and makes ZERO network calls.
    pub fn new(data_dir: &Path, profile: PerformanceProfile) -> Self {
        let now_utc = unix_now_utc();
        let vault_root_dir = data_dir.join("offline_runtime");
        let edition = ActiveEdition::current();

        // Owner-test Synthetic Fixture Demo uses ephemeral in-memory key store (`TestFixture` mode)
        // so zero plaintext keys are ever written to disk even on headless systems without D-Bus.
        let key_store: Arc<dyn VaultKeyStore> = Arc::new(InMemoryTestKeyStore::new());
        let key_store_label = "Ephemeral RAM Key Store (Synthetic Demo Mode — Zero Disk Key Files)";

        let vault = Arc::new(
            EncryptedVault::new(
                &vault_root_dir,
                edition,
                key_store,
                DEFAULT_CHUNK_SIZE,
                VaultRuntimeMode::TestFixture,
            )
            .unwrap_or_else(|_| {
                let fallback_dir = std::env::temp_dir().join("zerolog-offline-fallback");
                EncryptedVault::new(
                    fallback_dir,
                    edition,
                    Arc::new(InMemoryTestKeyStore::new()),
                    DEFAULT_CHUNK_SIZE,
                    VaultRuntimeMode::TestFixture,
                )
                .expect("fallback test fixture vault")
            }),
        );

        let constraints = OfflineTransferConstraints::default();
        let cfg = CoordinatorConfig {
            power_profile: profile,
            constraints: constraints.clone(),
            storage_budget: StorageBudgetConfig::default(),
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

        // Run crash recovery on lazy open to ensure zero leftover `.zlof.part` residue.
        let _ = coordinator.recover_account(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            now_utc,
        );

        let mut state = Self {
            active_section: OfflineSection::AvailableOffline,
            available_filter: AvailableFilter::All,
            search_query: String::new(),
            offline_mode_enabled: false,
            constraints,
            storage_budget_mib: StorageBudgetConfig::default().max_vault_bytes / (1024 * 1024),
            simulated_clock_offset_secs: 0,
            selected_row_index: None,
            vault_root_dir,
            vault,
            coordinator,
            demo_provider,
            key_store_label,
            active_transfers: Vec::new(),
            counts: OfflineSectionCounts::default(),
            cached_page_section: None,
            cached_page_query: String::new(),
            cached_page_offset: 0,
            cached_page_items: Vec::new(),
            cached_page_total: 0,
            cached_free_disk_bytes: free_disk,
            cache_dirty: true,
            pending_destructive: None,
            destructive_focus_initialized: false,
            status_banner: None,
            error_banner: None,
            inspected_vault_report: None,
            last_sr_announcement: None,
            last_sr_announced_at: None,
        };
        state.refresh_counts_and_disk();
        state
    }

    /// Current effective UTC timestamp including any owner-test simulated clock offset.
    #[must_use]
    pub fn effective_now_utc(&self) -> i64 {
        unix_now_utc().saturating_add(self.simulated_clock_offset_secs)
    }

    /// Number of items actively downloading right now (`0` -> `0 Hz` idle!).
    #[must_use]
    pub fn active_downloading_count(&self) -> usize {
        self.active_transfers.len()
    }

    /// Aggregate percentage (`0..=100`) across active downloading items, if any.
    #[must_use]
    pub fn active_downloading_percent(&self) -> u8 {
        if self.active_transfers.is_empty() {
            return 0;
        }
        let sum: u32 = self
            .active_transfers
            .iter()
            .map(|t| u32::from(t.percent))
            .sum();
        (sum / self.active_transfers.len() as u32).min(100) as u8
    }

    /// Returns the vault root directory (`<data_dir>/offline_runtime/offline-vault`).
    #[must_use]
    #[allow(dead_code)]
    pub fn vault_dir(&self) -> &Path {
        self.vault.vault_dir()
    }

    /// Returns the outer offline runtime root directory (`<data_dir>/offline_runtime`).
    #[must_use]
    #[allow(dead_code)]
    pub fn vault_root_dir(&self) -> &Path {
        &self.vault_root_dir
    }

    /// Synchronizes active `music-power` profile and constraints into `OfflineCoordinator`.
    pub fn sync_power_profile(
        &mut self,
        profile: PerformanceProfile,
        caps: music_power::SystemCapabilities,
    ) {
        self.constraints.offline_mode_enabled = self.offline_mode_enabled;
        self.coordinator
            .update_power_and_constraints(profile, caps, self.constraints.clone());
    }

    /// Returns the live derived `OfflinePowerPolicy` from `music-power`.
    #[must_use]
    pub fn power_policy(&self) -> OfflinePowerPolicy {
        self.coordinator.power_policy()
    }

    /// Toggles Offline Mode truthfully without bypassing licence checks or spoofing connectivity.
    pub fn set_offline_mode(&mut self, enabled: bool) {
        if self.offline_mode_enabled == enabled {
            return;
        }
        self.offline_mode_enabled = enabled;
        self.constraints.offline_mode_enabled = enabled;
        let policy = self.coordinator.power_policy();
        let caps = music_power::SystemCapabilities::detect();
        self.coordinator.update_power_and_constraints(
            policy.effective_profile,
            caps,
            self.constraints.clone(),
        );
        if enabled && !self.active_transfers.is_empty() {
            let now = self.effective_now_utc();
            let active_ids: Vec<String> = self
                .active_transfers
                .iter()
                .map(|t| t.item_id.clone())
                .collect();
            self.active_transfers.clear();
            for id in active_ids {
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
        self.announce_sr(
            if enabled {
                "Offline Mode enabled. Local files and verified non-expired offline items remain playable; licence checks remain enforced."
            } else {
                "Offline Mode disabled."
            },
            true,
        );
    }

    /// Updates user-configurable storage budget in MiB (zero artificial track-count caps!).
    pub fn set_storage_budget_mib(&mut self, mib: u64) {
        let clamped = mib.clamp(64, 1_048_576);
        self.storage_budget_mib = clamped;
        let cfg = StorageBudgetConfig {
            max_vault_bytes: clamped.saturating_mul(1024 * 1024),
            ..Default::default()
        };
        self.coordinator.update_storage_budget(cfg);
    }

    /// Steps active synthetic demo downloads in bounded increments (called strictly while
    /// `active_downloading_count() > 0`, collapsing immediately to `0 Hz` idle when done!).
    pub fn tick_active_transfers(&mut self) -> bool {
        if self.active_transfers.is_empty() {
            return false;
        }
        let policy = self.coordinator.power_policy();
        if !policy.transfers_allowed {
            let reason = policy
                .block_reason
                .unwrap_or_else(|| "Paused by power/network constraint.".to_owned());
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
        let mut milestone_announcement: Option<String> = None;

        for transfer in self.active_transfers.iter_mut().take(max_parallel) {
            if now_inst.duration_since(transfer.last_step_at).as_millis() < 90 {
                continue;
            }
            transfer.last_step_at = now_inst;
            let step = (transfer.total_bytes / 6).max(64 * 1024);
            transfer.bytes_transferred = transfer
                .bytes_transferred
                .saturating_add(step)
                .min(transfer.total_bytes);
            let pct = ((transfer.bytes_transferred.saturating_mul(100))
                / transfer.total_bytes.max(1))
            .min(100) as u8;
            transfer.percent = pct;

            // Coalesced AccessKit milestone announcement strictly at 25% / 50% / 75%
            let milestone = (pct / 25) * 25;
            if (25..100).contains(&milestone) && milestone > transfer.last_announced_milestone {
                transfer.last_announced_milestone = milestone;
                milestone_announcement = Some(format!(
                    "Downloading {} — {}% complete",
                    transfer.title, milestone
                ));
            }

            if transfer.bytes_transferred >= transfer.total_bytes {
                completed_ids.push(transfer.item_id.clone());
            }
        }

        if let Some(msg) = milestone_announcement {
            self.announce_sr(&msg, false);
        }

        if !completed_ids.is_empty() {
            self.active_transfers
                .retain(|t| !completed_ids.contains(&t.item_id));
            self.complete_synthetic_downloads_now();
        }

        !self.active_transfers.is_empty()
    }

    /// Enqueues a synthetic owner-test fixture via `OfflineCoordinator::enqueue`.
    pub fn queue_synthetic_fixture(
        &mut self,
        fixture: &SyntheticCatalogFixture,
        start_immediately: bool,
    ) {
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
                if start_immediately {
                    self.active_transfers.push(ActiveDemoTransfer {
                        item_id: fixture.item_id.to_owned(),
                        title: fixture.title.to_owned(),
                        total_bytes: fixture.size_bytes,
                        bytes_transferred: 0,
                        percent: 0,
                        last_announced_milestone: 0,
                        last_step_at: Instant::now(),
                    });
                    self.active_section = OfflineSection::Downloading;
                    self.status_banner = Some(format!(
                        "Started encrypted ZLOF download for synthetic fixture `{}`.",
                        fixture.title
                    ));
                    self.announce_sr(
                        &format!("Queued and downloading synthetic fixture {}", fixture.title),
                        true,
                    );
                } else {
                    self.status_banner = Some(format!(
                        "Queued synthetic fixture `{}` (ready to process into AES-256-GCM .zlof vault).",
                        fixture.title
                    ));
                    self.announce_sr("Queued 1 synthetic demo item for offline download", true);
                }
                self.cache_dirty = true;
                self.refresh_counts_and_disk();
            }
            Err(err) => {
                self.set_recoverable_error(&err);
            }
        }
    }

    /// Processes all queued synthetic jobs synchronously into encrypted `.zlof` containers
    /// and verifies every AES-256-GCM chunk tag (`Downloading -> Verified -> Playable`).
    pub fn complete_synthetic_downloads_now(&mut self) {
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);
        let coord = Arc::clone(&self.coordinator);
        let prov: Arc<dyn OfflineProvider> = Arc::clone(&self.demo_provider) as Arc<dyn OfflineProvider>;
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
            self.set_recoverable_error(&err);
        } else if ok_count > 0 {
            self.error_banner = None;
            self.status_banner = Some(format!(
                "Verified {ok_count} encrypted ZLOF v1 fixture(s) with AES-256-GCM chunk authentication — available offline."
            ));
            self.announce_sr("Download verified and available offline", true);
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Pauses a queued or actively downloading item.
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
                self.status_banner = Some(format!("Paused offline item `{item_id}` (User Paused)."));
                self.announce_sr("Download paused by user", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Resumes a paused item via `OfflineCoordinator::resume_job`.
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
                self.status_banner = Some(format!("Resumed `{item_id}` into download queue."));
                self.announce_sr("Download resumed", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Retries a failed item via `OfflineCoordinator::retry_job`.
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
                self.status_banner = Some(format!("Re-queued failed item `{item_id}` for retry."));
                self.announce_sr("Retrying failed download", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Cancels a queued or active download, cleaning up any `.zlof.part` residue atomically.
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
                self.status_banner =
                    Some(format!("Cancelled `{item_id}` and cleaned temporary vault files."));
                self.announce_sr("Download cancelled", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Verifies AES-256-GCM chunk authentication tags across the encrypted `.zlof` container
    /// and populates the vault inspection summary.
    pub fn verify_and_inspect_item(&mut self, item_id: &str) {
        let scope = match KeyScope::new(
            ActiveEdition::current(),
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
        ) {
            Ok(s) => s,
            Err(e) => {
                self.set_recoverable_error(&e);
                return;
            }
        };
        match self.vault.verify_object(&scope, item_id) {
            Ok(meta) => {
                let marker_ok = self.vault.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists();
                let overhead_pct = if meta.plaintext_len > 0 {
                    ((meta.encrypted_file_len.saturating_sub(meta.plaintext_len)) as f64
                        / meta.plaintext_len as f64)
                        * 100.0
                } else {
                    0.0
                };
                self.error_banner = None;
                self.inspected_vault_report = Some(format!(
                    "ZLOF v1 Verified OK · object={} · plaintext={} · encrypted={} (+{:.2}% AEAD framing) · chunks={} (<= 64 KiB) · no-export-marker={} · keystore={}",
                    meta.object_id,
                    format_bytes(meta.plaintext_len),
                    format_bytes(meta.encrypted_file_len),
                    overhead_pct,
                    meta.total_chunks,
                    if marker_ok { "present" } else { "missing" },
                    self.key_store_label,
                ));
                self.status_banner = Some(format!(
                    "Authenticated AES-256-GCM integrity verification passed for `{item_id}`."
                ));
            }
            Err(err) => self.set_recoverable_error(&err),
        }
    }

    /// Authorizes playback against the current simulated clock & entitlement state
    /// (NEVER bypasses licence checks even when Offline Mode is enabled!).
    pub fn test_authorize_playback(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        match self.coordinator.authorize_playback(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            item_id,
            now,
        ) {
            Ok(mut reader) => {
                use std::io::Read;
                let mut first_buf = [0u8; 4096];
                match reader.read(&mut first_buf) {
                    Ok(n) => {
                        self.error_banner = None;
                        self.status_banner = Some(format!(
                            "Playback authorized for `{item_id}` (Offline Mode: {}) — decrypted first {n} authenticated bytes from ZLOF v1 container.",
                            if self.offline_mode_enabled { "ON" } else { "OFF" }
                        ));
                    }
                    Err(e) => {
                        self.error_banner = Some((
                            format!("Corrupted offline container rejected: {e}"),
                            "Redownload or remove corrupted item.".to_owned(),
                        ));
                    }
                }
            }
            Err(err) => {
                self.set_recoverable_error(&err);
            }
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Advances simulated clock by `delta_secs` to test expiry (+8 days) or rollback (-1 day).
    pub fn adjust_simulated_clock(&mut self, delta_secs: i64) {
        self.simulated_clock_offset_secs =
            self.simulated_clock_offset_secs.saturating_add(delta_secs);
        let now = self.effective_now_utc();
        self.demo_provider.set_clock_utc(now);

        // Re-evaluate playable items against the new clock so expired items move cleanly to Expired.
        if let Ok(page) = self.coordinator.list_page(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            Some(OfflineItemState::Playable),
            0,
            256,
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
            "Simulated licence clock offset is now {:+.1} days (licence checks actively re-evaluated).",
            days
        ));
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Renews an expired/refresh-required synthetic fixture online (blocked when Offline Mode is ON!).
    pub fn renew_item(&mut self, item_id: &str) {
        if self.offline_mode_enabled {
            self.error_banner = Some((
                "Cannot renew offline licence while Offline Mode is enabled.".to_owned(),
                "Disable Offline Mode to reconnect and renew this simulated licence.".to_owned(),
            ));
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
                self.status_banner = Some(format!(
                    "Renewed simulated licence for `{item_id}` — item is Playable again."
                ));
                self.announce_sr("Offline licence renewed", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Revokes a synthetic fixture via `OfflineCoordinator::revoke_item` (immediately deletes `.zlof`).
    pub fn revoke_item(&mut self, item_id: &str) {
        let now = self.effective_now_utc();
        let coord = Arc::clone(&self.coordinator);
        let prov = Arc::clone(&self.demo_provider);
        let id = item_id.to_owned();
        let res = run_offline_future(async move {
            coord
                .revoke_item(prov.as_ref(), SYNTHETIC_DEMO_ACCOUNT_ID, &id, now)
                .await
        });
        match res {
            Ok(()) => {
                self.error_banner = None;
                self.status_banner = Some(format!(
                    "Revoked `{item_id}` and purged its encrypted .zlof container (local user files untouched)."
                ));
                self.announce_sr("Offline item revoked and container removed", true);
            }
            Err(err) => self.set_recoverable_error(&err),
        }
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Executes a confirmed destructive action after explicit modal confirmation.
    pub fn execute_confirmed_destructive(&mut self, action: PendingDestructiveAction) {
        let now = self.effective_now_utc();
        match action {
            PendingDestructiveAction::ClearOfflineVault => {
                self.active_transfers.clear();
                match self
                    .coordinator
                    .wipe_account(SYNTHETIC_DEMO_PROVIDER_ID, SYNTHETIC_DEMO_ACCOUNT_ID)
                {
                    Ok(()) => {
                        self.error_banner = None;
                        self.inspected_vault_report = None;
                        self.simulated_clock_offset_secs = 0;
                        self.status_banner = Some(
                            "Offline vault cleared (all encrypted .zlof objects & vault keys removed). Your local music files on disk were not affected."
                                .to_owned(),
                        );
                        self.announce_sr("Offline vault cleared", true);
                    }
                    Err(err) => self.set_recoverable_error(&err),
                }
            }
            PendingDestructiveAction::RemoveAllExpired => {
                let mut removed = 0usize;
                for st in [
                    OfflineItemState::Expired,
                    OfflineItemState::RefreshRequired,
                    OfflineItemState::Revoked,
                ] {
                    if let Ok(page) = self.coordinator.list_page(
                        SYNTHETIC_DEMO_PROVIDER_ID,
                        SYNTHETIC_DEMO_ACCOUNT_ID,
                        Some(st),
                        0,
                        500,
                    ) {
                        for entry in page.items {
                            if self
                                .coordinator
                                .remove_item(
                                    SYNTHETIC_DEMO_PROVIDER_ID,
                                    SYNTHETIC_DEMO_ACCOUNT_ID,
                                    &entry.item_id,
                                    now,
                                )
                                .is_ok()
                            {
                                removed += 1;
                            }
                        }
                    }
                }
                self.status_banner = Some(format!(
                    "Removed {removed} expired/revoked offline item(s). Your local music files on disk were not affected."
                ));
                self.announce_sr(&format!("Removed {removed} expired offline items"), true);
            }
            PendingDestructiveAction::CancelAllQueued => {
                let mut cancelled = 0usize;
                if let Ok(page) = self.coordinator.list_page(
                    SYNTHETIC_DEMO_PROVIDER_ID,
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    Some(OfflineItemState::Queued),
                    0,
                    500,
                ) {
                    for entry in page.items {
                        if self
                            .coordinator
                            .cancel_job(
                                SYNTHETIC_DEMO_PROVIDER_ID,
                                SYNTHETIC_DEMO_ACCOUNT_ID,
                                &entry.item_id,
                                now,
                            )
                            .is_ok()
                        {
                            cancelled += 1;
                        }
                    }
                }
                self.status_banner = Some(format!("Cancelled {cancelled} queued download(s)."));
                self.announce_sr("Cancelled all queued downloads", true);
            }
            PendingDestructiveAction::RemoveSingleItem { item_id, title, .. } => {
                match self.coordinator.remove_item(
                    SYNTHETIC_DEMO_PROVIDER_ID,
                    SYNTHETIC_DEMO_ACCOUNT_ID,
                    &item_id,
                    now,
                ) {
                    Ok(()) => {
                        self.error_banner = None;
                        self.status_banner = Some(format!(
                            "Removed `{title}` from offline vault. Your local music files on disk were not affected."
                        ));
                        // Deterministic focus retention: step to previous row if needed
                        if let Some(sel) = self.selected_row_index {
                            self.selected_row_index = Some(sel.saturating_sub(1));
                        }
                        self.announce_sr("Removed item from offline vault", true);
                    }
                    Err(err) => self.set_recoverable_error(&err),
                }
            }
        }
        self.pending_destructive = None;
        self.destructive_focus_initialized = false;
        self.cache_dirty = true;
        self.refresh_counts_and_disk();
    }

    /// Generates a secret-safe redacted diagnostic snapshot from `OfflineCoordinator`.
    pub fn inspect_vault_summary(&mut self) {
        let marker_ok = self.vault.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists();
        match self.coordinator.diagnostic_summary(
            SYNTHETIC_DEMO_PROVIDER_ID,
            SYNTHETIC_DEMO_ACCOUNT_ID,
            vec![format!(
                "no_export_marker={}",
                if marker_ok { "present" } else { "missing" }
            )],
        ) {
            Ok(diag) => {
                self.inspected_vault_report = Some(format!(
                    "Edition: {} · Provider: {} · Account Hash: {} · Power: {} (max {} jobs) · Vault Used: {} / {} · Key Store: {} · Export Guard: .zerolog-no-export {}",
                    diag.edition.display_name(),
                    diag.provider,
                    diag.account_scope_fingerprint,
                    diag.power_profile,
                    diag.max_concurrent_jobs,
                    format_bytes(diag.vault_bytes_used),
                    format_bytes(diag.storage_budget_bytes),
                    self.key_store_label,
                    if marker_ok { "ACTIVE" } else { "MISSING" },
                ));
            }
            Err(err) => self.set_recoverable_error(&err),
        }
    }

    fn set_recoverable_error(&mut self, err: &OfflineError) {
        let next_step = match err {
            OfflineError::StorageBudgetExceeded { .. } => {
                "Open Storage Management and increase your Storage Budget or remove old items."
            }
            OfflineError::DiskFull { .. } => {
                "Free disk space on this drive or remove unused offline items."
            }
            OfflineError::VaultCorrupted { .. } => {
                "Corrupted container rejected before playback — Retry Download or Remove Item."
            }
            OfflineError::ClockRollbackDetected { .. } => {
                "System clock rolled back — reconnect online (Offline Mode OFF) and Renew Licence."
            }
            OfflineError::EntitlementDenied { .. } => {
                "Playback denied by licence policy — Renew online (if eligible) or Remove Item."
            }
            OfflineError::ConstraintBlocked { .. } => {
                "Adjust Offline Mode, Wi-Fi-Only, or battery settings in Downloads -> Settings."
            }
            OfflineError::DuplicateJob { .. } => "This fixture is already queued or downloading.",
            _ => "Retry the action or inspect Storage Management.",
        };
        self.error_banner = Some((err.to_string(), next_step.to_owned()));
        self.announce_sr(&format!("Offline action failed: {err}"), true);
    }

    fn announce_sr(&mut self, text: &str, immediate: bool) {
        let now = Instant::now();
        if !immediate {
            if let Some(prev) = self.last_sr_announced_at {
                if now.duration_since(prev).as_secs() < 5 {
                    return;
                }
            }
        }
        self.last_sr_announcement = Some(text.to_owned());
        self.last_sr_announced_at = Some(now);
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
                playable: count_of(OfflineItemState::Playable) + count_of(OfflineItemState::Verified),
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

    fn ensure_section_page_loaded(&mut self, section: OfflineSection, offset: usize) {
        let query_norm = self.search_query.trim().to_ascii_lowercase();
        if !self.cache_dirty
            && self.cached_page_section == Some(section)
            && self.cached_page_query == query_norm
            && self.cached_page_offset == offset
        {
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
        let mut total = 0usize;
        for &st in states {
            if let Ok(page) = self.coordinator.list_page(
                SYNTHETIC_DEMO_PROVIDER_ID,
                SYNTHETIC_DEMO_ACCOUNT_ID,
                Some(st),
                offset,
                200,
            ) {
                total = total.saturating_add(page.total_matching);
                for entry in page.items {
                    if section == OfflineSection::Queued
                        && self
                            .active_transfers
                            .iter()
                            .any(|t| t.item_id == entry.item_id.as_ref())
                    {
                        total = total.saturating_sub(1);
                        continue;
                    }
                    if !query_norm.is_empty() {
                        let title_match = entry
                            .title_hint
                            .as_deref()
                            .is_some_and(|t| t.to_ascii_lowercase().contains(&query_norm));
                        let id_match = entry.item_id.to_ascii_lowercase().contains(&query_norm);
                        if !title_match && !id_match {
                            continue;
                        }
                    }
                    items.push(entry);
                }
            }
        }
        items.sort_by(|a, b| a.item_id.cmp(&b.item_id));
        if !query_norm.is_empty() {
            total = items.len();
        }
        self.cached_page_section = Some(section);
        self.cached_page_query = query_norm;
        self.cached_page_offset = offset;
        self.cached_page_items = items;
        self.cached_page_total = total;
        self.cache_dirty = false;
    }

    /// Returns the count badge for a section tab in O(1).
    #[must_use]
    pub fn count_for_section(&self, section: OfflineSection, local_track_count: usize) -> Option<usize> {
        match section {
            OfflineSection::AvailableOffline => Some(local_track_count + self.counts.playable),
            OfflineSection::Queued => Some(self.counts.queued),
            OfflineSection::Downloading => Some(self.counts.downloading),
            OfflineSection::Paused => Some(self.counts.paused),
            OfflineSection::Failed => Some(self.counts.failed),
            OfflineSection::Expired => Some(self.counts.expired),
            OfflineSection::StorageManagement | OfflineSection::Settings => None,
        }
    }
}

// ============================================================================
// Compact Top-Strip Active Downloads Pill (`0 dp` / hidden when Downloading == 0)
// ============================================================================

/// Renders the compact Swiss Console active-downloads status pill in the top utility bar.
///
/// Strictly returns `0.0` width and emits ZERO paint shapes when `Downloading == 0`
/// (or when `app.offline_ui` has not been lazily initialized yet), preserving `0 Hz` idle.
pub fn render_active_downloads_pill(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    right_edge_x: f32,
    cy: f32,
) -> f32 {
    let Some(off) = app.offline_ui.as_ref() else {
        return 0.0;
    };
    let active_count = off.active_downloading_count();
    if active_count == 0 {
        return 0.0;
    }
    let pct = off.active_downloading_percent();
    let ct = contrast_tokens_for(p);

    let label = format!("Downloading {active_count} · {pct}%");
    let pill_w = 166.0_f32;
    let pill_h = 28.0_f32;
    let rect = Rect::from_min_size(
        pos2(right_edge_x - pill_w, cy - pill_h * 0.5),
        vec2(pill_w, pill_h),
    );
    let resp = ui.interact(rect, Id::new("top_active_downloads_pill"), Sense::click());
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Button,
            true,
            format!("{label}. Activate to open Downloads."),
        )
    });

    let fill = if resp.hovered() {
        p.surface_3
    } else {
        blend_color(p.surface_2, p.accent, 0.14)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(14),
        fill,
        Stroke::new(1.5_f32, ct.interactive_border_strong),
        StrokeKind::Inside,
    );
    paint_download_glyph(
        ui.painter(),
        pos2(rect.left() + 15.0, rect.center().y),
        13.0,
        p.accent_text,
    );
    ui.painter().text(
        pos2(rect.left() + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        &label,
        font_mono_medium(11.5),
        p.text_primary,
    );
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, 14, p.focus_ring);
    }
    if resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Active offline downloads — click to jump to Downloads")
        .clicked()
    {
        app.open_downloads_section(OfflineSection::Downloading);
    }
    pill_w + 8.0
}

// ============================================================================
// Main Swiss Console `Downloads` Workspace Renderer (Direct `CentralPanel`)
// ============================================================================

/// Renders the dedicated Option 2 Swiss Console `Downloads` workspace directly inside `CentralPanel`.
pub fn render_downloads_workspace(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    ctx: &egui::Context,
    p: LookPalette,
    total_w: f32,
) {
    let ct = contrast_tokens_for(p);
    let screen_w = ctx.screen_rect().width();
    let use_left_rail = screen_w >= DOWNLOADS_RAIL_BREAKPOINT && total_w >= 860.0;
    let local_track_count = app.local_track_count();
    let active_profile = app.performance_profile;
    let sys_caps = app.system_capabilities.clone();
    let reduced_motion = app.effective_reduced_motion();

    // Ensure lazy state is initialized and synchronized with current `music-power` profile
    {
        let off = app.ensure_offline_ui();
        off.sync_power_profile(active_profile, sys_caps);
        off.tick_active_transfers();
    }

    // Collect actions requested inside sub-renders that mutate `app` (e.g., playing a local track or switching profile)
    let mut play_local_row: Option<usize> = None;
    let mut new_power_profile: Option<PerformanceProfile> = None;

    // 1. Workspace Header Bar + Explicit Offline Mode Switch
    render_downloads_header(app, ui, p, ct, total_w, local_track_count);

    vspace(ui, 8.0);

    // 2. Responsive Layout: Wide `224 dp` Left Rail OR Collapsible Wrapping Segmented Top Bar (< 1,080 dp)
    if use_left_rail {
        let avail = ui.available_rect_before_wrap();
        let rail_rect = Rect::from_min_max(
            pos2(avail.left() + 12.0, avail.top()),
            pos2(
                (avail.left() + 12.0 + DOWNLOADS_RAIL_WIDTH).min(avail.right() - 300.0),
                (avail.bottom() - 8.0).max(avail.top() + 120.0),
            ),
        );
        let main_rect = Rect::from_min_max(
            pos2(rail_rect.right() + 12.0, avail.top()),
            pos2((avail.right() - 12.0).max(rail_rect.right() + 160.0), rail_rect.bottom()),
        );

        ui.painter().rect(
            rail_rect,
            CornerRadius::same(8),
            p.surface_1,
            Stroke::new(1.0_f32, ct.interactive_border),
            StrokeKind::Inside,
        );
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rail_rect.shrink(6.0)), |ui| {
            render_downloads_rail(app, ui, p, ct, local_track_count);
        });

        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(main_rect), |ui| {
            let main_w = ui.available_width();
            render_active_section_body(
                app,
                ui,
                p,
                ct,
                main_w,
                local_track_count,
                reduced_motion,
                &mut play_local_row,
                &mut new_power_profile,
            );
        });
    } else {
        // Compact `< 1,080 dp` (1024x600 & 200% zoom): single-column wrapping segmented top bar -> ZERO 2D scroll!
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 4))
            .show(ui, |ui| {
                render_downloads_compact_tabs(app, ui, p, ct, local_track_count);
            });
        vspace(ui, 6.0);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 0))
            .show(ui, |ui| {
                let main_w = ui.available_width();
                render_active_section_body(
                    app,
                    ui,
                    p,
                    ct,
                    main_w,
                    local_track_count,
                    reduced_motion,
                    &mut play_local_row,
                    &mut new_power_profile,
                );
            });
    }

    // 3. Apply deferred app-level actions cleanly outside UI borrow scopes
    if let Some(row_idx) = play_local_row {
        if app.is_local_paged() {
            app.play_paged_local_row(row_idx, false);
        } else {
            let tracks = Arc::clone(&app.local_tracks);
            if row_idx < tracks.len() {
                app.play_from_arc(tracks, row_idx);
            }
        }
    }
    if let Some(prof) = new_power_profile {
        app.set_performance_profile(prof);
    }

    // 4. Destructive Confirmation Modal (`Order::Foreground`, Cancel focused by default)
    render_destructive_confirmation_modal(app, ctx, p, ct);
}

fn render_downloads_header(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    total_w: f32,
    local_track_count: usize,
) {
    let offline_on = app
        .offline_ui
        .as_ref()
        .is_some_and(|o| o.offline_mode_enabled);
    let compact_hdr = total_w < 740.0;

    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, ct.interactive_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(14, 10))
        .outer_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                paint_download_glyph(
                    ui.painter(),
                    pos2(ui.cursor().left() + 10.0, ui.cursor().top() + 12.0),
                    18.0,
                    p.accent_text,
                );
                ui.allocate_exact_size(vec2(26.0, 24.0), Sense::hover());
                ui.label(
                    egui::RichText::new("Downloads")
                        .font(font_bold(if compact_hdr { 17.0 } else { 20.0 }))
                        .color(p.text_primary),
                );
                ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());

                render_origin_badge(ui, p, ct, ContentOrigin::LocalFile, false);
                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                render_origin_badge(ui, p, ct, ContentOrigin::SyntheticDemo, compact_hdr);
                if !compact_hdr {
                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                    render_origin_badge(ui, p, ct, ContentOrigin::Streaming, false);
                }
                ui.allocate_exact_size(vec2(12.0, 1.0), Sense::hover());

                // Explicit Offline Mode Switch (accessible toggle with >= 3.0:1 / >= 7.0:1 border)
                let toggle_label = if offline_on {
                    "Offline Mode: ON"
                } else {
                    "Offline Mode: OFF"
                };
                if render_hc_toggle_button(
                    ui,
                    "downloads_offline_mode_switch",
                    toggle_label,
                    offline_on,
                    p,
                    ct,
                    "Toggle Offline Mode. Keeps playback local to Local Files and verified non-expired offline items without bypassing licence checks.",
                )
                .clicked()
                {
                    app.ensure_offline_ui().set_offline_mode(!offline_on);
                }
            });

            vspace(ui, 6.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!(
                        "Offline Mode keeps playback local to your Local Files ({local_track_count} indexed) and verified non-expired Synthetic Demo fixtures, and pauses optional network requests. It does not bypass required provider licence checks or simulate an internet connection."
                    ))
                    .font(font_regular(12.0))
                    .color(p.text_secondary),
                )
                .wrap(),
            );
        });
}

fn render_downloads_rail(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    local_track_count: usize,
) {
    let off = app.ensure_offline_ui();
    let w = ui.available_width();

    ScrollArea::vertical()
        .id_salt("downloads_rail_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new("SECTIONS")
                    .font(font_mono_medium(10.5))
                    .color(p.text_muted),
            );
            vspace(ui, 6.0);

            for &sec in OfflineSection::all() {
                if sec == OfflineSection::StorageManagement {
                    vspace(ui, 4.0);
                    let (div_r, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
                    ui.painter().rect_filled(div_r, CornerRadius::ZERO, p.divider);
                    vspace(ui, 6.0);
                }

                let active = off.active_section == sec;
                let count = off.count_for_section(sec, local_track_count);
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
                let a11y_label = match count {
                    Some(n) => format!("{}, {n} items", sec.label()),
                    None => sec.label().to_owned(),
                };
                resp.widget_info(|| {
                    WidgetInfo::selected(WidgetType::SelectableLabel, true, active, a11y_label.clone())
                });

                let fill = if active {
                    blend_color(p.surface_2, p.accent, 0.22)
                } else if resp.hovered() {
                    p.surface_2
                } else {
                    Color32::TRANSPARENT
                };
                let stroke = if active {
                    Stroke::new(1.5_f32, ct.interactive_border_strong)
                } else if resp.hovered() {
                    Stroke::new(1.0_f32, ct.interactive_border)
                } else {
                    Stroke::NONE
                };
                ui.painter().rect(
                    rect.shrink2(vec2(1.0, 1.5)),
                    CornerRadius::same(6),
                    fill,
                    stroke,
                    StrokeKind::Inside,
                );

                paint_single_line_ellipsis(
                    ui.painter(),
                    pos2(rect.left() + 10.0, rect.top() + 9.0),
                    (w - 58.0).max(60.0),
                    sec.label(),
                    if active {
                        font_semibold(13.0)
                    } else {
                        font_medium(13.0)
                    },
                    if active { p.text_primary } else { p.text_secondary },
                );

                if let Some(n) = count {
                    ui.painter().text(
                        pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        format!("{n}"),
                        font_mono_medium(11.5),
                        if active { p.accent_text } else { p.text_muted },
                    );
                }
                if resp.has_focus() {
                    paint_focus_ring(ui.painter(), rect.shrink2(vec2(1.0, 1.5)), 6, p.focus_ring);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    off.active_section = sec;
                    off.cache_dirty = true;
                }
            }

            vspace(ui, 14.0);
            let used = off.counts.vault_bytes_used;
            let budget = off.storage_budget_mib.saturating_mul(1024 * 1024).max(1);
            let pct = ((used as f64 / budget as f64) * 100.0).clamp(0.0, 100.0);

            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("STORAGE SNAPSHOT")
                            .font(font_mono_medium(10.0))
                            .color(p.text_muted),
                    );
                    vspace(ui, 6.0);
                    paint_static_progress_bar(ui, ui.available_width(), 8.0, (pct / 100.0) as f32, p, ct);
                    vspace(ui, 6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "{} / {}",
                            format_bytes(used),
                            format_bytes(budget)
                        ))
                        .font(font_mono_medium(11.5))
                        .color(p.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(format!(
                            "Free disk: {}",
                            format_bytes(off.cached_free_disk_bytes)
                        ))
                        .font(font_mono(10.5))
                        .color(p.text_secondary),
                    );
                });
        });
}

fn render_downloads_compact_tabs(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    local_track_count: usize,
) {
    let off = app.ensure_offline_ui();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for &sec in OfflineSection::all() {
            let active = off.active_section == sec;
            let lbl = match off.count_for_section(sec, local_track_count) {
                Some(n) => format!("{} ({n})", sec.compact_label()),
                None => sec.compact_label().to_owned(),
            };
            if render_hc_toggle_button(
                ui,
                &format!("dl_tab_{}", sec.compact_label()),
                &lbl,
                active,
                p,
                ct,
                sec.label(),
            )
            .clicked()
            {
                off.active_section = sec;
                off.cache_dirty = true;
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_active_section_body(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
    local_track_count: usize,
    reduced_motion: bool,
    play_local_row: &mut Option<usize>,
    new_power_profile: &mut Option<PerformanceProfile>,
) {
    let section = app.ensure_offline_ui().active_section;

    // Inline status / recoverable error banners + edition-isolated blocked commercial notices
    render_offline_feedback_banners(app, ui, p, ct);
    render_edition_blocked_provider_notices(ui, p, ct);

    match section {
        OfflineSection::AvailableOffline => {
            render_available_offline_section(
                app,
                ui,
                p,
                ct,
                w,
                local_track_count,
                play_local_row,
            );
        }
        OfflineSection::Queued => render_queued_section(app, ui, p, ct, w),
        OfflineSection::Downloading => {
            render_downloading_section(app, ui, p, ct, w, reduced_motion);
        }
        OfflineSection::Paused => render_paused_section(app, ui, p, ct, w),
        OfflineSection::Failed => render_failed_section(app, ui, p, ct, w),
        OfflineSection::Expired => render_expired_section(app, ui, p, ct, w),
        OfflineSection::StorageManagement => {
            render_storage_management_section(app, ui, p, ct, w, local_track_count);
        }
        OfflineSection::Settings => {
            render_settings_section(app, ui, p, ct, new_power_profile);
        }
    }
}

fn render_offline_feedback_banners(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
) {
    let off = app.ensure_offline_ui();
    if let Some((err_msg, next_step)) = off.error_banner.clone() {
        egui::Frame::NONE
            .fill(p.danger_bg)
            .stroke(Stroke::new(1.5_f32, ct.danger_ink))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new("Action required:")
                            .font(font_semibold(12.5))
                            .color(ct.danger_ink),
                    );
                    ui.label(
                        egui::RichText::new(&err_msg)
                            .font(font_regular(12.5))
                            .color(p.text_primary),
                    );
                });
                vspace(ui, 3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("Next step: {next_step}"))
                            .font(font_medium(12.0))
                            .color(p.text_secondary),
                    );
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    if render_hc_action_button(ui, "err_dismiss", "Dismiss", false, p, ct).clicked()
                    {
                        off.error_banner = None;
                    }
                });
            });
        vspace(ui, 8.0);
    }

    if let Some(status) = off.status_banner.clone() {
        egui::Frame::NONE
            .fill(p.surface_2)
            .stroke(Stroke::new(1.0_f32, ct.success_ink))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(&status)
                            .font(font_regular(12.0))
                            .color(p.text_primary),
                    );
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    if render_hc_action_button(ui, "status_dismiss", "OK", false, p, ct).clicked() {
                        off.status_banner = None;
                    }
                });
            });
        vspace(ui, 8.0);
    }
}

/// Renders strictly non-actionable, compile-time-isolated blocked commercial provider notices.
///
/// Edition Isolation Invariant (`Gate O3` / `strings -a`):
/// - `edition-core`: ZERO Spotify strings, ZERO YouTube strings compiled.
/// - `edition-youtube-proposal`: ZERO Spotify strings compiled.
/// - `edition-spotify-proposal`: ZERO YouTube strings compiled.
fn render_edition_blocked_provider_notices(
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
) {
    #[cfg(any(
        feature = "edition-spotify-proposal",
        feature = "edition-youtube-proposal",
        feature = "edition-multi-gated"
    ))]
    {
        let policy = CapabilityPolicy::new();
        let now = unix_now_utc();
        let active_ed = ActiveEdition::current();

        #[cfg(any(feature = "edition-spotify-proposal", feature = "edition-multi-gated"))]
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
            render_non_actionable_blocked_card(
                ui,
                p,
                ct,
                "Spotify",
                eval.capability.user_explanation(),
            );
            vspace(ui, 6.0);
        }

        #[cfg(any(feature = "edition-youtube-proposal", feature = "edition-multi-gated"))]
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
            render_non_actionable_blocked_card(
                ui,
                p,
                ct,
                "YouTube Music",
                eval.capability.user_explanation(),
            );
            vspace(ui, 6.0);
        }
    }

    #[cfg(not(any(
        feature = "edition-spotify-proposal",
        feature = "edition-youtube-proposal",
        feature = "edition-multi-gated"
    )))]
    {
        let _ = (ui, p, ct);
    }
}

#[cfg(any(
    feature = "edition-spotify-proposal",
    feature = "edition-youtube-proposal",
    feature = "edition-multi-gated"
))]
fn render_non_actionable_blocked_card(
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    service_label: &str,
    explanation: &str,
) {
    // Verify verbatim Council copy at runtime & debug time
    let text = if explanation.is_empty() {
        VERBATIM_BLOCKED_PROVIDER_COPY
    } else {
        explanation
    };
    egui::Frame::NONE
        .fill(p.warning_bg)
        .stroke(Stroke::new(1.25_f32, ct.warning_ink))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                render_origin_badge(ui, p, ct, ContentOrigin::ApprovalRequired, false);
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                ui.label(
                    egui::RichText::new(format!("{service_label}:"))
                        .font(font_semibold(12.5))
                        .color(ct.warning_ink),
                );
                ui.label(
                    egui::RichText::new(text)
                        .font(font_regular(12.5))
                        .color(p.text_primary),
                );
            });
        });
}

// ============================================================================
// Section 1 — Available Offline (Local Files + Synthetic Demo + Virtualized List)
// ============================================================================

fn render_available_offline_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
    local_track_count: usize,
    play_local_row: &mut Option<usize>,
) {
    let stacked = w < DOWNLOADS_ROW_STACK_BREAKPOINT;

    // Toolbar: Filter chips + Search input
    {
        let off = app.ensure_offline_ui();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for filt in [
                AvailableFilter::All,
                AvailableFilter::LocalFiles,
                AvailableFilter::SyntheticDemo,
            ] {
                if render_hc_toggle_button(
                    ui,
                    &format!("avail_filter_{}", filt.label()),
                    filt.label(),
                    off.available_filter == filt,
                    p,
                    ct,
                    &format!("Filter available offline items by {}", filt.label()),
                )
                .clicked()
                {
                    off.available_filter = filt;
                }
            }

            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.25_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .show(ui, |ui| {
                    let resp = ui.add(
                        TextEdit::singleline(&mut off.search_query)
                            .id_salt("downloads_search_input")
                            .frame(false)
                            .font(font_regular(13.0))
                            .text_color(p.text_primary)
                            .hint_text("Search offline items…")
                            .desired_width((w * 0.32).clamp(140.0, 280.0)),
                    );
                    if resp.has_focus() {
                        paint_focus_ring(ui.painter(), resp.rect.expand(4.0), 6, p.focus_ring);
                    }
                    if resp.changed() {
                        off.cache_dirty = true;
                    }
                });
        });
    }

    vspace(ui, 8.0);

    // Interactive Synthetic Fixture Demo Control Panel (Owner Test Only)
    render_synthetic_demo_workbench(app, ui, p, ct);

    vspace(ui, 8.0);

    let (filter, search_lower, syn_entries) = {
        let off = app.ensure_offline_ui();
        off.ensure_section_page_loaded(OfflineSection::AvailableOffline, 0);
        (
            off.available_filter,
            off.search_query.trim().to_ascii_lowercase(),
            off.cached_page_items.clone(),
        )
    };

    let show_syn = matches!(filter, AvailableFilter::All | AvailableFilter::SyntheticDemo);
    let show_local = matches!(filter, AvailableFilter::All | AvailableFilter::LocalFiles);

    // Deferred actions on synthetic entries
    let mut act_auth_play: Option<String> = None;
    let mut act_verify: Option<String> = None;
    let mut act_revoke: Option<String> = None;
    let mut act_request_remove: Option<(String, String, u64)> = None;

    let syn_count = if show_syn { syn_entries.len() } else { 0 };
    let local_display_count = if show_local {
        if search_lower.is_empty() {
            local_track_count
        } else {
            // Bounded scan for in-memory libraries; paged libraries show total count hint cleanly
            if app.is_local_paged() {
                local_track_count
            } else {
                app.local_tracks
                    .iter()
                    .filter(|t| {
                        t.title.to_ascii_lowercase().contains(&search_lower)
                            || t.artist.to_ascii_lowercase().contains(&search_lower)
                    })
                    .count()
            }
        }
    } else {
        0
    };
    let total_rows = syn_count + local_display_count;

    if total_rows == 0 {
        render_empty_section_card(
            ui,
            p,
            ct,
            "No offline items available yet.",
            "Scan your Local Music folder (works offline immediately with zero account required) or queue a Synthetic Demo fixture above to verify encrypted ZLOF v1 vault storage.",
        );
        return;
    }

    let row_h = if stacked { 76.0 } else { 52.0 };
    ScrollArea::vertical()
        .id_salt("downloads_available_virt_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, total_rows, |ui, range| {
            for row_idx in range {
                if row_idx < syn_count {
                    let entry = &syn_entries[row_idx];
                    let title = entry
                        .title_hint
                        .as_deref()
                        .unwrap_or(entry.item_id.as_ref());
                    let state_text = format!(
                        "{} · {} · {} chunks",
                        if entry.state == OfflineItemState::Playable {
                            "Playable"
                        } else {
                            "Verified (Authorize Required)"
                        },
                        format_bytes(entry.byte_size),
                        entry.chunk_count,
                    );
                    render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                        if stacked {
                            ui.vertical(|ui| {
                                ui.horizontal_wrapped(|ui| {
                                    render_origin_badge(
                                        ui,
                                        p,
                                        ct,
                                        ContentOrigin::SyntheticDemo,
                                        true,
                                    );
                                    ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                    ui.label(
                                        egui::RichText::new(title)
                                            .font(font_semibold(13.0))
                                            .color(p.text_primary),
                                    );
                                });
                                vspace(ui, 3.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        egui::RichText::new(&state_text)
                                            .font(font_mono(11.0))
                                            .color(ct.success_ink),
                                    );
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    if render_hc_action_button(
                                        ui,
                                        &format!("syn_play_{}", entry.item_id),
                                        "Play (Auth)",
                                        true,
                                        p,
                                        ct,
                                    )
                                    .clicked()
                                    {
                                        act_auth_play = Some(entry.item_id.to_string());
                                    }
                                    if render_hc_action_button(
                                        ui,
                                        &format!("syn_ver_{}", entry.item_id),
                                        "Verify",
                                        false,
                                        p,
                                        ct,
                                    )
                                    .clicked()
                                    {
                                        act_verify = Some(entry.item_id.to_string());
                                    }
                                    if render_hc_action_button(
                                        ui,
                                        &format!("syn_rev_{}", entry.item_id),
                                        "Revoke",
                                        false,
                                        p,
                                        ct,
                                    )
                                    .clicked()
                                    {
                                        act_revoke = Some(entry.item_id.to_string());
                                    }
                                    if render_hc_action_button(
                                        ui,
                                        &format!("syn_rm_{}", entry.item_id),
                                        "Remove",
                                        false,
                                        p,
                                        ct,
                                    )
                                    .clicked()
                                    {
                                        act_request_remove = Some((
                                            entry.item_id.to_string(),
                                            title.to_owned(),
                                            entry.byte_size,
                                        ));
                                    }
                                });
                            });
                        } else {
                            ui.horizontal(|ui| {
                                render_origin_badge(
                                    ui,
                                    p,
                                    ct,
                                    ContentOrigin::SyntheticDemo,
                                    true,
                                );
                                ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                render_origin_badge(
                                    ui,
                                    p,
                                    ct,
                                    ContentOrigin::AvailableOffline,
                                    false,
                                );
                                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                ui.label(
                                    egui::RichText::new(title)
                                        .font(font_semibold(13.0))
                                        .color(p.text_primary),
                                );
                                ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                                ui.label(
                                    egui::RichText::new(&state_text)
                                        .font(font_mono(11.5))
                                        .color(ct.success_ink),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if render_hc_action_button(
                                            ui,
                                            &format!("syn_rm_{}", entry.item_id),
                                            "Remove",
                                            false,
                                            p,
                                            ct,
                                        )
                                        .clicked()
                                        {
                                            act_request_remove = Some((
                                                entry.item_id.to_string(),
                                                title.to_owned(),
                                                entry.byte_size,
                                            ));
                                        }
                                        ui.allocate_exact_size(vec2(4.0, 1.0), Sense::hover());
                                        if render_hc_action_button(
                                            ui,
                                            &format!("syn_rev_{}", entry.item_id),
                                            "Revoke",
                                            false,
                                            p,
                                            ct,
                                        )
                                        .clicked()
                                        {
                                            act_revoke = Some(entry.item_id.to_string());
                                        }
                                        ui.allocate_exact_size(vec2(4.0, 1.0), Sense::hover());
                                        if render_hc_action_button(
                                            ui,
                                            &format!("syn_ver_{}", entry.item_id),
                                            "Verify",
                                            false,
                                            p,
                                            ct,
                                        )
                                        .clicked()
                                        {
                                            act_verify = Some(entry.item_id.to_string());
                                        }
                                        ui.allocate_exact_size(vec2(4.0, 1.0), Sense::hover());
                                        if render_hc_action_button(
                                            ui,
                                            &format!("syn_play_{}", entry.item_id),
                                            "Play",
                                            true,
                                            p,
                                            ct,
                                        )
                                        .clicked()
                                        {
                                            act_auth_play = Some(entry.item_id.to_string());
                                        }
                                    },
                                );
                            });
                        }
                    });
                } else {
                    let local_idx = row_idx - syn_count;
                    let track_info: Option<(String, String)> = if app.is_local_paged() {
                        app.get_paged_local_track_cloned(local_idx, false)
                            .map(|t| (t.title, t.artist))
                    } else {
                        app.local_tracks
                            .get(local_idx)
                            .map(|t| (t.title.clone(), t.artist.clone()))
                    };
                    if let Some((title, artist)) = track_info {
                        render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                            if stacked {
                                ui.vertical(|ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        render_origin_badge(
                                            ui,
                                            p,
                                            ct,
                                            ContentOrigin::LocalFile,
                                            false,
                                        );
                                        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                                        ui.label(
                                            egui::RichText::new(format!("{title} — {artist}"))
                                                .font(font_semibold(13.0))
                                                .color(p.text_primary),
                                        );
                                    });
                                    vspace(ui, 3.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new("External Local File · No Account Required")
                                                .font(font_mono(11.0))
                                                .color(p.text_secondary),
                                        );
                                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                        if render_hc_action_button(
                                            ui,
                                            &format!("loc_play_{local_idx}"),
                                            "Play",
                                            true,
                                            p,
                                            ct,
                                        )
                                        .clicked()
                                        {
                                            *play_local_row = Some(local_idx);
                                        }
                                    });
                                });
                            } else {
                                ui.horizontal(|ui| {
                                    render_origin_badge(ui, p, ct, ContentOrigin::LocalFile, false);
                                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                    ui.label(
                                        egui::RichText::new(format!("{title} — {artist}"))
                                            .font(font_medium(13.0))
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if render_hc_action_button(
                                                ui,
                                                &format!("loc_play_{local_idx}"),
                                                "Play",
                                                true,
                                                p,
                                                ct,
                                            )
                                            .clicked()
                                            {
                                                *play_local_row = Some(local_idx);
                                            }
                                            ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                                            ui.label(
                                                egui::RichText::new("Local File · Always Offline")
                                                    .font(font_mono(11.0))
                                                    .color(p.text_secondary),
                                            );
                                        },
                                    );
                                });
                            }
                        });
                    }
                }
            }
        });

    if let Some(id) = act_auth_play {
        app.ensure_offline_ui().test_authorize_playback(&id);
    }
    if let Some(id) = act_verify {
        app.ensure_offline_ui().verify_and_inspect_item(&id);
    }
    if let Some(id) = act_revoke {
        app.ensure_offline_ui().revoke_item(&id);
    }
    if let Some((item_id, title, bytes)) = act_request_remove {
        let off = app.ensure_offline_ui();
        off.pending_destructive = Some(PendingDestructiveAction::RemoveSingleItem {
            item_id,
            title,
            bytes,
        });
        off.destructive_focus_initialized = false;
    }
}

/// Interactive Synthetic Fixture Demo workbench (Owner Test Only; zero commercial audio).
fn render_synthetic_demo_workbench(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
) {
    let off = app.ensure_offline_ui();
    let clock_days = off.simulated_clock_offset_secs as f64 / 86_400.0;
    let inspected = off.inspected_vault_report.clone();

    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.25_f32, ct.demo_ink))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                render_origin_badge(ui, p, ct, ContentOrigin::SyntheticDemo, false);
                ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                ui.label(
                    egui::RichText::new(SYNTHETIC_DEMO_PANEL_LABEL)
                        .font(font_semibold(12.5))
                        .color(p.text_primary),
                );
            });
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for fixture in SYNTHETIC_DEMO_CATALOG.iter().take(3) {
                    let lbl = format!("+ Queue {}", fixture.format_label);
                    if render_hc_action_button(
                        ui,
                        &format!("syn_q_{}", fixture.item_id),
                        &lbl,
                        false,
                        p,
                        ct,
                    )
                    .clicked()
                    {
                        off.queue_synthetic_fixture(fixture, false);
                    }
                }
                if render_hc_action_button(
                    ui,
                    "syn_dl_live",
                    "Download Fixture (Live Pill)",
                    true,
                    p,
                    ct,
                )
                .clicked()
                {
                    off.queue_synthetic_fixture(&SYNTHETIC_DEMO_CATALOG[3], true);
                }
                if render_hc_action_button(
                    ui,
                    "syn_inspect_vault",
                    "Inspect .zlof Vault",
                    false,
                    p,
                    ct,
                )
                .clicked()
                {
                    off.inspect_vault_summary();
                }
            });
            vspace(ui, 6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(
                    egui::RichText::new(format!("Simulated Clock: {:+.1}d", clock_days))
                        .font(font_mono_medium(11.5))
                        .color(p.text_secondary),
                );
                if render_hc_action_button(
                    ui,
                    "syn_clock_expire",
                    "Test Expiry (+8d)",
                    false,
                    p,
                    ct,
                )
                .clicked()
                {
                    off.adjust_simulated_clock(8 * 24 * 3600);
                }
                if render_hc_action_button(
                    ui,
                    "syn_clock_rollback",
                    "Test Rollback (-1d)",
                    false,
                    p,
                    ct,
                )
                .clicked()
                {
                    off.adjust_simulated_clock(-24 * 3600);
                }
                if off.simulated_clock_offset_secs != 0
                    && render_hc_action_button(
                        ui,
                        "syn_clock_reset",
                        "Reset Clock",
                        false,
                        p,
                        ct,
                    )
                    .clicked()
                {
                    let delta = -off.simulated_clock_offset_secs;
                    off.adjust_simulated_clock(delta);
                }
            });

            if let Some(rep) = inspected {
                vspace(ui, 6.0);
                egui::Frame::NONE
                    .fill(p.surface_1)
                    .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(rep)
                                    .font(font_mono(11.0))
                                    .color(p.text_secondary),
                            )
                            .wrap(),
                        );
                    });
            }
        });
}

// ============================================================================
// Sections 2–6 — Queued, Downloading, Paused, Failed, Expired
// ============================================================================

fn render_queued_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
) {
    let stacked = w < DOWNLOADS_ROW_STACK_BREAKPOINT;
    let items = {
        let off = app.ensure_offline_ui();
        off.ensure_section_page_loaded(OfflineSection::Queued, 0);
        off.cached_page_items.clone()
    };

    if items.is_empty() {
        render_empty_section_card(
            ui,
            p,
            ct,
            "No downloads queued.",
            "Queue a Synthetic Demo fixture in Available Offline to test bounded power-aware queuing and AES-256-GCM vault ingestion.",
        );
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if render_hc_action_button(
            ui,
            "queued_process_all",
            "Process Queue Now (Encrypt & Verify)",
            true,
            p,
            ct,
        )
        .clicked()
        {
            app.ensure_offline_ui().complete_synthetic_downloads_now();
        }
        if render_hc_action_button(
            ui,
            "queued_cancel_all",
            "Cancel All Queued…",
            false,
            p,
            ct,
        )
        .clicked()
        {
            let off = app.ensure_offline_ui();
            off.pending_destructive = Some(PendingDestructiveAction::CancelAllQueued);
            off.destructive_focus_initialized = false;
        }
    });
    vspace(ui, 8.0);

    let mut act_pause: Option<String> = None;
    let mut act_cancel: Option<String> = None;
    let row_h = if stacked { 70.0 } else { 48.0 };
    ScrollArea::vertical()
        .id_salt("downloads_queued_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, items.len(), |ui, range| {
            for idx in range {
                let entry = &items[idx];
                let title = entry.title_hint.as_deref().unwrap_or(entry.item_id.as_ref());
                render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(format!("#{}", idx + 1))
                                .font(font_mono_medium(12.0))
                                .color(p.text_muted),
                        );
                        ui.allocate_exact_size(vec2(6.0, 1.0), Sense::hover());
                        render_origin_badge(ui, p, ct, ContentOrigin::SyntheticDemo, true);
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(title)
                                .font(font_medium(13.0))
                                .color(p.text_primary),
                        );
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        if render_hc_action_button(
                            ui,
                            &format!("q_pause_{}", entry.item_id),
                            "Pause",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_pause = Some(entry.item_id.to_string());
                        }
                        if render_hc_action_button(
                            ui,
                            &format!("q_cancel_{}", entry.item_id),
                            "Cancel",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_cancel = Some(entry.item_id.to_string());
                        }
                    });
                });
            }
        });

    if let Some(id) = act_pause {
        app.ensure_offline_ui().pause_item(&id);
    }
    if let Some(id) = act_cancel {
        app.ensure_offline_ui().cancel_item(&id);
    }
}

fn render_downloading_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
    reduced_motion: bool,
) {
    let (policy, active_list) = {
        let off = app.ensure_offline_ui();
        (off.power_policy(), off.active_transfers.clone())
    };

    ui.label(
        egui::RichText::new(format!(
            "Active concurrency cap: {} job(s) · {} KiB chunks · Profile: {:?}{}",
            policy.max_concurrent_jobs,
            policy.chunk_buffer_bytes / 1024,
            policy.effective_profile,
            if reduced_motion {
                " · Reduced Motion (Static Progress)"
            } else {
                ""
            }
        ))
        .font(font_mono(11.5))
        .color(p.text_secondary),
    );
    vspace(ui, 8.0);

    if active_list.is_empty() {
        render_empty_section_card(
            ui,
            p,
            ct,
            "No active downloads (0 Hz idle).",
            "When Downloading count reaches 0, the compact top-strip pill disappears (0 dp) and RepaintPolicy returns immediately to Wait (0 Hz idle).",
        );
        return;
    }

    let mut act_pause: Option<String> = None;
    let mut act_cancel: Option<String> = None;
    let mut act_finish_now = false;

    if render_hc_action_button(
        ui,
        "dl_complete_now",
        "Complete & Verify Immediately",
        true,
        p,
        ct,
    )
    .clicked()
    {
        act_finish_now = true;
    }
    vspace(ui, 8.0);

    for transfer in &active_list {
        egui::Frame::NONE
            .fill(p.surface_2)
            .stroke(Stroke::new(1.0_f32, ct.interactive_border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    render_origin_badge(ui, p, ct, ContentOrigin::SyntheticDemo, true);
                    ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                    ui.label(
                        egui::RichText::new(&transfer.title)
                            .font(font_semibold(13.0))
                            .color(p.text_primary),
                    );
                });
                vspace(ui, 6.0);
                paint_static_progress_bar(
                    ui,
                    (w - 40.0).max(160.0),
                    10.0,
                    f32::from(transfer.percent) / 100.0,
                    p,
                    ct,
                );
                vspace(ui, 6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} / {} ({}%)",
                            format_bytes(transfer.bytes_transferred),
                            format_bytes(transfer.total_bytes),
                            transfer.percent
                        ))
                        .font(font_mono_medium(12.0))
                        .color(p.text_primary),
                    );
                    ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                    if render_hc_action_button(
                        ui,
                        &format!("dl_pause_{}", transfer.item_id),
                        "Pause",
                        false,
                        p,
                        ct,
                    )
                    .clicked()
                    {
                        act_pause = Some(transfer.item_id.clone());
                    }
                    if render_hc_action_button(
                        ui,
                        &format!("dl_cancel_{}", transfer.item_id),
                        "Cancel",
                        false,
                        p,
                        ct,
                    )
                    .clicked()
                    {
                        act_cancel = Some(transfer.item_id.clone());
                    }
                });
            });
        vspace(ui, 6.0);
    }

    if act_finish_now {
        app.ensure_offline_ui().complete_synthetic_downloads_now();
    } else if let Some(id) = act_pause {
        app.ensure_offline_ui().pause_item(&id);
    } else if let Some(id) = act_cancel {
        app.ensure_offline_ui().cancel_item(&id);
    }
}

fn render_paused_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
) {
    let stacked = w < DOWNLOADS_ROW_STACK_BREAKPOINT;
    let items = {
        let off = app.ensure_offline_ui();
        off.ensure_section_page_loaded(OfflineSection::Paused, 0);
        off.cached_page_items.clone()
    };

    if items.is_empty() {
        render_empty_section_card(ui, p, ct, "No paused downloads.", "Paused items retain their queue state and display their exact pause reason (User Paused, Wi-Fi Only, Battery Restriction, or Storage Budget).");
        return;
    }

    let mut act_resume: Option<String> = None;
    let mut act_cancel: Option<String> = None;
    let row_h = if stacked { 72.0 } else { 50.0 };
    ScrollArea::vertical()
        .id_salt("downloads_paused_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, items.len(), |ui, range| {
            for idx in range {
                let entry = &items[idx];
                let title = entry.title_hint.as_deref().unwrap_or(entry.item_id.as_ref());
                let reason = human_pause_reason(entry.last_error_code.as_deref());
                render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        render_origin_badge(ui, p, ct, ContentOrigin::SyntheticDemo, true);
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(title)
                                .font(font_medium(13.0))
                                .color(p.text_primary),
                        );
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(format!("[{reason}]"))
                                .font(font_mono(11.5))
                                .color(ct.warning_ink),
                        );
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        if render_hc_action_button(
                            ui,
                            &format!("p_resume_{}", entry.item_id),
                            "Resume",
                            true,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_resume = Some(entry.item_id.to_string());
                        }
                        if render_hc_action_button(
                            ui,
                            &format!("p_cancel_{}", entry.item_id),
                            "Cancel",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_cancel = Some(entry.item_id.to_string());
                        }
                    });
                });
            }
        });

    if let Some(id) = act_resume {
        app.ensure_offline_ui().resume_item(&id);
    }
    if let Some(id) = act_cancel {
        app.ensure_offline_ui().cancel_item(&id);
    }
}

fn render_failed_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
) {
    let stacked = w < DOWNLOADS_ROW_STACK_BREAKPOINT;
    let items = {
        let off = app.ensure_offline_ui();
        off.ensure_section_page_loaded(OfflineSection::Failed, 0);
        off.cached_page_items.clone()
    };

    if items.is_empty() {
        render_empty_section_card(ui, p, ct, "No failed downloads.", "Failed items display recoverable causes (Disk full, Corrupted container, Permission denied, Timeout) with Retry and Remove actions.");
        return;
    }

    let mut act_retry: Option<String> = None;
    let mut act_remove: Option<(String, String, u64)> = None;
    let row_h = if stacked { 74.0 } else { 52.0 };
    ScrollArea::vertical()
        .id_salt("downloads_failed_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, items.len(), |ui, range| {
            for idx in range {
                let entry = &items[idx];
                let title = entry.title_hint.as_deref().unwrap_or(entry.item_id.as_ref());
                let cause = human_failure_reason(entry.last_error_code.as_deref());
                render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .font(font_semibold(13.0))
                                .color(p.text_primary),
                        );
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(cause)
                                .font(font_mono(11.5))
                                .color(ct.danger_ink),
                        );
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        if render_hc_action_button(
                            ui,
                            &format!("f_retry_{}", entry.item_id),
                            "Retry",
                            true,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_retry = Some(entry.item_id.to_string());
                        }
                        if render_hc_action_button(
                            ui,
                            &format!("f_remove_{}", entry.item_id),
                            "Remove",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_remove = Some((
                                entry.item_id.to_string(),
                                title.to_owned(),
                                entry.byte_size,
                            ));
                        }
                    });
                });
            }
        });

    if let Some(id) = act_retry {
        app.ensure_offline_ui().retry_item(&id);
    }
    if let Some((item_id, title, bytes)) = act_remove {
        let off = app.ensure_offline_ui();
        off.pending_destructive = Some(PendingDestructiveAction::RemoveSingleItem {
            item_id,
            title,
            bytes,
        });
        off.destructive_focus_initialized = false;
    }
}

fn render_expired_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
) {
    let stacked = w < DOWNLOADS_ROW_STACK_BREAKPOINT;
    let (offline_on, items) = {
        let off = app.ensure_offline_ui();
        off.ensure_section_page_loaded(OfflineSection::Expired, 0);
        (off.offline_mode_enabled, off.cached_page_items.clone())
    };

    if items.is_empty() {
        render_empty_section_card(
            ui,
            p,
            ct,
            "No expired offline items.",
            "Expired, refresh-required, or revoked items are blocked from playback until renewed online (or removed). Offline Mode never bypasses expiry checks.",
        );
        return;
    }

    if render_hc_action_button(
        ui,
        "expired_remove_all",
        "Remove All Expired…",
        false,
        p,
        ct,
    )
    .clicked()
    {
        let off = app.ensure_offline_ui();
        off.pending_destructive = Some(PendingDestructiveAction::RemoveAllExpired);
        off.destructive_focus_initialized = false;
    }
    vspace(ui, 8.0);

    let mut act_renew: Option<String> = None;
    let mut act_remove: Option<(String, String, u64)> = None;
    let row_h = if stacked { 74.0 } else { 52.0 };
    ScrollArea::vertical()
        .id_salt("downloads_expired_scroll")
        .auto_shrink([false, false])
        .show_rows(ui, row_h, items.len(), |ui, range| {
            for idx in range {
                let entry = &items[idx];
                let title = entry.title_hint.as_deref().unwrap_or(entry.item_id.as_ref());
                let badge = match entry.state {
                    OfflineItemState::Revoked => "Revoked — Playback Permanently Blocked",
                    OfflineItemState::RefreshRequired => "Refresh Required — Reconnect Online",
                    _ => "Expired — Renewal Required Online",
                };
                let can_renew = !offline_on && entry.state != OfflineItemState::Revoked;
                render_download_row_frame(ui, p, ct, row_h, stacked, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(title)
                                .font(font_semibold(13.0))
                                .color(p.text_primary),
                        );
                        ui.allocate_exact_size(vec2(8.0, 1.0), Sense::hover());
                        ui.label(
                            egui::RichText::new(badge)
                                .font(font_mono(11.5))
                                .color(ct.warning_ink),
                        );
                        ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                        if can_renew
                            && render_hc_action_button(
                                ui,
                                &format!("exp_renew_{}", entry.item_id),
                                "Renew Online",
                                true,
                                p,
                                ct,
                            )
                            .clicked()
                        {
                            act_renew = Some(entry.item_id.to_string());
                        }
                        if render_hc_action_button(
                            ui,
                            &format!("exp_rm_{}", entry.item_id),
                            "Remove",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            act_remove = Some((
                                entry.item_id.to_string(),
                                title.to_owned(),
                                entry.byte_size,
                            ));
                        }
                    });
                });
            }
        });

    if let Some(id) = act_renew {
        app.ensure_offline_ui().renew_item(&id);
    }
    if let Some((item_id, title, bytes)) = act_remove {
        let off = app.ensure_offline_ui();
        off.pending_destructive = Some(PendingDestructiveAction::RemoveSingleItem {
            item_id,
            title,
            bytes,
        });
        off.destructive_focus_initialized = false;
    }
}

// ============================================================================
// Section 7 — Storage Management
// ============================================================================

fn render_storage_management_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    w: f32,
    local_track_count: usize,
) {
    let off = app.ensure_offline_ui();
    let used = off.counts.vault_bytes_used;
    let budget_mib = off.storage_budget_mib;
    let budget_bytes = budget_mib.saturating_mul(1024 * 1024).max(1);
    let free_disk = off.cached_free_disk_bytes;
    let frac = (used as f64 / budget_bytes as f64).clamp(0.0, 1.0) as f32;

    ScrollArea::vertical()
        .id_salt("downloads_storage_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Offline Vault Storage Budget (Zero Track-Count Caps)")
                            .font(font_semibold(15.0))
                            .color(p.text_primary),
                    );
                    vspace(ui, 8.0);
                    paint_static_progress_bar(ui, (w - 56.0).max(160.0), 12.0, frac, p, ct);
                    vspace(ui, 8.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(18.0, 6.0);
                        ui.label(
                            egui::RichText::new(format!("Vault Used: {}", format_bytes(used)))
                                .font(font_mono_medium(12.5))
                                .color(p.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(format!("Budget: {}", format_bytes(budget_bytes)))
                                .font(font_mono_medium(12.5))
                                .color(p.accent_text),
                        );
                        ui.label(
                            egui::RichText::new(format!(
                                "OS Free Disk: {}",
                                format_bytes(free_disk)
                            ))
                            .font(font_mono(12.5))
                            .color(p.text_secondary),
                        );
                    });

                    vspace(ui, 10.0);
                    ui.label(
                        egui::RichText::new("Configure Storage Budget (MiB / GiB):")
                            .font(font_medium(12.5))
                            .color(p.text_secondary),
                    );
                    vspace(ui, 6.0);

                    let mut slider_mib = budget_mib;
                    let slider_resp = ui.add(
                        egui::Slider::new(&mut slider_mib, 256..=32_768)
                            .suffix(" MiB")
                            .logarithmic(true),
                    );
                    if slider_resp.changed() {
                        off.set_storage_budget_mib(slider_mib);
                    }

                    vspace(ui, 6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for &preset_mib in STORAGE_BUDGET_PRESETS_MIB {
                            let label = if preset_mib >= 1024 {
                                format!("{} GiB", preset_mib / 1024)
                            } else {
                                format!("{preset_mib} MiB")
                            };
                            if render_hc_toggle_button(
                                ui,
                                &format!("budget_{preset_mib}"),
                                &label,
                                off.storage_budget_mib == preset_mib,
                                p,
                                ct,
                                &format!("Set offline storage budget to {label}"),
                            )
                            .clicked()
                            {
                                off.set_storage_budget_mib(preset_mib);
                            }
                        }
                    });
                });

            vspace(ui, 10.0);

            // Per-origin breakdown card
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Per-Origin Breakdown & Export Exclusion")
                            .font(font_semibold(14.0))
                            .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "• Synthetic Demo Encrypted Vault (.zlof): {} ({} manifest entries)",
                            format_bytes(used),
                            off.counts.total_manifest_entries
                        ))
                        .font(font_mono(12.0))
                        .color(p.text_primary),
                    );
                    vspace(ui, 4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "• External Local User Library: {local_track_count} tracks — never modified or deleted by vault cleanup."
                        ))
                        .font(font_regular(12.0))
                        .color(ct.success_ink),
                    );
                    vspace(ui, 4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "• Protected Vault Guard: `{VAULT_NO_EXPORT_MARKER}` blocks Transfer/Export and cloud archive pickers from reading vault containers."
                        ))
                        .font(font_mono(11.0))
                        .color(p.text_secondary),
                    );
                    vspace(ui, 10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        if render_hc_action_button(
                            ui,
                            "storage_remove_expired",
                            "Remove All Expired…",
                            false,
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            off.pending_destructive =
                                Some(PendingDestructiveAction::RemoveAllExpired);
                            off.destructive_focus_initialized = false;
                        }
                        if render_hc_danger_button(
                            ui,
                            "storage_clear_vault",
                            "Clear Offline Vault…",
                            p,
                            ct,
                        )
                        .clicked()
                        {
                            off.pending_destructive =
                                Some(PendingDestructiveAction::ClearOfflineVault);
                            off.destructive_focus_initialized = false;
                        }
                    });
                });
        });
}

// ============================================================================
// Section 8 — Settings (Power-Aware Concurrency, Wi-Fi Only, Battery; No Unsupported Knobs)
// ============================================================================

fn render_settings_section(
    app: &mut NativeMusicPlayerApp,
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    new_power_profile: &mut Option<PerformanceProfile>,
) {
    let active_profile = app.performance_profile;
    let sys_caps = app.system_capabilities.clone();
    let off = app.ensure_offline_ui();
    let policy = off.power_policy();

    ScrollArea::vertical()
        .id_salt("downloads_settings_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Network & Battery Constraints
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Network & Battery Download Constraints")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        if render_hc_toggle_button(
                            ui,
                            "set_wifi_only",
                            if off.constraints.wifi_only {
                                "Wi-Fi Only (Skip Metered): ON"
                            } else {
                                "Wi-Fi Only (Skip Metered): OFF"
                            },
                            off.constraints.wifi_only,
                            p,
                            ct,
                            "Block offline downloads while on cellular or metered connections",
                        )
                        .clicked()
                        {
                            off.constraints.wifi_only = !off.constraints.wifi_only;
                            off.sync_power_profile(active_profile, sys_caps.clone());
                        }
                        if render_hc_toggle_button(
                            ui,
                            "set_low_battery",
                            if off.constraints.pause_on_low_battery {
                                "Pause Below 20% Battery: ON"
                            } else {
                                "Pause Below 20% Battery: OFF"
                            },
                            off.constraints.pause_on_low_battery,
                            p,
                            ct,
                            "Automatically pause downloads when battery drops below 20%",
                        )
                        .clicked()
                        {
                            off.constraints.pause_on_low_battery =
                                !off.constraints.pause_on_low_battery;
                            off.sync_power_profile(active_profile, sys_caps.clone());
                        }
                    });
                });

            vspace(ui, 10.0);

            // `music-power` Concurrency Policy
            egui::Frame::NONE
                .fill(p.surface_2)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Power-Aware Concurrency (`music-power`)")
                            .font(font_semibold(14.5))
                            .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "Active Profile: {:?} -> Effective: {:?} · Memory Tier: {:?} · Max Concurrent Jobs: {} · Chunk Buffer: {} KiB",
                            active_profile,
                            policy.effective_profile,
                            policy.memory_tier,
                            policy.max_concurrent_jobs,
                            policy.chunk_buffer_bytes / 1024,
                        ))
                        .font(font_mono(11.5))
                        .color(p.text_primary),
                    );
                    vspace(ui, 6.0);
                    ui.label(
                        egui::RichText::new(
                            "Concurrency limits: Eco = 1 job (32 KiB) · Balanced = 2 jobs (64 KiB) · Automatic = adaptive via ResourceBudget · Extreme <= 4 jobs (capped at <= 2 on battery).",
                        )
                        .font(font_regular(12.0))
                        .color(p.text_secondary),
                    );
                    vspace(ui, 8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        for &prof in PerformanceProfile::all() {
                            if render_hc_toggle_button(
                                ui,
                                &format!("off_prof_{}", prof.as_str()),
                                prof.as_str(),
                                active_profile == prof,
                                p,
                                ct,
                                &format!("Select {} performance profile", prof.as_str()),
                            )
                            .clicked()
                            {
                                *new_power_profile = Some(prof);
                            }
                        }
                    });
                });

            vspace(ui, 10.0);

            // Truthful disclosure why Quality & Automatic Playlist Refresh controls are omitted
            egui::Frame::NONE
                .fill(p.surface_1)
                .stroke(Stroke::new(1.0_f32, ct.interactive_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "Download quality selection and automatic playlist refresh controls are omitted because no active provider in this edition supports configurable remote quality or background playlist sync. Zero background polling threads are spawned.",
                        )
                        .font(font_regular(12.0))
                        .color(p.text_secondary),
                    );
                });
        });
}

// ============================================================================
// Destructive Confirmation Modal (`Cancel` focused by default + Local Files Safe Copy)
// ============================================================================

fn render_destructive_confirmation_modal(
    app: &mut NativeMusicPlayerApp,
    ctx: &egui::Context,
    p: LookPalette,
    ct: OfflineContrastTokens,
) {
    let pending = app
        .offline_ui
        .as_ref()
        .and_then(|o| o.pending_destructive.clone());
    let Some(action) = pending else {
        return;
    };

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if let Some(off) = app.offline_ui.as_mut() {
            off.pending_destructive = None;
            off.destructive_focus_initialized = false;
        }
        return;
    }

    let (title, detail, confirm_label) = {
        let off = app.ensure_offline_ui();
        match &action {
            PendingDestructiveAction::ClearOfflineVault => (
                "Clear Offline Vault?",
                format!(
                    "This will permanently delete {} encrypted vault item(s) ({}) and destroy the scoped vault encryption key.",
                    off.counts.total_manifest_entries,
                    format_bytes(off.counts.vault_bytes_used)
                ),
                "Clear Offline Vault",
            ),
            PendingDestructiveAction::RemoveAllExpired => (
                "Remove All Expired Offline Items?",
                format!(
                    "This will remove {} expired/revoked offline item(s) from the local encrypted vault.",
                    off.counts.expired
                ),
                "Remove Expired",
            ),
            PendingDestructiveAction::CancelAllQueued => (
                "Cancel All Queued Downloads?",
                format!(
                    "This will cancel {} queued download(s) and remove any partial temporary files.",
                    off.counts.queued
                ),
                "Cancel All Queued",
            ),
            PendingDestructiveAction::RemoveSingleItem { title, bytes, .. } => (
                "Remove From Offline Vault?",
                format!(
                    "This will delete the encrypted vault copy of \"{title}\" ({}).",
                    format_bytes(*bytes)
                ),
                "Remove Offline Copy",
            ),
        }
    };

    let screen = ctx.screen_rect();
    let mut confirmed = false;
    let mut cancelled = false;

    egui::Area::new(Id::new("offline_destructive_scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.left_top())
        .show(ctx, |ui| {
            let (sr, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(sr, CornerRadius::ZERO, Color32::from_black_alpha(175));
            if resp.clicked() {
                cancelled = true;
            }
        });

    let modal_w = 480.0_f32.min((screen.width() - 32.0).max(260.0));
    let modal_h = 248.0_f32.min((screen.height() - 32.0).max(190.0));
    let modal_rect = Rect::from_center_size(screen.center(), vec2(modal_w, modal_h));

    egui::Area::new(Id::new("offline_destructive_dialog"))
        .order(Order::Foreground)
        .fixed_pos(modal_rect.left_top())
        .show(ctx, |ui| {
            ui.painter().rect(
                modal_rect,
                CornerRadius::same(12),
                p.sheet_bg,
                Stroke::new(2.0_f32, ct.danger_ink),
                StrokeKind::Inside,
            );
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(modal_rect.shrink(18.0)), |ui| {
                ui.horizontal(|ui| {
                    paint_icon(
                        ui.painter(),
                        pos2(ui.cursor().left() + 10.0, ui.cursor().top() + 12.0),
                        18.0,
                        Icon::Alert,
                        ct.danger_ink,
                    );
                    ui.allocate_exact_size(vec2(26.0, 22.0), Sense::hover());
                    ui.label(
                        egui::RichText::new(title)
                            .font(font_bold(17.0))
                            .color(p.text_primary),
                    );
                });
                vspace(ui, 10.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(detail)
                            .font(font_regular(13.0))
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                vspace(ui, 10.0);
                egui::Frame::NONE
                    .fill(p.surface_2)
                    .stroke(Stroke::new(1.0_f32, ct.success_ink))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(VERBATIM_LOCAL_FILES_SAFE_COPY)
                                    .font(font_semibold(12.5))
                                    .color(ct.success_ink),
                            )
                            .wrap(),
                        );
                    });
                vspace(ui, 16.0);

                ui.horizontal(|ui| {
                    let cancel_resp = render_hc_action_button(
                        ui,
                        "offline_confirm_cancel",
                        "Cancel",
                        true,
                        p,
                        ct,
                    );
                    // Focus safe non-destructive Cancel button by default on modal open (`COUNCIL.md §6`)
                    if let Some(off) = app.offline_ui.as_mut() {
                        if !off.destructive_focus_initialized {
                            cancel_resp.request_focus();
                            off.destructive_focus_initialized = true;
                        }
                    }
                    if cancel_resp.clicked() {
                        cancelled = true;
                    }
                    ui.allocate_exact_size(vec2(10.0, 1.0), Sense::hover());
                    if render_hc_danger_button(
                        ui,
                        "offline_confirm_execute",
                        confirm_label,
                        p,
                        ct,
                    )
                    .clicked()
                    {
                        confirmed = true;
                    }
                });
            });
        });

    if confirmed {
        app.ensure_offline_ui()
            .execute_confirmed_destructive(action);
    } else if cancelled {
        if let Some(off) = app.offline_ui.as_mut() {
            off.pending_destructive = None;
            off.destructive_focus_initialized = false;
        }
    }
}

// ============================================================================
// Reusable High-Contrast Swiss Console Micro-Widgets & Vector Glyphs
// ============================================================================

/// Paints a crisp geometric downward-arrow + tray Download glyph (zero external assets).
pub fn paint_download_glyph(
    painter: &egui::Painter,
    center: Pos2,
    size: f32,
    color: Color32,
) {
    let r = size * 0.45;
    let stroke = Stroke::new((size * 0.11).clamp(1.4, 2.4), color);
    // Vertical shaft
    painter.line_segment(
        [pos2(center.x, center.y - r), pos2(center.x, center.y + r * 0.35)],
        stroke,
    );
    // Arrowhead V
    painter.line_segment(
        [
            pos2(center.x - r * 0.55, center.y - r * 0.10),
            pos2(center.x, center.y + r * 0.42),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(center.x + r * 0.55, center.y - r * 0.10),
            pos2(center.x, center.y + r * 0.42),
        ],
        stroke,
    );
    // Horizontal tray base
    painter.line_segment(
        [
            pos2(center.x - r * 0.85, center.y + r * 0.85),
            pos2(center.x + r * 0.85, center.y + r * 0.85),
        ],
        stroke,
    );
}

/// Paints non-color-only geometric badge + explicit text + AccessKit label (`COUNCIL.md §4`).
pub fn render_origin_badge(
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    origin: ContentOrigin,
    compact: bool,
) {
    let label = if compact {
        origin.short_badge_text()
    } else {
        origin.badge_text()
    };
    let ink = match origin {
        ContentOrigin::Streaming => ct.streaming_ink,
        ContentOrigin::LocalFile => ct.success_ink,
        ContentOrigin::SyntheticDemo => ct.demo_ink,
        ContentOrigin::AvailableOffline => ct.success_ink,
        ContentOrigin::ApprovalRequired => ct.warning_ink,
    };
    let border_col = match origin {
        ContentOrigin::Streaming => ct.interactive_border,
        _ => ink,
    };

    let font = font_mono_medium(10.5);
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), ink)
            .size()
            .x
    });
    let badge_w = (22.0 + text_w + 8.0).max(54.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(badge_w, 22.0), Sense::hover());
    resp.widget_info(|| {
        WidgetInfo::labeled(
            WidgetType::Label,
            true,
            origin.accessible_description(),
        )
    });

    ui.painter().rect(
        rect,
        CornerRadius::same(4),
        ct.badge_surface,
        Stroke::new(1.0_f32, border_col),
        StrokeKind::Inside,
    );

    // Distinct geometric icon per origin (never color alone!)
    let ic = pos2(rect.left() + 11.0, rect.center().y);
    let sw = Stroke::new(1.4_f32, ink);
    match origin {
        ContentOrigin::Streaming => {
            // Concentric wave arcs
            ui.painter().circle_filled(ic, 1.8, ink);
            ui.painter().circle_stroke(ic, 4.5, sw);
        }
        ContentOrigin::LocalFile => {
            // Folder outline
            let fr = Rect::from_center_size(ic, vec2(9.0, 7.0));
            ui.painter()
                .rect_stroke(fr, CornerRadius::same(1), sw, StrokeKind::Inside);
        }
        ContentOrigin::SyntheticDemo => {
            // Geometric triangle/flask test marker
            ui.painter().line_segment([pos2(ic.x, ic.y - 4.5), pos2(ic.x - 4.2, ic.y + 4.0)], sw);
            ui.painter().line_segment([pos2(ic.x, ic.y - 4.5), pos2(ic.x + 4.2, ic.y + 4.0)], sw);
            ui.painter()
                .line_segment([pos2(ic.x - 4.2, ic.y + 4.0), pos2(ic.x + 4.2, ic.y + 4.0)], sw);
        }
        ContentOrigin::AvailableOffline => {
            // Checkmark inside diamond/shield
            ui.painter()
                .line_segment([pos2(ic.x - 3.5, ic.y), pos2(ic.x - 0.8, ic.y + 3.0)], sw);
            ui.painter()
                .line_segment([pos2(ic.x - 0.8, ic.y + 3.0), pos2(ic.x + 4.0, ic.y - 3.2)], sw);
        }
        ContentOrigin::ApprovalRequired => {
            // Lock / info outline
            let br = Rect::from_center_size(pos2(ic.x, ic.y + 1.5), vec2(7.5, 5.5));
            ui.painter()
                .rect_stroke(br, CornerRadius::same(1), sw, StrokeKind::Inside);
            ui.painter()
                .circle_stroke(pos2(ic.x, ic.y - 2.2), 2.3, sw);
        }
    }

    ui.painter().text(
        pos2(rect.left() + 21.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        ink,
    );
    let _ = p;
}

fn render_hc_toggle_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    selected: bool,
    p: LookPalette,
    ct: OfflineContrastTokens,
    a11y_desc: &str,
) -> egui::Response {
    let font = if selected {
        font_semibold(12.0)
    } else {
        font_medium(12.0)
    };
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), p.text_primary)
            .size()
            .x
    });
    let (rect, _) = ui.allocate_exact_size(vec2((text_w + 22.0).max(56.0), 30.0), Sense::hover());
    let resp = ui.interact(rect, Id::new(("off_toggle", id_salt)), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, selected, a11y_desc));

    let fill = if selected {
        p.accent
    } else if resp.hovered() {
        p.surface_3
    } else {
        p.surface_2
    };
    let stroke = Stroke::new(
        if p.high_contrast || selected { 1.5_f32 } else { 1.25_f32 },
        if selected {
            ct.interactive_border_strong
        } else {
            ct.interactive_border
        },
    );
    let fg = if selected {
        p.on_accent
    } else {
        p.text_primary
    };
    ui.painter()
        .rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, 6, p.focus_ring);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn render_hc_action_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    primary: bool,
    p: LookPalette,
    ct: OfflineContrastTokens,
) -> egui::Response {
    let font = if primary {
        font_semibold(12.0)
    } else {
        font_medium(12.0)
    };
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), p.text_primary)
            .size()
            .x
    });
    let (rect, _) = ui.allocate_exact_size(vec2((text_w + 20.0).max(52.0), 28.0), Sense::hover());
    let resp = ui.interact(rect, Id::new(("off_act", id_salt)), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));

    let fill = if primary {
        if resp.hovered() {
            blend_color(p.accent, Color32::WHITE, 0.12)
        } else {
            p.accent
        }
    } else if resp.hovered() {
        p.surface_3
    } else {
        p.surface_1
    };
    let stroke = Stroke::new(
        if p.high_contrast { 1.5_f32 } else { 1.25_f32 },
        if primary {
            ct.interactive_border_strong
        } else {
            ct.interactive_border
        },
    );
    let fg = if primary { p.on_accent } else { p.text_primary };
    ui.painter()
        .rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, 6, p.focus_ring);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn render_hc_danger_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    p: LookPalette,
    ct: OfflineContrastTokens,
) -> egui::Response {
    let font = font_semibold(12.0);
    let text_w = ui.fonts(|f| {
        f.layout_no_wrap(label.to_owned(), font.clone(), ct.danger_ink)
            .size()
            .x
    });
    let (rect, _) = ui.allocate_exact_size(vec2((text_w + 22.0).max(64.0), 30.0), Sense::hover());
    let resp = ui.interact(rect, Id::new(("off_danger", id_salt)), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
    let fill = if resp.hovered() {
        blend_color(p.danger_bg, ct.danger_ink, 0.15)
    } else {
        p.danger_bg
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(6),
        fill,
        Stroke::new(1.5_f32, ct.danger_ink),
        StrokeKind::Inside,
    );
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, ct.danger_ink);
    if resp.has_focus() {
        paint_focus_ring(ui.painter(), rect, 6, p.focus_ring);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn render_download_row_frame(
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    row_h: f32,
    _stacked: bool,
    content: impl FnOnce(&mut Ui),
) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, row_h), Sense::hover());
    let card = rect.shrink2(vec2(0.0, 2.0));
    ui.painter().rect(
        card,
        CornerRadius::same(6),
        p.surface_2,
        Stroke::new(1.0_f32, ct.interactive_border),
        StrokeKind::Inside,
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(card.shrink2(vec2(10.0, 6.0))), content);
}

fn render_empty_section_card(
    ui: &mut Ui,
    p: LookPalette,
    ct: OfflineContrastTokens,
    heading: &str,
    body: &str,
) {
    egui::Frame::NONE
        .fill(p.surface_2)
        .stroke(Stroke::new(1.0_f32, ct.interactive_border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(heading)
                    .font(font_semibold(14.5))
                    .color(p.text_primary),
            );
            vspace(ui, 4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(body)
                        .font(font_regular(12.5))
                        .color(p.text_secondary),
                )
                .wrap(),
            );
        });
}

/// Deterministic, non-shimmering progress bar (100% WCAG SC 2.3.3 reduced-motion compliant).
fn paint_static_progress_bar(
    ui: &mut Ui,
    width: f32,
    height: f32,
    fraction: f32,
    p: LookPalette,
    ct: OfflineContrastTokens,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(width.max(40.0), height), Sense::hover());
    let cr = CornerRadius::same((height * 0.5).max(2.0) as u8);
    ui.painter().rect(
        rect,
        cr,
        p.surface_1,
        Stroke::new(1.0_f32, ct.interactive_border),
        StrokeKind::Inside,
    );
    let fill_w = (rect.width() * fraction.clamp(0.0, 1.0)).max(0.0);
    if fill_w > 1.0 {
        let fill_r = Rect::from_min_size(rect.left_top(), vec2(fill_w, rect.height()));
        ui.painter().rect_filled(fill_r, cr, p.accent);
    }
}

fn human_pause_reason(code: Option<&str>) -> &'static str {
    match code {
        Some("constraint_blocked") => "Network / Battery / Offline Mode Restriction",
        Some("rate_limited") => "Rate Limited — Backoff Active",
        Some("storage_budget_exceeded") => "Storage Budget Reached",
        Some("interrupted_write_recovered") => "Recovered After Interrupted Write",
        _ => "User Paused",
    }
}

fn human_failure_reason(code: Option<&str>) -> &'static str {
    match code {
        Some("disk_full") => "Disk full — free space required",
        Some("storage_budget_exceeded") => "Storage budget reached",
        Some("vault_corrupted" | "vault_crypto_error") => {
            "Corrupted container — integrity check failed"
        }
        Some("timeout") => "Operation timed out",
        Some("entitlement_denied") => "Entitlement verification failed",
        Some("missing_vault_object") => "Encrypted container missing on disk",
        _ => "Transfer failed — retry or remove",
    }
}

/// Formats a byte count in tabular human-readable units.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    if bytes as f64 >= GIB {
        format!("{:.2} GiB", bytes as f64 / GIB)
    } else if bytes as f64 >= MIB {
        format!("{:.2} MiB", bytes as f64 / MIB)
    } else if bytes as f64 >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB)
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

/// Runs a lightweight local async `music-offline` future without spawning any persistent idle pool.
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
    use crate::theme::{palette_for, ThemeMode};
    use nmp_core::LayoutMode;

    fn relative_luminance(c: Color32) -> f64 {
        fn channel(v: u8) -> f64 {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn offline_ui_borders_and_hc_inks_satisfy_wcag_22_contrast_targets() {
        for layout in [LayoutMode::Library, LayoutMode::Discovery, LayoutMode::Classic] {
            // Standard Dark & Light: interactive borders >= 3.0:1 against surface_1 & surface_2 (SC 1.4.11)
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = palette_for(layout, mode, false);
                let ct = contrast_tokens_for(p);
                let r1 = contrast_ratio(ct.interactive_border, p.surface_1);
                let r2 = contrast_ratio(ct.interactive_border, p.surface_2);
                assert!(
                    r1 >= 3.0 && r2 >= 3.0,
                    "{layout:?}/{mode:?} standard border contrast must be >= 3.0:1 (got {r1:.2}, {r2:.2})"
                );
            }

            // High-Contrast Dark & Light: borders AND status inks >= 7.0:1
            for mode in [ThemeMode::Dark, ThemeMode::Light] {
                let p = palette_for(layout, mode, true);
                let ct = contrast_tokens_for(p);
                for (name, fg) in [
                    ("interactive_border", ct.interactive_border),
                    ("success_ink", ct.success_ink),
                    ("warning_ink", ct.warning_ink),
                    ("danger_ink", ct.danger_ink),
                    ("demo_ink", ct.demo_ink),
                ] {
                    let ratio_s1 = contrast_ratio(fg, p.surface_1);
                    let ratio_s2 = contrast_ratio(fg, p.surface_2);
                    assert!(
                        ratio_s1 >= 7.0 && ratio_s2 >= 7.0,
                        "{layout:?}/{mode:?} HC `{name}` must be >= 7.0:1 (got s1={ratio_s1:.2}, s2={ratio_s2:.2})"
                    );
                }
            }
        }
    }

    #[test]
    fn offline_ui_synthetic_demo_lifecycle_and_offline_mode_licence_enforcement() {
        let dir = std::env::temp_dir().join(format!(
            "zerolog-offline-ui-test-{}-{}",
            std::process::id(),
            unix_now_utc()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = OfflineUiState::new(&dir, PerformanceProfile::Balanced);
        assert_eq!(state.active_downloading_count(), 0);
        assert!(state.vault_dir().join(VAULT_NO_EXPORT_MARKER).exists());

        // Queue -> Complete -> Verify -> Authorize Playback
        let fx = &SYNTHETIC_DEMO_CATALOG[0];
        state.queue_synthetic_fixture(fx, false);
        assert_eq!(state.counts.queued, 1);

        state.complete_synthetic_downloads_now();
        assert_eq!(state.counts.playable, 1);
        assert_eq!(state.active_downloading_count(), 0);

        state.verify_and_inspect_item(fx.item_id);
        assert!(state
            .inspected_vault_report
            .as_deref()
            .unwrap_or("")
            .contains("ZLOF v1 Verified OK"));

        // Enable Offline Mode & advance clock past 7-day simulated licence -> playback MUST still be DENIED!
        state.set_offline_mode(true);
        assert!(state.offline_mode_enabled);
        state.adjust_simulated_clock(8 * 24 * 3600);
        state.test_authorize_playback(fx.item_id);
        assert!(
            state.error_banner.is_some(),
            "Expired synthetic item MUST remain blocked even when Offline Mode is enabled"
        );
        assert_eq!(state.counts.expired, 1);

        // Renewing while Offline Mode is ON must be refused
        state.renew_item(fx.item_id);
        assert!(state.error_banner.is_some());

        // Disabling Offline Mode allows online renewal
        state.set_offline_mode(false);
        state.renew_item(fx.item_id);
        assert!(state.error_banner.is_none());
        assert_eq!(state.counts.playable, 1);

        // Confirmed destructive vault wipe removes encrypted objects while preserving external local files
        let external_local = dir.join("user_song.flac");
        std::fs::write(&external_local, b"local-user-audio").unwrap();
        state.execute_confirmed_destructive(PendingDestructiveAction::ClearOfflineVault);
        assert_eq!(state.counts.total_manifest_entries, 0);
        assert!(external_local.exists(), "Local user file MUST NEVER be deleted by vault wipe");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offline_sections_and_verbatim_copy_match_council_spec() {
        assert_eq!(OfflineSection::all().len(), 8);
        assert_eq!(
            VERBATIM_BLOCKED_PROVIDER_COPY,
            "Provider approval required — offline downloads are not available for this service in this edition."
        );
        assert_eq!(
            VERBATIM_LOCAL_FILES_SAFE_COPY,
            "Your local music files on disk will not be affected."
        );
    }
}
