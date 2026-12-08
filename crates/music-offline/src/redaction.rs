//! Secret-safe diagnostics and string/path redaction for `music-offline`.
//!
//! Guarantees that diagnostic summaries, log messages, and error details never expose
//! OS usernames, home directory paths, OAuth/API tokens, raw 256-bit vault keys, or
//! credentialed URLs.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ActiveEdition;

/// Canonical placeholder replacing redacted secrets, tokens, and keys.
pub const REDACTED_PLACEHOLDER: &str = "[REDACTED]";

/// Canonical placeholder replacing OS usernames in home paths.
pub const REDACTED_USER_PLACEHOLDER: &str = "[USER]";

/// Canonical placeholder replacing email-like account identifiers.
pub const REDACTED_ACCOUNT_PLACEHOLDER: &str = "[ACCOUNT]";

/// Query parameter and key-value field names whose values are always redacted.
const SENSITIVE_PARAM_KEYS: &[&str] = &[
    "access_token",
    "refresh_token",
    "client_secret",
    "api_key",
    "apikey",
    "authorization",
    "auth",
    "bearer",
    "password",
    "passwd",
    "pwd",
    "secret",
    "signature",
    "sig",
    "token",
    "key",
    "vault_key",
];

/// Redacts usernames, home paths, tokens, 256-bit hex keys, email identifiers, and
/// credentialed URLs from an arbitrary string.
#[must_use]
pub fn redact_str(input: &str) -> String {
    let mut out = input.to_owned();

    // 1. Redact explicit runtime home directory paths first if present in environment.
    for env_key in ["HOME", "USERPROFILE"] {
        if let Ok(home) = std::env::var(env_key) {
            if home.len() >= 3 {
                out = out.replace(&home, "[HOME]");
            }
        }
    }

    // 2. Redact standard Unix/macOS/Windows home directory path prefixes.
    out = redact_home_prefix(&out, "/home/", '/');
    out = redact_home_prefix(&out, "/Users/", '/');
    out = redact_home_prefix(&out, "C:\\Users\\", '\\');
    out = redact_home_prefix(&out, "c:\\users\\", '\\');

    // 3. Redact embedded URL userinfo (`scheme://user:pass@host`).
    out = redact_url_userinfo(&out);

    // 4. Redact `Bearer <token>` and `Basic <token>` authorization values.
    out = redact_auth_scheme(&out, "Bearer ");
    out = redact_auth_scheme(&out, "bearer ");
    out = redact_auth_scheme(&out, "Basic ");
    out = redact_auth_scheme(&out, "basic ");

    // 5. Redact sensitive query / key=value / key:value parameters.
    out = redact_sensitive_kv(&out);

    // 6. Redact raw 64-hex-char (256-bit) key-like hex sequences.
    out = redact_hex_keys(&out);

    // 7. Redact email-like account identifiers (`user@domain.tld`).
    out = redact_emails(&out);

    // 8. Redact current OS username tokens when appearing as isolated path segments.
    for env_key in ["USER", "USERNAME"] {
        if let Ok(user) = std::env::var(env_key) {
            if user.len() >= 3 {
                let slash_pattern = format!("/{user}/");
                out = out.replace(&slash_pattern, "/[USER]/");
                let backslash_pattern = format!("\\{user}\\");
                out = out.replace(&backslash_pattern, "\\[USER]\\");
            }
        }
    }

    out
}

/// Redacts a filesystem [`Path`] so home directories and usernames never leak into logs
/// or diagnostics.
#[must_use]
pub fn redact_path(path: &Path) -> String {
    redact_str(&path.to_string_lossy())
}

fn redact_home_prefix(input: &str, prefix: &str, sep: char) -> String {
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel_idx) = input[cursor..].find(prefix) {
        let start = cursor + rel_idx;
        result.push_str(&input[cursor..start]);
        result.push_str(prefix);
        let after_prefix = start + prefix.len();
        let rest = &input[after_prefix..];
        let seg_end = rest
            .find(|c: char| c == sep || c.is_whitespace() || c == '\'' || c == '"' || c == ')')
            .unwrap_or(rest.len());
        if seg_end > 0 {
            result.push_str(REDACTED_USER_PLACEHOLDER);
        }
        cursor = after_prefix + seg_end;
    }
    result.push_str(&input[cursor..]);
    result
}

fn redact_url_userinfo(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel_idx) = input[cursor..].find("://") {
        let scheme_end = cursor + rel_idx + 3;
        result.push_str(&input[cursor..scheme_end]);
        let rest = &input[scheme_end..];
        // Authority ends at '/', '?', '#', whitespace, or quotes.
        let authority_end = rest
            .find(|c: char| {
                c == '/' || c == '?' || c == '#' || c.is_whitespace() || c == '"' || c == '\''
            })
            .unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at_pos) = authority.rfind('@') {
            result.push_str(REDACTED_PLACEHOLDER);
            result.push('@');
            result.push_str(&authority[at_pos + 1..]);
        } else {
            result.push_str(authority);
        }
        cursor = scheme_end + authority_end;
    }
    result.push_str(&input[cursor..]);
    result
}

fn redact_auth_scheme(input: &str, scheme_prefix: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel_idx) = input[cursor..].find(scheme_prefix) {
        let start = cursor + rel_idx;
        result.push_str(&input[cursor..start]);
        result.push_str(scheme_prefix);
        let val_start = start + scheme_prefix.len();
        let rest = &input[val_start..];
        let val_end = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == ';')
            .unwrap_or(rest.len());
        if val_end > 0 {
            result.push_str(REDACTED_PLACEHOLDER);
        }
        cursor = val_start + val_end;
    }
    result.push_str(&input[cursor..]);
    result
}

