//! Atomic file writer with overwrite confirmation guard and vetted authenticated
//! export encryption (PBKDF2-HMAC-SHA256 + AES-256-GCM via `ring`, zero custom crypto).

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::num::NonZeroU32;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::error::FormatError;

/// Default PBKDF2-HMAC-SHA256 iteration count aligned with OWASP recommendations.
pub const DEFAULT_PBKDF2_ITERATIONS: u32 = 600_000;

/// Minimum PBKDF2-HMAC-SHA256 iteration count enforced when decrypting or encrypting.
pub const MIN_PBKDF2_ITERATIONS: u32 = 10_000;

/// Envelope identifier for authenticated ZeroLog Music encrypted exports.
pub const ENCRYPTED_EXPORT_FORMAT_V1: &str = "zerolog-transfer-enc-v1";

/// Options controlling [`atomic_write_file`] and [`atomic_write_with`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtomicWriteOptions {
    /// Must be explicitly `true` to overwrite an existing destination file.
    pub overwrite_confirmed: bool,
    /// Optional POSIX permission bits applied to the newly created file (default `0o600`).
    pub unix_mode: Option<u32>,
}

impl Default for AtomicWriteOptions {
    fn default() -> Self {
        Self {
            overwrite_confirmed: false,
            unix_mode: Some(0o600),
        }
    }
}

/// Atomically writes `data` to `path` via sibling temp file + `sync_all()` + atomic `rename()`.
pub fn atomic_write_file(
    path: &Path,
    data: &[u8],
    options: &AtomicWriteOptions,
) -> Result<(), FormatError> {
    atomic_write_with(path, options, |writer| {
        writer.write_all(data)?;
        Ok(())
    })
}

/// Streams content through `write_fn` into a sibling temporary file, calls `flush()` and
/// `sync_all()`, and atomically renames it into `path`.
///
/// Refuses to overwrite an existing file unless `options.overwrite_confirmed == true`.
/// Always cleans up the temporary file if an error occurs before rename.
pub fn atomic_write_with<F>(
    path: &Path,
    options: &AtomicWriteOptions,
    write_fn: F,
) -> Result<(), FormatError>
where
    F: FnOnce(&mut BufWriter<File>) -> Result<(), FormatError>,
{
    if path.exists() && !options.overwrite_confirmed {
        return Err(FormatError::OverwriteConfirmationRequired {
            path: path.display().to_string(),
        });
    }

    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let base_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export");
    let tmp_path = parent.join(format!(
        ".{base_name}.tmp-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ));

    let res = (|| -> Result<(), FormatError> {
        let file = create_temp_file(&tmp_path, options.unix_mode)?;
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        write_fn(&mut writer)?;
        writer.flush()?;
        let file = writer.into_inner().map_err(|e| FormatError::Io(e.into_error()))?;
        file.sync_all()?;
        drop(file);

        // Re-check overwrite guard immediately prior to rename (reduces TOCTOU window).
        if path.exists() && !options.overwrite_confirmed {
            return Err(FormatError::OverwriteConfirmationRequired {
                path: path.display().to_string(),
            });
        }
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    res
}

fn create_temp_file(path: &Path, unix_mode: Option<u32>) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if let Some(mode) = unix_mode {
            opts.mode(mode);
        }
    }
    #[cfg(not(unix))]
    let _ = unix_mode;
    opts.open(path)
}

/// Self-describing authenticated encryption envelope produced by [`encrypt_export_bytes`].
///
/// Uses vetted `ring` primitives only:
/// - Key derivation: `PBKDF2-HMAC-SHA256` with random 16-byte salt.
/// - AEAD cipher: `AES-256-GCM` with random 96-bit nonce and header-bound AAD.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedExportEnvelope {
    pub format: String,
    pub kdf: String,
    pub iterations: u32,
    pub cipher: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

impl EncryptedExportEnvelope {
    fn aad_bytes(&self) -> Vec<u8> {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.format, self.kdf, self.iterations, self.cipher, self.salt_b64, self.nonce_b64
        )
        .into_bytes()
    }
}

/// Encrypts serialized export bytes with a user passphrase using `ring` PBKDF2-HMAC-SHA256
/// and `AES-256-GCM` (default 600,000 PBKDF2 iterations).
pub fn encrypt_export_bytes(
    plaintext: &[u8],
    passphrase: &str,
) -> Result<EncryptedExportEnvelope, FormatError> {
    encrypt_export_bytes_with_iterations(plaintext, passphrase, DEFAULT_PBKDF2_ITERATIONS)
}

/// Encrypts serialized export bytes with an explicit PBKDF2 iteration count
/// (must be `>= MIN_PBKDF2_ITERATIONS`).
pub fn encrypt_export_bytes_with_iterations(
    plaintext: &[u8],
    passphrase: &str,
    iterations: u32,
) -> Result<EncryptedExportEnvelope, FormatError> {
    if passphrase.is_empty() {
        return Err(FormatError::Encryption(
            "encryption passphrase must not be empty".to_string(),
        ));
    }
    if iterations < MIN_PBKDF2_ITERATIONS {
        return Err(FormatError::Encryption(format!(
            "PBKDF2 iterations ({iterations}) below minimum safe floor ({MIN_PBKDF2_ITERATIONS})"
        )));
    }
    let iter_nz = NonZeroU32::new(iterations).ok_or_else(|| {
        FormatError::Encryption("PBKDF2 iterations must be non-zero".to_string())
    })?;

    let rng = SystemRandom::new();
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut salt)
        .map_err(|_| FormatError::Encryption("CSPRNG salt generation failed".to_string()))?;
    rng.fill(&mut nonce_bytes)
        .map_err(|_| FormatError::Encryption("CSPRNG nonce generation failed".to_string()))?;

    let mut key_bytes = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iter_nz,
        &salt,
        passphrase.as_bytes(),
        &mut *key_bytes,
    );

    let unbound = UnboundKey::new(&AES_256_GCM, &*key_bytes)
        .map_err(|_| FormatError::Encryption("failed to initialize AES-256-GCM key".to_string()))?;
    let key = LessSafeKey::new(unbound);

    let mut envelope = EncryptedExportEnvelope {
        format: ENCRYPTED_EXPORT_FORMAT_V1.to_string(),
        kdf: "pbkdf2-hmac-sha256".to_string(),
        iterations,
        cipher: "aes-256-gcm".to_string(),
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: String::new(),
    };
    let aad = Aad::from(envelope.aad_bytes());
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(nonce, aad, &mut in_out)
        .map_err(|_| FormatError::Encryption("AES-256-GCM encryption failed".to_string()))?;

    envelope.ciphertext_b64 = B64.encode(&in_out);
    Ok(envelope)
}

