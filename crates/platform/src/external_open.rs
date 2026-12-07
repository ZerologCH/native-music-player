//! Strict external HTTPS URL validation and safe OS browser launching.
//!
//! Security invariants:
//! 1. Only `https://` URLs are permitted (never `http://`, `file://`,
//!    `javascript:`, `data:`, custom protocol handlers, etc.).
//! 2. Embedded credentials (`user:pass@`, `user@`, or bare `@` in authority)
//!    are rejected.
//! 3. Control characters, newlines, NUL bytes, whitespace, and shell
//!    metacharacters in the scheme or host are rejected **before** URL parsing.
//! 4. OS launchers are invoked via [`std::process::Command::new`] with direct
//!    argument passing — NEVER through `sh -c`, `cmd /c`, or any shell.

use std::process::{Command, Stdio};

use url::Url;

use crate::PlatformError;

/// Maximum accepted byte length for an external HTTPS URL.
pub const MAX_EXTERNAL_URL_LEN: usize = 4096;

/// Concrete OS command specification built for opening a validated HTTPS URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalOpenCommand {
    /// Executable invoked directly via [`Command::new`] (never a shell).
    pub program: &'static str,
    /// Direct argument vector passed verbatim without shell interpolation.
    pub args: Vec<String>,
}

/// Strictly validates that `raw` is a safe external `https://` URL.
///
/// Rejects:
/// - Empty strings or strings exceeding [`MAX_EXTERNAL_URL_LEN`],
/// - Any control characters (`\n`, `\r`, `\t`, `\0`, C0/C1 controls) or whitespace,
/// - Any scheme other than `https://` (e.g. `http://`, `file://`, `javascript:`, `data:`),
/// - Embedded credentials (`user:pass@`, `user@`, or any `@` in authority),
/// - Missing hosts, malformed ports, or shell metacharacters in the scheme/host.
pub fn validate_external_https_url(raw: &str) -> Result<Url, PlatformError> {
    if raw.is_empty() {
        return Err(PlatformError::InvalidExternalUrl(
            "URL must not be empty".to_owned(),
        ));
    }

    if raw.len() > MAX_EXTERNAL_URL_LEN {
        return Err(PlatformError::InvalidExternalUrl(format!(
            "URL exceeds maximum length of {MAX_EXTERNAL_URL_LEN} bytes"
        )));
    }

    // Check raw input BEFORE `Url::parse` because WHATWG URL parsing silently
    // strips ASCII tabs, CR, LF, and surrounding C0 control characters.
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(PlatformError::InvalidExternalUrl(
            "URL must not contain control characters, newlines, or whitespace".to_owned(),
        ));
    }

    // Require an explicit `https://` prefix (ASCII case-insensitive).
    let Some(prefix) = raw.get(..8) else {
        return Err(PlatformError::InvalidExternalUrl(
            "only https:// URLs are permitted".to_owned(),
        ));
    };
    if !prefix.eq_ignore_ascii_case("https://") {
        return Err(PlatformError::InvalidExternalUrl(
            "only https:// URLs are permitted".to_owned(),
        ));
    }

    let after_scheme = &raw[8..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let raw_authority = &after_scheme[..authority_end];

    if raw_authority.is_empty() {
        return Err(PlatformError::InvalidExternalUrl(
            "URL is missing a host".to_owned(),
        ));
    }

    // Catch `@` in raw authority (including `https://@example.com` where
    // `Url::parse` leaves `username()` empty and `password()` as `None`).
    if raw_authority.contains('@') {
        return Err(PlatformError::InvalidExternalUrl(
            "embedded credentials are not permitted in external URLs".to_owned(),
        ));
    }

    let (raw_host, raw_port) = match raw_authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (raw_authority, None),
    };

    if raw_host.is_empty() {
        return Err(PlatformError::InvalidExternalUrl(
            "URL host must not be empty".to_owned(),
        ));
    }

    if raw_host.chars().any(is_shell_metachar) {
        return Err(PlatformError::InvalidExternalUrl(
            "URL host contains disallowed shell metacharacters".to_owned(),
        ));
    }

    if let Some(port) = raw_port {
        if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(PlatformError::InvalidExternalUrl(
                "URL port is malformed".to_owned(),
            ));
        }
    }

    let parsed = Url::parse(raw)
        .map_err(|err| PlatformError::InvalidExternalUrl(format!("failed to parse URL: {err}")))?;

    if parsed.scheme() != "https" {
        return Err(PlatformError::InvalidExternalUrl(format!(
            "scheme `{}` is not permitted; only `https` is allowed",
            parsed.scheme()
        )));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(PlatformError::InvalidExternalUrl(
            "embedded credentials are not permitted in external URLs".to_owned(),
        ));
    }

    let Some(host) = parsed.host_str() else {
        return Err(PlatformError::InvalidExternalUrl(
            "parsed URL is missing a host".to_owned(),
        ));
    };

    if !is_valid_ascii_host(host) {
        return Err(PlatformError::InvalidExternalUrl(format!(
            "URL host `{host}` is not a valid hostname"
        )));
    }

    if parsed
        .as_str()
        .chars()
        .any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(PlatformError::InvalidExternalUrl(
            "normalized URL contains control characters or whitespace".to_owned(),
        ));
    }

    Ok(parsed)
}

