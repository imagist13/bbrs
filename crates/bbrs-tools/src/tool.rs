use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use bbrs_config::hooks::HooksConfig;
use bbrs_protocol::events::ToolCategory;
use bbrs_types::message::ContentBlock;
use bbrs_types::presentation::ToolPresentation;
use bbrs_types::skill_types::ContextModifier;
use bbrs_types::tool::{JsonSchema, ReadObservation, ToolResult, ToolResultSemantics};

/// Complete output from one tool execution.
///
/// Most tools only return a textual [`ToolResult`]. Tools that load provider
/// input, such as `ViewImage`, can additionally supply content blocks that the
/// engine appends as a separate user message after the tool result.
#[derive(Debug, Clone)]
pub struct ToolExecutionOutput {
    pub result: ToolResult,
    /// Complete source output retained outside the model-facing result when a
    /// tool presents a smaller view to the model.
    pub artifact_content: Option<String>,
    pub follow_up_blocks: Vec<ContentBlock>,
    /// Structured, renderable facts that stay out of the model conversation.
    pub presentations: Vec<ToolPresentation>,
}

/// Host-only progress text emitted while a tool is still running.
///
/// Updates are rendered by the host and are never added to model context.
pub type ToolUpdateCallback = Arc<dyn Fn(&str) + Send + Sync>;

/// Routes a tool-scoped progress callback to the host with its call identity.
pub type ToolUpdateEmitter = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

impl From<ToolResult> for ToolExecutionOutput {
    fn from(result: ToolResult) -> Self {
        Self {
            result,
            artifact_content: None,
            follow_up_blocks: Vec::new(),
            presentations: Vec::new(),
        }
    }
}

/// Truncate a string to at most `max_bytes`, snapping to a char boundary.
pub fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A tool that the agent can invoke
#[async_trait]
pub trait Tool: Send + Sync {
    /// Tool name (must match API schema)
    fn name(&self) -> &str;

    /// Human-readable description for the LLM
    fn description(&self) -> &str;

    /// JSON Schema for input parameters
    fn input_schema(&self) -> JsonSchema;

    /// Whether this tool is safe to run concurrently
    fn is_concurrency_safe(&self, input: &Value) -> bool;

    /// Execute the tool
    async fn execute(&self, input: Value) -> ToolResult;

    /// Classify the semantic effect of a completed call.
    ///
    /// The default is conservative: errors are failures and successful output
    /// is new evidence. Tools that can prove a no-op, verification, or state
    /// mutation should override this method at the point where that fact is
    /// known.
    fn result_semantics(&self, _input: &Value, result: &ToolResult) -> ToolResultSemantics {
        if result.is_error {
            ToolResultSemantics::Failure
        } else {
            ToolResultSemantics::NewEvidence
        }
    }

    /// Return structured evidence facts that the agent can retain without
    /// parsing human-readable tool output.
    fn read_observation(&self, _input: &Value, _result: &ToolResult) -> Option<ReadObservation> {
        None
    }

    /// Invalidate any in-memory deduplication state tied to a tool result that
    /// has left the projected model context.
    fn invalidate_context_result(&self, _input: &Value) {}

    /// Execute the tool and optionally provide content for the next model turn.
    ///
    /// The default preserves the existing text-only tool contract. Multimodal
    /// loaders override this method so their binary payload never travels in
    /// the textual tool-result channel.
    async fn execute_with_follow_up(&self, input: Value) -> ToolExecutionOutput {
        self.execute(input).await.into()
    }

    /// Execute the tool while optionally streaming host-only progress updates.
    ///
    /// Implementations that do not emit updates inherit their normal
    /// follow-up and presentation output unchanged.
    async fn execute_with_update(&self, input: Value, _on_update: Option<ToolUpdateCallback>) -> ToolExecutionOutput {
        self.execute_with_follow_up(input).await
    }

    /// Whether advertising and executing this tool requires image-input
    /// support from the currently selected model.
    fn requires_image_input(&self) -> bool {
        false
    }

    /// Return an optional context modifier based on the tool input.
    /// Called after execute() to collect any engine-level overrides.
    /// Only SkillTool overrides this; all other tools return None.
    fn context_modifier_for(&self, _input: &Value) -> Option<ContextModifier> {
        None
    }

    /// Return any hooks declared in the skill's frontmatter for dynamic registration.
    /// Called after a successful execute() so the orchestration layer can merge
    /// the returned hooks into the active HookEngine.
    /// Only SkillTool overrides this; all other tools return None.
    fn skill_hooks_for(&self, _input: &Value) -> Option<HooksConfig> {
        None
    }

    /// Max result size in chars before truncation
    fn max_result_size(&self) -> usize {
        50_000
    }

    /// Tool category for protocol classification
    fn category(&self) -> ToolCategory;

    /// Whether this tool's schema should be deferred (sent as name-only stub).
    /// Override to `true` for tools with large schemas or infrequent use.
    fn is_deferred(&self) -> bool {
        false
    }

    /// Human-readable description of what the tool will do with the given input
    fn describe(&self, input: &Value) -> String {
        format!("{}: {}", self.name(), serde_json::to_string(input).unwrap_or_default())
    }
}

#[cfg(test)]
#[path = "tool_test.rs"]
mod tool_test;
