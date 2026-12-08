//! `transfer-provider-api`: strictly transfer-only provider trait (zero playback,
//! zero audio streams, zero player state), rich capability manifest, resumable
//! reconcile-before-retry runner, and deterministic fault-injecting mock provider.

pub mod error;
pub mod manifest;
pub mod mock;
pub mod runner;
pub mod traits;

pub use error::ProviderApiError;
pub use manifest::{
    CapabilityEntry, CapabilityStatus, TransferCapabilityManifest, TransferDataType,
    TransferDirection,
};
pub use mock::{generate_synthetic_catalog, FaultAction, MockMetrics, MockOp, MockTransferProvider};
pub use runner::{RunnerConfig, TransferRunner};
pub use traits::{
    AddItemsResult, CreatePlaylistRequest, CreatedPlaylist, PageCursor, TransferPage,
    TransferProvider,
};