fn redact_sensitive_kv(input: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;
    let bytes = input.as_bytes();

    while cursor < input.len() {
        let mut matched_delim_pos: Option<(usize, usize)> = None;
        for key in SENSITIVE_PARAM_KEYS {
            if lower[cursor..].starts_with(key) {
                // Ensure key is at a word/parameter boundary.
                let prev_ok = cursor == 0 || {
                    let prev = bytes[cursor - 1] as char;
                    !prev.is_ascii_alphanumeric() && prev != '_'
                };
                if !prev_ok {
                    continue;
                }
                let after_key = cursor + key.len();
                if after_key < input.len() {
                    let sep = bytes[after_key] as char;
                    if sep == '=' || sep == ':' {
                        // Skip optional quotes / spaces right after ':'
                        let mut val_start = after_key + 1;
                        while val_start < input.len()
                            && matches!(bytes[val_start] as char, ' ' | '"' | '\'')
                        {
                            val_start += 1;
                        }
                        matched_delim_pos = Some((after_key + 1, val_start));
                        break;
                    }
                }
            }
        }

        if let Some((sep_end, val_start)) = matched_delim_pos {
            result.push_str(&input[cursor..sep_end]);
            // Preserve leading spaces/quotes up to value start.
            result.push_str(&input[sep_end..val_start]);
            let rest = &input[val_start..];
            let val_end = rest
                .find(|c: char| {
                    c == '&'
                        || c == '#'
                        || c == '"'
                        || c == '\''
                        || c == ','
                        || c == ';'
                        || c == ')'
                        || c == '}'
                        || c.is_whitespace()
                })
                .unwrap_or(rest.len());
            if val_end > 0 && &rest[..val_end] != REDACTED_PLACEHOLDER {
                result.push_str(REDACTED_PLACEHOLDER);
            } else {
                result.push_str(&rest[..val_end]);
            }
            cursor = val_start + val_end;
        } else {
            // Advance one UTF-8 char safely.
            let ch = input[cursor..].chars().next().unwrap_or('\0');
            result.push(ch);
            cursor += ch.len_utf8();
        }
    }

    result
}

fn redact_hex_keys(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_hexdigit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_hexdigit() {
                i += 1;
            }
            let run_len = i - start;
            let prev_boundary = start == 0 || !chars[start - 1].is_ascii_alphanumeric();
            let next_boundary = i == chars.len() || !chars[i].is_ascii_alphanumeric();
            // 64 hex chars = 256-bit key material; redact raw key-sized hex strings.
            if run_len >= 64 && prev_boundary && next_boundary {
                result.push_str(REDACTED_PLACEHOLDER);
            } else {
                for &ch in &chars[start..i] {
                    result.push(ch);
                }
            }
        } else {
            result.push(chars[i]);
            i += 1;
        }
    }
    result
}

fn redact_emails(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    for (idx, token) in input.split(' ').enumerate() {
        if idx > 0 {
            result.push(' ');
        }
        if is_email_like_token(token) {
            result.push_str(REDACTED_ACCOUNT_PLACEHOLDER);
        } else {
            result.push_str(token);
        }
    }
    result
}

fn is_email_like_token(token: &str) -> bool {
    let trimmed = token.trim_matches(|c: char| matches!(c, ',' | ';' | '"' | '\'' | '(' | ')' | '<' | '>'));
    if trimmed.contains("://") || trimmed.starts_with('[') {
        return false;
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        && domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
}

/// Secret-safe diagnostic summary suitable for local support inspection.
///
/// Contains strictly aggregate counts, edition/power posture, and redacted status strings:
/// never raw usernames, home paths, OAuth tokens, encryption keys, or credentialed URLs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticSummary {
    /// Compiled edition identifier.
    pub edition: ActiveEdition,
    /// Canonical provider identifier.
    pub provider: String,
    /// Short non-reversible account scope fingerprint (never raw account email/username).
    pub account_scope_fingerprint: String,
    /// Active effective power profile string.
    pub power_profile: String,
    /// Maximum bounded concurrent download jobs.
    pub max_concurrent_jobs: usize,
    /// Current queued job count.
    pub queued_jobs: usize,
    /// Total bytes stored in the encrypted vault for this scope.
    pub vault_bytes_used: u64,
    /// User-configured maximum vault storage budget in bytes.
    pub storage_budget_bytes: u64,
    /// Item counts grouped by [`crate::OfflineItemState`] string label.
    pub counts_by_state: BTreeMap<String, u64>,
    /// Redacted recent advisory notes (guaranteed scrubbed via [`redact_str`]).
    pub advisories: Vec<String>,
}

impl DiagnosticSummary {
    /// Sanitizes all free-form string fields in place using [`redact_str`].
    #[must_use]
    pub fn redacted(mut self) -> Self {
        self.provider = redact_str(&self.provider);
        self.account_scope_fingerprint = redact_str(&self.account_scope_fingerprint);
        self.power_profile = redact_str(&self.power_profile);
        self.advisories = self
            .advisories
            .into_iter()
            .map(|note| redact_str(&note))
            .collect();
        self
    }

    /// Serializes the summary to redacted pretty JSON guaranteed to scrub secrets and paths.
    pub fn to_redacted_json(&self) -> Result<String, serde_json::Error> {
        let safe = self.clone().redacted();
        let raw = serde_json::to_string_pretty(&safe)?;
        Ok(redact_str(&raw))
    }
}
