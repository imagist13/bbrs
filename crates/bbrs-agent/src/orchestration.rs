use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::confirm::{ConfirmResult, ToolConfirmer};
use bbrs_config::hooks::HookEngine;
use bbrs_protocol::events::{OutputType, ProtocolEvent, ToolCategory, ToolInfo, ToolStatus};
use bbrs_protocol::writer::ProtocolEmitter;
use bbrs_protocol::{ToolApprovalManager, ToolApprovalResult};
use bbrs_types::message::ContentBlock;
use bbrs_types::presentation::ToolPresentation;
use bbrs_types::skill_types::ContextModifier;
use bbrs_types::tool::ToolResult;

use bbrs_tools::ToolUpdateEmitter;
use bbrs_tools::registry::ToolRegistry;

use crate::safety::{SafetyViolation, assess_tool_call};

/// The combined output of a tool execution batch: protocol content blocks
/// paired with per-call context modifiers (None for non-skill tools).
pub struct ToolCallOutcome {
    pub results: Vec<ContentBlock>,
    pub modifiers: Vec<Option<ContextModifier>>,
    pub follow_up_blocks: Vec<ContentBlock>,
    pub artifact_contents: BTreeMap<String, String>,
}

pub type ToolControlHandler<'a> = dyn FnMut(&ContentBlock) -> Option<ToolResult> + Send + 'a;

struct SingleToolExecution {
    block: ContentBlock,
    modifier: Option<ContextModifier>,
    artifact_content: Option<String>,
    follow_up_blocks: Vec<ContentBlock>,
    presentations: Vec<ToolPresentation>,
}

impl std::ops::Deref for ToolCallOutcome {
    type Target = Vec<ContentBlock>;
    fn deref(&self) -> &Self::Target {
        &self.results
    }
}

impl std::ops::DerefMut for ToolCallOutcome {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.results
    }
}

/// Partition tool calls and execute them with optional confirmation and hooks
pub async fn execute_tool_calls(
    registry: &ToolRegistry,
    tool_calls: &[ContentBlock],
    confirmer: &Arc<Mutex<ToolConfirmer>>,
    hooks: Option<&mut HookEngine>,
    compaction_level: bbrs_compact::CompactLevel,
    toon_enabled: bool,
) -> Result<ToolCallOutcome, ExecutionControl> {
    execute_tool_calls_with_updates(
        registry,
        tool_calls,
        confirmer,
        hooks,
        compaction_level,
        toon_enabled,
        None,
        None,
    )
    .await
}

/// Execute tool calls while routing host-only progress updates to the supplied emitter.
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_calls_with_updates(
    registry: &ToolRegistry,
    tool_calls: &[ContentBlock],
    confirmer: &Arc<Mutex<ToolConfirmer>>,
    mut hooks: Option<&mut HookEngine>,
    compaction_level: bbrs_compact::CompactLevel,
    toon_enabled: bool,
    update_emitter: Option<&ToolUpdateEmitter>,
    mut control_handler: Option<&mut ToolControlHandler<'_>>,
) -> Result<ToolCallOutcome, ExecutionControl> {
    let mut results = Vec::new();
    let mut modifiers = Vec::new();
    let mut follow_up_blocks = Vec::new();
    let mut artifact_contents = BTreeMap::new();

    for batch in partition(registry, tool_calls) {
        if batch.is_concurrent {
            // For concurrent batch, confirm all first, then execute approved ones.
            // Concurrent tools are never SkillTool (is_concurrency_safe=false for Skill),
            // so no skill hooks merging is needed here.
            let mut approved = Vec::new();
            for call in &batch.calls {
                match confirm_call(confirmer, call)? {
                    Some(denied) => {
                        results.push(denied);
                        modifiers.push(None);
                    }
                    None => approved.push(call),
                }
            }
            // Reborrow as shared for concurrent execution.
            let hooks_shared: Option<&HookEngine> = hooks.as_deref();
            let futures: Vec<_> = approved
                .iter()
                .map(|call| {
                    execute_single(
                        registry,
                        call,
                        hooks_shared,
                        compaction_level,
                        toon_enabled,
                        update_emitter,
                    )
                })
                .collect();
            let batch_results = futures::future::join_all(futures).await;
            for execution in batch_results {
                record_artifact_content(&mut artifact_contents, &execution);
                results.push(execution.block);
                modifiers.push(execution.modifier);
                follow_up_blocks.extend(execution.follow_up_blocks);
            }
        } else {
            for call in &batch.calls {
                if let Some(handler) = control_handler.as_deref_mut()
                    && let Some(result) = handler(call)
                {
                    results.push(control_result_block(call, result));
                    modifiers.push(None);
                    continue;
                }
                match confirm_call(confirmer, call)? {
                    Some(denied) => {
                        results.push(denied);
                        modifiers.push(None);
                    }
                    None => {
                        // Reborrow as shared for execute_single, then reclaim mut for merge.
                        {
                            let hooks_shared: Option<&HookEngine> = hooks.as_deref();
                            let execution = execute_single(
                                registry,
                                call,
                                hooks_shared,
                                compaction_level,
                                toon_enabled,
                                update_emitter,
                            )
                            .await;
                            // Merge skill hooks after a successful sequential execution.
                            if !block_is_error(&execution.block) {
                                maybe_merge_skill_hooks(registry, call, hooks.as_deref_mut());
                            }
                            record_artifact_content(&mut artifact_contents, &execution);
                            results.push(execution.block);
                            modifiers.push(execution.modifier);
                            follow_up_blocks.extend(execution.follow_up_blocks);
                        }
                    }
                }
            }
        }
    }

    Ok(ToolCallOutcome {
        results,
        modifiers,
        follow_up_blocks,
        artifact_contents,
    })
}

