use chrono::{DateTime, Utc};

use super::super::model::{FramePayload, MemoryFrame, MemoryScope};
use super::activity::{active_frames, current_artifact_ids};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorkingView {
    pub goals: Vec<MemoryFrame>,
    pub constraints: Vec<MemoryFrame>,
    pub plans: Vec<MemoryFrame>,
    pub facts: Vec<MemoryFrame>,
    pub artifacts: Vec<MemoryFrame>,
    pub evidence: Vec<EvidenceView>,
    pub decisions: Vec<MemoryFrame>,
    pub open_loops: Vec<MemoryFrame>,
    pub hypotheses: Vec<MemoryFrame>,
    pub next_action: Option<MemoryFrame>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceView {
    pub frame: MemoryFrame,
    pub applies_to_current_artifact: bool,
}

impl WorkingView {
    pub fn project(frames: &[MemoryFrame], session_id: &str, turn_id: &str, as_of: DateTime<Utc>) -> Self {
        let current: Vec<MemoryFrame> = frames
            .iter()
            .filter(|frame| {
                frame.scope == MemoryScope::Run
                    && frame.session_id.as_deref() == Some(session_id)
                    && frame.turn_id.as_deref() == Some(turn_id)
            })
            .cloned()
            .collect();
        let active = active_frames(&current, as_of);
        let current_artifacts = current_artifact_ids(&active);
        let mut view = Self::default();
        for frame in active {
            if frame.logical_key.as_deref() == Some("run:next-action") {
                view.next_action = Some(frame);
                continue;
            }
            match &frame.payload {
                FramePayload::Goal { .. } => view.goals.push(frame),
                FramePayload::Constraint { .. } => view.constraints.push(frame),
                FramePayload::Plan { .. } => view.plans.push(frame),
                FramePayload::Fact { .. } => view.facts.push(frame),
                FramePayload::Artifact { .. } if current_artifacts.contains(&frame.id) => view.artifacts.push(frame),
                FramePayload::Artifact { .. } => {}
                FramePayload::Evidence { artifact_ids, .. } => {
                    let applies =
                        !artifact_ids.is_empty() && artifact_ids.iter().all(|id| current_artifacts.contains(id));
                    view.evidence.push(EvidenceView {
                        frame,
                        applies_to_current_artifact: applies,
                    });
                }
                FramePayload::Decision { .. } => view.decisions.push(frame),
                FramePayload::OpenLoop { .. } => view.open_loops.push(frame),
                FramePayload::Hypothesis { .. } => view.hypotheses.push(frame),
                FramePayload::Summary { .. }
                | FramePayload::Outcome { .. }
                | FramePayload::Preference { .. }
                | FramePayload::Reference { .. } => {}
            }
        }
        view
    }

    pub fn is_empty(&self) -> bool {
        self.goals.is_empty()
            && self.constraints.is_empty()
            && self.plans.is_empty()
            && self.facts.is_empty()
            && self.artifacts.is_empty()
            && self.evidence.is_empty()
            && self.decisions.is_empty()
            && self.open_loops.is_empty()
            && self.hypotheses.is_empty()
            && self.next_action.is_none()
    }

    pub fn estimated_tokens(&self) -> usize {
        self.render().len() / 4
    }
}
