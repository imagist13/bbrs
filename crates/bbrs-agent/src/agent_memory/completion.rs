use std::collections::HashSet;

use bbrs_memory::frame::{
    EvidenceOutcome, FrameDraft, FrameKind, FramePayload, MemoryFrame, OutcomeStatus, SourceRef, WorkingView,
};

pub(super) struct CompletionPolicy {
    required_evidence: Vec<String>,
}

pub(crate) struct CompletionValidation {
    pub(crate) accepted: bool,
    pub(crate) message: String,
}

pub(super) struct CompletionEvaluation {
    pub(super) validation: CompletionValidation,
    pub(super) outcome: Option<CompletionOutcome>,
}

pub(super) struct CompletionOutcome {
    pub(super) status: OutcomeStatus,
    pub(super) text: String,
    pub(super) unresolved: Vec<String>,
    pub(super) required_evidence: Vec<String>,
}

impl CompletionPolicy {
    pub(super) fn new() -> Self {
        Self {
            required_evidence: Vec::new(),
        }
    }

    pub(super) fn begin_run(&mut self) {
        self.required_evidence.clear();
    }

    pub(super) fn requirements(&self) -> &[String] {
        &self.required_evidence
    }

    pub(super) fn inherit_requirements(&mut self, inherited: &[String]) {
        for requirement in inherited {
            if !self.required_evidence.contains(requirement) {
                self.required_evidence.push(requirement.clone());
            }
        }
    }
}

pub(super) fn evaluate_completion(
    input: &serde_json::Value,
    view: Option<&WorkingView>,
    required_evidence: &[String],
) -> CompletionEvaluation {
    let Some(status) = input.get("status").and_then(serde_json::Value::as_str) else {
        return rejected("Missing required parameter: status");
    };
    let Some(summary) = input.get("summary").and_then(serde_json::Value::as_str) else {
        return rejected("Missing required parameter: summary");
    };
    if summary.trim().is_empty() {
        return rejected("summary must not be empty");
    }
    let Some(evidence_ids) = string_array(input.get("evidence_ids")) else {
        return rejected("Missing required string array: evidence_ids");
    };
    let Some(unresolved) = string_array(input.get("unresolved")) else {
        return rejected("Missing required string array: unresolved");
    };
    let outcome = match status {
        "complete" => OutcomeStatus::Complete,
        "partial" => OutcomeStatus::Partial,
        "blocked" => OutcomeStatus::Blocked,
        other => return rejected(&format!("Unknown completion status: {other}")),
    };
    if outcome != OutcomeStatus::Complete {
        if unresolved.iter().all(|item| item.trim().is_empty()) {
            return rejected("partial or blocked outcomes must name unresolved work");
        }
        return accepted(
            format!("Completion accepted as {status} with unresolved work recorded."),
            Some(CompletionOutcome {
                status: outcome,
                text: summary.to_string(),
                unresolved,
                required_evidence: required_evidence.to_vec(),
            }),
        );
    }
    let Some(view) = view else {
        return accepted(
            "No active task memory requires evidence.".to_string(),
            Some(CompletionOutcome {
                status: outcome,
                text: summary.to_string(),
                unresolved: Vec::new(),
                required_evidence: required_evidence.to_vec(),
            }),
        );
    };
    if view.artifacts.is_empty() && required_evidence.is_empty() {
        if !unresolved.is_empty() {
            return rejected("complete outcome must not contain unresolved work");
        }
        return accepted(
            "Completion accepted; this task made no artifact changes.".to_string(),
            Some(CompletionOutcome {
                status: outcome,
                text: summary.to_string(),
                unresolved: Vec::new(),
                required_evidence: Vec::new(),
            }),
        );
    }
    if !unresolved.is_empty() {
        return rejected("complete outcome must not contain unresolved work; use partial or blocked");
    }
    if evidence_ids.is_empty() {
        return rejected("complete outcome for changed artifacts requires current evidence IDs");
    }
    let mut covered = HashSet::new();
    for id in &evidence_ids {
        let Some(item) = view.evidence.iter().find(|item| item.frame.id == *id) else {
            return rejected(&format!("evidence frame {id} is not active in this run"));
        };
        if !item.applies_to_current_artifact {
            return rejected(&format!("evidence frame {id} applies to an older artifact"));
        }
        let FramePayload::Evidence {
            requirement, outcome, ..
        } = &item.frame.payload
        else {
            continue;
        };
        if *outcome != EvidenceOutcome::Passed {
            return rejected(&format!("evidence frame {id} did not pass"));
        }
        covered.insert(requirement.as_str());
    }
    let missing: Vec<&str> = required_evidence
        .iter()
        .filter(|requirement| !covered.contains(requirement.as_str()))
        .map(String::as_str)
        .collect();
    if !missing.is_empty() {
        return rejected(&format!(
            "completion evidence is missing required coverage: {}",
            missing.join(", ")
        ));
    }
    accepted(
        "Completion accepted. Evidence applies to the current artifact.".to_string(),
        Some(CompletionOutcome {
            status: outcome,
            text: summary.to_string(),
            unresolved: Vec::new(),
            required_evidence: required_evidence.to_vec(),
        }),
    )
}