/// Signal that the user wants to abort
#[derive(Debug)]
pub enum ExecutionControl {
    Quit,
}

/// Confirm a single tool call. Returns Ok(Some(result)) if denied, Ok(None) if approved, Err if quit.
fn confirm_call(
    confirmer: &Arc<Mutex<ToolConfirmer>>,
    call: &ContentBlock,
) -> Result<Option<ContentBlock>, ExecutionControl> {
    let ContentBlock::ToolUse { id, name, input, .. } = call else {
        return Ok(None);
    };
    if let Some(violation) = assess_tool_call(name, input) {
        return Ok(Some(safety_blocked_result(id, violation)));
    }

    let input_display = serde_json::to_string(input).unwrap_or_default();
    let result = confirmer
        .lock()
        .unwrap()
        .check(name, &truncate_display(&input_display, 200));

    match result {
        ConfirmResult::Approved => Ok(None),
        ConfirmResult::Denied => Ok(Some(ContentBlock::ToolResult {
            tool_use_id: id.clone(),
            content: "Tool execution denied by user".to_string(),
            is_error: true,
        })),
        ConfirmResult::Quit => Err(ExecutionControl::Quit),
    }
}

async fn execute_single(
    registry: &ToolRegistry,
    call: &ContentBlock,
    hooks: Option<&HookEngine>,
    compaction_level: bbrs_compact::CompactLevel,
    toon_enabled: bool,
    update_emitter: Option<&ToolUpdateEmitter>,
) -> SingleToolExecution {
    let ContentBlock::ToolUse { id, name, input, .. } = call else {
        unreachable!("execute_single called with non-ToolUse block")
    };

    let start = std::time::Instant::now();
    tracing::info!(target: "bbrs_agent", tool = %name, call_id = %id, "tool execution started");

    if let Some(violation) = assess_tool_call(name, input) {
        return SingleToolExecution {
            block: safety_blocked_result(id, violation),
            modifier: None,
            artifact_content: None,
            follow_up_blocks: Vec::new(),
            presentations: Vec::new(),
        };
    }

    // Run pre-tool-use hooks
    if let Some(hook_engine) = hooks
        && let Err(e) = hook_engine.run_pre_tool_use(name, input).await
    {
        return SingleToolExecution {
            block: ContentBlock::ToolResult {
                tool_use_id: id.clone(),
                content: format!("Blocked by hook: {}", e),
                is_error: true,
            },
            modifier: None,
            artifact_content: None,
            follow_up_blocks: Vec::new(),
            presentations: Vec::new(),
        };
    }

    let (result, modifier, artifact_content, follow_up_blocks, presentations) = match registry.get(name) {
        Some(tool) => {
            let max_size = tool.max_result_size();
            let on_update = update_emitter.cloned().map(|emitter| {
                let call_id = id.clone();
                let tool_name = name.clone();
                Arc::new(move |text: &str| emitter(&call_id, &tool_name, text)) as bbrs_tools::ToolUpdateCallback
            });
            let execution = tool.execute_with_update(input.clone(), on_update).await;
            let r = execution.result;
            let artifact_content = execution.artifact_content;
            let modifier = if r.is_error {
                None
            } else {
                tool.context_modifier_for(input)
            };
            let follow_up_blocks = if r.is_error {
                Vec::new()
            } else {
                execution.follow_up_blocks
            };
            let presentations = if r.is_error {
                Vec::new()
            } else {
                execution.presentations
            };
            let error_content = if r.is_error && tool.is_deferred() {
                maybe_append_deferred_hint(&r.content, tool.input_schema(), input)
            } else {
                r.content.clone()
            };
            let content = truncate_result(&error_content, max_size);
            let content = bbrs_compact::compact_output(&content, compaction_level);
            let content = if toon_enabled {
                bbrs_compact::compact_output_toon(&content)
            } else {
                content
            };
            (
                ToolResult {
                    content,
                    is_error: r.is_error,
                },
                modifier,
                artifact_content,
                follow_up_blocks,
                presentations,
            )
        }
        None => (
            ToolResult {
                content: format!("Unknown tool: {}", name),
                is_error: true,
            },
            None,
            None,
            Vec::new(),
            Vec::new(),
        ),
    };

    // Run post-tool-use hooks
    if let Some(hook_engine) = hooks {
        let messages = hook_engine.run_post_tool_use(name, input, &result.content).await;
        for msg in messages {
            tracing::info!(target: "bbrs_agent", hook_message = %msg, "post-tool-use hook output");
        }
    }

    let duration_ms = start.elapsed().as_millis() as u64;
    tracing::info!(target: "bbrs_agent", duration_ms, success = !result.is_error, "tool execution completed");

    SingleToolExecution {
        block: ContentBlock::ToolResult {
            tool_use_id: id.clone(),
            content: result.content,
            is_error: result.is_error,
        },
        modifier,
        artifact_content,
        follow_up_blocks,
        presentations,
    }
}

