mod common;

use std::collections::VecDeque;
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bbrs_agent::engine::AgentEngine;
use bbrs_agent::execution::{
    ArtifactStore, ContextPolicy, ExecutionLog, ModelRequestKind, ProjectionLimits, RunBudget, RunPhase, RunState,
    ToolCallRecord, project,
};
use bbrs_agent::output::null_sink::NullSink;
use bbrs_agent::session::{Session, SessionManager};
use bbrs_config::file_cache::FileCacheConfig;
use bbrs_protocol::events::ToolCategory;
use bbrs_providers::{LlmProvider, ProviderError};
use bbrs_tools::Tool;
use bbrs_tools::file_cache::FileStateCache;
use bbrs_tools::read::ReadTool;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::{LlmEvent, LlmRequest};
use bbrs_types::message::{ContentBlock, Message, Role, StopReason, TokenUsage};
use bbrs_types::tool::{JsonSchema, ToolResult, ToolResultSemantics};
use serde_json::{Value, json};
use tempfile::tempdir;
use tokio::sync::mpsc;

use common::test_config;

struct ScriptedProvider {
    requests: Arc<Mutex<Vec<LlmRequest>>>,
    responses: Mutex<VecDeque<Vec<LlmEvent>>>,
}

impl ScriptedProvider {
    fn new(responses: Vec<Vec<LlmEvent>>) -> Self {
        Self {
            requests: Arc::new(Mutex::new(Vec::new())),
            responses: Mutex::new(VecDeque::from(responses)),
        }
    }
}

#[async_trait]
impl LlmProvider for ScriptedProvider {
    async fn stream(&self, request: &LlmRequest) -> Result<mpsc::Receiver<LlmEvent>, ProviderError> {
        self.requests.lock().expect("request lock").push(request.clone());
        let events = self
            .responses
            .lock()
            .expect("response lock")
            .pop_front()
            .unwrap_or_else(final_turn);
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

fn final_turn() -> Vec<LlmEvent> {
    vec![
        LlmEvent::TextDelta("done".to_string()),
        LlmEvent::Done {
            stop_reason: StopReason::EndTurn,
            usage: TokenUsage::default(),
        },
    ]
}

struct SemanticNoopTool {
    executions: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for SemanticNoopTool {
    fn name(&self) -> &str {
        "Query"
    }

    fn description(&self) -> &str {
        "returns an empty result"
    }

    fn input_schema(&self) -> JsonSchema {
        json!({"type": "object"})
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true
    }

    async fn execute(&self, input: Value) -> ToolResult {
        let execution = self.executions.fetch_add(1, Ordering::SeqCst);
        ToolResult {
            content: format!("nothing found for spelling {execution} in {input}"),
            is_error: false,
        }
    }

    fn result_semantics(&self, _input: &Value, _result: &ToolResult) -> ToolResultSemantics {
        ToolResultSemantics::NoChange
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }
}

#[tokio::test]
async fn budget_exhaustion_never_sends_an_implicit_finalization_request() {
    let provider = Arc::new(ScriptedProvider::new(vec![
        tool_turn("budget-read", "Query", json!({"spelling": "one"})),
        final_turn(),
    ]));
    let requests = Arc::clone(&provider.requests);
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(SemanticNoopTool {
        executions: Arc::new(AtomicUsize::new(0)),
    }));
    let mut config = test_config();
    config.max_turns = Some(1);
    let mut engine =
        AgentEngine::new_with_provider(provider, config, registry, Arc::new(NullSink), std::env::temp_dir());

    let result = engine.run("inspect once", "").await.expect("run");

    assert_eq!(result.stop_reason, StopReason::MaxTurns);
    assert_eq!(result.turns, 1);
    assert_eq!(requests.lock().expect("requests").len(), 1);
}

#[tokio::test]
async fn semantically_equivalent_empty_queries_trigger_one_stall_steer() {
    let provider = Arc::new(ScriptedProvider::new(vec![
        tool_turn("empty-1", "Query", json!({"query": "needle"})),
        tool_turn("empty-2", "Query", json!({"pattern": "needle", "path": "."})),
        final_turn(),
    ]));
    let requests = Arc::clone(&provider.requests);
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(SemanticNoopTool {
        executions: Arc::new(AtomicUsize::new(0)),
    }));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        Arc::new(NullSink),
        std::env::temp_dir(),
    );

    engine.run("look for evidence", "").await.expect("run");

    let requests = requests.lock().expect("requests");
    assert_eq!(requests.len(), 3);
    let third = serde_json::to_string(&requests[2].messages).expect("serialize request");
    assert!(third.contains("No new workspace state or useful observation"));
}

