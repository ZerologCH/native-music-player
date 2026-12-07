use std::fmt;
use std::ptr;
use std::sync::atomic::{compiler_fence, Ordering};

/// Placeholder emitted by [`SecretString`] whenever formatted via [`fmt::Debug`] or [`fmt::Display`].
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

/// Overwrites all bytes in `bytes` with zeroes using volatile writes and a
/// compiler fence so the store cannot be elided by the optimizer.
pub(crate) fn zeroize_bytes(bytes: &mut [u8]) {
    for byte in bytes.iter_mut() {
        // SAFETY: `byte` is a valid, aligned, mutable reference to an initialized `u8`.
        unsafe {
            ptr::write_volatile(byte, 0);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Overwrites the active UTF-8 buffer of `s` with NUL bytes (`0x00`, valid UTF-8).
pub(crate) fn zeroize_string(s: &mut str) {
    // SAFETY: Writing `0u8` (ASCII NUL) to every byte preserves valid UTF-8.
    let bytes = unsafe { s.as_bytes_mut() };
    zeroize_bytes(bytes);
}

/// Performs a constant-time equality comparison on two byte slices to avoid
/// timing side-channels when comparing secrets, OAuth `state` parameters, or
/// PKCE challenges.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let len_eq = a.len() == b.len();
    let max_len = a.len().max(b.len());
    let mut diff: u8 = 0;

    for i in 0..max_len {
        let ba = a.get(i).copied().unwrap_or(0);
        let bb = b.get(i).copied().unwrap_or(0);
        diff |= ba ^ bb;
    }

    len_eq && diff == 0
}

/// A wrapper around a sensitive string (such as an OAuth access token, refresh
/// token, or PKCE code verifier).
///
/// - [`fmt::Debug`] and [`fmt::Display`] always emit `"[REDACTED]"`.
/// - Deliberately does **not** implement `serde::Serialize` to prevent
///   accidental serialization into logs, telemetry, or configuration files.
/// - Overwrites its backing buffer with zeroes on [`Drop`].
#[derive(Clone)]
pub struct SecretString {
    inner: String,
}

impl SecretString {
    /// Wraps `secret` in a redacted, zeroizing [`SecretString`].
    pub fn new(secret: impl Into<String>) -> Self {
        Self {
            inner: secret.into(),
        }
    }

    /// Controlled internal accessor for the underlying secret material.
    ///
    /// Callers must never log, display, or persist the returned slice outside
    /// secure credential storage or authenticated HTTPS headers.
    #[inline]
    pub fn expose_secret(&self) -> &str {
        &self.inner
    }

    /// Returns the byte length of the underlying secret without exposing its value.
    #[inline]
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` if the underlying secret has zero length.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl From<String> for SecretString {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl From<&str> for SecretString {
    fn from(value: &str) -> Self {
        Self::new(value)
    }
}

impl PartialEq for SecretString {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(self.inner.as_bytes(), other.inner.as_bytes())
    }
}

impl Eq for SecretString {}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED_PLACEHOLDER)
    }
}

impl Drop for SecretString {
    fn drop(&mut self) {
        zeroize_string(&mut self.inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_and_display_never_leak_secret() {
        let raw = "super_secret_oauth_token_987654321";
        let secret = SecretString::new(raw);

        let dbg = format!("{secret:?}");
        let dbg_pretty = format!("{secret:#?}");
        let disp = format!("{secret}");

        assert_eq!(dbg, "[REDACTED]");
        assert_eq!(dbg_pretty, "[REDACTED]");
        assert_eq!(disp, "[REDACTED]");
        assert!(!dbg.contains(raw));
        assert!(!dbg_pretty.contains(raw));
        assert!(!disp.contains(raw));
        assert_eq!(secret.expose_secret(), raw);
        assert_eq!(secret.len(), raw.len());
        assert!(!secret.is_empty());
    }

    #[test]
    fn nested_struct_debug_never_leaks_secret() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Wrapper {
            token: SecretString,
        }

        let raw = "access_token_xyz_123";
        let w = Wrapper {
            token: SecretString::from(raw),
        };
        let rendered = format!("{w:?}");
        assert!(rendered.contains("[REDACTED]"));
        assert!(!rendered.contains(raw));
    }

    #[test]
    fn equality_uses_constant_time_comparison() {
        let a = SecretString::new("alpha-token");
        let b = SecretString::new("alpha-token");
        let c = SecretString::new("alpha-tokeN");
        let d = SecretString::new("alpha-token-longer");

        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_ne!(a, d);

        assert!(constant_time_eq(b"", b""));
        assert!(constant_time_eq(b"abc123", b"abc123"));
        assert!(!constant_time_eq(b"abc123", b"abc124"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"abcd", b"abc"));
    }

    #[test]
    fn zeroize_overwrites_all_string_bytes_including_utf8() {
        let mut s = String::from("secret-🔐-value");
        let original_len = s.len();
        zeroize_string(&mut s);

        assert_eq!(s.len(), original_len);
        assert!(s.as_bytes().iter().all(|&b| b == 0));
    }

    #[test]
    fn empty_secret_handles_drop_cleanly() {
        let s = SecretString::new("");
        assert!(s.is_empty());
        assert_eq!(s.len(), 0);
        assert_eq!(format!("{s}"), "[REDACTED]");
        drop(s);
    }
}
