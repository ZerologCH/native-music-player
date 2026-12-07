use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::secret::{constant_time_eq, zeroize_bytes, SecretString};

/// RFC 7636 PKCE challenge method identifier for SHA-256.
pub const PKCE_METHOD_S256: &str = "S256";

/// CSPRNG byte length for PKCE `code_verifier` (64 bytes -> 86 base64url chars, within RFC 7636's 43..=128 range).
const VERIFIER_ENTROPY_BYTES: usize = 64;

/// CSPRNG byte length for OAuth `state` CSRF token (32 bytes -> 43 base64url chars, 256 bits).
const STATE_ENTROPY_BYTES: usize = 32;

/// Minimum RFC 7636 `code_verifier` length in characters.
const MIN_VERIFIER_LEN: usize = 43;

/// Maximum RFC 7636 `code_verifier` length in characters.
const MAX_VERIFIER_LEN: usize = 128;

/// RFC 7636 PKCE S256 challenge material plus CSRF `state` token for an OAuth 2.0 authorization flow.
#[derive(Clone, Debug)]
pub struct PkceChallenge {
    /// High-entropy secret `code_verifier` sent only during the HTTPS token exchange.
    pub verifier: SecretString,
    /// Base64url (no-padding) SHA-256 digest of `verifier`, sent in the authorization URL.
    pub challenge: String,
    /// Challenge method; always `"S256"` (RFC 7636).
    pub method: &'static str,
    /// High-entropy CSRF `state` parameter verified in constant time on callback.
    pub state: String,
}

impl PkceChallenge {
    /// Generates a fresh RFC 7636 PKCE S256 challenge and CSRF `state` token using OS CSPRNG.
    pub fn generate() -> Self {
        let mut verifier_raw = [0u8; VERIFIER_ENTROPY_BYTES];
        OsRng.fill_bytes(&mut verifier_raw);
        let verifier_encoded = URL_SAFE_NO_PAD.encode(verifier_raw);
        zeroize_bytes(&mut verifier_raw);

        let challenge = compute_s256_challenge(&verifier_encoded);

        let mut state_raw = [0u8; STATE_ENTROPY_BYTES];
        OsRng.fill_bytes(&mut state_raw);
        let state = URL_SAFE_NO_PAD.encode(state_raw);
        zeroize_bytes(&mut state_raw);

        Self {
            verifier: SecretString::new(verifier_encoded),
            challenge,
            method: PKCE_METHOD_S256,
            state,
        }
    }
}

/// Computes `BASE64URL-ENCODE(SHA256(ASCII(verifier)))` without padding per RFC 7636 §4.2.
pub fn compute_s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Checks whether `verifier` conforms to RFC 7636 §4.1 character set and length rules.
pub fn is_valid_code_verifier(verifier: &str) -> bool {
    let len = verifier.len();
    (MIN_VERIFIER_LEN..=MAX_VERIFIER_LEN).contains(&len)
        && verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// Verifies an RFC 7636 S256 `code_verifier` against its `code_challenge` in constant time.
///
/// Returns `false` if `verifier` violates RFC 7636 length/character rules, if
/// `challenge` is empty, or if the computed S256 digest does not match.
pub fn verify_code_challenge(verifier: &str, challenge: &str) -> bool {
    if !is_valid_code_verifier(verifier) || challenge.is_empty() {
        return false;
    }

    let expected = compute_s256_challenge(verifier);
    constant_time_eq(expected.as_bytes(), challenge.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7636_appendix_b_test_vector() {
        // Official RFC 7636 Appendix B test vector
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected_challenge = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

        assert_eq!(compute_s256_challenge(verifier), expected_challenge);
        assert!(verify_code_challenge(verifier, expected_challenge));
    }

    #[test]
    fn generated_challenge_has_expected_lengths_and_verifies() {
        let pkce = PkceChallenge::generate();

        assert_eq!(pkce.method, "S256");
        assert_eq!(pkce.verifier.len(), 86);
        assert_eq!(pkce.challenge.len(), 43);
        assert_eq!(pkce.state.len(), 43);

        // No base64 padding characters
        assert!(!pkce.verifier.expose_secret().contains('='));
        assert!(!pkce.challenge.contains('='));
        assert!(!pkce.state.contains('='));

        assert!(is_valid_code_verifier(pkce.verifier.expose_secret()));
        assert!(verify_code_challenge(
            pkce.verifier.expose_secret(),
            &pkce.challenge
        ));
    }

    #[test]
    fn generated_challenges_are_unique() {
        let a = PkceChallenge::generate();
        let b = PkceChallenge::generate();

        assert_ne!(a.verifier, b.verifier);
        assert_ne!(a.challenge, b.challenge);
        assert_ne!(a.state, b.state);
    }

    #[test]
    fn debug_redacts_verifier() {
        let pkce = PkceChallenge::generate();
        let debug_str = format!("{pkce:?}");
        assert!(debug_str.contains("[REDACTED]"));
        assert!(!debug_str.contains(pkce.verifier.expose_secret()));
    }

    #[test]
    fn verify_rejects_invalid_verifiers_and_mismatched_challenges() {
        let pkce = PkceChallenge::generate();
        assert!(!verify_code_challenge(
            pkce.verifier.expose_secret(),
            "wrong_challenge"
        ));
        assert!(!verify_code_challenge(pkce.verifier.expose_secret(), ""));

        // Too short (< 43 chars), even if challenge matches hash
        let short_verifier = "too_short_verifier";
        let short_challenge = compute_s256_challenge(short_verifier);
        assert!(!verify_code_challenge(short_verifier, &short_challenge));

        // Too long (> 128 chars)
        let long_verifier = "a".repeat(129);
        let long_challenge = compute_s256_challenge(&long_verifier);
        assert!(!verify_code_challenge(&long_verifier, &long_challenge));

        // Disallowed character ('+')
        let bad_char_verifier = format!("{}+", "a".repeat(43));
        let bad_char_challenge = compute_s256_challenge(&bad_char_verifier);
        assert!(!verify_code_challenge(
            &bad_char_verifier,
            &bad_char_challenge
        ));
    }
}
