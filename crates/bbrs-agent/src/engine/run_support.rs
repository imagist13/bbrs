use std::collections::BTreeMap;

use super::AgentEngine;
use crate::compact::pressure::{available_input_budget, working_set_budget};
use crate::context_usage::{estimate_text_tokens, estimate_tool_definitions_tokens};
use crate::error::AgentError;
use crate::execution::{ProjectionLimits, RunState, TerminationReason, ToolResultRecord, eviction_key, project};
use bbrs_types::message::{ContentBlock, Message, Role, StopReason};
use bbrs_types::tool::{ToolDef, ToolResult, ToolResultSemantics};
use tracing::warn;

impl AgentEngine {
    pub(super) fn structured_tool_results(
        &mut self,
        calls: &[ContentBlock],
        messages: &[Message],
        artifact_contents: &BTreeMap<String, String>,
        malformed_round: bool,
    ) -> Vec<ToolResultRecord> {
        calls
            .iter()
            .filter_map(|call| {
                let ContentBlock::ToolUse { id, name, input, .. } = call else {
                    return None;
                };
                let (content, is_error) =
                    messages
                        .iter()
                        .rev()
                        .flat_map(|message| &message.content)
                        .find_map(|block| {
                            if let ContentBlock::ToolResult {
                                tool_use_id,
                                content,
                                is_error,
                            } = block
                                && tool_use_id == id
                            {
                                Some((content.clone(), *is_error))
                            } else {
                                None
                            }
                        })?;
                let tool_result = ToolResult {
                    content: content.clone(),
                    is_error,
                };
                let semantics = self.tools.get(name).map_or(ToolResultSemantics::Failure, |tool| {
                    tool.result_semantics(input, &tool_result)
                });
                let mut observation = self
                    .tools
                    .get(name)
                    .and_then(|tool| tool.read_observation(input, &tool_result));
                let artifact = if let Some(full) = artifact_contents.get(id) {
                    self.artifacts.store_text_with_view(full, &content)
                } else {
                    self.artifacts.store_text(&content)
                };
                if let Some(observation) = observation.as_mut() {
                    observation.artifact_id = Some(artifact.id.clone());
                }
                Some(ToolResultRecord {
                    call_id: id.clone(),
                    semantics,
                    artifact: Some(artifact),
                    uncertain: false,
                    malformed: malformed_round,
                    observation,
                })
            })
            .collect()
    }

    pub(super) fn recover_pending_tool_round(&mut self) -> Result<(), AgentError> {
        let Some(mut state) = self.run_state.clone() else {
            return Ok(());
        };
        let Some(pending) = state.pending_tool_round().cloned() else {
            return Ok(());
        };
        let recovery = state
            .recover_interrupted_tools()
            .map_err(|error| AgentError::InvalidRunState(error.to_string()))?;
        let results = recovery
            .uncertain
            .iter()
            .map(|result| {
                let name = pending
                    .calls
                    .iter()
                    .find(|call| call.id == result.call_id)
                    .map_or("unknown", |call| call.name.as_str());
                ContentBlock::ToolResult {
                    tool_use_id: result.call_id.clone(),
                    content: format!(
                        "Execution was interrupted after tool '{name}' may have started, and its result was not committed. \
                         The outcome is uncertain, so the call was not replayed automatically. Inspect any external state \
                         before deciding whether to repeat it."
                    ),
                    is_error: true,
                }
            })
            .collect::<Vec<_>>();
        self.emit_tool_results(
            &pending
                .calls
                .iter()
                .map(|call| ContentBlock::ToolUse {
                    id: call.id.clone(),
                    name: call.name.clone(),
                    input: call.input.clone(),
                    extra: None,
                })
                .collect::<Vec<_>>(),
            &results,
        );
        self.push_history(Role::User, results);
        self.run_state = Some(state);
        self.save_session();
        Ok(())
    }

    pub(super) fn stop_run(
        &mut self,
        state: &mut RunState,
        reason: TerminationReason,
    ) -> Result<crate::engine::AgentResult, AgentError> {
        let termination = state.terminate(reason.clone());
        self.run_state = Some(state.clone());
        self.save_session();
        if reason == TerminationReason::MaxTurns {
            let message = match self.max_turns_per_run {
                Some(limit) => format!(
                    "Stopped after reaching the turn budget (max_turns={limit}); the task did not converge. Try adjusting the request or retrying."
                ),
                None => "Stopped because the run could not converge within its model-request budget.".to_string(),
            };
            warn!(target: "bbrs_agent", ?reason, "stopping agent run at declared budget");
            self.output.emit_error(&message);
        }
        Ok(crate::engine::AgentResult {
            text: String::new(),
            stop_reason: StopReason::MaxTurns,
            usage: self.total_usage.clone(),
            turns: termination.model_turns,
        })
    }

    pub(super) fn project_context(&mut self, system: &str, tools: &[ToolDef]) -> Vec<Message> {
        let total_input_budget = self
            .run_state
            .as_ref()
            .map(|state| state.budget.input_token_budget)
            .unwrap_or_else(|| available_input_budget(&self.compact_config).min(usize::MAX as u64) as usize);
        let fixed_tokens = estimate_text_tokens(system).saturating_add(estimate_tool_definitions_tokens(tools));
        let available = total_input_budget.saturating_sub(fixed_tokens as usize);
        let working_total = working_set_budget(&self.compact_config).min(total_input_budget as u64) as usize;
        let working_available = working_total
            .saturating_sub(fixed_tokens as usize)
            .max(8_000usize.min(available))
            .min(available.max(1));
        let projected = project(
            &self.execution_log,
            &self.artifacts,
            &self.context_policy,
            ProjectionLimits {
                input_budget_tokens: available.max(1),
                working_set_budget_tokens: working_available.max(1),
                keep_recent_results: self.compact_config.working_set_keep_recent.max(1),
                cache_stable: true,
            },
        );
        let evictions = projected.newly_externalized.clone();
        for eviction in &evictions {
            if let (Some(name), Some(input)) = (&eviction.tool_name, &eviction.tool_input) {
                self.tools.invalidate_context_result(name, input);
            }
            self.context_policy
                .invalidated_artifacts
                .insert(eviction_key(&eviction.tool_use_id, &eviction.artifact.id));
        }
        if !evictions.is_empty() {
            self.context_state.record_microcompact();
        }
        projected.messages
    }

    /// A summary checkpoint contains new text, not the original tool-result
    /// blocks. Drop every producer-side deduplication shortcut because those
    /// original blocks are no longer available for "unchanged" replies.
    pub(super) fn invalidate_all_projected_result_caches(&mut self) {
        let mut producers = std::collections::HashMap::new();
        let mut results = Vec::new();
        for record in self.execution_log.records() {
            let crate::execution::ExecutionRecordKind::Message(recorded) = &record.kind else {
                continue;
            };
            for block in &recorded.message.content {
                if let ContentBlock::ToolUse { id, name, input, .. } = block {
                    producers.insert(id.clone(), (name.clone(), input.clone()));
                }
            }
            results.extend(
                recorded
                    .tool_results
                    .iter()
                    .map(|(tool_use_id, artifact)| (tool_use_id.clone(), artifact.id.clone())),
            );
        }
        for (tool_use_id, artifact_id) in results {
            let Some((name, input)) = producers.get(&tool_use_id) else {
                continue;
            };
            self.tools.invalidate_context_result(name, input);
            self.context_policy
                .invalidated_artifacts
                .insert(eviction_key(&tool_use_id, &artifact_id));
        }
    }
}
