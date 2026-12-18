mod common;

use std::collections::VecDeque;
use std::fs;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::engine::AgentEngine;
use bbrs_agent::output::OutputSink;
use bbrs_agent::output::null_sink::NullSink;
use bbrs_agent::session::{ForkBoundary, SessionManager};
use bbrs_memory::paths::auto_memory_dir;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{MessageOrigin, StopReason, TokenUsage};
use serial_test::serial;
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
                    LlmEvent::TextDelta(format!("response {index}")),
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

    fn requests(&self) -> Arc<Mutex<Vec<LlmRequest>>> {
        Arc::clone(&self.requests)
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
            .unwrap_or_else(|| {
                vec![LlmEvent::Done {
                    stop_reason: StopReason::EndTurn,
                    usage: TokenUsage::default(),
                }]
            });
        let (tx, rx) = mpsc::channel(8);
        tokio::spawn(async move {
            for event in events {
                let _ = tx.send(event).await;
            }
        });
        Ok(rx)
    }
}

struct EnvRestore {
    previous: Option<String>,
}

impl Drop for EnvRestore {
    fn drop(&mut self) {
        unsafe {
            match &self.previous {
                Some(value) => std::env::set_var("BBRS_MEMORY_DIR", value),
                None => std::env::remove_var("BBRS_MEMORY_DIR"),
            }
        }
    }
}

fn request_text(request: &LlmRequest, origin: MessageOrigin) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.origin == origin)
        .flat_map(|message| &message.content)
        .filter_map(|block| match block {
            bbrs_types::message::ContentBlock::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn context_message_count(request: &LlmRequest) -> usize {
    request
        .messages
        .iter()
        .filter(|message| message.origin == MessageOrigin::Context)
        .count()
}

#[tokio::test]
#[serial]
async fn memory_changes_emit_one_context_notice_without_rebuilding_the_system_prompt() {
    let workspace = tempdir().expect("workspace");
    let memory_base = tempdir().expect("memory base");
    let previous = std::env::var("BBRS_MEMORY_DIR").ok();
    unsafe {
        std::env::set_var("BBRS_MEMORY_DIR", memory_base.path());
    }
    let memory_dir = auto_memory_dir(workspace.path()).expect("memory dir");
    fs::create_dir_all(&memory_dir).expect("create memory dir");
    let memory_file = memory_dir.join("project_notes.md");
    fs::write(&memory_file, "always run focused tests").expect("write initial memory");
    fs::write(workspace.path().join("AGENTS.md"), "follow workspace rule v1").expect("write instructions");
    fs::create_dir_all(workspace.path().join("reports")).expect("create nested directory");
    fs::write(
        workspace.path().join("reports").join("AGENTS.md"),
        "reports must be uppercase",
    )
    .expect("write nested instructions");

    let provider = Arc::new(RecordingProvider::new(4));
    let requests = provider.requests();
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        ToolRegistry::new(),
        Arc::new(NullSink) as Arc<dyn OutputSink>,
        workspace.path().to_path_buf(),
    );
    unsafe {
        std::env::remove_var("BBRS_MEMORY_DIR");
    }

    engine.run("first request", "").await.expect("first run");
    engine.run("second request", "").await.expect("unchanged run");
    fs::write(&memory_file, "always run integration tests").expect("update memory");
    fs::write(workspace.path().join("AGENTS.md"), "follow workspace rule v2").expect("update instructions");
    engine.run("third request", "").await.expect("changed run");
    fs::remove_file(&memory_file).expect("remove memory");
    engine.run("fourth request", "").await.expect("removed run");

    let requests = requests.lock().expect("request lock");
    assert_eq!(requests.len(), 4);
    assert!(requests[0].system.contains("always run focused tests"));
    assert!(!requests[0].system.contains("follow workspace rule v1"));
    let initial_context = request_text(&requests[0], MessageOrigin::Context);
    assert!(initial_context.contains("follow workspace rule v1"));
    assert!(initial_context.contains("These instructions apply to files under `reports/`."));
    assert!(initial_context.contains("reports must be uppercase"));
    assert_eq!(context_message_count(&requests[0]), context_message_count(&requests[1]));
    assert!(requests[2].system.contains("always run focused tests"));
    assert!(!requests[2].system.contains("follow workspace rule v1"));
    assert!(!requests[2].system.contains("always run integration tests"));
    let update = request_text(&requests[2], MessageOrigin::Context);
    assert!(update.contains("always run integration tests"));
    assert!(update.contains("follow workspace rule v2"));
    assert!(update.contains("<context kind=\"instruction and context update\">"));
    let removal = request_text(&requests[3], MessageOrigin::Context);
    assert!(removal.contains("action=\"remove\""));
    assert!(removal.contains("memory/project_notes.md"));

    drop(EnvRestore { previous });
}

#[tokio::test]
#[serial]
async fn context_state_and_blobs_are_persisted_with_the_session() {
    let workspace = tempdir().expect("workspace");
    let memory_base = tempdir().expect("memory base");
    let previous = std::env::var("BBRS_MEMORY_DIR").ok();
    unsafe {
        std::env::set_var("BBRS_MEMORY_DIR", memory_base.path());
    }
    let memory_dir = auto_memory_dir(workspace.path()).expect("memory dir");
    fs::create_dir_all(&memory_dir).expect("create memory dir");
    fs::write(memory_dir.join("user_style.md"), "prefers concise answers").expect("write memory");

    let sessions = tempdir().expect("sessions directory");
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = sessions.path().to_string_lossy().to_string();
    let provider = Arc::new(RecordingProvider::new(1));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        config,
        ToolRegistry::new(),
        Arc::new(NullSink) as Arc<dyn OutputSink>,
        workspace.path().to_path_buf(),
    );
    unsafe {
        std::env::remove_var("BBRS_MEMORY_DIR");
    }
    engine
        .init_session(
            "anthropic",
            &workspace.path().to_string_lossy(),
            Some("context-session"),
        )
        .expect("init session");
    engine.run("hello", "").await.expect("run");

    let manager = SessionManager::new(sessions.path().to_path_buf(), 5);
    let session = manager.load("context-session").expect("load session");
    assert!(session.context_memory.is_initialized());
    assert_eq!(session.context_memory.epoch(), 1);
    let blob_dir = sessions.path().join("context-blobs");
    assert!(fs::read_dir(blob_dir).expect("blob directory").count() >= 1);

    drop(EnvRestore { previous });
}

