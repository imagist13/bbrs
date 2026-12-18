use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Digest;

use bbrs_types::tool::{ReadObservation, ToolResultSemantics};

use super::artifact::ArtifactRef;

pub const RUN_STATE_VERSION: u32 = 1;

/// Durable checkpoint for one user-initiated agent run.
///
/// The state contains decisions and references only. Provider calls, tool
/// execution, file writes, and event emission are performed by the engine
/// after a transition has been durably checkpointed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunState {
    pub schema_version: u32,
    pub run_id: String,
    pub turn_id: String,
    pub phase: RunPhase,
    pub model_turns: usize,
    pub tool_rounds: usize,
    pub budget: RunBudget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_tool_round: Option<ToolRoundCheckpoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub completed_results: Vec<ResultReference>,
    #[serde(default)]
    pub retries: RetryState,
    #[serde(default)]
    pub progress: ProgressState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub termination: Option<Termination>,
}

impl RunState {
    pub fn new(run_id: impl Into<String>, turn_id: impl Into<String>, budget: RunBudget) -> Self {
        Self {
            schema_version: RUN_STATE_VERSION,
            run_id: run_id.into(),
            turn_id: turn_id.into(),
            phase: RunPhase::Ready,
            model_turns: 0,
            tool_rounds: 0,
            budget,
            pending_tool_round: None,
            completed_results: Vec::new(),
            retries: RetryState::default(),
            progress: ProgressState::default(),
            termination: None,
        }
    }

    /// Check whether a model request fits the predeclared run budget.
    ///
    /// Normal turns may not consume the finalization reserve. A requested
    /// finalization may use it, but the engine never invokes finalization as
    /// an automatic consequence of exhausting normal turns.
    pub fn begin_model_request(&mut self, kind: ModelRequestKind) -> Result<(), StateTransitionError> {
        if self.termination.is_some() {
            return Err(StateTransitionError::Terminated);
        }
        if !matches!(self.phase, RunPhase::Ready | RunPhase::AwaitingModel) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        let requested = self.model_turns.saturating_add(1);
        let available = self.budget.max_model_requests;
        if available.is_some_and(|available| requested > available) {
            return Err(StateTransitionError::BudgetExhausted(kind));
        }
        self.model_turns = requested;
        self.phase = RunPhase::ModelRequest {
            kind,
            request_number: requested,
        };
        Ok(())
    }

    /// Consume the single empty-final retry and reopen the model phase.
    pub fn retry_after_empty_final(&mut self) -> Result<bool, StateTransitionError> {
        if !matches!(self.phase, RunPhase::ModelRequest { .. }) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        if !self.retries.allow_empty_final_retry() {
            return Ok(false);
        }
        self.phase = RunPhase::AwaitingModel;
        Ok(true)
    }

    /// Reopen model generation after rejecting a final answer that still has
    /// explicit unfinished work or verification obligations.
    pub fn retry_after_rejected_final(&mut self) -> Result<(), StateTransitionError> {
        if !matches!(self.phase, RunPhase::ModelRequest { .. }) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        self.phase = RunPhase::AwaitingModel;
        Ok(())
    }

    /// Convert a truncated normal response into an explicitly budgeted
    /// finalization request. No other transition schedules this request.
    pub fn request_finalization(&mut self) -> Result<(), StateTransitionError> {
        if !matches!(self.phase, RunPhase::ModelRequest { .. }) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        self.phase = RunPhase::AwaitingModel;
        self.begin_model_request(ModelRequestKind::Finalization)
    }

    /// Record that a provider response requested tools, before any side effect
    /// is attempted. Callers must persist the returned state before execution.
    pub fn begin_tool_round(
        &mut self,
        calls: Vec<ToolCallRecord>,
    ) -> Result<&ToolRoundCheckpoint, StateTransitionError> {
        if !matches!(self.phase, RunPhase::ModelRequest { .. }) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        if calls.is_empty() {
            return Err(StateTransitionError::EmptyToolRound);
        }
        self.tool_rounds = self.tool_rounds.saturating_add(1);
        self.pending_tool_round = Some(ToolRoundCheckpoint {
            round: self.tool_rounds,
            calls,
            write_ahead: true,
        });
        self.phase = RunPhase::ExecutingTools {
            round: self.tool_rounds,
        };
        Ok(self
            .pending_tool_round
            .as_ref()
            .expect("pending tool round was inserted above"))
    }