/// Decrypts and authenticates an [`EncryptedExportEnvelope`] back into plaintext bytes.
pub fn decrypt_export_bytes(
    envelope: &EncryptedExportEnvelope,
    passphrase: &str,
) -> Result<Zeroizing<Vec<u8>>, FormatError> {
    if envelope.format != ENCRYPTED_EXPORT_FORMAT_V1 {
        return Err(FormatError::Encryption(format!(
            "unsupported encrypted export format '{}'",
            envelope.format
        )));
    }
    if envelope.kdf != "pbkdf2-hmac-sha256" || envelope.cipher != "aes-256-gcm" {
        return Err(FormatError::Encryption(
            "unsupported KDF or AEAD cipher in export envelope".to_string(),
        ));
    }
    if envelope.iterations < MIN_PBKDF2_ITERATIONS {
        return Err(FormatError::Encryption(
            "envelope PBKDF2 iteration count is below minimum threshold".to_string(),
        ));
    }
    let iter_nz = NonZeroU32::new(envelope.iterations).ok_or_else(|| {
        FormatError::Encryption("invalid zero PBKDF2 iteration count".to_string())
    })?;

    let salt = B64
        .decode(&envelope.salt_b64)
        .map_err(|e| FormatError::Encryption(format!("invalid salt base64: {e}")))?;
    if salt.len() < 16 {
        return Err(FormatError::Encryption("salt shorter than 16 bytes".to_string()));
    }

    let nonce_vec = B64
        .decode(&envelope.nonce_b64)
        .map_err(|e| FormatError::Encryption(format!("invalid nonce base64: {e}")))?;
    let nonce_arr: [u8; NONCE_LEN] = nonce_vec
        .try_into()
        .map_err(|_| FormatError::Encryption("nonce must be exactly 12 bytes".to_string()))?;

    let mut ciphertext = B64
        .decode(&envelope.ciphertext_b64)
        .map_err(|e| FormatError::Encryption(format!("invalid ciphertext base64: {e}")))?;

    let mut key_bytes = Zeroizing::new([0u8; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iter_nz,
        &salt,
        passphrase.as_bytes(),
        &mut *key_bytes,
    );

    let unbound = UnboundKey::new(&AES_256_GCM, &*key_bytes)
        .map_err(|_| FormatError::Encryption("failed to initialize AES-256-GCM key".to_string()))?;
    let key = LessSafeKey::new(unbound);
    let aad = Aad::from(envelope.aad_bytes());
    let nonce = Nonce::assume_unique_for_key(nonce_arr);

    let plaintext = key
        .open_in_place(nonce, aad, &mut ciphertext)
        .map_err(|_| {
            FormatError::Encryption(
                "decryption authentication failed (wrong passphrase or tampered export)"
                    .to_string(),
            )
        })?;
    Ok(Zeroizing::new(plaintext.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn atomic_write_respects_overwrite_guard() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("library.json");

        atomic_write_file(&target, b"v1", &AtomicWriteOptions::default()).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"v1");

        // Second write without overwrite confirmation MUST fail and keep original content intact!
        let err = atomic_write_file(&target, b"v2", &AtomicWriteOptions::default()).unwrap_err();
        assert!(matches!(err, FormatError::OverwriteConfirmationRequired { .. }));
        assert_eq!(fs::read(&target).unwrap(), b"v1");

        // Explicit confirmation succeeds atomically
        atomic_write_file(
            &target,
            b"v2",
            &AtomicWriteOptions {
                overwrite_confirmed: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"v2");
    }

    #[test]
    fn authenticated_aes256_gcm_export_roundtrip_and_tamper_detection() {
        let payload = br#"{"schema_version":"1.0","playlists":[]}"#;
        let env =
            encrypt_export_bytes_with_iterations(payload, "correct-horse-battery", 10_000).unwrap();
        let dec = decrypt_export_bytes(&env, "correct-horse-battery").unwrap();
        assert_eq!(&*dec, payload);

        // Wrong passphrase must fail
        assert!(decrypt_export_bytes(&env, "wrong-passphrase").is_err());

        // Tampered header AAD must fail
        let mut tampered = env.clone();
        tampered.iterations += 1;
        assert!(decrypt_export_bytes(&tampered, "correct-horse-battery").is_err());

        // Tampered ciphertext must fail
        let mut tampered_ct = env;
        tampered_ct.ciphertext_b64.pop();
        tampered_ct.ciphertext_b64.push('A');
        assert!(decrypt_export_bytes(&tampered_ct, "correct-horse-battery").is_err());
    }
}
