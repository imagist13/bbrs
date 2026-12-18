mod common;

use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::ToolProfile;
use bbrs_agent::bootstrap::AgentBootstrap;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_agent::session::SessionManager;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{StopReason, TokenUsage};
use serde_json::{Value, json};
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
        self.requests.lock().expect("requests").push(request.clone());
        let events = self
            .responses
            .lock()
            .expect("responses")
            .pop_front()
            .unwrap_or_else(|| final_turn("done"));
        let (sender, receiver) = mpsc::channel(16);
        tokio::spawn(async move {
            for event in events {
                let _ = sender.send(event).await;
            }
        });
        Ok(receiver)
    }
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

#[tokio::test]
async fn unfinished_todo_rejects_premature_final_and_retries_in_same_run() {
    let workspace = tempdir().expect("workspace");
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn(
            "todo-1",
            "TodoWrite",
            json!({
                "todos": [
                    {"content": "Apply the requested optimization", "status": "in_progress"}
                ]
            }),
        ),
        final_turn("Would you like me to start?"),
        tool_turn(
            "todo-2",
            "TodoWrite",
            json!({
                "todos": [
                    {"content": "Apply the requested optimization", "status": "completed"}
                ]
            }),
        ),
        final_turn("The work is complete."),
    ]));
    let requests = Arc::clone(&provider.requests);
    let built = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;

    let result = engine.run("optimize the tui", "").await.expect("run");

    assert_eq!(result.text, "The work is complete.");
    let requests = requests.lock().expect("requests");
    assert_eq!(requests.len(), 4);
    let reminder = serde_json::to_string(&requests[2].messages).expect("serialize reminder");
    assert!(reminder.contains("Completion guard"));
    assert!(reminder.contains("Apply the requested optimization"));
    assert!(reminder.contains("Do not ask the user to confirm"));
}

#[tokio::test]
async fn completed_and_blocked_todos_do_not_block_final_answer() {
    let workspace = tempdir().expect("workspace");
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn(
            "todo-closed",
            "TodoWrite",
            json!({
                "todos": [
                    {"content": "Inspect the task", "status": "completed"},
                    {"content": "External service is unavailable", "status": "blocked"}
                ]
            }),
        ),
        final_turn("Finished the available work."),
    ]));
    let requests = Arc::clone(&provider.requests);
    let built = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;

    let result = engine.run("finish what is possible", "").await.expect("run");

    assert_eq!(result.text, "Finished the available work.");
    assert_eq!(requests.lock().expect("requests").len(), 2);
}

#[tokio::test]
async fn provider_failure_rolls_back_structured_workspace_edits() {
    let workspace = tempdir().expect("workspace");
    let path = workspace.path().join("existing.txt");
    fs::write(&path, "original\n").expect("seed file");
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn(
            "write-before-failure",
            "Write",
            json!({"file_path": path, "content": "modified\n"}),
        ),
        vec![LlmEvent::Error("provider failed".to_string())],
    ]));
    let built = AgentBootstrap::new(test_config(), workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;

    let result = engine.run("modify the file", "").await;

    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).expect("original file"), "original\n");
}

#[tokio::test]
async fn unfinished_work_after_guard_rolls_back_and_never_reports_completion() {
    let workspace = tempdir().expect("workspace");
    let path = workspace.path().join("partial.txt");
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn(
            "todo-open",
            "TodoWrite",
            json!({
                "todos": [
                    {"content": "Finish the implementation", "status": "in_progress"}
                ]
            }),
        ),
        tool_turn(
            "write-partial",
            "Write",
            json!({"file_path": path, "content": "partial\n"}),
        ),
        final_turn("Done."),
        final_turn("Really done."),
    ]));
    let mut config = test_config();
    config.max_turns = Some(20);
    let built = AgentBootstrap::new(config, workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;

    let result = engine.run("complete the implementation", "").await;

    assert!(result.is_err(), "incomplete work must not return success");
    assert!(!path.exists(), "partial workspace edit should be rolled back");
}

#[tokio::test]
async fn mutation_requires_explicit_verification_before_final() {
    let workspace = tempdir().expect("workspace");
    let path = workspace.path().join("created.txt");
    #[cfg(windows)]
    let verification_command = "Write-Output verification_ok";
    #[cfg(not(windows))]
    let verification_command = "printf verification_ok";
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn("write-1", "Write", json!({"file_path": path, "content": "created\n"})),
        final_turn("Done."),
        tool_turn(
            "verify-1",
            "ExecCommand",
            json!({"cmd": verification_command, "verify": true}),
        ),
        final_turn("Done with verification."),
    ]));
    let requests = Arc::clone(&provider.requests);
    let mut config = test_config();
    config.max_turns = Some(20);
    let built = AgentBootstrap::new(config, workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;

    let result = engine.run("create the file", "").await.expect("run");

    assert_eq!(result.text, "Done with verification.");
    assert_eq!(fs::read_to_string(&path).expect("created file"), "created\n");
    let requests = requests.lock().expect("requests");
    assert_eq!(requests.len(), 4);
    let reminder = serde_json::to_string(&requests[2].messages).expect("serialize reminder");
    assert!(reminder.contains("Workspace files were modified"));
    assert!(reminder.contains("verify=true"));
}

#[tokio::test]
async fn todo_obligation_survives_session_reload() {
    let workspace = tempdir().expect("workspace");
    let sessions = tempdir().expect("sessions");
    let provider = Arc::new(RecordingProvider::new(vec![
        tool_turn(
            "todo-persist",
            "TodoWrite",
            json!({
                "todos": [
                    {"content": "Finish the optimization", "status": "in_progress"}
                ]
            }),
        ),
        final_turn("Still unfinished."),
    ]));
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = sessions.path().to_string_lossy().into_owned();
    let built = AgentBootstrap::new(config, workspace.path().to_string_lossy(), Arc::new(NullSink))
        .provider(provider)
        .tool_profile(ToolProfile::Coding)
        .build()
        .await
        .expect("bootstrap");
    let mut engine = built.engine;
    engine
        .init_session(
            "test-provider",
            &workspace.path().to_string_lossy(),
            Some("todo-persist"),
        )
        .expect("session");

    let result = engine.run("finish the task", "").await;
    assert!(result.is_err());

    let manager = SessionManager::new(sessions.path().to_path_buf(), 5);
    let session = manager.load("todo-persist").expect("load session");
    assert!(session.todo_list.has_unfinished());
    assert_eq!(session.todo_list.items()[0].content, "Finish the optimization");
}
