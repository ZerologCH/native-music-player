//! Authenticated streaming chunked encrypted container vault (`ZLOF` v1) and key management.
//!
//! # Security Architecture
//! - **AEAD**: Reviewed AES-256-GCM (`aes-gcm` crate); zero custom cryptography.
//! - **Streaming bounds**: Chunk size is strictly bounded (`<= 64 KiB`). Both encryption and
//!   decryption operate in O(1) memory without loading full audio files into RAM.
//! - **Unique nonces**: Every chunk receives a fresh 96-bit OS CSPRNG nonce via `getrandom`
//!   (and within a write session nonces are also checked for uniqueness).
//! - **Authenticated Associated Data (AAD)**: Every chunk authenticates:
//!   `(magic, version, flags, chunk_size, provider_scope_hash, account_scope_hash,
//!   object_id_hash, chunk_index, is_final_flag, plaintext_len)` and the final chunk also
//!   authenticates `(total_chunks, total_plaintext_len)`.
//! - **Verify before yield**: Decryption verifies each chunk's 128-bit GCM authentication tag
//!   before yielding any plaintext bytes; corrupted, truncated, reordered, extended, or
//!   wrong-account containers fail immediately.
//! - **Zero plaintext temp files**: Ciphertext streams directly into a `0o600` `.part` file
//!   with `sync_all()` + atomic rename + parent directory sync. Interrupted writes delete the
//!   `.part` file immediately on drop.
//! - **Key isolation & production hardening**: Keys are wrapped in [`Zeroizing`] (`VaultKey`),
//!   scoped by `(edition, provider, account_id)`, separated from OAuth tokens under
//!   [`VAULT_KEYRING_SERVICE`], and production mode rejects insecure/mock key stores.
//! - **Export exclusion**: Vault directories include `.zerolog-no-export`, and [`is_vault_path`]
//!   lets `transfer-*` crates block any export of protected vault files.
//! - **Documented limitations**: Encryption does not defend against a fully compromised host
//!   OS/root attacker with live process memory inspection, nor does file deletion guarantee
//!   physical NAND/SSD forensic erasure under wear-leveling.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use parking_lot::RwLock;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

use crate::error::OfflineError;
use crate::redaction::{redact_path, REDACTED_PLACEHOLDER};
use crate::ActiveEdition;

/// Four-byte magic prefix for ZeroLog Offline (`ZLOF`) containers.
pub const VAULT_MAGIC: [u8; 4] = *b"ZLOF";

/// Current container format version.
pub const VAULT_FORMAT_VERSION: u16 = 1;

/// Fixed binary header size in bytes for `ZLOF` v1.
pub const VAULT_HEADER_LEN: usize = 124;

/// Maximum permitted plaintext chunk size (64 KiB).
pub const MAX_CHUNK_SIZE: usize = 64 * 1024;

/// Default plaintext chunk size (64 KiB).
pub const DEFAULT_CHUNK_SIZE: usize = 64 * 1024;

/// AES-256-GCM nonce length in bytes (96 bits).
pub const GCM_NONCE_LEN: usize = 12;

/// AES-256-GCM authentication tag length in bytes (128 bits).
pub const GCM_TAG_LEN: usize = 16;

/// AES-256 key length in bytes (256 bits).
pub const VAULT_KEY_LEN: usize = 32;

/// Dedicated OS keyring service identifier for offline vault keys, strictly separate from
/// OAuth provider tokens (`ch.zerolog.native-music-player`).
pub const VAULT_KEYRING_SERVICE: &str = "ch.zerolog.native-music-player.offline-vault";

/// Vault subdirectory name inside the app-private data root.
pub const VAULT_DIR_NAME: &str = "offline-vault";

/// Encrypted vault container file extension.
pub const VAULT_FILE_EXT: &str = "zlof";

/// Marker file placed inside vault directories so transfer/export and backup tools exclude them.
pub const VAULT_NO_EXPORT_MARKER: &str = ".zerolog-no-export";

/// Contents written into `.zerolog-no-export` marker files.
const NO_EXPORT_MARKER_CONTENT: &[u8] =
    b"ZeroLog Music protected offline vault directory. Do not export, sync, or archive.\n";

/// Zeroizing 256-bit AES vault key wrapper.
///
/// Never implements `Serialize`, and [`fmt::Debug`] / [`fmt::Display`] always emit `"[REDACTED]"`.
#[derive(Clone)]
pub struct VaultKey {
    bytes: Zeroizing<[u8; VAULT_KEY_LEN]>,
}

impl VaultKey {
    /// Wraps a 32-byte key in a zeroizing [`VaultKey`].
    #[must_use]
    pub fn from_bytes(raw: [u8; VAULT_KEY_LEN]) -> Self {
        Self {
            bytes: Zeroizing::new(raw),
        }
    }

    /// Generates a fresh 256-bit key using the operating system's CSPRNG (`getrandom`).
    pub fn generate_random() -> Result<Self, OfflineError> {
        let mut raw = Zeroizing::new([0u8; VAULT_KEY_LEN]);
        getrandom::getrandom(&mut *raw).map_err(|e| OfflineError::VaultCryptoError {
            message: format!("OS CSPRNG failure generating vault key: {e}"),
        })?;
        Ok(Self { bytes: raw })
    }

    /// Controlled internal accessor for AES-256-GCM initialization.
    #[inline]
    pub(crate) fn as_bytes(&self) -> &[u8; VAULT_KEY_LEN] {
        &self.bytes
    }
}

impl fmt::Debug for VaultKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

impl fmt::Display for VaultKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

/// Isolation scope identifying an edition, provider, and account partition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyScope {
    /// Compiled edition identifier (e.g., `"core"`, `"spotify-proposal"`).
    pub edition: String,
    /// Canonical provider identifier (e.g., `"synthetic-fixture"`).
    pub provider: String,
    /// Account identifier within the provider.
    pub account_id: String,
}

impl KeyScope {
    /// Creates and validates a new [`KeyScope`].
    pub fn new(
        edition: ActiveEdition,
        provider: impl Into<String>,
        account_id: impl Into<String>,
    ) -> Result<Self, OfflineError> {
        let provider = provider.into();
        let account_id = account_id.into();
        validate_safe_identifier("provider", &provider)?;
        validate_safe_identifier("account_id", &account_id)?;
        Ok(Self {
            edition: edition.as_str().to_owned(),
            provider,
            account_id,
        })
    }

    /// Keyring user key strictly namespaced by `(edition, provider, account_scope_hash)`.
    #[must_use]
    pub fn keyring_account_label(&self) -> String {
        format!(
            "{}:{}:{}",
            self.edition,
            self.provider,
            hex::encode(self.account_scope_hash())
        )
    }

    /// SHA-256 domain-separated provider scope hash bound into container headers and AAD.
    #[must_use]
    pub fn provider_scope_hash(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(b"zlof:v1:provider:");
        hasher.update(self.edition.as_bytes());
        hasher.update(b":");
        hasher.update(self.provider.as_bytes());
        hasher.finalize().into()
    }

    /// SHA-256 domain-separated account scope hash bound into container headers and AAD.
    #[must_use]
    pub fn account_scope_hash(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(b"zlof:v1:account:");
        hasher.update(self.edition.as_bytes());
        hasher.update(b":");
        hasher.update(self.provider.as_bytes());
        hasher.update(b":");
        hasher.update(self.account_id.as_bytes());
        hasher.finalize().into()
    }

