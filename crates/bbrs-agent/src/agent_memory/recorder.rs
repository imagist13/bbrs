use std::collections::HashMap;

use serde_json::to_vec;
use sha2::{Digest, Sha256};

use bbrs_memory::frame::{EvidenceOutcome, FrameDraft, FrameKind, FramePayload, MemoryFrame, SourceRef};
use bbrs_types::message::ContentBlock;

use super::inspection::InspectionTracker;

pub(super) struct ToolObserver {
    inspections: InspectionTracker,
}

pub(super) struct ObservedToolRound {
    pub(super) frames: Vec<FrameDraft>,
}

impl ToolObserver {
    pub(super) fn new() -> Self {
        Self {
            inspections: InspectionTracker::new(),
        }
    }

    pub(super) fn reset_run(&mut self) {
        self.inspections.reset();
    }

    pub(super) fn inspection_warnings(&self) -> &[String] {
        self.inspections.warnings()
    }

    pub(super) fn observe(
        &mut self,
        session_id: &str,
        turn_id: &str,
        calls: &[ContentBlock],
        results: &[ContentBlock],
        current_artifacts: &[MemoryFrame],
    ) -> ObservedToolRound {
        let result_by_id: HashMap<&str, bool> = results
            .iter()
            .filter_map(|block| match block {
                ContentBlock::ToolResult {
                    tool_use_id, is_error, ..
                } => Some((tool_use_id.as_str(), *is_error)),
                _ => None,
            })
            .collect();
        let mut frames = Vec::new();
        for call in calls {
            let ContentBlock::ToolUse { id, name, input, .. } = call else {
                continue;
            };
            if !matches!(name.as_str(), "Write" | "Edit") || result_by_id.get(id.as_str()) != Some(&false) {
                continue;
            }
            let Some(path) = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(serde_json::Value::as_str)
            else {
                continue;
            };
            frames.push(
                FrameDraft::new(
                    FrameKind::Artifact,
                    FramePayload::Artifact {
                        paths: vec![path.to_string()],
                        revision: revision_digest(name, input, id),
                        operation: name.clone(),
                    },
                )
                .in_session(session_id, Some(turn_id.to_string()))
                .with_source(SourceRef::ToolCall { call_id: id.clone() }),
            );
        }
        if !frames.is_empty() {
            self.inspections.reset();
            return ObservedToolRound { frames };
        }
        self.inspections.observe(calls, &result_by_id);
        let artifact_ids: Vec<String> = current_artifacts.iter().map(|frame| frame.id.clone()).collect();
        if artifact_ids.is_empty() {
            return ObservedToolRound { frames };
        }
        for call in calls {
            let ContentBlock::ToolUse { id, name, input, .. } = call else {
                continue;
            };
            let Some(requirement) = verification_requirement(name, input) else {
                continue;
            };
            let Some(is_error) = result_by_id.get(id.as_str()) else {
                continue;
            };
            frames.push(
                FrameDraft::new(
                    FrameKind::Evidence,
                    FramePayload::Evidence {
                        requirement: requirement.to_string(),
                        artifact_ids: artifact_ids.clone(),
                        outcome: if *is_error {
                            EvidenceOutcome::Failed
                        } else {
                            EvidenceOutcome::Passed
                        },
                        summary: if *is_error {
                            format!("{name} reported failure")
                        } else {
                            format!("{name} completed successfully")
                        },
                        coverage: Some(requirement.to_string()),
                    },
                )
                .in_session(session_id, Some(turn_id.to_string()))
                .with_source(SourceRef::ToolCall { call_id: id.clone() }),
            );
        }
        ObservedToolRound { frames }
    }
}

fn verification_requirement(name: &str, input: &serde_json::Value) -> Option<&'static str> {
    if name != "ExecCommand" {
        return None;
    }
    let command = input
        .get("cmd")
        .or_else(|| input.get("command"))
        .and_then(serde_json::Value::as_str)?
        .to_ascii_lowercase();
    if ["playwright", "cypress", "webdriver", "e2e"]
        .iter()
        .any(|needle| command.contains(needle))
    {
        return Some("runtime-e2e");
    }
    if ["cargo test", "bun test", "vitest", "jest", "pytest", "nextest"]
        .iter()
        .any(|needle| command.contains(needle))
    {
        return Some("tests");
    }
    if [
        "cargo check",
        "cargo clippy",
        "tsc",
        "typecheck",
        "lint",
        "oxlint",
        "git diff --check",
    ]
    .iter()
    .any(|needle| command.contains(needle))
    {
        return Some("static-check");
    }
    None
}

fn revision_digest(name: &str, input: &serde_json::Value, call_id: &str) -> String {
    let bytes = to_vec(&serde_json::json!({"tool":name,"input":input,"call_id":call_id})).unwrap_or_default();
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
