mod common;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::ToolProfile;
use bbrs_agent::bootstrap::AgentBootstrap;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{MessageOrigin, StopReason, TokenUsage};
use tempfile::tempdir;
use tokio::sync::mpsc;

use common::test_config;

struct RecordingProvider {
    requests: Arc<Mutex<Vec<LlmRequest>>>,
    responses: Mutex<VecDeque<Vec<LlmEvent>>>,
}

impl RecordingProvider {
    fn new(response_count: usize) -> Self {
        let responses = (0..response_count)
            .map(|index| {
                vec![
                    LlmEvent::TextDelta(format!("response-{index}")),
                    LlmEvent::Done {
                        stop_reason: StopReason::EndTurn,
                        usage: TokenUsage::default(),
                    },
                ]
            })
            .collect();
        Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            responses: Mutex::new(responses),
        }
    }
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
        let (sender, receiver) = mpsc::channel(8);
        tokio::spawn(async move {
            for event in events {
                let _ = sender.send(event).await;
            }
        });
        Ok(receiver)
    }
}

fn context_text(request: &LlmRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.origin == MessageOrigin::Context)
        .flat_map(|message| &message.content)
        .filter_map(|block| match block {
            bbrs_types::message::ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn workspace_environment_is_kept_after_a_shared_static_prompt_prefix() {
    let first_workspace = tempdir().expect("first workspace");
    let second_workspace = tempdir().expect("second workspace");
    let first_provider = Arc::new(RecordingProvider::new(1));
    let second_provider = Arc::new(RecordingProvider::new(1));

    let mut first = AgentBootstrap::new(
        test_config(),
        first_workspace.path().to_string_lossy(),
        Arc::new(NullSink),
    )
    .provider(first_provider.clone())
    .tool_profile(ToolProfile::Coding)
    .build()
    .await
    .expect("first bootstrap")
    .engine;
    let mut second = AgentBootstrap::new(
        test_config(),
        second_workspace.path().to_string_lossy(),
        Arc::new(NullSink),
    )
    .provider(second_provider.clone())
    .tool_profile(ToolProfile::Coding)
    .build()
    .await
    .expect("second bootstrap")
    .engine;

    first.run("inspect first workspace", "").await.expect("first run");
    second.run("inspect second workspace", "").await.expect("second run");

    let first_request = &first_provider.requests.lock().expect("first requests")[0];
    let second_request = &second_provider.requests.lock().expect("second requests")[0];
    assert_eq!(
        first_request.system, second_request.system,
        "workspace-specific environment data must not fork the static system prefix"
    );
    assert!(
        !first_request
            .system
            .contains(&first_workspace.path().to_string_lossy().to_string())
    );
    assert!(
        !first_request
            .system
            .contains(&second_workspace.path().to_string_lossy().to_string())
    );
    assert!(context_text(first_request).contains(&first_workspace.path().to_string_lossy().to_string()));
    assert!(context_text(second_request).contains(&second_workspace.path().to_string_lossy().to_string()));
    assert_eq!(
        first_request.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>(),
        second_request.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn appended_turns_preserve_the_previously_sent_request_prefix() {
    let workspace = tempdir().expect("workspace");
    let provider = Arc::new(RecordingProvider::new(2));
    let mut engine = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider.clone())
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap")
        .engine;

    engine.run("first task", "").await.expect("first run");
    engine.run("second task", "").await.expect("second run");

    let requests = provider.requests.lock().expect("requests");
    let first = &requests[0];
    let second = &requests[1];
    assert_eq!(first.system, second.system);
    assert_eq!(
        first.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>(),
        second.tools.iter().map(|tool| &tool.name).collect::<Vec<_>>()
    );
    let wire_prefix = |messages: &[bbrs_types::message::Message]| {
        messages
            .iter()
            .map(|message| {
                (
                    format!("{:?}", message.role),
                    serde_json::to_string(&message.content).expect("message content"),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        wire_prefix(&second.messages[..first.messages.len()]),
        wire_prefix(&first.messages)
    );
    assert!(second.messages.len() > first.messages.len());
}
