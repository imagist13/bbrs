use std::path::Path;

use chrono::{DateTime, Utc};

use bbrs_memory::frame::{
    FrameDraft, FrameError, FrameKind, FramePayload, FrameStore, OutcomeStatus, SourceRef, WorkingView,
};
use bbrs_types::message::ContentBlock;
use bbrs_types::tool::ToolResult;

use super::CompletionValidation;
use super::carryover;
use super::completion::{self, CompletionEvaluation, CompletionPolicy};
use super::context::build_working_context;
use super::fold::summary_frame;
use super::recorder::ToolObserver;

pub(crate) struct AgentMemory {
    store: FrameStore,
    session_id: Option<String>,
    current_turn_id: Option<String>,
    initialization_error: Option<String>,
    observer: ToolObserver,
    completion: CompletionPolicy,
    carryover_active: bool,
}

impl AgentMemory {
    pub(crate) fn in_memory() -> Self {
        Self::from_store(FrameStore::in_memory(), None)
    }

    pub(crate) fn open(path: &Path) -> Self {
        match FrameStore::open(path) {
            Ok(store) => Self::from_store(store, None),
            Err(error) => Self::from_store(FrameStore::in_memory(), Some(error.to_string())),
        }
    }

    fn from_store(store: FrameStore, initialization_error: Option<String>) -> Self {
        Self {
            store,
            session_id: None,
            current_turn_id: None,
            initialization_error,
            observer: ToolObserver::new(),
            completion: CompletionPolicy::new(),
            carryover_active: false,
        }
    }

    pub(crate) fn attach_session(&mut self, session_id: &str, path: &Path) -> Result<(), FrameError> {
        if self.session_id.as_deref() == Some(session_id) && self.initialization_error.is_none() {
            return Ok(());
        }
        self.store = FrameStore::open(path)?;
        self.session_id = Some(session_id.to_string());
        self.initialization_error = None;
        Ok(())
    }

    pub(crate) fn attach_memory_session(&mut self, session_id: &str) {
        self.session_id = Some(session_id.to_string());
    }

    pub(crate) fn begin_run(&mut self, session_id: &str, turn_id: &str, request: &str) -> Result<(), FrameError> {
        self.take_initialization_error()?;
        self.session_id = Some(session_id.to_string());
        self.current_turn_id = Some(turn_id.to_string());
        self.observer.reset_run();
        self.completion.begin_run();
        self.carryover_active = false;
        let carried = carryover::find(self.store.frames(), session_id, request);
        let goal = FrameDraft::new(
            FrameKind::Goal,
            FramePayload::Goal {
                text: request.to_string(),
            },
        )
        .in_session(session_id, Some(turn_id.to_string()))
        .with_logical_key(format!("run:{turn_id}:goal"))
        .with_source(SourceRef::External {
            kind: "user_request".to_string(),
            reference: turn_id.to_string(),
        });
        self.store.append(goal)?;
        if let Some(carried) = carried {
            self.completion.inherit_requirements(carried.required_evidence());
            self.carryover_active = true;
            if !self.completion.requirements().is_empty() {
                self.append_requirement_constraint(session_id, turn_id)?;
            }
            self.store.append(carried.constraint(session_id, turn_id))?;
        }
        Ok(())
    }

    pub(crate) fn record_tool_round(
        &mut self,
        calls: &[ContentBlock],
        results: &[ContentBlock],
    ) -> Result<(), FrameError> {
        self.take_initialization_error()?;
        let (Some(session_id), Some(turn_id)) = (self.session_id.clone(), self.current_turn_id.clone()) else {
            return Ok(());
        };
        let artifacts = self
            .working_view(Utc::now())
            .map(|view| view.artifacts)
            .unwrap_or_default();
        let observed = self.observer.observe(&session_id, &turn_id, calls, results, &artifacts);
        for frame in observed.frames {
            self.store.append(frame)?;
        }
        Ok(())
    }