    /// Short 16-hex-char non-reversible fingerprint suitable for redacted diagnostics.
    #[must_use]
    pub fn account_fingerprint(&self) -> String {
        let full = hex::encode(self.account_scope_hash());
        full[..16].to_owned()
    }
}

/// Computes the domain-separated SHA-256 hash of an object identifier.
#[must_use]
pub fn object_id_hash(object_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"zlof:v1:object:");
    hasher.update(object_id.as_bytes());
    hasher.finalize().into()
}

/// Security classification of a [`VaultKeyStore`] backend.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum KeyStoreSecurityLevel {
    /// Real OS keyring / Android Keystore / Windows DPAPI / macOS Keychain / Secret Service.
    HardwareBackedOsKeyring,
    /// Ephemeral in-memory mock key store permitted ONLY in test/fixture mode.
    EphemeralTestMock,
}

/// Runtime mode controlling whether insecure/mock key stores are rejected.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum VaultRuntimeMode {
    /// Production runtime: strictly rejects any non-OS-keyring / mock key store.
    Production,
    /// Headless test/fixture runtime: permits [`InMemoryTestKeyStore`] for unit/E2E tests.
    TestFixture,
}

/// Platform-injectable key storage abstraction for encrypted vault keys.
///
/// Desktop (`apps/desktop`) and mobile (`apps/mobile`) inject real OS keyring / Android
/// Keystore implementations reporting [`KeyStoreSecurityLevel::HardwareBackedOsKeyring`].
pub trait VaultKeyStore: Send + Sync {
    /// Declares whether this key store is OS/hardware-backed or an ephemeral test mock.
    fn security_level(&self) -> KeyStoreSecurityLevel;

    /// Human-readable backend identifier for audit logs (never secret material).
    fn store_kind(&self) -> &'static str;

    /// Loads the existing 256-bit key for `scope`, or generates and persists a new CSPRNG key.
    fn get_or_create_key(&self, scope: &KeyScope) -> Result<VaultKey, OfflineError>;

    /// Loads the existing 256-bit key for `scope`, returning `Ok(None)` if absent.
    fn load_key(&self, scope: &KeyScope) -> Result<Option<VaultKey>, OfflineError>;

    /// Deletes the vault key for `scope` (idempotent if absent).
    fn delete_key(&self, scope: &KeyScope) -> Result<(), OfflineError>;
}

/// Thread-safe in-memory [`VaultKeyStore`] strictly for headless tests and synthetic fixtures.
///
/// Always reports [`KeyStoreSecurityLevel::EphemeralTestMock`] and is unconditionally
/// rejected by [`EncryptedVault::open_production`] and [`VaultRuntimeMode::Production`].
#[derive(Default)]
pub struct InMemoryTestKeyStore {
    keys: RwLock<HashMap<KeyScope, VaultKey>>,
}

impl InMemoryTestKeyStore {
    /// Creates an empty in-memory test key store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of stored scoped keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.keys.read().len()
    }

    /// Returns `true` if no keys are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.keys.read().is_empty()
    }
}

impl fmt::Debug for InMemoryTestKeyStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InMemoryTestKeyStore")
            .field("key_count", &self.len())
            .finish()
    }
}

impl VaultKeyStore for InMemoryTestKeyStore {
    fn security_level(&self) -> KeyStoreSecurityLevel {
        KeyStoreSecurityLevel::EphemeralTestMock
    }

    fn store_kind(&self) -> &'static str {
        "in-memory-test-mock"
    }

    fn get_or_create_key(&self, scope: &KeyScope) -> Result<VaultKey, OfflineError> {
        if let Some(existing) = self.keys.read().get(scope).cloned() {
            return Ok(existing);
        }
        let fresh = VaultKey::generate_random()?;
        let mut guard = self.keys.write();
        let entry = guard.entry(scope.clone()).or_insert(fresh);
        Ok(entry.clone())
    }

    fn load_key(&self, scope: &KeyScope) -> Result<Option<VaultKey>, OfflineError> {
        Ok(self.keys.read().get(scope).cloned())
    }

    fn delete_key(&self, scope: &KeyScope) -> Result<(), OfflineError> {
        self.keys.write().remove(scope);
        Ok(())
    }
}

/// Validates an untrusted logical identifier (provider, account, or object ID) to prevent
/// path traversal, control-character injection, or absurdly long identifiers.
pub fn validate_safe_identifier(label: &str, value: &str) -> Result<(), OfflineError> {
    if value.is_empty() {
        return Err(OfflineError::UnsafePath {
            reason: format!("{label} must not be empty"),
        });
    }
    if value.len() > 256 {
        return Err(OfflineError::UnsafePath {
            reason: format!("{label} exceeds maximum length of 256 bytes"),
        });
    }
    if value == "." || value == ".." || value.contains("..") {
        return Err(OfflineError::UnsafePath {
            reason: format!("{label} contains forbidden traversal sequence `..`"),
        });
    }
    for ch in value.chars() {
        if ch == '/'
            || ch == '\\'
            || ch == '\0'
            || ch.is_control()
            || matches!(ch, '*' | '?' | '"' | '<' | '>' | '|')
        {
            return Err(OfflineError::UnsafePath {
                reason: format!("{label} contains forbidden path or control character"),
            });
        }
    }
    Ok(())
}

/// Validates a relative path component list against path traversal (`..`, absolute root,
/// Windows drive prefixes, NUL bytes) and resolves it safely inside `base_dir`.
pub fn validate_and_join_safe_subpath(
    base_dir: &Path,
    relative: &Path,
) -> Result<PathBuf, OfflineError> {
    let raw = relative.to_string_lossy();
    if raw.contains('\0') {
        return Err(OfflineError::UnsafePath {
            reason: "subpath contains NUL byte".to_owned(),
        });
    }
    if relative.is_absolute() {
        return Err(OfflineError::UnsafePath {
            reason: "absolute path is forbidden inside vault root".to_owned(),
        });
    }
    let mut joined = base_dir.to_path_buf();
    let mut saw_normal = false;
    for comp in relative.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s.contains('/') || s.contains('\\') || s == ".." {
                    return Err(OfflineError::UnsafePath {
                        reason: "forbidden path separator or parent traversal".to_owned(),
                    });
                }
                joined.push(part);
                saw_normal = true;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(OfflineError::UnsafePath {
                    reason: "path traversal component rejected".to_owned(),
                });
            }
        }
    }
    if !saw_normal {
        return Err(OfflineError::UnsafePath {
            reason: "relative path must contain at least one normal segment".to_owned(),
        });
    }
    reject_symlinks_under(base_dir, &joined)?;
    Ok(joined)
}

