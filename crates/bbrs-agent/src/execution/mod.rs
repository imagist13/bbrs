//! Durable execution facts, artifacts, run state, and context projection.

mod artifact;
mod context;
mod records;
mod state;

pub use artifact::{Artifact, ArtifactRef, ArtifactStore};
pub(crate) use context::eviction_key;
pub use context::{
    ArtifactEviction, ContextPolicy, ContextSummaryCheckpoint, ProjectedContext, ProjectionLimits, project,
};
pub use records::{
    ExecutionLog, ExecutionRecord, ExecutionRecordKind, RecordedControl, RecordedMessage, RuntimeControlKind,
};
pub use state::*;