#[tokio::test]
async fn read_reuses_evidence_while_the_original_result_remains_visible() {
    let workspace = tempdir().expect("workspace");
    let path = workspace.path().join("fresh.txt");
    fs::write(&path, "distinctive content that must be visible again").expect("seed file");
    let path = path.to_string_lossy().to_string();
    let provider = Arc::new(ScriptedProvider::new(vec![
        tool_turn("read-1", "Read", json!({"file_path": path})),
        tool_turn("read-2", "Read", json!({"file_path": path})),
        tool_turn("read-3", "Read", json!({"file_path": path})),
        final_turn(),
    ]));
    let requests = Arc::clone(&provider.requests);
    let cache = Arc::new(std::sync::RwLock::new(FileStateCache::new(&FileCacheConfig::default())));
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(ReadTool::new(Some(cache))));
    let mut engine = AgentEngine::new_with_provider(
        provider,
        test_config(),
        registry,
        Arc::new(NullSink),
        workspace.path().to_path_buf(),
    );

    engine.run("read the evidence", "").await.expect("run");

    let requests = requests.lock().expect("requests");
    assert_eq!(requests.len(), 4);
    let before_third_read = serde_json::to_string(&requests[2].messages).expect("serialize request");
    assert!(before_third_read.contains("distinctive content that must be visible again"));
    let after_third_read = serde_json::to_string(&requests[3].messages).expect("serialize request");
    assert!(after_third_read.contains("distinctive content that must be visible again"));
    assert!(after_third_read.contains("File unchanged since last read"));
}

struct CheckpointProbe {
    session_directory: std::path::PathBuf,
    observed: Arc<AtomicBool>,
}

#[async_trait]
impl Tool for CheckpointProbe {
    fn name(&self) -> &str {
        "Probe"
    }

    fn description(&self) -> &str {
        "checks durable state"
    }

    fn input_schema(&self) -> JsonSchema {
        json!({"type": "object"})
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    async fn execute(&self, _input: Value) -> ToolResult {
        let sessions = self.session_directory.join("sessions");
        let found_pending = fs::read_dir(sessions)
            .expect("sessions directory")
            .filter_map(Result::ok)
            .map(|entry| entry.path().join("state.json"))
            .filter_map(|path| fs::read_to_string(path).ok())
            .filter_map(|json| serde_json::from_str::<Session>(&json).ok())
            .any(|session| {
                session.run_state.as_ref().is_some_and(|state| {
                    matches!(state.phase, RunPhase::ExecutingTools { .. })
                        && state.pending_tool_round.as_ref().is_some_and(|round| round.write_ahead)
                })
            });
        self.observed.store(found_pending, Ordering::SeqCst);
        ToolResult {
            content: "observed".to_string(),
            is_error: false,
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }
}

#[tokio::test]
async fn pending_tool_round_is_on_disk_before_tool_execution() {
    let directory = tempdir().expect("session directory");
    let observed = Arc::new(AtomicBool::new(false));
    let provider = Arc::new(ScriptedProvider::new(vec![
        tool_turn("write-ahead", "Probe", json!({})),
        final_turn(),
    ]));
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(CheckpointProbe {
        session_directory: directory.path().to_path_buf(),
        observed: Arc::clone(&observed),
    }));
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = directory.path().to_string_lossy().into_owned();
    let mut engine =
        AgentEngine::new_with_provider(provider, config, registry, Arc::new(NullSink), std::env::temp_dir());
    engine.init_session("test-provider", "/tmp", None).expect("session");

    engine.run("probe checkpoint", "").await.expect("run");

    assert!(observed.load(Ordering::SeqCst));
}

#[tokio::test]
async fn resumed_pending_round_is_uncertain_and_is_not_replayed() {
    let directory = tempdir().expect("session directory");
    let manager = SessionManager::new(directory.path().to_path_buf(), 5);
    let mut session = manager
        .create("test-provider", "test-model", "/tmp", Some("interrupted"))
        .expect("session");
    let mut artifacts = ArtifactStore::default();
    let mut log = ExecutionLog::default();
    let user = Message::now(
        Role::User,
        vec![ContentBlock::Text {
            text: "perform side effect".to_string(),
        }],
    );
    let assistant = Message::now(
        Role::Assistant,
        vec![ContentBlock::ToolUse {
            id: "side-effect-1".to_string(),
            name: "SideEffect".to_string(),
            input: json!({"target": "x"}),
            extra: None,
        }],
    );
    log.append_message(user.clone(), &mut artifacts);
    log.append_message(assistant.clone(), &mut artifacts);
    session.messages = vec![user, assistant];
    session.execution_log = log;
    session.artifacts = artifacts;
    let mut state = RunState::new(
        "interrupted-run",
        "interrupted-turn",
        RunBudget {
            max_model_requests: Some(4),
            finalization_reserve: 1,
            max_consecutive_failed_rounds: 3,
            max_consecutive_malformed_rounds: 3,
            stall_after_rounds: 2,
            input_token_budget: 100_000,
        },
    );
    state.begin_model_request(ModelRequestKind::Normal).expect("model");
    state
        .begin_tool_round(vec![ToolCallRecord::new(
            "side-effect-1".to_string(),
            "SideEffect".to_string(),
            json!({"target": "x"}),
        )])
        .expect("pending");
    session.run_state = Some(state);
    manager.save(&session).expect("save interrupted session");

    let executions = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(ScriptedProvider::new(vec![final_turn()]));
    let requests = Arc::clone(&provider.requests);
    let mut registry = ToolRegistry::new();
    registry.register(Box::new(CountingSideEffect {
        executions: Arc::clone(&executions),
    }));
    let loaded = manager.load("interrupted").expect("load");
    let mut config = test_config();
    config.session.enabled = true;
    config.session.directory = directory.path().to_string_lossy().into_owned();
    let mut engine = AgentEngine::resume_with_provider(
        provider,
        config,
        registry,
        Arc::new(NullSink),
        loaded,
        std::env::temp_dir(),
    );

    engine.run("continue safely", "").await.expect("resume run");

    assert_eq!(executions.load(Ordering::SeqCst), 0);
    let request = serde_json::to_string(&requests.lock().expect("requests")[0].messages).expect("serialize");
    assert!(request.contains("outcome is uncertain"));
    assert!(request.contains("not replayed automatically"));
}

struct CountingSideEffect {
    executions: Arc<AtomicUsize>,
}

#[async_trait]
impl Tool for CountingSideEffect {
    fn name(&self) -> &str {
        "SideEffect"
    }