/// Verifies that neither `root` nor any existing path component from `root` down to
/// `target` is a symbolic link, and that `target` stays strictly inside `root`.
pub fn reject_symlinks_under(root: &Path, target: &Path) -> Result<(), OfflineError> {
    if let Ok(meta) = fs::symlink_metadata(root) {
        if meta.file_type().is_symlink() {
            return Err(OfflineError::SymlinkRejected {
                path: redact_path(root),
            });
        }
    }

    let rel = target.strip_prefix(root).map_err(|_| OfflineError::UnsafePath {
        reason: "target path escapes vault root".to_owned(),
    })?;

    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => {
                cur.push(part);
                if let Ok(meta) = fs::symlink_metadata(&cur) {
                    if meta.file_type().is_symlink() {
                        return Err(OfflineError::SymlinkRejected {
                            path: redact_path(&cur),
                        });
                    }
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(OfflineError::UnsafePath {
                    reason: "illegal path traversal component".to_owned(),
                });
            }
        }
    }

    // Canonical containment check against the deepest existing ancestor.
    if root.exists() {
        let canon_root = fs::canonicalize(root).map_err(|e| OfflineError::Io {
            operation: "canonicalize_root".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        let mut probe = target;
        while !probe.exists() {
            if let Some(parent) = probe.parent() {
                probe = parent;
            } else {
                break;
            }
        }
        if probe.exists() {
            let canon_probe = fs::canonicalize(probe).map_err(|e| OfflineError::Io {
                operation: "canonicalize_target".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            if !canon_probe.starts_with(&canon_root) {
                return Err(OfflineError::UnsafePath {
                    reason: "resolved canonical path escaped vault root".to_owned(),
                });
            }
        }
    }

    Ok(())
}

/// Returns `true` if `path` belongs to a ZeroLog offline vault or protected exclusion zone.
///
/// Resolves symlink indirection (canonicalizing existing paths, symlink targets, and deepest
/// existing ancestors for not-yet-created export targets) before checking vault extensions,
/// directory names, and `.zerolog-no-export` markers so symlinks cannot bypass
/// [`ensure_export_allowed`].
///
/// Transfer and export crates (`transfer-*`) call this helper to guarantee offline vault
/// audio containers are never exported or exposed to playlist transfer workbenches.
#[must_use]
pub fn is_vault_path(path: &Path) -> bool {
    if is_vault_path_direct(path) {
        return true;
    }
    if let Ok(canon) = fs::canonicalize(path) {
        if is_vault_path_direct(&canon) {
            return true;
        }
    }
    // Check direct symlink target (including dangling symlinks pointing into a vault).
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        if let Ok(target) = fs::read_link(path) {
            let resolved = if target.is_absolute() {
                target
            } else {
                path.parent()
                    .map_or_else(|| target.clone(), |parent| parent.join(&target))
            };
            if is_vault_path_direct(&resolved) || is_vault_path_via_existing_ancestor(&resolved) {
                return true;
            }
        }
    }
    // Check deepest existing ancestor canonicalization (covers non-existent files under a
    // symlinked directory pointing into a protected vault).
    is_vault_path_via_existing_ancestor(path)
}

fn is_vault_path_via_existing_ancestor(path: &Path) -> bool {
    let mut suffix = Vec::new();
    let mut cur = path;
    while !cur.exists() {
        let Some(name) = cur.file_name() else {
            return false;
        };
        suffix.push(name.to_os_string());
        let Some(parent) = cur.parent() else {
            return false;
        };
        if parent.as_os_str().is_empty() {
            return false;
        }
        cur = parent;
    }
    let Ok(mut canon) = fs::canonicalize(cur) else {
        return false;
    };
    for part in suffix.into_iter().rev() {
        canon.push(part);
    }
    is_vault_path_direct(&canon)
}

fn is_vault_path_direct(path: &Path) -> bool {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        if ext.eq_ignore_ascii_case(VAULT_FILE_EXT) {
            return true;
        }
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if lower == VAULT_NO_EXPORT_MARKER
            || lower.ends_with(".zlof")
            || lower.contains(".zlof.part")
        {
            return true;
        }
    }
    for comp in path.components() {
        if let Component::Normal(seg) = comp {
            if let Some(s) = seg.to_str() {
                if s.eq_ignore_ascii_case(VAULT_DIR_NAME) || s == VAULT_NO_EXPORT_MARKER {
                    return true;
                }
            }
        }
    }
    // Check ancestor directories on disk for `.zerolog-no-export` marker files.
    let mut ancestor = if path.is_dir() {
        Some(path)
    } else {
        path.parent()
    };
    while let Some(dir) = ancestor {
        if dir.join(VAULT_NO_EXPORT_MARKER).exists() {
            return true;
        }
        ancestor = dir.parent();
    }
    false
}

/// Rejects export attempts targeting any protected offline vault path.
pub fn ensure_export_allowed(path: &Path) -> Result<(), OfflineError> {
    if is_vault_path(path) {
        return Err(OfflineError::ExportBlocked {
            path: redact_path(path),
        });
    }
    Ok(())
}

/// Parsed binary header of a `ZLOF` v1 encrypted container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultHeader {
    /// Format version (must equal [`VAULT_FORMAT_VERSION`]).
    pub version: u16,
    /// Reserved flags (must be `0`).
    pub flags: u16,
    /// Maximum plaintext chunk size in bytes (`1..=MAX_CHUNK_SIZE`).
    pub chunk_size: u32,
    /// Domain-separated SHA-256 provider scope hash.
    pub provider_scope_hash: [u8; 32],
    /// Domain-separated SHA-256 account scope hash.
    pub account_scope_hash: [u8; 32],
    /// Domain-separated SHA-256 object ID hash.
    pub object_id_hash: [u8; 32],
    /// Exact plaintext length in bytes (authenticated in the final chunk's AAD).
    pub total_plaintext_len: u64,
    /// Exact total chunk count (`>= 1`, authenticated in the final chunk's AAD).
    pub total_chunks: u64,
}

impl VaultHeader {
    /// Serializes the fixed 124-byte `ZLOF` v1 header.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; VAULT_HEADER_LEN] {
        let mut buf = [0u8; VAULT_HEADER_LEN];
        buf[0..4].copy_from_slice(&VAULT_MAGIC);
        buf[4..6].copy_from_slice(&self.version.to_le_bytes());
        buf[6..8].copy_from_slice(&self.flags.to_le_bytes());
        buf[8..12].copy_from_slice(&self.chunk_size.to_le_bytes());
        buf[12..44].copy_from_slice(&self.provider_scope_hash);
        buf[44..76].copy_from_slice(&self.account_scope_hash);
        buf[76..108].copy_from_slice(&self.object_id_hash);
        buf[108..116].copy_from_slice(&self.total_plaintext_len.to_le_bytes());
        buf[116..124].copy_from_slice(&self.total_chunks.to_le_bytes());
        buf
    }

    /// Parses and structurally validates a 124-byte `ZLOF` v1 header.
    pub fn from_bytes(buf: &[u8; VAULT_HEADER_LEN]) -> Result<Self, OfflineError> {
        if buf[0..4] != VAULT_MAGIC {
            return Err(OfflineError::VaultCorrupted {
                reason: "invalid vault magic header (expected ZLOF)".to_owned(),
            });
        }
        let version = u16::from_le_bytes([buf[4], buf[5]]);
        if version != VAULT_FORMAT_VERSION {
            return Err(OfflineError::VaultCorrupted {
                reason: format!("unsupported vault format version {version}"),
            });
        }
        let flags = u16::from_le_bytes([buf[6], buf[7]]);
        if flags != 0 {
            return Err(OfflineError::VaultCorrupted {
                reason: format!("unsupported non-zero vault header flags {flags:#x}"),
            });
        }
        let chunk_size = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        if chunk_size == 0 || (chunk_size as usize) > MAX_CHUNK_SIZE {
            return Err(OfflineError::VaultCorrupted {
                reason: format!("invalid vault chunk_size {chunk_size}"),
            });
        }
        let mut provider_scope_hash = [0u8; 32];
        provider_scope_hash.copy_from_slice(&buf[12..44]);
        let mut account_scope_hash = [0u8; 32];
        account_scope_hash.copy_from_slice(&buf[44..76]);
        let mut object_id_hash = [0u8; 32];
        object_id_hash.copy_from_slice(&buf[76..108]);
        let total_plaintext_len = u64::from_le_bytes(buf[108..116].try_into().unwrap());
        let total_chunks = u64::from_le_bytes(buf[116..124].try_into().unwrap());
        if total_chunks == 0 {
            return Err(OfflineError::VaultCorrupted {
                reason: "vault header total_chunks must be >= 1".to_owned(),
            });
        }
        Ok(Self {
            version,
            flags,
            chunk_size,
            provider_scope_hash,
            account_scope_hash,
            object_id_hash,
            total_plaintext_len,
            total_chunks,
        })
    }
}

