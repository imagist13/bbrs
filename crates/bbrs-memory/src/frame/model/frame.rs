use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::payload::{FramePayload, SourceRef};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryFrame {
    pub id: String,
    pub seq: u64,
    pub parent_ids: Vec<String>,
    pub session_id: Option<String>,
    pub turn_id: Option<String>,
    pub scope: MemoryScope,
    pub kind: FrameKind,
    pub logical_key: Option<String>,
    pub payload: FramePayload,
    pub sources: Vec<SourceRef>,
    pub supersedes: Vec<String>,
    pub retracts: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub valid_from: DateTime<Utc>,
    pub valid_until: Option<DateTime<Utc>>,
    pub confidence: Option<u8>,
    pub previous_checksum: Option<String>,
    pub checksum: String,
}

impl MemoryFrame {
    pub fn payload_text(&self) -> Option<&str> {
        match &self.payload {
            FramePayload::Goal { text }
            | FramePayload::Constraint { text }
            | FramePayload::Fact { text }
            | FramePayload::Decision { text, .. }
            | FramePayload::OpenLoop { text, .. }
            | FramePayload::Summary { text, .. }
            | FramePayload::Outcome { text, .. }
            | FramePayload::Preference { text, .. }
            | FramePayload::Reference { text, .. } => Some(text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameDraft {
    pub parent_ids: Vec<String>,
    pub session_id: Option<String>,
    pub turn_id: Option<String>,
    pub scope: MemoryScope,
    pub kind: FrameKind,
    pub logical_key: Option<String>,
    pub payload: FramePayload,
    pub sources: Vec<SourceRef>,
    pub supersedes: Vec<String>,
    pub retracts: Vec<String>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
    pub confidence: Option<u8>,
}

impl FrameDraft {
    pub fn new(kind: FrameKind, payload: FramePayload) -> Self {
        Self {
            parent_ids: Vec::new(),
            session_id: None,
            turn_id: None,
            scope: MemoryScope::Run,
            kind,
            logical_key: None,
            payload,
            sources: Vec::new(),
            supersedes: Vec::new(),
            retracts: Vec::new(),
            valid_from: None,
            valid_until: None,
            confidence: None,
        }
    }

    pub fn in_session(mut self, session_id: impl Into<String>, turn_id: Option<String>) -> Self {
        self.session_id = Some(session_id.into());
        self.turn_id = turn_id;
        self
    }

    pub fn with_source(mut self, source: SourceRef) -> Self {
        self.sources.push(source);
        self
    }

    pub fn with_parent(mut self, frame_id: impl Into<String>) -> Self {
        self.parent_ids.push(frame_id.into());
        self
    }

    pub fn with_parents(mut self, frame_ids: impl IntoIterator<Item = String>) -> Self {
        self.parent_ids.extend(frame_ids);
        self
    }

    pub fn superseding(mut self, frame_ids: impl IntoIterator<Item = String>) -> Self {
        self.supersedes.extend(frame_ids);
        self
    }

    pub fn retracting(mut self, frame_ids: impl IntoIterator<Item = String>) -> Self {
        self.retracts.extend(frame_ids);
        self
    }

    pub fn with_scope(mut self, scope: MemoryScope) -> Self {
        self.scope = scope;
        self
    }

    pub fn with_logical_key(mut self, key: impl Into<String>) -> Self {
        self.logical_key = Some(key.into());
        self
    }

    pub fn with_validity(mut self, valid_from: DateTime<Utc>, valid_until: Option<DateTime<Utc>>) -> Self {
        self.valid_from = Some(valid_from);
        self.valid_until = valid_until;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    Run,
    Session,
    Project,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    Goal,
    Constraint,
    Plan,
    Fact,
    Artifact,
    Evidence,
    Decision,
    OpenLoop,
    Hypothesis,
    Summary,
    Outcome,
    Preference,
    Reference,
}
