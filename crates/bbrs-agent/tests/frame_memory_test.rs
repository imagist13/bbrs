mod common;

use std::sync::{Arc, Mutex};

use bbrs_agent::engine::AgentEngine;
use bbrs_agent::output::OutputSink;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::LlmEvent;
use bbrs_types::message::{StopReason, TokenUsage};
use serde_json::{Value, json};
use tempfile::tempdir;

use common::{MockLlmProvider, MockTool, test_config};

#[derive(Default)]
struct ToolResultSink {
    results: Mutex<Vec<(String, bool, String)>>,
}

impl OutputSink for ToolResultSink {
    fn emit_text_delta(&self, _text: &str, _msg_id: &str) {}
    fn emit_thinking(&self, _text: &str, _msg_id: &str) {}
    fn emit_tool_call(&self, _tool_use_id: &str, _name: &str, _input: &str) {}

    fn emit_tool_result(&self, _tool_use_id: &str, name: &str, is_error: bool, content: &str) {
        self.results
            .lock()
            .expect("tool result lock")
            .push((name.to_string(), is_error, content.to_string()));
    }

    fn emit_stream_start(&self, _msg_id: &str) {}
    fn emit_stream_end(
        &self,
        _msg_id: &str,
        _turns: usize,
        _input_tokens: u64,
        _output_tokens: u64,
        _cache_creation_tokens: u64,
        _cache_read_tokens: u64,
    ) {
    }
    fn emit_error(&self, _msg: &str) {}
    fn emit_info(&self, _msg: &str) {}
}

fn tool_turn(id: &str, name: &str, input: Value) -> Vec<LlmEvent> {
    vec![
        LlmEvent::ToolUse {
            id: id.to_string(),
            name: name.to_string(),
            input,
            extra: None,
        },
        LlmEvent::Done {
            stop_reason: StopReason::ToolUse,
            usage: TokenUsage::default(),
        },
    ]
}

fn final_turn(text: &str) -> Vec<LlmEvent> {
    vec![
        LlmEvent::TextDelta(text.to_string()),
        LlmEvent::Done {
            stop_reason: StopReason::EndTurn,
            usage: TokenUsage::default(),
        },
    ]
}

fn completion_input(status: &str, unresolved: Vec<String>) -> Value {
    json!({
        "status": status,
        "summary": "memory completion test",
        "evidence_ids": [],
        "unresolved": unresolved,
    })
}

#[tokio::test]
async fn completion_does_not_infer_evidence_requirements_from_request_keywords() {
    let provider = Arc::new(MockLlmProvider::with_turns(vec![
        tool_turn("complete-1", "CompleteTask", completion_input("complete", Vec::new())),
        final_turn("No files needed changes."),
    ]));
    let registry = ToolRegistry::new();
    let output = Arc::new(ToolResultSink::default());
    let workspace = tempdir().expect("temp workspace");
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        output.clone(),
        workspace.path().to_path_buf(),
    );

    let result = engine
        .run("Update the UI page and persist the slider state", "")
        .await
        .expect("engine run");

    assert_eq!(result.stop_reason, StopReason::EndTurn);
    let results = output.results.lock().expect("tool result lock");
    let completion: Vec<_> = results.iter().filter(|(name, _, _)| name == "CompleteTask").collect();
    assert_eq!(completion.len(), 1);
    assert!(
        !completion[0].1,
        "keyword cues must not create hidden evidence requirements"
    );
}

#[tokio::test]
async fn artifact_changes_require_completion_and_duplicate_partial_is_idempotent() {
    let provider = Arc::new(MockLlmProvider::with_turns(vec![
        tool_turn(
            "write-1",
            "Write",
            json!({"file_path": "src/lib.rs", "content": "pub fn value() -> u8 { 1 }"}),
        ),
        tool_turn(
            "complete-unverified",
            "CompleteTask",
            completion_input("complete", Vec::new()),
        ),
        tool_turn(
            "complete-partial",
            "CompleteTask",
            completion_input("partial", vec!["runtime behavior has not been checked".to_string()]),
        ),
        tool_turn(
            "complete-duplicate",
            "CompleteTask",
            completion_input("partial", vec!["runtime behavior has not been checked".to_string()]),
        ),
        final_turn("Implemented the change; runtime verification remains."),
    ]));
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(MockTool::new("Write", "written", false)));
    let output = Arc::new(ToolResultSink::default());
    let workspace = tempdir().expect("temp workspace");
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        output.clone(),
        workspace.path().to_path_buf(),
    );

    let result = engine.run("Change the implementation", "").await.expect("engine run");

    assert_eq!(result.stop_reason, StopReason::EndTurn);
    let results = output.results.lock().expect("tool result lock");
    let completion: Vec<_> = results.iter().filter(|(name, _, _)| name == "CompleteTask").collect();
    assert_eq!(completion.len(), 3);
    assert!(completion[0].1, "complete without evidence must be rejected");
    assert!(!completion[1].1, "partial with unresolved work must be accepted");
    assert!(!completion[2].1);
    assert!(completion[2].2.contains("no duplicate outcome was appended"));
}