fn record_artifact_content(artifact_contents: &mut BTreeMap<String, String>, execution: &SingleToolExecution) {
    let Some(content) = execution.artifact_content.as_ref() else {
        return;
    };
    let ContentBlock::ToolResult { tool_use_id, .. } = &execution.block else {
        return;
    };
    artifact_contents.insert(tool_use_id.clone(), content.clone());
}

/// Execute tool calls with JSON stream protocol approval flow
#[allow(clippy::too_many_arguments)]
pub async fn execute_tool_calls_with_approval(
    registry: &ToolRegistry,
    tool_calls: &[ContentBlock],
    approval_manager: &Arc<ToolApprovalManager>,
    writer: &Arc<dyn ProtocolEmitter>,
    msg_id: &str,
    auto_approve: bool,
    allow_list: &[String],
    mut hooks: Option<&mut HookEngine>,
    compaction_level: bbrs_compact::CompactLevel,
    toon_enabled: bool,
    mut control_handler: Option<&mut ToolControlHandler<'_>>,
) -> Result<ToolCallOutcome, ExecutionControl> {
    let mut results = Vec::new();
    let mut modifiers = Vec::new();
    let mut follow_up_blocks = Vec::new();
    let mut artifact_contents = BTreeMap::new();
    let update_emitter: ToolUpdateEmitter = {
        let writer = Arc::clone(writer);
        let msg_id = msg_id.to_string();
        Arc::new(move |call_id, tool_name, text| {
            let _ = writer.emit(&ProtocolEvent::ToolOutputDelta {
                msg_id: msg_id.clone(),
                call_id: call_id.to_string(),
                tool_name: tool_name.to_string(),
                text: text.to_string(),
            });
        })
    };

    for call in tool_calls {
        let ContentBlock::ToolUse { id, name, input, .. } = call else {
            continue;
        };
        if let Some(violation) = assess_tool_call(name, input) {
            results.push(safety_blocked_result(id, violation));
            modifiers.push(None);
            continue;
        }

        let tool = registry.get(name);
        let category = tool.map(|t| t.category()).unwrap_or(ToolCategory::Exec);
        let description = tool.map(|t| t.describe(input)).unwrap_or_default();

        if let Some(handler) = control_handler.as_deref_mut()
            && let Some(result) = handler(call)
        {
            let _ = writer.emit(&ProtocolEvent::ToolRunning {
                msg_id: msg_id.to_string(),
                call_id: id.clone(),
                tool_name: name.clone(),
            });
            emit_protocol_result(writer, msg_id, id, name, result.clone(), None);
            results.push(control_result_block(call, result));
            modifiers.push(None);
            continue;
        }

        // Check if approval is needed
        let needs_approval = !auto_approve
            && !allow_list.contains(&name.to_string())
            && !approval_manager.is_auto_approved(&category.to_string());

        if needs_approval {
            // Emit tool_request and wait for approval
            let _ = writer.emit(&ProtocolEvent::ToolRequest {
                msg_id: msg_id.to_string(),
                call_id: id.clone(),
                tool: ToolInfo {
                    name: name.clone(),
                    category,
                    args: input.clone(),
                    description,
                },
            });

            let rx = approval_manager.request_approval(id, &category);
            match rx.await {
                Ok(ToolApprovalResult::Approved) => { /* continue to execute */ }
                Ok(ToolApprovalResult::Denied { reason }) => {
                    let _ = writer.emit(&ProtocolEvent::ToolCancelled {
                        msg_id: msg_id.to_string(),
                        call_id: id.clone(),
                        reason: reason.clone(),
                    });
                    results.push(ContentBlock::ToolResult {
                        tool_use_id: id.clone(),
                        content: format!("Tool denied: {reason}"),
                        is_error: true,
                    });
                    modifiers.push(None);
                    continue;
                }
                Err(_) => {
                    // Channel dropped — client disconnected
                    return Err(ExecutionControl::Quit);
                }
            }
        }

        // Emit tool_running
        let _ = writer.emit(&ProtocolEvent::ToolRunning {
            msg_id: msg_id.to_string(),
            call_id: id.clone(),
            tool_name: name.clone(),
        });

        // Execute the tool (reborrow as shared for execute_single, then reclaim mut for merge).
        let execution;
        {
            let hooks_shared: Option<&HookEngine> = hooks.as_deref();
            execution = execute_single(
                registry,
                call,
                hooks_shared,
                compaction_level,
                toon_enabled,
                Some(&update_emitter),
            )
            .await;
        }

        record_artifact_content(&mut artifact_contents, &execution);

        // Emit tool_result event
        let presentation = (!execution.presentations.is_empty()).then(|| ToolPresentation {
            changes: execution
                .presentations
                .into_iter()
                .flat_map(|presentation| presentation.changes)
                .collect(),
        });
        if let ContentBlock::ToolResult {
            content,
            is_error,
            tool_use_id,
        } = &execution.block
        {
            emit_protocol_result(
                writer,
                msg_id,
                tool_use_id,
                name,
                ToolResult {
                    content: content.clone(),
                    is_error: *is_error,
                },
                presentation,
            );
        }

        // Merge skill hooks after a successful execution.
        if !block_is_error(&execution.block) {
            maybe_merge_skill_hooks(registry, call, hooks.as_deref_mut());
        }

        results.push(execution.block);
        modifiers.push(execution.modifier);
        follow_up_blocks.extend(execution.follow_up_blocks);
    }

    Ok(ToolCallOutcome {
        results,
        modifiers,
        follow_up_blocks,
        artifact_contents,
    })
}

