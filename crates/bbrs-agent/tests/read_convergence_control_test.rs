mod common;

use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::engine::AgentEngine;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_agent::session::SessionManager;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_tools::read::ReadTool;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{ContentBlock, MessageOrigin, StopReason, TokenUsage};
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

fn read_call(id: &str, path: &std::path::Path, offset: u64, limit: u64) -> Vec<LlmEvent> {
    vec![
        LlmEvent::ToolUse {
            id: id.to_string(),
            name: "Read".to_string(),
            input: serde_json::json!({
                "file_path": path,
                "offset": offset,
                "limit": limit
            }),
            extra: None,
        },
        LlmEvent::Done {
            stop_reason: StopReason::ToolUse,
            usage: TokenUsage::default(),
        },
    ]
}

fn final_response(text: &str) -> Vec<LlmEvent> {
    vec![
        LlmEvent::TextDelta(text.to_string()),
        LlmEvent::Done {
            stop_reason: StopReason::EndTurn,
            usage: TokenUsage::default(),
        },
    ]
}

#[async_trait]
impl LlmProvider for RecordingProvider {
    async fn stream(&self, request: &LlmRequest) -> Result<mpsc::Receiver<LlmEvent>, ProviderError> {
        self.requests.lock().expect("requests").push(request.clone());
        let events = self
            .responses
            .lock()
            .expect("responses")
            .pop_front()
            .unwrap_or_default();
        let (sender, receiver) = mpsc::channel(16);
        tokio::spawn(async move {
            for event in events {
                let _ = sender.send(event).await;
            }
        });
        Ok(receiver)
    }
}

#[tokio::test]
async fn stall_control_reaches_model_projection_but_not_session_user_messages() {
    let workspace = tempdir().expect("workspace");
    let sessions = tempdir().expect("sessions");
    let file = workspace.path().join("sample.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\n").expect("write file");
    let provider = Arc::new(RecordingProvider::new(vec![
        read_call("read-initial", &file, 0, 3),
        read_call("read-overlap-1", &file, 1, 2),
        read_call("read-overlap-2", &file, 2, 1),
        read_call("read-overlap-3", &file, 1, 2),
        read_call("read-blocked", &file, 1, 2),
        final_response("done"),
    ]));
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = sessions.path().to_string_lossy().to_string();
    let mut tools = ToolRegistry::new();
    tools.register(Box::new(ReadTool::new(None)));
    let mut engine = AgentEngine::new_with_provider(
        provider.clone(),
        config,
        tools,
        Arc::new(NullSink),
        workspace.path().to_path_buf(),
    );
    engine
        .init_session("anthropic", &workspace.path().to_string_lossy(), Some("read-guard"))
        .expect("session");

    engine.run("inspect sample", "").await.expect("run");

    let requests = provider.requests.lock().expect("requests");
    assert_eq!(requests.len(), 6);
    let control_text = requests[5]
        .messages
        .iter()
        .filter(|message| message.origin == MessageOrigin::RuntimeControl)
        .flat_map(|message| &message.content)
        .filter_map(|block| match block {
            ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(control_text.contains("Tool use is disabled"));
    assert!(
        serde_json::to_string(&requests[5].messages)
            .expect("convergence messages")
            .contains("Read blocked: `")
    );
    let level_two = serde_json::to_string(&requests[4].messages).expect("level two request");
    assert!(level_two.contains("Further reads of this saturated file will be rejected"));
    assert!(
        requests[5].tools.is_empty(),
        "convergence request must not expose tools"
    );

    let manager = SessionManager::new(sessions.path().to_path_buf(), 5);
    let session = manager.load("read-guard").expect("load session");
    assert!(
        session
            .messages
            .iter()
            .all(|message| message.origin != MessageOrigin::RuntimeControl)
    );
    assert!(
        !serde_json::to_string(&session.messages)
            .expect("session messages")
            .contains("Runtime convergence")
    );
}