/// Metadata summary returned after writing or verifying a vault container.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultObjectMetadata {
    /// Logical object identifier.
    pub object_id: String,
    /// Exact plaintext payload length in bytes.
    pub plaintext_len: u64,
    /// On-disk encrypted container size in bytes.
    pub encrypted_file_len: u64,
    /// Number of authenticated AES-256-GCM chunks written/verified.
    pub total_chunks: u64,
}

fn build_chunk_aad(
    header: &VaultHeader,
    chunk_index: u64,
    is_final: bool,
    plaintext_len: u32,
    final_totals: Option<(u64, u64)>,
) -> Vec<u8> {
    let cap = if final_totals.is_some() { 137 } else { 121 };
    let mut aad = Vec::with_capacity(cap);
    aad.extend_from_slice(&VAULT_MAGIC);
    aad.extend_from_slice(&header.version.to_le_bytes());
    aad.extend_from_slice(&header.flags.to_le_bytes());
    aad.extend_from_slice(&header.chunk_size.to_le_bytes());
    aad.extend_from_slice(&header.provider_scope_hash);
    aad.extend_from_slice(&header.account_scope_hash);
    aad.extend_from_slice(&header.object_id_hash);
    aad.extend_from_slice(&chunk_index.to_le_bytes());
    aad.push(u8::from(is_final));
    aad.extend_from_slice(&plaintext_len.to_le_bytes());
    if let Some((total_chunks, total_plaintext_len)) = final_totals {
        aad.extend_from_slice(&total_chunks.to_le_bytes());
        aad.extend_from_slice(&total_plaintext_len.to_le_bytes());
    }
    aad
}

fn create_private_dir_all(root: &Path, dir: &Path) -> Result<(), OfflineError> {
    reject_symlinks_under(root, dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        use std::os::unix::fs::PermissionsExt;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(dir).map_err(|e| OfflineError::Io {
            operation: "create_private_dir".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        // Ensure final leaf directory has strict 0o700 permissions regardless of umask.
        let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir).map_err(|e| OfflineError::Io {
            operation: "create_private_dir".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
    }
    reject_symlinks_under(root, dir)?;
    Ok(())
}

fn open_read_nofollow(path: &Path, object_id: &str) -> Result<File, OfflineError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
            .open(path)
            .map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    OfflineError::NotFound {
                        item_id: object_id.to_owned(),
                    }
                } else if e.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error()) {
                    OfflineError::SymlinkRejected {
                        path: redact_path(path),
                    }
                } else {
                    OfflineError::Io {
                        operation: "open_vault_object".to_owned(),
                        message: redact_path(Path::new(&e.to_string())),
                    }
                }
            })
    }
    #[cfg(not(unix))]
    {
        File::open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                OfflineError::NotFound {
                    item_id: object_id.to_owned(),
                }
            } else {
                OfflineError::Io {
                    operation: "open_vault_object".to_owned(),
                    message: redact_path(Path::new(&e.to_string())),
                }
            }
        })
    }
}

pub(crate) fn create_private_new_file(path: &Path) -> Result<File, OfflineError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(|e| OfflineError::Io {
                operation: "create_private_file".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(path)
            .map_err(|e| OfflineError::Io {
                operation: "create_private_file".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })
    }
}

