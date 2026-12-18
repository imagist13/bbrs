mod common;

use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::engine::AgentEngine;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_tools::read::ReadTool;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{StopReason, TokenUsage};
use serde_json::json;
use tempfile::tempdir;
use tokio::sync::mpsc;

use common::test_config;

struct RecordingProvider {
    requests: Arc<Mutex<Vec<LlmRequest>>>,
    responses: Mutex<VecDeque<Vec<LlmEvent>>>,
}

impl RecordingProvider {
    fn new(responses: Vec<Vec<LlmEvent>>) -> Self {
        Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            responses: Mutex::new(VecDeque::from(responses)),
        }
    }
}

#[async_trait]
impl LlmProvider for RecordingProvider {
    async fn stream(&self, request: &LlmRequest) -> Result<mpsc::Receiver<LlmEvent>, ProviderError> {
        self.requests.lock().expect("request lock").push(request.clone());
        let events = self
            .responses
            .lock()
            .expect("response lock")
            .pop_front()
            .unwrap_or_default();
        let (tx, rx) = mpsc::channel(8);
        tokio::spawn(async move {
            for event in events {
                let _ = tx.send(event).await;
            }
        });
        Ok(rx)
    }
}

fn read_turn(id: &str, path: &str) -> Vec<LlmEvent> {
    vec![
        LlmEvent::ToolUse {
            id: id.to_string(),
            name: "Read".to_string(),
            input: json!({"file_path": path}),
            extra: None,
        },
        LlmEvent::Done {
            stop_reason: StopReason::ToolUse,
            usage: TokenUsage::default(),
        },
    ]
}

fn final_turn() -> Vec<LlmEvent> {
    vec![
        LlmEvent::TextDelta("finished".to_string()),
        LlmEvent::Done {
            stop_reason: StopReason::EndTurn,
            usage: TokenUsage::default(),
        },
    ]
}

#[tokio::test]
async fn repeated_overlapping_reads_emit_targeted_convergence() {
    let workspace = tempdir().expect("workspace");
    let path = workspace.path().join("sample.txt");
    fs::write(&path, "content").expect("seed file");
    let path = path.to_string_lossy().to_string();
    let provider = Arc::new(RecordingProvider::new(vec![
        read_turn("read-1", &path),
        read_turn("read-2", &path),
        read_turn("read-3", &path),
        final_turn(),
    ]));
    let requests = Arc::clone(&provider.requests);
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ReadTool::new(None)));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        Arc::new(NullSink),
        workspace.path().to_path_buf(),
    );

    engine.run("inspect sample", "").await.expect("run");

    let requests = requests.lock().expect("requests");
    assert_eq!(requests.len(), 4);
    let last = serde_json::to_string(&requests[3].messages).expect("serialize messages");
    assert!(last.contains("Runtime convergence"));
    assert!(last.contains("sample.txt"));
    assert!(last.contains("% covered"));
}
