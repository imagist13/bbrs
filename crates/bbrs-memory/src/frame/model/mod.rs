mod frame;
mod payload;

pub use frame::{FrameDraft, FrameKind, MemoryFrame, MemoryScope};
pub use payload::{EvidenceOutcome, FramePayload, HypothesisStatus, OutcomeStatus, SourceRef};