pub(crate) fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        if let Ok(dir) = File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn ensure_no_export_marker(root: &Path, dir: &Path) -> Result<(), OfflineError> {
    let marker = dir.join(VAULT_NO_EXPORT_MARKER);
    reject_symlinks_under(root, &marker)?;
    if !marker.exists() {
        let mut f = create_private_new_file(&marker)?;
        f.write_all(NO_EXPORT_MARKER_CONTENT)
            .map_err(|e| OfflineError::Io {
                operation: "write_no_export_marker".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
        f.sync_all().map_err(|e| OfflineError::Io {
            operation: "sync_no_export_marker".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        sync_parent_dir(&marker);
    }
    Ok(())
}

/// Authenticated streaming AES-256-GCM vault partitioned by `(edition, provider, account)`.
pub struct EncryptedVault {
    root_dir: PathBuf,
    vault_dir: PathBuf,
    edition: ActiveEdition,
    key_store: Arc<dyn VaultKeyStore>,
    chunk_size: usize,
    runtime_mode: VaultRuntimeMode,
}

impl fmt::Debug for EncryptedVault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EncryptedVault")
            .field("edition", &self.edition)
            .field("chunk_size", &self.chunk_size)
            .field("key_store_kind", &self.key_store.store_kind())
            .field("runtime_mode", &self.runtime_mode)
            .finish()
    }
}

impl EncryptedVault {
    /// Opens an [`EncryptedVault`] in strict [`VaultRuntimeMode::Production`], unconditionally
    /// rejecting any insecure or mock [`VaultKeyStore`].
    pub fn open_production(
        root_dir: impl Into<PathBuf>,
        edition: ActiveEdition,
        key_store: Arc<dyn VaultKeyStore>,
    ) -> Result<Self, OfflineError> {
        Self::new(
            root_dir,
            edition,
            key_store,
            DEFAULT_CHUNK_SIZE,
            VaultRuntimeMode::Production,
        )
    }

    /// Creates or opens an [`EncryptedVault`] with an explicit [`VaultRuntimeMode`] and
    /// bounded chunk size (`1..=MAX_CHUNK_SIZE`).
    pub fn new(
        root_dir: impl Into<PathBuf>,
        edition: ActiveEdition,
        key_store: Arc<dyn VaultKeyStore>,
        chunk_size: usize,
        runtime_mode: VaultRuntimeMode,
    ) -> Result<Self, OfflineError> {
        if runtime_mode == VaultRuntimeMode::Production
            && key_store.security_level() != KeyStoreSecurityLevel::HardwareBackedOsKeyring
        {
            return Err(OfflineError::InsecureKeyStoreRejected {
                store_kind: key_store.store_kind().to_owned(),
            });
        }
        if chunk_size == 0 || chunk_size > MAX_CHUNK_SIZE {
            return Err(OfflineError::ChunkSizeExceeded {
                size: chunk_size,
                max_size: MAX_CHUNK_SIZE,
            });
        }

        let root_dir = root_dir.into();
        if let Ok(meta) = fs::symlink_metadata(&root_dir) {
            if meta.file_type().is_symlink() {
                return Err(OfflineError::SymlinkRejected {
                    path: redact_path(&root_dir),
                });
            }
        }
        if !root_dir.exists() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                let mut b = fs::DirBuilder::new();
                b.recursive(true).mode(0o700);
                b.create(&root_dir).map_err(|e| OfflineError::Io {
                    operation: "create_vault_root".to_owned(),
                    message: redact_path(Path::new(&e.to_string())),
                })?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(&root_dir).map_err(|e| OfflineError::Io {
                    operation: "create_vault_root".to_owned(),
                    message: redact_path(Path::new(&e.to_string())),
                })?;
            }
        }

        let vault_dir = root_dir.join(VAULT_DIR_NAME);
        create_private_dir_all(&root_dir, &vault_dir)?;
        ensure_no_export_marker(&root_dir, &vault_dir)?;

        Ok(Self {
            root_dir,
            vault_dir,
            edition,
            key_store,
            chunk_size,
            runtime_mode,
        })
    }

    /// Returns the vault root directory (`<root_dir>/offline-vault`).
    #[must_use]
    pub fn vault_dir(&self) -> &Path {
        &self.vault_dir
    }

    /// Returns the compiled edition bound to this vault.
    #[must_use]
    pub const fn edition(&self) -> ActiveEdition {
        self.edition
    }

    /// Returns the configured bounded chunk size (`<= 64 KiB`).
    #[must_use]
    pub const fn chunk_size(&self) -> usize {
        self.chunk_size
    }

    /// Computes the deterministic, traversal-safe directory for `(edition, provider, account)`.
    pub fn account_dir(&self, scope: &KeyScope) -> Result<PathBuf, OfflineError> {
        self.verify_scope_edition(scope)?;
        let ed_dir = self.edition.as_str();
        let prov_hex = hex::encode(scope.provider_scope_hash());
        let acct_hex = hex::encode(scope.account_scope_hash());
        let dir = self
            .vault_dir
            .join(ed_dir)
            .join(&prov_hex[..32])
            .join(&acct_hex[..32]);
        reject_symlinks_under(&self.root_dir, &dir)?;
        Ok(dir)
    }

    /// Ensures the scoped account directory exists with private permissions and `.zerolog-no-export`.
    pub fn ensure_account_dir(&self, scope: &KeyScope) -> Result<PathBuf, OfflineError> {
        let dir = self.account_dir(scope)?;
        create_private_dir_all(&self.root_dir, &dir)?;
        ensure_no_export_marker(&self.root_dir, &dir)?;
        Ok(dir)
    }

    /// Computes the deterministic, traversal-safe container path `<object_hash>.zlof`.
    pub fn object_path(&self, scope: &KeyScope, object_id: &str) -> Result<PathBuf, OfflineError> {
        validate_safe_identifier("object_id", object_id)?;
        let dir = self.account_dir(scope)?;
        let obj_hex = hex::encode(object_id_hash(object_id));
        let path = dir.join(format!("{}.{VAULT_FILE_EXT}", &obj_hex[..40]));
        reject_symlinks_under(&self.root_dir, &path)?;
        Ok(path)
    }

    /// Starts a streaming encrypted write into a `0o600` `.part` file that atomically renames
    /// to `<object_hash>.zlof` only when [`StreamingVaultWriter::finish`] succeeds.
    ///
    /// Zero plaintext is ever written to disk. Dropping the writer before `finish()` deletes
    /// the `.part` file automatically.
    pub fn begin_write(
        &self,
        scope: &KeyScope,
        object_id: &str,
    ) -> Result<StreamingVaultWriter, OfflineError> {
        validate_safe_identifier("object_id", object_id)?;
        let account_dir = self.ensure_account_dir(scope)?;
        let final_path = self.object_path(scope, object_id)?;
        let obj_hex = hex::encode(object_id_hash(object_id));
        let part_path = account_dir.join(format!(
            "{}.{VAULT_FILE_EXT}.part.{}",
            &obj_hex[..40],
            Uuid::new_v4().simple()
        ));
        reject_symlinks_under(&self.root_dir, &part_path)?;

        let key = self.key_store.get_or_create_key(scope)?;
        let cipher = Aes256Gcm::new(key.as_bytes().into());

        let header = VaultHeader {
            version: VAULT_FORMAT_VERSION,
            flags: 0,
            chunk_size: self.chunk_size as u32,
            provider_scope_hash: scope.provider_scope_hash(),
            account_scope_hash: scope.account_scope_hash(),
            object_id_hash: object_id_hash(object_id),
            total_plaintext_len: 0,
            total_chunks: 1,
        };

        let mut file = create_private_new_file(&part_path)?;
        file.write_all(&header.to_bytes())
            .map_err(|e| OfflineError::Io {
                operation: "write_header_placeholder".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;

        Ok(StreamingVaultWriter {
            root_dir: self.root_dir.clone(),
            part_path,
            final_path,
            object_id: object_id.to_owned(),
            header,
            cipher,
            file: Some(file),
            pending: Zeroizing::new(Vec::with_capacity(self.chunk_size)),
            chunk_index: 0,
            total_plaintext_len: 0,
            used_nonces: HashSet::new(),
            finished: false,
        })
    }

    /// Streams plaintext from `reader` directly into an authenticated encrypted container
    /// using bounded memory (`<= chunk_size`).
    pub fn write_from_reader<R: Read>(
        &self,
        scope: &KeyScope,
        object_id: &str,
        mut reader: R,
    ) -> Result<VaultObjectMetadata, OfflineError> {
        let mut writer = self.begin_write(scope, object_id)?;
        let mut scratch = Zeroizing::new(vec![0u8; self.chunk_size]);
        loop {
            let n = reader.read(&mut scratch).map_err(|e| OfflineError::Io {
                operation: "read_plaintext_source".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            if n == 0 {
                break;
            }
            writer.write_plaintext(&scratch[..n])?;
        }
        writer.finish()
    }

    /// Opens a streaming decrypting reader (`impl std::io::Read`) that verifies every chunk's
    /// AES-256-GCM authentication tag and AAD BEFORE yielding plaintext bytes.
    pub fn open_decrypt_reader(
        &self,
        scope: &KeyScope,
        object_id: &str,
    ) -> Result<VaultDecryptReader, OfflineError> {
        validate_safe_identifier("object_id", object_id)?;
        let path = self.object_path(scope, object_id)?;
        reject_symlinks_under(&self.root_dir, &path)?;

        let key = self
            .key_store
            .load_key(scope)?
            .ok_or_else(|| OfflineError::VaultCryptoError {
                message: "vault key not found for requested account scope".to_owned(),
            })?;

        let mut file = open_read_nofollow(&path, object_id)?;

        let mut raw_header = [0u8; VAULT_HEADER_LEN];
        file.read_exact(&mut raw_header).map_err(|_| {
            OfflineError::VaultCorrupted {
                reason: "truncated vault container header".to_owned(),
            }
        })?;
        let header = VaultHeader::from_bytes(&raw_header)?;

        // Constant-time verification of header scope bindings before attempting decryption.
        let expected_provider = scope.provider_scope_hash();
        let expected_account = scope.account_scope_hash();
        let expected_object = object_id_hash(object_id);
        let scope_ok = bool::from(
            header.provider_scope_hash.ct_eq(&expected_provider)
                & header.account_scope_hash.ct_eq(&expected_account)
                & header.object_id_hash.ct_eq(&expected_object),
        );
        if !scope_ok {
            return Err(OfflineError::VaultCorrupted {
                reason: "vault container scope header does not match requested (edition, provider, account, object)"
                    .to_owned(),
            });
        }

        let cipher = Aes256Gcm::new(key.as_bytes().into());
        Ok(VaultDecryptReader {
            file,
            header,
            cipher,
            next_chunk_index: 0,
            plaintext_yielded: 0,
            finished: false,
            buf: Zeroizing::new(Vec::new()),
            buf_pos: 0,
        })
    }

    /// Streams through the entire vault container in bounded memory (`<= 64 KiB`), verifying
    /// every chunk's authentication tag, ordering, and final-chunk completeness without
    /// writing or retaining plaintext.
    pub fn verify_object(
        &self,
        scope: &KeyScope,
        object_id: &str,
    ) -> Result<VaultObjectMetadata, OfflineError> {
        let path = self.object_path(scope, object_id)?;
        let encrypted_file_len = fs::metadata(&path)
            .map_err(|e| OfflineError::Io {
                operation: "stat_vault_object".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?
            .len();

        let mut reader = self.open_decrypt_reader(scope, object_id)?;
        let expected_len = reader.header().total_plaintext_len;
        let expected_chunks = reader.header().total_chunks;
        let mut scratch = Zeroizing::new(vec![0u8; MAX_CHUNK_SIZE]);
        let mut verified_bytes: u64 = 0;

        loop {
            let n = reader
                .read(&mut scratch)
                .map_err(|e| OfflineError::VaultCorrupted {
                    reason: e.to_string(),
                })?;
            if n == 0 {
                break;
            }
            verified_bytes = verified_bytes.saturating_add(n as u64);
        }

        if verified_bytes != expected_len {
            return Err(OfflineError::VaultCorrupted {
                reason: format!(
                    "verified plaintext length {verified_bytes} != header total_plaintext_len {expected_len}"
                ),
            });
        }

        Ok(VaultObjectMetadata {
            object_id: object_id.to_owned(),
            plaintext_len: verified_bytes,
            encrypted_file_len,
            total_chunks: expected_chunks,
        })
    }

    /// Deletes a single encrypted vault container if present (idempotent).
    pub fn delete_object(&self, scope: &KeyScope, object_id: &str) -> Result<bool, OfflineError> {
        let path = self.object_path(scope, object_id)?;
        reject_symlinks_under(&self.root_dir, &path)?;
        if path.exists() {
            fs::remove_file(&path).map_err(|e| OfflineError::Io {
                operation: "delete_vault_object".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            sync_parent_dir(&path);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Returns `true` if the encrypted container file for `(scope, object_id)` exists.
    pub fn object_exists(&self, scope: &KeyScope, object_id: &str) -> Result<bool, OfflineError> {
        let path = self.object_path(scope, object_id)?;
        reject_symlinks_under(&self.root_dir, &path)?;
        Ok(path.exists())
    }

    /// Removes all orphaned `*.part*` files inside the scoped account directory.
    ///
    /// Returns the number of cleaned-up partial files.
    pub fn cleanup_part_files(&self, scope: &KeyScope) -> Result<usize, OfflineError> {
        let dir = self.account_dir(scope)?;
        if !dir.exists() {
            return Ok(0);
        }
        reject_symlinks_under(&self.root_dir, &dir)?;
        let mut removed = 0usize;
        for entry in fs::read_dir(&dir).map_err(|e| OfflineError::Io {
            operation: "read_account_dir".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })? {
            let entry = entry.map_err(|e| OfflineError::Io {
                operation: "read_account_dir_entry".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            let path = entry.path();
            reject_symlinks_under(&self.root_dir, &path)?;
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.contains(".part") || name.contains(".tmp.") {
                    fs::remove_file(&path).map_err(|e| OfflineError::Io {
                        operation: "remove_part_file".to_owned(),
                        message: redact_path(Path::new(&e.to_string())),
                    })?;
                    removed += 1;
                }
            }
        }
        if removed > 0 {
            sync_parent_dir(&dir.join(VAULT_NO_EXPORT_MARKER));
        }
        Ok(removed)
    }

    /// Wipes all encrypted objects, partial files, manifests, and vault keys belonging
    /// strictly to `scope`, leaving all other accounts, providers, and unrelated local
    /// user-owned media untouched.
    pub fn wipe_account_scope(&self, scope: &KeyScope) -> Result<(), OfflineError> {
        self.verify_scope_edition(scope)?;
        // Delete cryptographic key first so any residual bytes become permanently unreadable.
        self.key_store.delete_key(scope)?;
        let dir = self.account_dir(scope)?;
        if dir.exists() {
            reject_symlinks_under(&self.root_dir, &dir)?;
            // Walk children verifying no symlinks before removing.
            for entry in fs::read_dir(&dir).map_err(|e| OfflineError::Io {
                operation: "wipe_read_dir".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })? {
                let entry = entry.map_err(|e| OfflineError::Io {
                    operation: "wipe_read_entry".to_owned(),
                    message: redact_path(Path::new(&e.to_string())),
                })?;
                let p = entry.path();
                reject_symlinks_under(&self.root_dir, &p)?;
                if p.is_file() {
                    fs::remove_file(&p).map_err(|e| OfflineError::Io {
                        operation: "wipe_remove_file".to_owned(),
                        message: redact_path(Path::new(&e.to_string())),
                    })?;
                }
            }
            fs::remove_dir(&dir).map_err(|e| OfflineError::Io {
                operation: "wipe_remove_dir".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
            sync_parent_dir(&dir);
        }
        Ok(())
    }

    fn verify_scope_edition(&self, scope: &KeyScope) -> Result<(), OfflineError> {
        if scope.edition != self.edition.as_str() {
            return Err(OfflineError::EditionIsolationViolation {
                active_edition: self.edition.as_str().to_owned(),
                requested_provider: format!("{}:{}", scope.edition, scope.provider),
            });
        }
        Ok(())
    }
}

/// Bounded-memory streaming writer for a `ZLOF` v1 AES-256-GCM container.
///
/// Automatically deletes the `.part` file and zeroizes buffered plaintext if dropped
/// without completing [`Self::finish`].
pub struct StreamingVaultWriter {
    root_dir: PathBuf,
    part_path: PathBuf,
    final_path: PathBuf,
    object_id: String,
    header: VaultHeader,
    cipher: Aes256Gcm,
    file: Option<File>,
    pending: Zeroizing<Vec<u8>>,
    chunk_index: u64,
    total_plaintext_len: u64,
    used_nonces: HashSet<[u8; GCM_NONCE_LEN]>,
    finished: bool,
}

impl StreamingVaultWriter {
    /// Appends plaintext bytes, encrypting and flushing full chunks (`<= chunk_size`)
    /// directly to the `.part` file without ever buffering the entire object in RAM.
    pub fn write_plaintext(&mut self, mut data: &[u8]) -> Result<(), OfflineError> {
        let max_chunk = self.header.chunk_size as usize;
        while !data.is_empty() {
            // If pending buffer is already full AND more plaintext is arriving, we know
            // the pending chunk is NOT the final chunk -> encrypt and flush immediately.
            if self.pending.len() == max_chunk {
                let to_flush = std::mem::take(&mut *self.pending);
                let mut zeroizing_chunk = Zeroizing::new(to_flush);
                self.flush_chunk(&zeroizing_chunk, false, None)?;
                zeroizing_chunk.zeroize();
                self.pending.reserve(max_chunk);
            }

            let space = max_chunk - self.pending.len();
            let take = space.min(data.len());
            self.pending.extend_from_slice(&data[..take]);
            self.total_plaintext_len = self.total_plaintext_len.saturating_add(take as u64);
            data = &data[take..];
        }
        Ok(())
    }

    /// Returns total plaintext bytes accepted so far.
    #[must_use]
    pub const fn bytes_written(&self) -> u64 {
        self.total_plaintext_len
    }

    /// Finalizes the stream: encrypts the final authenticated chunk (binding `total_chunks`
    /// and `total_plaintext_len` in AAD), writes the finalized header, `sync_all()`s, and
    /// atomically renames `.part` -> `.zlof`.
    pub fn finish(mut self) -> Result<VaultObjectMetadata, OfflineError> {
        let total_chunks = self.chunk_index + 1;
        let total_plaintext_len = self.total_plaintext_len;
        let final_chunk = Zeroizing::new(std::mem::take(&mut *self.pending));

        self.flush_chunk(
            &final_chunk,
            true,
            Some((total_chunks, total_plaintext_len)),
        )?;

        self.header.total_chunks = total_chunks;
        self.header.total_plaintext_len = total_plaintext_len;

        let mut file = self.file.take().ok_or_else(|| OfflineError::Io {
            operation: "finish_vault_writer".to_owned(),
            message: "vault writer file handle already closed".to_owned(),
        })?;

        file.seek(SeekFrom::Start(0)).map_err(|e| OfflineError::Io {
            operation: "seek_vault_header".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        file.write_all(&self.header.to_bytes())
            .map_err(|e| OfflineError::Io {
                operation: "write_final_vault_header".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;
        file.sync_all().map_err(|e| OfflineError::Io {
            operation: "sync_vault_part".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        let encrypted_file_len = file
            .metadata()
            .map_err(|e| OfflineError::Io {
                operation: "stat_vault_part".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?
            .len();
        drop(file);

        reject_symlinks_under(&self.root_dir, &self.final_path)?;
        fs::rename(&self.part_path, &self.final_path).map_err(|e| OfflineError::Io {
            operation: "atomic_rename_vault_object".to_owned(),
            message: redact_path(Path::new(&e.to_string())),
        })?;
        sync_parent_dir(&self.final_path);

        self.finished = true;
        Ok(VaultObjectMetadata {
            object_id: self.object_id.clone(),
            plaintext_len: total_plaintext_len,
            encrypted_file_len,
            total_chunks,
        })
    }

    /// Explicitly aborts the streaming write and removes the `.part` file immediately.
    pub fn abort(mut self) {
        self.cleanup_incomplete();
    }

    fn flush_chunk(
        &mut self,
        plaintext: &[u8],
        is_final: bool,
        final_totals: Option<(u64, u64)>,
    ) -> Result<(), OfflineError> {
        let plaintext_len = u32::try_from(plaintext.len()).map_err(|_| {
            OfflineError::ChunkSizeExceeded {
                size: plaintext.len(),
                max_size: MAX_CHUNK_SIZE,
            }
        })?;
        if plaintext.len() > MAX_CHUNK_SIZE {
            return Err(OfflineError::ChunkSizeExceeded {
                size: plaintext.len(),
                max_size: MAX_CHUNK_SIZE,
            });
        }

        // Generate a fresh 96-bit CSPRNG nonce and double-check uniqueness within this stream.
        let mut nonce_bytes = [0u8; GCM_NONCE_LEN];
        loop {
            getrandom::getrandom(&mut nonce_bytes).map_err(|e| OfflineError::VaultCryptoError {
                message: format!("OS CSPRNG failure generating chunk nonce: {e}"),
            })?;
            if self.used_nonces.insert(nonce_bytes) {
                break;
            }
        }

        let aad = build_chunk_aad(
            &self.header,
            self.chunk_index,
            is_final,
            plaintext_len,
            final_totals,
        );

        let ciphertext = self
            .cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| OfflineError::VaultCryptoError {
                message: "AES-256-GCM chunk encryption failed".to_owned(),
            })?;

        let ct_len = u32::try_from(ciphertext.len()).map_err(|_| OfflineError::VaultCryptoError {
            message: "encrypted chunk length overflow".to_owned(),
        })?;

        let file = self.file.as_mut().ok_or_else(|| OfflineError::Io {
            operation: "write_vault_chunk".to_owned(),
            message: "vault writer closed".to_owned(),
        })?;

        file.write_all(&self.chunk_index.to_le_bytes())
            .and_then(|()| file.write_all(&[u8::from(is_final)]))
            .and_then(|()| file.write_all(&ct_len.to_le_bytes()))
            .and_then(|()| file.write_all(&nonce_bytes))
            .and_then(|()| file.write_all(&ciphertext))
            .map_err(|e| OfflineError::Io {
                operation: "write_vault_chunk".to_owned(),
                message: redact_path(Path::new(&e.to_string())),
            })?;

        self.chunk_index = self.chunk_index.saturating_add(1);
        Ok(())
    }

    fn cleanup_incomplete(&mut self) {
        self.pending.zeroize();
        self.file.take();
        if !self.finished && self.part_path.exists() {
            let _ = fs::remove_file(&self.part_path);
        }
        self.finished = true;
    }
}

impl Drop for StreamingVaultWriter {
    fn drop(&mut self) {
        if !self.finished {
            self.cleanup_incomplete();
        }
    }
}

/// Streaming authenticated decryptor for a `ZLOF` v1 container.
///
/// Verifies every chunk's AES-256-GCM tag and AAD before yielding any plaintext bytes.
/// Plaintext chunk buffers are zeroized on chunk advance and on [`Drop`].
pub struct VaultDecryptReader {
    file: File,
    header: VaultHeader,
    cipher: Aes256Gcm,
    next_chunk_index: u64,
    plaintext_yielded: u64,
    finished: bool,
    buf: Zeroizing<Vec<u8>>,
    buf_pos: usize,
}

impl VaultDecryptReader {
    /// Returns the parsed container header.
    #[must_use]
    pub const fn header(&self) -> &VaultHeader {
        &self.header
    }

    fn load_next_chunk(&mut self) -> io::Result<bool> {
        self.buf.zeroize();
        self.buf.clear();
        self.buf_pos = 0;

        if self.finished {
            return Ok(false);
        }

        // Read chunk record prefix: chunk_index(8) + is_final(1) + ct_len(4) + nonce(12) = 25 bytes
        let mut prefix = [0u8; 25];
        if let Err(e) = self.file.read_exact(&mut prefix) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "truncated vault stream before authenticated final chunk (expected chunk {}): {e}",
                    self.next_chunk_index
                ),
            ));
        }

        let chunk_index = u64::from_le_bytes(prefix[0..8].try_into().unwrap());
        let is_final_byte = prefix[8];
        let ct_len = u32::from_le_bytes(prefix[9..13].try_into().unwrap()) as usize;
        let nonce_bytes: [u8; GCM_NONCE_LEN] = prefix[13..25].try_into().unwrap();

        if chunk_index != self.next_chunk_index {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "chunk reordering or duplication detected: expected index {}, got {chunk_index}",
                    self.next_chunk_index
                ),
            ));
        }

        let is_final = match is_final_byte {
            0 => false,
            1 => true,
            other => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid chunk final flag {other}"),
                ));
            }
        };

        let max_ct_len = (self.header.chunk_size as usize) + GCM_TAG_LEN;
        if ct_len < GCM_TAG_LEN || ct_len > max_ct_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("corrupted ciphertext chunk length {ct_len} (bounds {GCM_TAG_LEN}..={max_ct_len})"),
            ));
        }

        let mut ciphertext = vec![0u8; ct_len];
        self.file.read_exact(&mut ciphertext).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "truncated ciphertext payload inside vault chunk",
            )
        })?;

        let plaintext_len = (ct_len - GCM_TAG_LEN) as u32;
        let final_totals = if is_final {
            if chunk_index + 1 != self.header.total_chunks {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "final chunk index {} mismatches header total_chunks {}",
                        chunk_index, self.header.total_chunks
                    ),
                ));
            }
            Some((self.header.total_chunks, self.header.total_plaintext_len))
        } else {
            if chunk_index + 1 >= self.header.total_chunks {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "missing final chunk marker at expected end of container",
                ));
            }
            None
        };

        let aad = build_chunk_aad(
            &self.header,
            chunk_index,
            is_final,
            plaintext_len,
            final_totals,
        );

        // Verify AES-256-GCM tag BEFORE exposing plaintext to caller, and wrap immediately
        // in `Zeroizing` so every early-return/error path wipes plaintext bytes on drop.
        let plaintext = Zeroizing::new(
            self.cipher
                .decrypt(
                    Nonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: &ciphertext,
                        aad: &aad,
                    },
                )
                .map_err(|_| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "AES-256-GCM authentication tag verification failed (tampered ciphertext, header, AAD, or wrong account key)",
                    )
                })?,
        );

        self.plaintext_yielded = self.plaintext_yielded.saturating_add(plaintext.len() as u64);
        self.next_chunk_index = self.next_chunk_index.saturating_add(1);

        if is_final {
            if self.plaintext_yielded != self.header.total_plaintext_len {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "final decrypted length {} mismatches header {}",
                        self.plaintext_yielded, self.header.total_plaintext_len
                    ),
                ));
            }
            // Reject any trailing unauthenticated garbage bytes appended after the final chunk.
            let mut trailing = [0u8; 1];
            let extra = self.file.read(&mut trailing)?;
            if extra != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected trailing bytes after authenticated final vault chunk",
                ));
            }
            self.finished = true;
        }

        self.buf = plaintext;
        self.buf_pos = 0;
        Ok(true)
    }
}