/// Builds the OS-specific non-shell command for opening a validated HTTPS URL.
///
/// - Linux: `xdg-open <url>`
/// - macOS: `open <url>`
/// - Windows: `rundll32.exe url.dll,FileProtocolHandler <url>`
pub fn build_external_open_command(url: &Url) -> Result<ExternalOpenCommand, PlatformError> {
    let validated = validate_external_https_url(url.as_str())?;
    let url_arg = validated.as_str().to_owned();

    #[cfg(target_os = "linux")]
    {
        Ok(ExternalOpenCommand {
            program: "xdg-open",
            args: vec![url_arg],
        })
    }

    #[cfg(target_os = "macos")]
    {
        Ok(ExternalOpenCommand {
            program: "open",
            args: vec![url_arg],
        })
    }

    #[cfg(target_os = "windows")]
    {
        Ok(ExternalOpenCommand {
            program: "rundll32.exe",
            args: vec!["url.dll,FileProtocolHandler".to_owned(), url_arg],
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = url_arg;
        Err(PlatformError::Unsupported(
            "external HTTPS URL opening is not supported on this OS".to_owned(),
        ))
    }
}

/// Validates `raw` as a safe `https://` URL and opens it using the host OS
/// default browser via direct process spawning (no shell interpolation).
pub fn open_external_https_url(raw: &str) -> Result<(), PlatformError> {
    let validated = validate_external_https_url(raw)?;
    let command = build_external_open_command(&validated)?;

    tracing::info!(
        program = command.program,
        url = %validated,
        "launching external HTTPS URL"
    );

    Command::new(command.program)
        .args(&command.args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| {
            PlatformError::ExternalOpenFailed(format!(
                "failed to spawn `{}`: {err}",
                command.program
            ))
        })?;

    Ok(())
}

fn is_shell_metachar(c: char) -> bool {
    matches!(
        c,
        ';' | '|'
            | '&'
            | '$'
            | '`'
            | '('
            | ')'
            | '<'
            | '>'
            | '{'
            | '}'
            | '['
            | ']'
            | '\\'
            | '"'
            | '\''
            | '*'
            | '?'
            | '!'
            | '~'
            | '^'
            | '%'
            | ','
            | '#'
            | '@'
    )
}

fn is_valid_ascii_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return false;
    }
    host.split('.')
        .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_https_urls() {
        let valid_cases = [
            "https://zerolog.ch/music-player/",
            "https://example.com",
            "https://music.example.org:8443/track/42?ref=nmp&utm_source=desktop#lyrics",
            "HTTPS://Example.COM/Path/With-Dash_And.Dot",
        ];

        for raw in valid_cases {
            let parsed = validate_external_https_url(raw)
                .unwrap_or_else(|err| panic!("expected `{raw}` to be accepted, got {err}"));
            assert_eq!(parsed.scheme(), "https");
        }
    }

    #[test]
    fn rejects_non_https_schemes() {
        let rejected = [
            "http://example.com",
            "file:///etc/passwd",
            "file://localhost/C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "data:text/html,<script>alert(1)</script>",
            "ftp://example.com/archive.zip",
            "mailto:user@example.com",
            "https:example.com",
            "",
        ];

        for raw in rejected {
            match validate_external_https_url(raw) {
                Err(PlatformError::InvalidExternalUrl(_)) => {}
                other => panic!("expected InvalidExternalUrl for `{raw}`, got {other:?}"),
            }
        }
    }

    #[test]
    fn rejects_embedded_credentials() {
        let rejected = [
            "https://user:pass@example.com/track",
            "https://user@example.com/track",
            "https://:pass@example.com/track",
            "https://@example.com/track",
        ];

        for raw in rejected {
            match validate_external_https_url(raw) {
                Err(PlatformError::InvalidExternalUrl(_)) => {}
                other => {
                    panic!("expected InvalidExternalUrl for credential URL `{raw}`, got {other:?}")
                }
            }
        }
    }

    #[test]
    fn rejects_control_chars_newlines_and_whitespace() {
        let rejected = [
            "https://example.com/path\nnewline",
            "https://example.com/path\r\ninjected",
            "https://example.com/path\0nul",
            "https://example.com/\ttab",
            "ht\ttps://example.com/",
            " https://example.com/",
            "https://example.com/ ",
            "https://example.com/has space",
        ];

        for raw in rejected {
            match validate_external_https_url(raw) {
                Err(PlatformError::InvalidExternalUrl(_)) => {}
                other => panic!(
                    "expected InvalidExternalUrl for control/whitespace URL `{raw}`, got {other:?}"
                ),
            }
        }
    }

    #[test]
    fn rejects_shell_metacharacters_and_malformed_hosts() {
        let rejected = [
            "https://example.com;id/path",
            "https://example.com|cat/path",
            "https://example.com&whoami/path",
            "https://$(whoami).example.com/",
            "https://`id`.example.com/",
            "https://example.com\\evil/",
            "https://.example.com/",
            "https://example.com./",
            "https://example..com/",
            "https://-bad.example.com/",
            "https://example.com:abc/",
            "https://",
        ];

        for raw in rejected {
            match validate_external_https_url(raw) {
                Err(PlatformError::InvalidExternalUrl(_)) => {}
                other => panic!(
                    "expected InvalidExternalUrl for malicious host URL `{raw}`, got {other:?}"
                ),
            }
        }
    }

    #[test]
    fn open_external_https_url_rejects_invalid_url_before_spawning() {
        let err = open_external_https_url("file:///etc/passwd")
            .expect_err("file:// URL must fail validation before spawning");
        assert!(matches!(err, PlatformError::InvalidExternalUrl(_)));
    }

    #[test]
    fn build_external_open_command_never_uses_a_shell() {
        let url = validate_external_https_url("https://zerolog.ch/music-player/").unwrap();
        let cmd = build_external_open_command(&url).expect("build command");

        assert_ne!(cmd.program, "sh");
        assert_ne!(cmd.program, "bash");
        assert_ne!(cmd.program, "cmd");
        assert_ne!(cmd.program, "cmd.exe");
        assert_ne!(cmd.program, "powershell");
        assert_ne!(cmd.program, "powershell.exe");

        assert_eq!(cmd.args.last().map(String::as_str), Some(url.as_str()));

        #[cfg(target_os = "linux")]
        assert_eq!(cmd.program, "xdg-open");
        #[cfg(target_os = "macos")]
        assert_eq!(cmd.program, "open");
        #[cfg(target_os = "windows")]
        {
            assert_eq!(cmd.program, "rundll32.exe");
            assert_eq!(cmd.args[0], "url.dll,FileProtocolHandler");
        }
    }
}
