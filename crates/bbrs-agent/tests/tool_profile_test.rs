mod common;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::ToolProfile;
use bbrs_agent::bootstrap::AgentBootstrap;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{StopReason, TokenUsage};
use tempfile::tempdir;
use tokio::sync::mpsc;

use common::test_config;

struct RecordingProvider {
    requests: Arc<Mutex<Vec<LlmRequest>>>,
    responses: Mutex<VecDeque<Vec<LlmEvent>>>,
}

impl RecordingProvider {
    fn new() -> Self {
        Self::with_responses(vec![vec![
            LlmEvent::TextDelta("done".to_string()),
            LlmEvent::Done {
                stop_reason: StopReason::EndTurn,
                usage: TokenUsage::default(),
            },
        ]])
    }

    fn with_responses(responses: Vec<Vec<LlmEvent>>) -> Self {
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

#[tokio::test]
async fn coding_profile_hides_extended_tools_while_full_profile_keeps_them() {
    let workspace = tempdir().expect("workspace");
    let coding_provider = Arc::new(RecordingProvider::new());
    let coding = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(coding_provider.clone())
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("coding bootstrap");
    let mut coding_engine = coding.engine;
    coding_engine.run("hello", "").await.expect("coding run");

    let coding_names: Vec<_> = coding_provider.requests.lock().expect("requests")[0]
        .tools
        .iter()
        .map(|tool| tool.name.clone())
        .collect();
    for expected in ["Read", "Write", "Edit", "ExecCommand", "Grep", "Glob", "TodoWrite"] {
        assert!(coding_names.iter().any(|name| name == expected));
    }
    for hidden in ["Skill", "Spawn", "ToolSearch"] {
        assert!(!coding_names.iter().any(|name| name == hidden));
    }

    let full_provider = Arc::new(RecordingProvider::new());
    let full = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(full_provider.clone())
        .tool_profile(ToolProfile::Full)
        .build()
        .await
        .expect("full bootstrap");
    let mut full_engine = full.engine;
    full_engine.run("hello", "").await.expect("full run");
    let full_names: Vec<_> = full_provider.requests.lock().expect("requests")[0]
        .tools
        .iter()
        .map(|tool| tool.name.clone())
        .collect();
    for expected in ["Read", "Skill", "ToolSearch"] {
        assert!(full_names.iter().any(|name| name == expected));
    }
    assert!(!full_names.iter().any(|name| name == "Spawn"));
}

#[tokio::test]
async fn tool_search_activates_a_deferred_tool_for_the_next_request() {
    let workspace = tempdir().expect("workspace");
    let provider = Arc::new(RecordingProvider::with_responses(vec![
        vec![
            LlmEvent::ToolUse {
                id: "search-1".to_string(),
                name: "ToolSearch".to_string(),
                input: serde_json::json!({"query": "spawn"}),
                extra: None,
            },
            LlmEvent::Done {
                stop_reason: StopReason::ToolUse,
                usage: TokenUsage::default(),
            },
        ],
        vec![
            LlmEvent::TextDelta("done".to_string()),
            LlmEvent::Done {
                stop_reason: StopReason::EndTurn,
                usage: TokenUsage::default(),
            },
        ],
    ]));
    let built = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider.clone())
        .tool_profile(ToolProfile::Full)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;
    engine.run("find a deferred tool", "").await.expect("run");

    let requests = provider.requests.lock().expect("requests");
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].tools.iter().any(|tool| tool.name == "Spawn"));
    let spawn = requests[1]
        .tools
        .iter()
        .find(|tool| tool.name == "Spawn")
        .expect("activated Spawn tool");
    assert!(!spawn.deferred, "activated tools must include their full schema");
}
