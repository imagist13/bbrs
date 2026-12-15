mod common;

use std::sync::Arc;

use bbrs_agent::engine::AgentEngine;
use bbrs_agent::error::AgentError;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::LlmEvent;
use bbrs_types::message::{StopReason, TokenUsage};
use serde_json::json;

use common::{MockLlmProvider, MockTool, test_config};

#[tokio::test]
async fn orange_pressure_blocks_the_request_when_summary_and_fallback_fail() {
    let provider = Arc::new(MockLlmProvider::with_turns(vec![
        vec![
            LlmEvent::ToolUse {
                id: "read-1".to_string(),
                name: "Read".to_string(),
                input: json!({"file_path": "src/main.rs"}),
                extra: None,
            },
            LlmEvent::Done {
                stop_reason: StopReason::ToolUse,
                usage: TokenUsage {
                    input_tokens: 150_000,
                    output_tokens: 100,
                    ..Default::default()
                },
            },
        ],
        vec![LlmEvent::Error("summary failed".to_string())],
    ]));
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(MockTool::new("Read", "contents", false)));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        Arc::new(NullSink),
        std::env::temp_dir(),
    );

    let error = engine
        .run("Inspect the project", "msg-pressure")
        .await
        .expect_err("orange pressure must block an un-folded request");

    assert!(
        matches!(error, AgentError::ContextTooLong { .. }),
        "unexpected error: {error}"
    );
}
