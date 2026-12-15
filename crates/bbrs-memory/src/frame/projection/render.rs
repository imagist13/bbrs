use super::super::model::{EvidenceOutcome, FramePayload, HypothesisStatus, MemoryFrame};
use super::working::{EvidenceView, WorkingView};

impl WorkingView {
    pub fn render(&self) -> String {
        self.render_full()
    }

    pub fn render_with_budget(&self, max_tokens: usize) -> String {
        let full = self.render_full();
        let max_bytes = max_tokens.saturating_mul(4);
        if full.len() <= max_bytes {
            return full;
        }
        let mut output = [
            working_header(),
            frame_section("Goal", &self.goals),
            frame_section("Constraints", &self.constraints),
            frame_section("Open loops", &self.open_loops),
        ]
        .concat();
        let rule = completion_rule();
        let optional = [
            ("Artifacts", artifact_section(&self.artifacts)),
            ("Evidence", evidence_section(&self.evidence)),
            ("Plan", frame_section("Plan", &self.plans)),
            ("Next action", next_action_section(self.next_action.as_ref())),
            ("Decisions", frame_section("Decisions", &self.decisions)),
            ("Facts", frame_section("Facts", &self.facts)),
            ("Hypotheses", hypothesis_section(&self.hypotheses)),
        ];
        let mut omitted = Vec::new();
        for (name, section) in optional {
            if section.is_empty() {
                continue;
            }
            if output.len().saturating_add(section.len()).saturating_add(rule.len()) <= max_bytes {
                output.push_str(&section);
            } else {
                omitted.push(name);
            }
        }
        if !omitted.is_empty() {
            output.push_str(&format!(
                "\n[Working view budget omitted detail from: {}. The immutable frames remain available by ID.]\n",
                omitted.join(", ")
            ));
        }
        output.push_str(&rule);
        output
    }

    fn render_full(&self) -> String {
        [
            working_header(),
            frame_section("Goal", &self.goals),
            frame_section("Constraints", &self.constraints),
            frame_section("Plan", &self.plans),
            frame_section("Facts", &self.facts),
            artifact_section(&self.artifacts),
            evidence_section(&self.evidence),
            frame_section("Decisions", &self.decisions),
            frame_section("Open loops", &self.open_loops),
            hypothesis_section(&self.hypotheses),
            next_action_section(self.next_action.as_ref()),
            completion_rule(),
        ]
        .concat()
    }
}

fn working_header() -> String {
    String::from("[BBRS working memory — generated from active memory frames; not a new user request]\n")
}

fn frame_section(heading: &str, frames: &[MemoryFrame]) -> String {
    if frames.is_empty() {
        return String::new();
    }
    let mut output = format!("\n{heading}:\n");
    for frame in frames {
        output.push_str(&format!(
            "- {} (frame {})\n",
            frame.payload_text().unwrap_or("<non-text payload>"),
            short(&frame.id)
        ));
    }
    output
}

fn artifact_section(frames: &[MemoryFrame]) -> String {
    let mut output = String::new();
    for frame in frames {
        if let FramePayload::Artifact {
            paths,
            revision,
            operation,
        } = &frame.payload
        {
            if output.is_empty() {
                output.push_str("\nArtifacts:\n");
            }
            output.push_str(&format!(
                "- {} [{}] (frame {}, revision {})\n",
                paths.join(", "),
                operation,
                frame.id,
                short(revision)
            ));
        }
    }
    output
}

fn evidence_section(items: &[EvidenceView]) -> String {
    let mut output = String::new();
    for item in items {
        if let FramePayload::Evidence {
            requirement,
            outcome,
            summary,
            coverage,
            ..
        } = &item.frame.payload
        {
            if output.is_empty() {
                output.push_str("\nEvidence:\n");
            }
            output.push_str(&format!(
                "- {} [{}; {}; {} for current artifact] (frame {}): {}\n",
                requirement,
                outcome_name(*outcome),
                if item.applies_to_current_artifact {
                    "applies"
                } else {
                    "does not apply"
                },
                coverage.as_deref().unwrap_or("coverage not recorded"),
                item.frame.id,
                summary
            ));
        }
    }
    output
}

fn hypothesis_section(frames: &[MemoryFrame]) -> String {
    let mut output = String::new();
    for frame in frames {
        if let FramePayload::Hypothesis {
            question,
            explanation,
            discriminating_observation,
            status,
        } = &frame.payload
        {
            if output.is_empty() {
                output.push_str("\nHypotheses:\n");
            }
            output.push_str(&format!(
                "- [{}] {question}: {explanation}. Discriminating observation: {discriminating_observation} (frame {})\n",
                hypothesis_name(*status),
                short(&frame.id)
            ));
        }
    }
    output
}

fn next_action_section(frame: Option<&MemoryFrame>) -> String {
    let Some(frame) = frame else {
        return String::new();
    };
    format!(
        "\nNext action:\n{}\n",
        frame.payload_text().unwrap_or("<missing next action>")
    )
}

fn completion_rule() -> String {
    String::from(
        "\nCompletion rule: after changing files or external state, call CompleteTask with current evidence. Source edits and static checks do not prove runtime behavior or persistence.\n",
    )
}

fn short(value: &str) -> String {
    value.chars().take(8).collect()
}

fn outcome_name(outcome: EvidenceOutcome) -> &'static str {
    match outcome {
        EvidenceOutcome::Passed => "passed",
        EvidenceOutcome::Failed => "failed",
        EvidenceOutcome::Inconclusive => "inconclusive",
    }
}

fn hypothesis_name(status: HypothesisStatus) -> &'static str {
    match status {
        HypothesisStatus::Unresolved => "unresolved",
        HypothesisStatus::Supported => "supported",
        HypothesisStatus::Rejected => "rejected",
    }
}