impl Read for VaultDecryptReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.buf_pos >= self.buf.len() {
            if !self.load_next_chunk()? {
                return Ok(0);
            }
        }
        let avail = self.buf.len() - self.buf_pos;
        let to_copy = avail.min(out.len());
        out[..to_copy].copy_from_slice(&self.buf[self.buf_pos..self.buf_pos + to_copy]);
        self.buf_pos += to_copy;
        Ok(to_copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn open_decrypt_reader_and_nofollow_reject_symlinked_zlof() {
        use std::io::Cursor;
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().expect("tempdir");
        let edition = ActiveEdition::current();
        let ks = Arc::new(InMemoryTestKeyStore::new());
        let vault = EncryptedVault::new(
            tmp.path(),
            edition,
            ks,
            DEFAULT_CHUNK_SIZE,
            VaultRuntimeMode::TestFixture,
        )
        .expect("vault init");
        let scope = KeyScope::new(edition, "synthetic-unit", "acct-nofollow").expect("scope");

        // Write a real encrypted object, then relocate it and replace the vault path with a symlink.
        vault
            .write_from_reader(&scope, "target-obj", Cursor::new(b"secret audio payload"))
            .expect("write");
        let zlof_path = vault.object_path(&scope, "target-obj").expect("object path");
        let outside_copy = tmp.path().join("outside_real.zlof");
        fs::rename(&zlof_path, &outside_copy).expect("move zlof outside");
        symlink(&outside_copy, &zlof_path).expect("plant symlink");

        // 1. Atomic O_NOFOLLOW helper itself rejects the symlink without TOCTOU.
        let direct_err = open_read_nofollow(&zlof_path, "target-obj")
            .expect_err("O_NOFOLLOW must reject symlinked .zlof");
        assert!(
            matches!(direct_err, OfflineError::SymlinkRejected { .. }),
            "expected SymlinkRejected from O_NOFOLLOW, got {direct_err:?}"
        );

        // 2. High-level open_decrypt_reader rejects the symlinked .zlof.
        let reader_err = vault
            .open_decrypt_reader(&scope, "target-obj")
            .err()
            .expect("open_decrypt_reader must reject symlinked .zlof");
        assert!(
            matches!(reader_err, OfflineError::SymlinkRejected { .. }),
            "expected SymlinkRejected from open_decrypt_reader, got {reader_err:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn is_vault_path_blocks_symlink_indirection_into_vault_and_zlof() {
        use std::io::Cursor;
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().expect("tempdir");
        let edition = ActiveEdition::current();
        let ks = Arc::new(InMemoryTestKeyStore::new());
        let vault = EncryptedVault::new(
            tmp.path(),
            edition,
            ks,
            DEFAULT_CHUNK_SIZE,
            VaultRuntimeMode::TestFixture,
        )
        .expect("vault init");
        let scope = KeyScope::new(edition, "synthetic-unit", "acct-export-sym").expect("scope");
        vault
            .write_from_reader(&scope, "track-1", Cursor::new(b"protected bytes"))
            .expect("write");
        let zlof_path = vault.object_path(&scope, "track-1").expect("object path");

        let external_dir = tmp.path().join("user_exports");
        fs::create_dir_all(&external_dir).expect("create external dir");

        // 1. Harmless-looking symlink filename pointing directly to a `.zlof` file.
        let symlink_file = external_dir.join("playlist_export.json");
        symlink(&zlof_path, &symlink_file).expect("symlink to zlof");
        assert!(
            is_vault_path(&symlink_file),
            "symlink to .zlof MUST be detected as a vault path"
        );
        assert!(ensure_export_allowed(&symlink_file).is_err());

        // 2. Harmless-looking symlink directory pointing into `offline-vault`, targeting a new file.
        let symlink_dir = external_dir.join("innocent_dir");
        symlink(vault.vault_dir(), &symlink_dir).expect("symlink to vault dir");
        let new_file_via_symlink_dir = symlink_dir.join("new_export.json");
        assert!(
            is_vault_path(&new_file_via_symlink_dir),
            "non-existent path under symlinked vault dir MUST be blocked"
        );
        assert!(ensure_export_allowed(&new_file_via_symlink_dir).is_err());

        // 3. Dangling symlink pointing to a future `.zlof` inside vault.
        let dangling = external_dir.join("future_export.csv");
        symlink(vault.vault_dir().join("future.zlof"), &dangling).expect("dangling symlink");
        assert!(
            is_vault_path(&dangling),
            "dangling symlink targeting vault MUST be blocked"
        );
        assert!(ensure_export_allowed(&dangling).is_err());

        // 4. Legitimate normal user export file stays allowed.
        let safe_export = external_dir.join("legit_playlist.json");
        assert!(!is_vault_path(&safe_export));
        assert!(ensure_export_allowed(&safe_export).is_ok());
    }
}