pub(super) fn requirement_constraint(session_id: &str, turn_id: &str, required: &[String]) -> FrameDraft {
    FrameDraft::new(
        FrameKind::Constraint,
        FramePayload::Constraint {
            text: format!("Completion evidence must cover: {}.", required.join(", ")),
        },
    )
    .in_session(session_id, Some(turn_id.to_string()))
    .with_logical_key(format!("run:{turn_id}:completion-evidence"))
    .with_source(SourceRef::External {
        kind: "completion_policy".to_string(),
        reference: turn_id.to_string(),
    })
}

pub(super) fn outcome_frame(session_id: &str, turn_id: &str, outcome: CompletionOutcome) -> FrameDraft {
    FrameDraft::new(
        FrameKind::Outcome,
        FramePayload::Outcome {
            status: outcome.status,
            text: outcome.text,
            unresolved: outcome.unresolved,
            required_evidence: outcome.required_evidence,
        },
    )
    .in_session(session_id, Some(turn_id.to_string()))
    .with_logical_key(format!("run:{turn_id}:outcome"))
    .with_source(SourceRef::External {
        kind: "completion_action".to_string(),
        reference: turn_id.to_string(),
    })
}

pub(super) fn accepted_outcome_status(
    frames: &[MemoryFrame],
    session_id: &str,
    turn_id: &str,
) -> Option<OutcomeStatus> {
    let key = format!("run:{turn_id}:outcome");
    let current: Vec<_> = frames
        .iter()
        .filter(|frame| frame.session_id.as_deref() == Some(session_id) && frame.turn_id.as_deref() == Some(turn_id))
        .collect();
    let artifact_seq = current
        .iter()
        .filter(|frame| matches!(frame.payload, FramePayload::Artifact { .. }))
        .map(|frame| frame.seq)
        .max()
        .unwrap_or(0);
    current.iter().rev().find_map(|frame| {
        if frame.logical_key.as_deref() == Some(key.as_str())
            && frame.seq > artifact_seq
            && let FramePayload::Outcome { status, .. } = &frame.payload
        {
            Some(*status)
        } else {
            None
        }
    })
}

fn string_array(value: Option<&serde_json::Value>) -> Option<Vec<String>> {
    value?
        .as_array()?
        .iter()
        .map(|item| item.as_str().map(str::to_string))
        .collect()
}

fn accepted(message: String, outcome: Option<CompletionOutcome>) -> CompletionEvaluation {
    CompletionEvaluation {
        validation: CompletionValidation {
            accepted: true,
            message,
        },
        outcome,
    }
}

fn rejected(message: &str) -> CompletionEvaluation {
    CompletionEvaluation {
        validation: CompletionValidation {
            accepted: false,
            message: format!("Completion rejected: {message}. Provide current evidence or report partial/blocked."),
        },
        outcome: None,
    }
}
