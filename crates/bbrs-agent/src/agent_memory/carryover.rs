use bbrs_memory::frame::{FrameDraft, FrameKind, FramePayload, MemoryFrame, MemoryScope, OutcomeStatus, SourceRef};

pub(super) struct Carryover {
    frame_id: String,
    status: OutcomeStatus,
    unresolved: Vec<String>,
    required_evidence: Vec<String>,
}

pub(super) fn find(frames: &[MemoryFrame], session_id: &str, request: &str) -> Option<Carryover> {
    if !is_continuation_request(request) {
        return None;
    }
    let latest = frames
        .iter()
        .filter(|frame| {
            frame.scope == MemoryScope::Run
                && frame.session_id.as_deref() == Some(session_id)
                && matches!(frame.payload, FramePayload::Outcome { .. })
        })
        .max_by_key(|frame| frame.seq)?;
    let FramePayload::Outcome {
        status,
        unresolved,
        required_evidence,
        ..
    } = &latest.payload
    else {
        return None;
    };
    if *status == OutcomeStatus::Complete {
        return None;
    }
    Some(Carryover {
        frame_id: latest.id.clone(),
        status: *status,
        unresolved: unresolved.clone(),
        required_evidence: required_evidence.clone(),
    })
}

impl Carryover {
    pub(super) fn required_evidence(&self) -> &[String] {
        &self.required_evidence
    }

    pub(super) fn constraint(&self, session_id: &str, turn_id: &str) -> FrameDraft {
        let unresolved = if self.unresolved.is_empty() {
            "no explicit unresolved items were recorded".to_string()
        } else {
            self.unresolved.join("; ")
        };
        let evidence = if self.required_evidence.is_empty() {
            "no explicit evidence category was recorded".to_string()
        } else {
            self.required_evidence.join(", ")
        };
        FrameDraft::new(
            FrameKind::Constraint,
            FramePayload::Constraint {
                text: format!(
                    "Continuing the latest {} outcome. Preserve these unresolved obligations: {unresolved}. Completion evidence must cover: {evidence}",
                    status_name(self.status)
                ),
            },
        )
        .in_session(session_id, Some(turn_id.to_string()))
        .with_logical_key(format!("run:{turn_id}:carryover"))
        .with_parent(self.frame_id.clone())
        .with_source(SourceRef::Frame {
            frame_id: self.frame_id.clone(),
        })
    }
}

fn is_continuation_request(request: &str) -> bool {
    let request = request.trim().to_lowercase();
    ["继续", "接着", "完成它", "continue", "resume", "keep going"]
        .iter()
        .any(|cue| request.contains(cue))
}

fn status_name(status: OutcomeStatus) -> &'static str {
    match status {
        OutcomeStatus::Complete => "complete",
        OutcomeStatus::Partial => "partial",
        OutcomeStatus::Blocked => "blocked",
    }
}