    /// Commit results for the exact pending round. Tool outputs are already in
    /// the artifact store; this transition records only immutable references
    /// and updates progress/guards.
    pub fn commit_tool_round(
        &mut self,
        mut results: Vec<ToolResultRecord>,
    ) -> Result<RoundTransition, StateTransitionError> {
        let pending = self
            .pending_tool_round
            .take()
            .ok_or(StateTransitionError::NoPendingToolRound)?;
        if results.len() != pending.calls.len()
            || pending
                .calls
                .iter()
                .zip(&results)
                .any(|(call, result)| call.id != result.call_id)
        {
            self.pending_tool_round = Some(pending);
            return Err(StateTransitionError::ResultMismatch);
        }

        let (progressed, observed_files) = observe_progress(&mut self.progress, &mut results);
        let failure_key = failures_key(&pending.calls, &results);
        self.retries.update_failures(failure_key.as_deref());
        let all_malformed = results.iter().all(|result| result.malformed);
        self.retries.update_malformed(all_malformed);

        for result in &results {
            self.completed_results.push(ResultReference {
                call_id: result.call_id.clone(),
                semantics: result.semantics,
                artifact: result.artifact.clone(),
                uncertain: result.uncertain,
            });
        }

        let mut stall_notice = None;
        if progressed {
            self.progress.no_progress_rounds = 0;
        } else if !results
            .iter()
            .all(|result| result.semantics == ToolResultSemantics::Failure)
        {
            self.progress.no_progress_rounds = self.progress.no_progress_rounds.saturating_add(1);
            stall_notice = if observed_files.is_empty() {
                (self.budget.stall_after_rounds > 0
                    && self.progress.no_progress_rounds == self.budget.stall_after_rounds)
                    .then(|| StallNotice {
                        level: 1,
                        path: "workspace".to_string(),
                        coverage_percent: 0,
                        recent_overlap_percent: 0,
                        low_yield_rounds: self.progress.no_progress_rounds as u8,
                    })
            } else {
                self.progress
                    .note_low_yield_round(&observed_files, self.budget.stall_after_rounds)
            };
        }

        let malformed_limit = all_malformed
            && self.budget.max_consecutive_malformed_rounds > 0
            && self.retries.consecutive_malformed_rounds >= self.budget.max_consecutive_malformed_rounds;
        if malformed_limit {
            let termination = self.finish(TerminationReason::RepeatedMalformedToolCall);
            return Ok(RoundTransition::Stop { termination });
        }
        let failed_limit = self.budget.max_consecutive_failed_rounds > 0
            && self.retries.consecutive_failed_rounds >= self.budget.max_consecutive_failed_rounds;
        if failed_limit {
            let termination = self.finish(TerminationReason::RepeatedToolFailure);
            return Ok(RoundTransition::Stop { termination });
        }

        self.phase = RunPhase::AwaitingModel;
        Ok(RoundTransition::Continue { stall_notice })
    }

    /// Complete a normal answer.
    pub fn complete(&mut self) -> Result<Termination, StateTransitionError> {
        if !matches!(self.phase, RunPhase::ModelRequest { .. }) {
            return Err(StateTransitionError::UnexpectedPhase(self.phase));
        }
        Ok(self.finish(TerminationReason::Completed))
    }

    /// Convert an ambiguous pending round into explicit uncertain results.
    ///
    /// No call is replayed. This is the only transition allowed from the
    /// write-ahead `ExecutingTools` phase after a process/session resume.
    pub fn recover_interrupted_tools(&mut self) -> Result<RecoveryTransition, StateTransitionError> {
        let Some(pending) = self.pending_tool_round.take() else {
            return Err(StateTransitionError::NoPendingToolRound);
        };
        let uncertain = pending
            .calls
            .into_iter()
            .map(|call| ToolResultRecord {
                call_id: call.id,
                semantics: ToolResultSemantics::Failure,
                artifact: None,
                uncertain: true,
                malformed: false,
                observation: None,
            })
            .collect::<Vec<_>>();
        self.completed_results
            .extend(uncertain.iter().map(|result| ResultReference {
                call_id: result.call_id.clone(),
                semantics: result.semantics,
                artifact: None,
                uncertain: true,
            }));
        self.phase = RunPhase::AwaitingModel;
        Ok(RecoveryTransition { uncertain })
    }

