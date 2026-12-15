mod error;
mod model;
mod projection;
mod storage;

pub use error::{FrameError, Result};
pub use model::{
    EvidenceOutcome, FrameDraft, FrameKind, FramePayload, HypothesisStatus, MemoryFrame, MemoryScope, OutcomeStatus,
    SourceRef,
};
pub use projection::{EvidenceView, WorkingView, active_frame_ids};
pub use storage::FrameStore;
