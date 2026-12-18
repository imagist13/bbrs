use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use bbrs_types::message::{ContentBlock, Message, Role};

use super::artifact::{ArtifactRef, ArtifactStore};

const EXECUTION_LOG_VERSION: u32 = 1;

/// Append-only facts from which every model-facing context is derived.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionLog {
    schema_version: u32,
    records: Vec<ExecutionRecord>,
}

impl Default for ExecutionLog {
    fn default() -> Self {
        Self {
            schema_version: EXECUTION_LOG_VERSION,
            records: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRecord {
    pub sequence: u64,
    pub turn_id: Option<String>,
    pub recorded_at: DateTime<Utc>,
    pub kind: ExecutionRecordKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExecutionRecordKind {
    Message(RecordedMessage),
    /// A runtime instruction injected by the loop itself. It is projected as
    /// a user message for provider compatibility, but remains distinct from
    /// user conversation and tool output in the execution history.
    Control(RecordedControl),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedControl {
    pub kind: RuntimeControlKind,
    pub message: Message,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeControlKind {
    EmptyFinalRetry,
    StallSteer,
    StallRestrict,
    StallConverge,
    ToolRecovery,
    CompletionGuard,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedMessage {
    pub message: Message,
    /// `Message::content` deliberately contains an empty string at these
    /// locations. The authoritative result lives in `ArtifactStore`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_results: BTreeMap<String, ArtifactRef>,
}

impl RecordedMessage {
    pub fn restore(&self, artifacts: &ArtifactStore) -> Message {
        let mut message = self.message.clone();
        for block in &mut message.content {
            if let ContentBlock::ToolResult {
                tool_use_id, content, ..
            } = block
                && let Some(reference) = self.tool_results.get(tool_use_id)
                && let Some(artifact) = artifacts.get(&reference.id)
            {
                *content = artifact.model_text().to_string();
            }
        }
        message
    }
}

impl ExecutionLog {
    pub fn append_message(&mut self, message: Message, artifacts: &mut ArtifactStore) -> u64 {
        self.append_message_with_artifacts(message, artifacts, &BTreeMap::new())
    }

    /// Append a message while retaining a potentially larger source body out
    /// of the model-facing tool result. `artifact_contents` is keyed by
    /// `tool_use_id` and is used only for successful non-empty results.
    pub(crate) fn append_message_with_artifacts(
        &mut self,
        mut message: Message,
        artifacts: &mut ArtifactStore,
        artifact_contents: &BTreeMap<String, String>,
    ) -> u64 {
        let mut tool_results = BTreeMap::new();
        for block in &mut message.content {
            if let ContentBlock::ToolResult {
                tool_use_id, content, ..
            } = block
            {
                let reference = if let Some(full) = artifact_contents.get(tool_use_id) {
                    artifacts.store_text_with_view(full, content)
                } else {
                    artifacts.store_text(content)
                };
                *content = String::new();
                tool_results.insert(tool_use_id.clone(), reference);
            }
        }
        let sequence = self.records.len() as u64 + 1;
        self.records.push(ExecutionRecord {
            sequence,
            turn_id: message.turn_id.clone(),
            recorded_at: message.timestamp.unwrap_or_else(Utc::now),
            kind: ExecutionRecordKind::Message(RecordedMessage { message, tool_results }),
        });
        sequence
    }

    pub fn append_control(&mut self, kind: RuntimeControlKind, message: Message) -> u64 {
        let sequence = self.records.len() as u64 + 1;
        self.records.push(ExecutionRecord {
            sequence,
            turn_id: message.turn_id.clone(),
            recorded_at: message.timestamp.unwrap_or_else(Utc::now),
            kind: ExecutionRecordKind::Control(RecordedControl { kind, message }),
        });
        sequence
    }

    /// Seed a legacy Session once. Historical rows remain readable, while new
    /// records become the authority for future projections.
    pub fn import_legacy(&mut self, messages: &[Message], artifacts: &mut ArtifactStore) {
        if self.records.is_empty() {
            for message in messages {
                self.append_message(message.clone(), artifacts);
            }
        }
    }

    pub fn records(&self) -> &[ExecutionRecord] {
        &self.records
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn last_role(&self) -> Option<Role> {
        self.records
            .iter()
            .rev()
            .map(|record| match &record.kind {
                ExecutionRecordKind::Message(message) => message.message.role,
                ExecutionRecordKind::Control(control) => control.message.role,
            })
            .next()
    }
}