    pub fn terminate(&mut self, reason: TerminationReason) -> Termination {
        self.finish(reason)
    }

    pub fn pending_tool_round(&self) -> Option<&ToolRoundCheckpoint> {
        self.pending_tool_round.as_ref()
    }

    pub fn restricted_read_versions(&self) -> BTreeMap<String, String> {
        self.progress.restricted_read_versions()
    }

    pub fn is_terminal(&self) -> bool {
        self.termination.is_some()
    }

    fn finish(&mut self, reason: TerminationReason) -> Termination {
        let termination = Termination {
            reason,
            model_turns: self.model_turns,
            tool_rounds: self.tool_rounds,
        };
        self.phase = RunPhase::Terminal;
        self.termination = Some(termination.clone());
        termination
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunBudget {
    pub max_model_requests: Option<usize>,
    /// Requests held back from normal turns. Requested finalization may use
    /// this capacity, but budget exhaustion never schedules it implicitly.
    pub finalization_reserve: usize,
    pub max_consecutive_failed_rounds: usize,
    pub max_consecutive_malformed_rounds: usize,
    pub stall_after_rounds: usize,
    pub input_token_budget: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RunPhase {
    Ready,
    ModelRequest {
        kind: ModelRequestKind,
        request_number: usize,
    },
    ExecutingTools {
        round: usize,
    },
    AwaitingModel,
    Terminal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelRequestKind {
    Normal,
    Finalization,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRoundCheckpoint {
    pub round: usize,
    pub calls: Vec<ToolCallRecord>,
    /// Always true in persisted state. Kept explicit so readers can verify
    /// that execution requires a write-ahead checkpoint.
    pub write_ahead: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: String,
    pub name: String,
    pub input: Value,
    pub input_digest: String,
}

impl ToolCallRecord {
    pub fn new(id: String, name: String, input: Value) -> Self {
        let input_digest = digest_json(&input);
        Self {
            id,
            name,
            input,
            input_digest,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResultRecord {
    pub call_id: String,
    pub semantics: ToolResultSemantics,
    pub artifact: Option<ArtifactRef>,
    /// The call may have produced an external side effect, but its result was
    /// not committed before interruption. Recovery never executes it again.
    #[serde(default, skip_serializing_if = "is_false")]
    pub uncertain: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub malformed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observation: Option<ReadObservation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultReference {
    pub call_id: String,
    pub semantics: ToolResultSemantics,
    pub artifact: Option<ArtifactRef>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub uncertain: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RetryState {
    #[serde(default)]
    pub empty_final_retries: usize,
    #[serde(default)]
    pub consecutive_failed_rounds: usize,
    #[serde(default)]
    pub consecutive_malformed_rounds: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_failed_round: Option<String>,
}

impl RetryState {
    pub fn allow_empty_final_retry(&mut self) -> bool {
        if self.empty_final_retries >= 1 {
            return false;
        }
        self.empty_final_retries += 1;
        true
    }

    fn update_failures(&mut self, fingerprint: Option<&str>) {
        let Some(fingerprint) = fingerprint else {
            self.consecutive_failed_rounds = 0;
            self.last_failed_round = None;
            return;
        };
        if self.last_failed_round.as_deref() == Some(fingerprint) {
            self.consecutive_failed_rounds = self.consecutive_failed_rounds.saturating_add(1);
        } else {
            self.consecutive_failed_rounds = 1;
            self.last_failed_round = Some(fingerprint.to_string());
        }
    }

    fn update_malformed(&mut self, malformed: bool) {
        if malformed {
            self.consecutive_malformed_rounds = self.consecutive_malformed_rounds.saturating_add(1);
        } else {
            self.consecutive_malformed_rounds = 0;
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProgressState {
    #[serde(default)]
    pub no_progress_rounds: usize,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    seen_evidence: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    read_coverage: BTreeMap<String, FileReadCoverage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StallNotice {
    pub level: u8,
    pub path: String,
    pub coverage_percent: u8,
    pub recent_overlap_percent: u8,
    pub low_yield_rounds: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileReadCoverage {
    version: String,
    total_lines: usize,
    covered: Vec<LineRange>,
    initialized: bool,
    low_yield_rounds: u8,
    last_notice_level: u8,
    #[serde(default)]
    recent_overlaps: Vec<u8>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct LineRange {
    start: usize,
    end: usize,
}

impl ProgressState {
    fn record_read(&mut self, observation: &ReadObservation) -> bool {
        let entry = self
            .read_coverage
            .entry(observation.path.clone())
            .or_insert_with(|| FileReadCoverage {
                version: observation.file_version.clone(),
                total_lines: observation.total_lines,
                covered: Vec::new(),
                initialized: false,
                low_yield_rounds: 0,
                last_notice_level: 0,
                recent_overlaps: Vec::new(),
            });
        if entry.version != observation.file_version {
            entry.version = observation.file_version.clone();
            entry.covered.clear();
            entry.initialized = false;
            entry.low_yield_rounds = 0;
            entry.last_notice_level = 0;
            entry.recent_overlaps.clear();
        }
        entry.total_lines = observation.total_lines;

        let first_observation = !entry.initialized;
        entry.initialized = true;
        if observation.end_line < observation.start_line {
            return first_observation;
        }

        let observed_lines = observation.end_line - observation.start_line + 1;
        let overlap = entry.overlap_lines(observation.start_line, observation.end_line);
        let overlap_percent = ((overlap.saturating_mul(100)) / observed_lines.max(1)).min(100) as u8;
        entry.recent_overlaps.push(overlap_percent);
        if entry.recent_overlaps.len() > 8 {
            entry.recent_overlaps.remove(0);
        }
        let previous = entry.covered_lines();
        entry.add_range(LineRange {
            start: observation.start_line,
            end: observation.end_line,
        });
        let new_evidence = entry.covered_lines() > previous || first_observation;
        if new_evidence {
            entry.low_yield_rounds = 0;
            entry.last_notice_level = 0;
        }
        new_evidence
    }

    fn note_low_yield_round(&mut self, files: &BTreeSet<String>, base: usize) -> Option<StallNotice> {
        if files.is_empty() || base == 0 {
            return None;
        }
        let mut notice = None;
        for path in files {
            let Some(entry) = self.read_coverage.get_mut(path) else {
                continue;
            };
            entry.low_yield_rounds = entry.low_yield_rounds.saturating_add(1);
            let level = if entry.low_yield_rounds as usize >= base.saturating_add(2) {
                3
            } else if entry.low_yield_rounds as usize >= base.saturating_add(1) {
                2
            } else if entry.low_yield_rounds as usize >= base {
                1
            } else {
                0
            };
            if level <= entry.last_notice_level {
                continue;
            }
            entry.last_notice_level = level;
            let recent = &entry.recent_overlaps;
            let recent_start = recent.len().saturating_sub(4);
            let recent_overlap_percent = if recent.is_empty() {
                0
            } else {
                (recent[recent_start..]
                    .iter()
                    .map(|value| u16::from(*value))
                    .sum::<u16>()
                    / (recent.len() - recent_start) as u16) as u8
            };
            let coverage_percent = entry
                .covered_lines()
                .saturating_mul(100)
                .checked_div(entry.total_lines)
                .unwrap_or(0)
                .min(100) as u8;
            let candidate = StallNotice {
                level,
                path: path.clone(),
                coverage_percent,
                recent_overlap_percent,
                low_yield_rounds: entry.low_yield_rounds,
            };
            if notice
                .as_ref()
                .is_none_or(|current: &StallNotice| candidate.level > current.level)
            {
                notice = Some(candidate);
            }
        }
        notice
    }

    fn restricted_read_versions(&self) -> BTreeMap<String, String> {
        self.read_coverage
            .iter()
            .filter(|(_, entry)| entry.last_notice_level >= 2)
            .map(|(path, entry)| (path.clone(), entry.version.clone()))
            .collect()
    }
}

impl FileReadCoverage {
    fn covered_lines(&self) -> usize {
        self.covered.iter().map(range_len).sum()
    }

    fn overlap_lines(&self, start: usize, end: usize) -> usize {
        self.covered
            .iter()
            .map(|range| {
                if range.end < start || range.start > end {
                    0
                } else {
                    range.end.min(end) - range.start.max(start) + 1
                }
            })
            .sum()
    }

    fn add_range(&mut self, range: LineRange) {
        self.covered.push(range);
        self.covered.sort_by_key(|range| range.start);
        let mut merged: Vec<LineRange> = Vec::with_capacity(self.covered.len());
        for range in self.covered.drain(..) {
            if let Some(last) = merged.last_mut()
                && range.start <= last.end.saturating_add(1)
            {
                last.end = last.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        self.covered = merged;
    }
}

fn range_len(range: &LineRange) -> usize {
    range.end.saturating_sub(range.start).saturating_add(1)
}

#[derive(Debug, Clone)]
pub enum RoundTransition {
    Continue { stall_notice: Option<StallNotice> },
    Stop { termination: Termination },
}

#[derive(Debug, Clone)]
pub struct RecoveryTransition {
    pub uncertain: Vec<ToolResultRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Termination {
    pub reason: TerminationReason,
    pub model_turns: usize,
    pub tool_rounds: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminationReason {
    Completed,
    MaxTurns,
    MaxTokens,
    EmptyFinal,
    RepeatedToolFailure,
    RepeatedMalformedToolCall,
    ProviderFailure,
    Aborted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateTransitionError {
    UnexpectedPhase(RunPhase),
    BudgetExhausted(ModelRequestKind),
    EmptyToolRound,
    NoPendingToolRound,
    ResultMismatch,
    Terminated,
}

impl std::fmt::Display for StateTransitionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnexpectedPhase(phase) => write!(formatter, "run state is in unexpected phase {phase:?}"),
            Self::BudgetExhausted(kind) => write!(formatter, "{kind:?} model request exceeds the run budget"),
            Self::EmptyToolRound => formatter.write_str("cannot checkpoint an empty tool round"),
            Self::NoPendingToolRound => formatter.write_str("run has no pending tool round"),
            Self::ResultMismatch => formatter.write_str("tool results do not match the pending tool calls"),
            Self::Terminated => formatter.write_str("run is already terminal"),
        }
    }
}

impl std::error::Error for StateTransitionError {}

fn observe_progress(progress: &mut ProgressState, results: &mut [ToolResultRecord]) -> (bool, BTreeSet<String>) {
    let mut progressed = false;
    let mut observed_files = BTreeSet::new();
    for result in results {
        if let Some(observation) = &result.observation {
            let new_evidence = progress.record_read(observation);
            result.semantics = if new_evidence {
                ToolResultSemantics::NewEvidence
            } else {
                ToolResultSemantics::NoChange
            };
            observed_files.insert(observation.path.clone());
            progressed |= new_evidence;
            continue;
        }
        match result.semantics {
            ToolResultSemantics::StateChanged | ToolResultSemantics::Verification => {
                progressed = true;
            }
            ToolResultSemantics::NewEvidence => {
                let key = result
                    .artifact
                    .as_ref()
                    .map(|artifact| artifact.digest.clone())
                    .unwrap_or_else(|| format!("result:{}", result.call_id));
                if progress.seen_evidence.insert(key) {
                    progressed = true;
                }
            }
            ToolResultSemantics::NoChange | ToolResultSemantics::Failure => {}
        }
    }
    (progressed, observed_files)
}

fn failures_key(calls: &[ToolCallRecord], results: &[ToolResultRecord]) -> Option<String> {
    let failures = calls
        .iter()
        .zip(results)
        .filter(|(_, result)| result.semantics == ToolResultSemantics::Failure && !result.malformed)
        .map(|(call, _)| format!("{}:{}", call.name, call.input_digest))
        .collect::<Vec<_>>();
    (!failures.is_empty()).then(|| failures.join("|"))
}

fn digest_json(input: &Value) -> String {
    let canonical = canonical_json(input);
    format!("{:x}", sha2::Sha256::digest(canonical.as_bytes()))
}

fn canonical_json(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            let body = entries
                .into_iter()
                .map(|(key, value)| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_default(),
                        canonical_json(value)
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{body}}}")
        }
        Value::Array(values) => format!("[{}]", values.iter().map(canonical_json).collect::<Vec<_>>().join(",")),
        _ => value.to_string(),
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}