#[tokio::test]
#[serial]
async fn forking_at_an_earlier_turn_rewinds_context_changes() {
    let workspace = tempdir().expect("workspace");
    let memory_base = tempdir().expect("memory base");
    let previous = std::env::var("BBRS_MEMORY_DIR").ok();
    unsafe {
        std::env::set_var("BBRS_MEMORY_DIR", memory_base.path());
    }
    let memory_dir = auto_memory_dir(workspace.path()).expect("memory dir");
    fs::create_dir_all(&memory_dir).expect("create memory dir");
    let memory_file = memory_dir.join("project_notes.md");
    fs::write(&memory_file, "version one").expect("write initial memory");

    let sessions = tempdir().expect("sessions directory");
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = sessions.path().to_string_lossy().to_string();
    let provider = Arc::new(RecordingProvider::new(2));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        config,
        ToolRegistry::new(),
        Arc::new(NullSink) as Arc<dyn OutputSink>,
        workspace.path().to_path_buf(),
    );
    unsafe {
        std::env::remove_var("BBRS_MEMORY_DIR");
    }
    engine
        .init_session(
            "anthropic",
            &workspace.path().to_string_lossy(),
            Some("context-fork-source"),
        )
        .expect("init session");
    engine.set_next_turn_id(Some("turn-1".to_string()));
    engine.run("first", "").await.expect("first run");
    fs::write(&memory_file, "version two").expect("update memory");
    engine.set_next_turn_id(Some("turn-2".to_string()));
    engine.run("second", "").await.expect("second run");

    let manager = SessionManager::new(sessions.path().to_path_buf(), 5);
    let source = manager.load("context-fork-source").expect("load source");
    assert_ne!(source.context_memory.initial(), source.context_memory.current());

    let old_fork = manager
        .fork_from(&source, Some("context-fork-old"), ForkBoundary::AtTurn("turn-1"))
        .expect("fork at first turn");
    assert_eq!(old_fork.context_memory.initial(), old_fork.context_memory.current());

    let head_fork = manager
        .fork_from(&source, Some("context-fork-head"), ForkBoundary::Head)
        .expect("fork at head");
    assert_ne!(head_fork.context_memory.initial(), head_fork.context_memory.current());

    drop(EnvRestore { previous });
}
