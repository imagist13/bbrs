use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_protocol::events::ToolCategory;
use bbrs_tools::Tool;
use bbrs_types::tool::{JsonSchema, ToolResult};

pub(crate) struct CompleteTaskTool;

#[async_trait]
impl Tool for CompleteTaskTool {
    fn name(&self) -> &str {
        "CompleteTask"
    }

    fn description(&self) -> &str {
        "Submit a task outcome for validation after changes have been made. Use complete only when cited evidence still applies to the latest artifacts. Use partial or blocked when a required boundary remains unverified."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type":"object",
            "properties":{
                "status":{"type":"string","enum":["complete","partial","blocked"]},
                "summary":{"type":"string"},
                "evidence_ids":{"type":"array","items":{"type":"string"}},
                "unresolved":{"type":"array","items":{"type":"string"}}
            },
            "required":["status","summary","evidence_ids","unresolved"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    async fn execute(&self, _input: Value) -> ToolResult {
        ToolResult {
            content: "Completion validation requires the active agent memory context.".to_string(),
            is_error: true,
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }
}
