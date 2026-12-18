use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use bbrs_types::message::{ContentBlock, Message, Role};

use super::artifact::{ArtifactRef, ArtifactStore};
use super::records::{ExecutionLog, ExecutionRecordKind};

/// Persistent, non-destructive rules used to derive the next model request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContextPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_checkpoint: Option<ContextSummaryCheckpoint>,
    /// Artifacts for which the producing tool cache has already been
    /// invalidated. Keeping this in the session makes projection idempotent.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub invalidated_artifacts: BTreeSet<String>,
    /// Cache-hit results that are invalid as evidence once their source is
    /// omitted. They are always projected as externalized until a tool
    /// produces fresh evidence.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub refresh_artifacts: BTreeSet<String>,
}

impl ContextPolicy {
    pub fn is_empty(&self) -> bool {
        self.summary_checkpoint.is_none() && self.invalidated_artifacts.is_empty() && self.refresh_artifacts.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSummaryCheckpoint {
    /// Number of execution records represented by `messages`.
    pub through_record: usize,
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Copy)]
pub struct ProjectionLimits {
    pub input_budget_tokens: usize,
    /// Externalize older result bodies once the projected prompt exceeds this
    /// working set. Whole-message pruning still waits for
    /// `input_budget_tokens`; the two limits serve different purposes.
    pub working_set_budget_tokens: usize,
    pub keep_recent_results: usize,
    /// Retain already-visible evidence while it fits, then make one bounded
    /// eviction pass with headroom instead of rewriting history every turn.
    pub cache_stable: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectedContext {
    pub messages: Vec<Message>,
    pub active_artifacts: BTreeSet<String>,
    pub newly_externalized: Vec<ArtifactEviction>,
    pub estimated_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactEviction {
    pub tool_use_id: String,
    pub artifact: ArtifactRef,
    pub tool_name: Option<String>,
    pub tool_input: Option<serde_json::Value>,
}

#[derive(Clone)]
struct ProjectionMessage {
    message: Message,
    tool_results: BTreeMap<String, ArtifactRef>,
}

/// Project the append-only execution facts into one bounded model request.
///
/// This is pure with respect to the execution log and artifact store. The
/// caller applies `newly_externalized` to tool-local caches and persists the
/// updated policy.
pub fn project(
    log: &ExecutionLog,
    artifacts: &ArtifactStore,
    policy: &ContextPolicy,
    limits: ProjectionLimits,
) -> ProjectedContext {
    let mut source = policy
        .summary_checkpoint
        .as_ref()
        .map(|checkpoint| {
            checkpoint
                .messages
                .iter()
                .cloned()
                .map(|message| ProjectionMessage {
                    message,
                    tool_results: BTreeMap::new(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let through = policy
        .summary_checkpoint
        .as_ref()
        .map_or(0, |checkpoint| checkpoint.through_record);
    source.extend(log.records().iter().skip(through).map(|record| match &record.kind {
        ExecutionRecordKind::Message(recorded) => ProjectionMessage {
            message: recorded.message.clone(),
            tool_results: recorded.tool_results.clone(),
        },
        ExecutionRecordKind::Control(control) => ProjectionMessage {
            message: control.message.clone(),
            tool_results: BTreeMap::new(),
        },
    }));

    let locations = artifact_locations(&source);
    let keep = limits.keep_recent_results.max(1);
    let mut selected: BTreeSet<String> = if limits.cache_stable {
        locations.iter().map(|location| location.reference.id.clone()).collect()
    } else {
        locations
            .iter()
            .rev()
            .take(keep)
            .map(|location| location.reference.id.clone())
            .collect()
    };
    selected.retain(|id| !policy.refresh_artifacts.contains(id));
    for location in &locations {
        if policy
            .invalidated_artifacts
            .contains(&eviction_key(&location.tool_use_id, &location.reference.id))
        {
            selected.remove(&location.reference.id);
        }
    }

    let mut messages = materialize(&source, artifacts, &selected);
    let mut estimated_tokens = estimate_tokens(&messages);
    if limits.cache_stable {
        let working_set = limits.working_set_budget_tokens.min(limits.input_budget_tokens).max(1);
        if estimated_tokens > working_set {
            let target = working_set.saturating_sub(working_set / 4).max(1);
            let removable = locations.len().saturating_sub(keep);
            for location in locations.iter().take(removable) {
                if estimated_tokens <= target {
                    break;
                }
                if selected.remove(&location.reference.id) {
                    messages = materialize(&source, artifacts, &selected);
                    estimated_tokens = estimate_tokens(&messages);
                }
            }
        }
    } else {
        let mut keep_index = locations.len().saturating_sub(keep);
        while estimated_tokens > limits.input_budget_tokens && keep_index > 0 {
            keep_index -= 1;
            let id = &locations[keep_index].reference.id;
            if selected.remove(id) {
                messages = materialize(&source, artifacts, &selected);
                estimated_tokens = estimate_tokens(&messages);
            }
        }
    }

    let mut retained_sources = (0..source.len()).collect::<Vec<_>>();
    while estimated_tokens > limits.input_budget_tokens && messages.len() > 2 {
        let Some((start, end)) = next_safe_cut(&messages) else {
            break;
        };
        messages.drain(start..end);
        retained_sources.drain(start..end);
        estimated_tokens = estimate_tokens(&messages);
    }

    let active_artifacts = locations
        .iter()
        .filter(|location| {
            retained_sources.contains(&location.message_index) && selected.contains(&location.reference.id)
        })
        .map(|location| location.reference.id.clone())
        .collect::<BTreeSet<_>>();
    let mut newly_externalized = Vec::new();
    for location in locations {
        if active_artifacts.contains(&location.reference.id)
            || policy
                .invalidated_artifacts
                .contains(&eviction_key(&location.tool_use_id, &location.reference.id))
        {
            continue;
        }
        let (tool_name, tool_input) = producer(&source, &location.tool_use_id);
        newly_externalized.push(ArtifactEviction {
            tool_use_id: location.tool_use_id,
            artifact: location.reference,
            tool_name,
            tool_input,
        });
    }

    ProjectedContext {
        messages,
        active_artifacts,
        newly_externalized,
        estimated_tokens,
    }
}

pub(crate) fn eviction_key(tool_use_id: &str, artifact_id: &str) -> String {
    format!("{tool_use_id}@{artifact_id}")
}

#[derive(Clone)]
struct ArtifactLocation {
    reference: ArtifactRef,
    tool_use_id: String,
    message_index: usize,
}

fn artifact_locations(messages: &[ProjectionMessage]) -> Vec<ArtifactLocation> {
    let mut locations = Vec::new();
    for (message_index, message) in messages.iter().enumerate() {
        for block in &message.message.content {
            let ContentBlock::ToolResult { tool_use_id, .. } = block else {
                continue;
            };
            if let Some(reference) = message.tool_results.get(tool_use_id) {
                locations.push(ArtifactLocation {
                    reference: reference.clone(),
                    tool_use_id: tool_use_id.clone(),
                    message_index,
                });
            }
        }
    }
    locations
}

fn materialize(source: &[ProjectionMessage], artifacts: &ArtifactStore, selected: &BTreeSet<String>) -> Vec<Message> {
    source
        .iter()
        .map(|source_message| {
            let mut message = source_message.message.clone();
            for block in &mut message.content {
                let ContentBlock::ToolResult {
                    tool_use_id, content, ..
                } = block
                else {
                    continue;
                };
                let Some(reference) = source_message.tool_results.get(tool_use_id) else {
                    continue;
                };
                if selected.contains(&reference.id) {
                    if let Some(fact) = artifacts.get(&reference.id) {
                        *content = fact.model_text().to_string();
                    }
                } else {
                    *content = externalized_stub(reference);
                }
            }
            message
        })
        .collect()
}

fn externalized_stub(reference: &ArtifactRef) -> String {
    format!(
        "[Tool result externalized. Artifact {} ({}, {} bytes) is no longer in model context. \
         Call the producing tool again if the content is needed.]",
        reference.id, reference.digest, reference.size_bytes
    )
}

fn producer(messages: &[ProjectionMessage], tool_use_id: &str) -> (Option<String>, Option<serde_json::Value>) {
    messages
        .iter()
        .flat_map(|message| &message.message.content)
        .find_map(|block| match block {
            ContentBlock::ToolUse { id, name, input, .. } if id == tool_use_id => {
                Some((Some(name.clone()), Some(input.clone())))
            }
            _ => None,
        })
        .unwrap_or((None, None))
}

fn next_safe_cut(messages: &[Message]) -> Option<(usize, usize)> {
    if let Some(index) = messages.iter().enumerate().skip(1).find_map(|(index, message)| {
        (message.role == Role::User
            && !message
                .content
                .iter()
                .any(|block| matches!(block, ContentBlock::ToolResult { .. })))
        .then_some(index)
    }) {
        return Some((0, index));
    }

    // With a single user prompt, discard complete older tool exchanges while
    // retaining the prompt and the newest exchange. Cutting at an assistant
    // tool-use message also removes its immediately following result, so
    // provider tool-call pairing remains valid.
    messages.iter().enumerate().skip(2).find_map(|(index, message)| {
        let starts_tool_exchange = message.role == Role::Assistant
            && message
                .content
                .iter()
                .any(|block| matches!(block, ContentBlock::ToolUse { .. }));
        let previous_was_result = messages[index - 1]
            .content
            .iter()
            .any(|block| matches!(block, ContentBlock::ToolResult { .. }));
        (starts_tool_exchange && previous_was_result).then_some((1, index))
    })
}

fn estimate_tokens(messages: &[Message]) -> usize {
    messages
        .iter()
        .flat_map(|message| &message.content)
        .map(|block| match block {
            ContentBlock::Text { text } => text.chars().count().div_ceil(4),
            ContentBlock::Thinking { thinking, .. } => thinking.chars().count().div_ceil(4),
            ContentBlock::ToolUse { input, .. } => input.to_string().chars().count().div_ceil(4),
            ContentBlock::ToolResult { content, .. } => content.chars().count().div_ceil(4),
            ContentBlock::Image { .. } => 2_000,
            ContentBlock::ProviderItem { .. } => 64,
        })
        .sum()
}
