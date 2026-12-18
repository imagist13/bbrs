use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_protocol::events::ToolCategory;
use bbrs_types::todo::TodoList;
use bbrs_types::tool::{JsonSchema, ToolResult, ToolResultSemantics};

use crate::Tool;

/// Publish or update the explicit task plan for the current user request.
pub struct TodoWriteTool;

impl TodoWriteTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TodoWriteTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for TodoWriteTool {
    fn name(&self) -> &str {
        "TodoWrite"
    }

    fn description(&self) -> &str {
        "Creates or replaces the explicit task plan for the current request.\n\n\
         Use it for multi-step work, not for a trivial single action. Mark exactly one item \
         in_progress while working, update items to completed only after the work is actually \
         done, and use blocked for work that cannot proceed. Before a final answer, every item \
         must be completed or explicitly blocked. The runtime enforces unfinished items and \
         does not infer a hidden task list when this tool has not been used."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "todos": {
                    "type": "array",
                    "description": "Complete replacement list; send [] to clear it",
                    "items": {
                        "type": "object",
                        "properties": {
                            "content": {
                                "type": "string",
                                "description": "Imperative description of the work item"
                            },
                            "status": {
                                "type": "string",
                                "enum": ["pending", "in_progress", "completed", "blocked"]
                            },
                            "active_form": {
                                "type": "string",
                                "description": "Optional wording shown while the item is in progress"
                            }
                        },
                        "required": ["content", "status"]
                    }
                }
            },
            "required": ["todos"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    async fn execute(&self, input: Value) -> ToolResult {
        match TodoList::parse_input(&input) {
            Ok(list) => ToolResult {
                content: list.render(),
                is_error: false,
            },
            Err(error) => ToolResult {
                content: error,
                is_error: true,
            },
        }
    }

    fn result_semantics(&self, _input: &Value, result: &ToolResult) -> ToolResultSemantics {
        if result.is_error {
            ToolResultSemantics::Failure
        } else {
            ToolResultSemantics::StateChanged
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }

    fn describe(&self, input: &Value) -> String {
        let count = input.get("todos").and_then(Value::as_array).map_or(0, Vec::len);
        format!("Update todo list ({count} items)")
    }
}