fn safety_blocked_result(tool_use_id: &str, violation: SafetyViolation) -> ContentBlock {
    ContentBlock::ToolResult {
        tool_use_id: tool_use_id.to_string(),
        content: format!(
            "[bbrs safety guard] Tool execution blocked: {}. \
             This protection cannot be bypassed by --auto-approve. Use a narrower, reversible \
             command or ask the user to perform the operation explicitly.",
            violation.message()
        ),
        is_error: true,
    }
}

/// If `call` is a Skill tool call that returned successfully, merge skill hooks into the engine.
fn merge_skill_hooks_into(engine: &mut HookEngine, registry: &ToolRegistry, call: &ContentBlock) {
    let ContentBlock::ToolUse { name, input, .. } = call else {
        return;
    };
    if name != "Skill" {
        return;
    }
    let Some(tool) = registry.get(name) else {
        return;
    };
    if let Some(skill_hooks) = tool.skill_hooks_for(input) {
        engine.merge_hooks(skill_hooks);
    }
}

fn maybe_merge_skill_hooks(registry: &ToolRegistry, call: &ContentBlock, hooks: Option<&mut HookEngine>) {
    if let Some(engine) = hooks {
        merge_skill_hooks_into(engine, registry, call);
    }
}

/// Returns true when a ContentBlock::ToolResult has is_error=true.
fn block_is_error(block: &ContentBlock) -> bool {
    matches!(block, ContentBlock::ToolResult { is_error: true, .. })
}

