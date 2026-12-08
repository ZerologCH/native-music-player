//! `transfer-core`: canonical versioned schema, high-precision local matching engine,
//! resumable atomic job journal, and rate-limit scheduler for ZeroLog Music Import & Export.

pub mod error;
pub mod job;
pub mod matcher;
pub mod scheduler;
pub mod schema;

pub use error::TransferError;
pub use job::{
    DestinationSnapshot, ItemTransferStatus, JobPhase, JournalItem, ReconciliationReport,
    TransferJob, TransferJournal, TransferOptions, WriteMode,
};
pub use matcher::{
    check_qualifier_compatibility, fold_text, normalize_track, parse_title_and_qualifiers,
    CandidateIndex, CandidateScore, MatchEngine, MatchOutcome, MatchReason, MatchStrategy,
    MatcherConfig, NormalizedTrackMeta, QualifierMask, ScoreBreakdown, TrackMatchResult,
};
pub use scheduler::{
    parse_retry_after_header, RateLimitConfig, RateLimitScheduler, RateLimitSignal,
    SchedulerAction,
};
pub use schema::{
    assert_no_secrets_in_text, normalize_isrc, ExportSource, LibraryExport, ProviderKind,
    ProviderTrackRef, TransferAlbum, TransferPlaylist, TransferTrack, CURRENT_SCHEMA_VERSION,
    MAX_FIELD_LEN, SUPPORTED_MAJOR_VERSION,
};