    pub(crate) fn working_view(&self, as_of: DateTime<Utc>) -> Option<WorkingView> {
        Some(WorkingView::project(
            self.store.frames(),
            self.session_id.as_deref()?,
            self.current_turn_id.as_deref()?,
            as_of,
        ))
    }

    pub(crate) fn working_context(&self, as_of: DateTime<Utc>) -> Option<String> {
        build_working_context(&self.working_view(as_of)?, self.observer.inspection_warnings())
    }

    pub(crate) fn record_context_fold(&mut self, summary: &str) -> Result<(), FrameError> {
        self.take_initialization_error()?;
        let (Some(session_id), Some(turn_id)) = (self.session_id.as_deref(), self.current_turn_id.as_deref()) else {
            return Ok(());
        };
        let draft = summary_frame(self.store.frames(), session_id, turn_id, summary);
        self.store.append(draft)?;
        Ok(())
    }

    pub(crate) fn completion_required(&self, as_of: DateTime<Utc>) -> bool {
        (self.carryover_active || self.working_view(as_of).is_some_and(|view| !view.artifacts.is_empty()))
            && !self.completion_accepted()
    }

    pub(crate) fn control_tool_result(&mut self, call: &ContentBlock) -> Option<ToolResult> {
        let ContentBlock::ToolUse { name, input, .. } = call else {
            return None;
        };
        if name != "CompleteTask" {
            return None;
        }
        let validation = self.validate_completion(input);
        Some(ToolResult {
            content: validation.message,
            is_error: !validation.accepted,
        })
    }

    pub(crate) fn validate_completion(&mut self, input: &serde_json::Value) -> CompletionValidation {
        if let Some(existing) = self.accepted_outcome_status() {
            let requested = input
                .get("status")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default();
            if existing == OutcomeStatus::Complete || requested != "complete" {
                return CompletionValidation {
                    accepted: true,
                    message: format!(
                        "Completion already recorded as {}; no duplicate outcome was appended.",
                        status_name(existing)
                    ),
                };
            }
        }
        let view = self.working_view(Utc::now());
        let evaluation = completion::evaluate_completion(input, view.as_ref(), self.completion.requirements());
        self.persist_outcome(evaluation)
    }

    fn append_requirement_constraint(&mut self, session_id: &str, turn_id: &str) -> Result<(), FrameError> {
        let draft = completion::requirement_constraint(session_id, turn_id, self.completion.requirements());
        self.store.append(draft)?;
        Ok(())
    }

    fn persist_outcome(&mut self, evaluation: CompletionEvaluation) -> CompletionValidation {
        let Some(outcome) = evaluation.outcome else {
            return evaluation.validation;
        };
        let (Some(session_id), Some(turn_id)) = (self.session_id.as_deref(), self.current_turn_id.as_deref()) else {
            return evaluation.validation;
        };
        let draft = completion::outcome_frame(session_id, turn_id, outcome);
        match self.store.append(draft) {
            Ok(_) => evaluation.validation,
            Err(error) => CompletionValidation {
                accepted: false,
                message: format!("Completion rejected: failed to persist outcome: {error}"),
            },
        }
    }

    fn completion_accepted(&self) -> bool {
        self.accepted_outcome_status().is_some()
    }

    fn accepted_outcome_status(&self) -> Option<OutcomeStatus> {
        completion::accepted_outcome_status(
            self.store.frames(),
            self.session_id.as_deref()?,
            self.current_turn_id.as_deref()?,
        )
    }

    fn take_initialization_error(&mut self) -> Result<(), FrameError> {
        if let Some(error) = self.initialization_error.take() {
            return Err(FrameError::InvalidFrame { line: 0, reason: error });
        }
        Ok(())
    }
}

fn status_name(status: OutcomeStatus) -> &'static str {
    match status {
        OutcomeStatus::Complete => "complete",
        OutcomeStatus::Partial => "partial",
        OutcomeStatus::Blocked => "blocked",
    }
}