fn control_result_block(call: &ContentBlock, result: ToolResult) -> ContentBlock {
    let ContentBlock::ToolUse { id, .. } = call else {
        unreachable!("control handler called with non-ToolUse block");
    };
    ContentBlock::ToolResult {
        tool_use_id: id.clone(),
        content: result.content,
        is_error: result.is_error,
    }
}

fn emit_protocol_result(
    writer: &Arc<dyn ProtocolEmitter>,
    msg_id: &str,
    call_id: &str,
    tool_name: &str,
    result: ToolResult,
    presentation: Option<ToolPresentation>,
) {
    let status = if result.is_error {
        ToolStatus::Error
    } else {
        ToolStatus::Success
    };
    let output_type = if presentation.is_some() {
        OutputType::Diff
    } else {
        OutputType::Text
    };
    let _ = writer.emit(&ProtocolEvent::ToolResult {
        msg_id: msg_id.to_string(),
        call_id: call_id.to_string(),
        tool_name: tool_name.to_string(),
        status,
        output: result.content,
        output_type,
        metadata: None,
        presentation,
    });
}

/// When a deferred tool fails AND the input is missing required fields from
/// its full schema, append a hint telling the LLM to call ToolSearch first.
/// If required fields are all present (or the schema has none), the original
/// error is returned unchanged — the failure is a runtime issue, not a
/// missing-schema problem.
fn maybe_append_deferred_hint(original_error: &str, schema: serde_json::Value, input: &serde_json::Value) -> String {
    let missing: Vec<&str> = schema["required"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .filter(|key| input.get(key).is_none())
                .collect()
        })
        .unwrap_or_default();

    if missing.is_empty() {
        return original_error.to_string();
    }

    format!(
        "{}\n\nThis is a deferred tool — its full parameter schema was not loaded. \
         Call ToolSearch to load the schema, then retry.",
        original_error
    )
}

fn truncate_result(content: &str, max_chars: usize) -> String {
    if content.len() <= max_chars {
        return content.to_string();
    }
    let half = max_chars / 2;
    // Find char boundaries to avoid panicking on multi-byte characters
    let head_end = content
        .char_indices()
        .nth(half)
        .map(|(i, _)| i)
        .unwrap_or(content.len());
    let tail_start = content.char_indices().rev().nth(half - 1).map(|(i, _)| i).unwrap_or(0);
    let head = &content[..head_end];
    let tail = &content[tail_start..];
    format!(
        "{}\n\n... [truncated {} chars] ...\n\n{}",
        head,
        content.len() - max_chars,
        tail
    )
}

fn truncate_display(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        // Find a char boundary to avoid panicking on multi-byte characters
        let end = s.char_indices().nth(max).map(|(i, _)| i).unwrap_or(s.len());
        format!("{}...", &s[..end])
    }
}

struct Batch<'a> {
    is_concurrent: bool,
    calls: Vec<&'a ContentBlock>,
}

fn partition<'a>(registry: &ToolRegistry, calls: &'a [ContentBlock]) -> Vec<Batch<'a>> {
    let mut batches: Vec<Batch<'a>> = Vec::new();

    for call in calls {
        let ContentBlock::ToolUse { name, input, .. } = call else {
            continue;
        };
        let is_safe = registry
            .get(name)
            .map(|t| t.is_concurrency_safe(input))
            .unwrap_or(false);

        match batches.last_mut() {
            Some(last) if last.is_concurrent && is_safe => {
                last.calls.push(call);
            }
            _ => {
                batches.push(Batch {
                    is_concurrent: is_safe,
                    calls: vec![call],
                });
            }
        }
    }

    batches
}

#[cfg(test)]
#[path = "orchestration_test.rs"]
mod orchestration_test;