    fn description(&self) -> &str {
        "has an external side effect"
    }

    fn input_schema(&self) -> JsonSchema {
        json!({"type": "object"})
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    async fn execute(&self, _input: Value) -> ToolResult {
        self.executions.fetch_add(1, Ordering::SeqCst);
        ToolResult {
            content: "executed".to_string(),
            is_error: false,
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Exec
    }
}

#[test]
fn sessions_without_execution_fields_deserialize_with_safe_defaults() {
    let directory = tempdir().expect("session directory");
    let manager = SessionManager::new(directory.path().to_path_buf(), 5);
    let session = manager
        .create("test-provider", "test-model", "/tmp", Some("legacy"))
        .expect("session");
    let mut value = serde_json::to_value(session).expect("serialize session");
    let object = value.as_object_mut().expect("session object");
    object.remove("run_state");
    object.remove("execution_log");
    object.remove("artifacts");
    object.remove("context_policy");

    let restored: Session = serde_json::from_value(value).expect("deserialize legacy session");

    assert!(restored.run_state.is_none());
    assert!(restored.execution_log.is_empty());
    assert!(restored.artifacts.is_empty());
}

#[test]
fn projection_externalizes_prompt_text_without_deleting_evidence() {
    let mut artifacts = ArtifactStore::default();
    let mut log = ExecutionLog::default();
    log.append_message(
        Message::now(
            Role::User,
            vec![ContentBlock::Text {
                text: "inspect two files".to_string(),
            }],
        ),
        &mut artifacts,
    );
    for (index, evidence) in ["first evidence", "second evidence"].into_iter().enumerate() {
        let call_id = format!("call-{index}");
        log.append_message(
            Message::now(
                Role::Assistant,
                vec![ContentBlock::ToolUse {
                    id: call_id.clone(),
                    name: "Read".to_string(),
                    input: json!({"file_path": format!("file-{index}")}),
                    extra: None,
                }],
            ),
            &mut artifacts,
        );
        log.append_message(
            Message::now(
                Role::User,
                vec![ContentBlock::ToolResult {
                    tool_use_id: call_id,
                    content: evidence.to_string(),
                    is_error: false,
                }],
            ),
            &mut artifacts,
        );
    }

    let projected = project(
        &log,
        &artifacts,
        &ContextPolicy::default(),
        ProjectionLimits {
            input_budget_tokens: 100_000,
            working_set_budget_tokens: 100_000,
            keep_recent_results: 1,
            cache_stable: false,
        },
    );

    let serialized = serde_json::to_string(&projected.messages).expect("serialize projection");
    assert!(serialized.contains("Tool result externalized"));
    assert!(serialized.contains("second evidence"));
    assert_eq!(projected.newly_externalized.len(), 1);
    assert_eq!(projected.newly_externalized[0].tool_name.as_deref(), Some("Read"));
    assert_eq!(artifacts.len(), 2, "projection must not delete immutable evidence");
    assert_eq!(
        artifacts
            .get(&projected.newly_externalized[0].artifact.id)
            .expect("evidence")
            .content,
        "first evidence"
    );
}
