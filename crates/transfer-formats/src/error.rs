//! Error types for `transfer-formats`.

use thiserror::Error;
use transfer_core::TransferError;

/// Unified error type for format parsing, serialization, archive safety checks,
/// atomic file writes, and authenticated export encryption.
#[derive(Debug, Error)]
pub enum FormatError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON format error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("CSV format error at line {line}: {message}")]
    Csv { line: usize, message: String },

    #[error("M3U format error at line {line}: {message}")]
    M3u { line: usize, message: String },

    #[error("Google Takeout parse error: {0}")]
    Takeout(String),

    #[error("input size limit exceeded (max {max_bytes} bytes)")]
    SizeLimitExceeded { max_bytes: u64 },

    #[error("JSON nesting depth limit exceeded (max {max_depth})")]
    NestingLimitExceeded { max_depth: usize },

    #[error("line length limit exceeded at line {line} (max {max_bytes} bytes)")]
    LineTooLong { line: usize, max_bytes: usize },

    #[error("row/entry limit exceeded (max {max_entries})")]
    EntryLimitExceeded { max_entries: usize },

    #[error("refusing to overwrite existing file '{path}' without explicit overwrite confirmation")]
    OverwriteConfirmationRequired { path: String },

    #[error("rejected protected, signed, or unsafe URL/scheme: {0}")]
    InvalidProtectedUrl(String),

    #[error("rejected path traversal attempt: {0}")]
    PathTraversal(String),

    #[error("rejected symlink entry: {0}")]
    SymlinkRejected(String),

    #[error("zip-bomb or abnormal expansion ratio detected: {0}")]
    ZipBombDetected(String),

    #[error("authenticated export encryption/decryption error: {0}")]
    Encryption(String),

    #[error(transparent)]
    Core(#[from] TransferError),
}
