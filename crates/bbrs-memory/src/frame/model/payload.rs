use serde::{Deserialize, Serialize};

use super::FrameKind;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FramePayload {
    Goal {
        text: String,
    },
    Constraint {
        text: String,
    },
    Plan {
        steps: Vec<String>,
    },
    Fact {
        text: String,
    },
    Artifact {
        paths: Vec<String>,
        revision: String,
        operation: String,
    },
    Evidence {
        requirement: String,
        artifact_ids: Vec<String>,
        outcome: EvidenceOutcome,
        summary: String,
        coverage: Option<String>,
    },
    Decision {
        text: String,
        rationale: Option<String>,
    },
    OpenLoop {
        text: String,
        blocking: bool,
    },
    Hypothesis {
        question: String,
        explanation: String,
        discriminating_observation: String,
        status: HypothesisStatus,
    },
    Summary {
        text: String,
        covered_seq_start: u64,
        covered_seq_end: u64,
    },
    Outcome {
        status: OutcomeStatus,
        text: String,
        #[serde(default)]
        unresolved: Vec<String>,
        #[serde(default)]
        required_evidence: Vec<String>,
    },
    Preference {
        text: String,
        reason: Option<String>,
    },
    Reference {
        text: String,
        location: String,
    },
}

impl FramePayload {
    pub const fn kind(&self) -> FrameKind {
        match self {
            Self::Goal { .. } => FrameKind::Goal,
            Self::Constraint { .. } => FrameKind::Constraint,
            Self::Plan { .. } => FrameKind::Plan,
            Self::Fact { .. } => FrameKind::Fact,
            Self::Artifact { .. } => FrameKind::Artifact,
            Self::Evidence { .. } => FrameKind::Evidence,
            Self::Decision { .. } => FrameKind::Decision,
            Self::OpenLoop { .. } => FrameKind::OpenLoop,
            Self::Hypothesis { .. } => FrameKind::Hypothesis,
            Self::Summary { .. } => FrameKind::Summary,
            Self::Outcome { .. } => FrameKind::Outcome,
            Self::Preference { .. } => FrameKind::Preference,
            Self::Reference { .. } => FrameKind::Reference,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceOutcome {
    Passed,
    Failed,
    Inconclusive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisStatus {
    Unresolved,
    Supported,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    Complete,
    Partial,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SourceRef {
    Journal { entry_id: String },
    ToolCall { call_id: String },
    Object { digest: String },
    Frame { frame_id: String },
    External { kind: String, reference: String },
}
