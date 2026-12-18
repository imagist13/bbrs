use std::collections::{BTreeMap, BTreeSet};
use std::mem::replace;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::cache_diagnostics::{CacheBreakDetector, CacheDiagnostic, CacheStats};
use crate::commands::{CommandContext, CommandRegistry, CommandResult, SlashCommand, default_registry};
use crate::compact::auto::{CompactError, autocompact, should_autocompact};
use crate::compact::emergency::is_at_emergency_limit;
use crate::compact::estimate::{estimate_tokens_from_tool_image, estimate_tokens_from_tool_result};
use crate::compact::pressure::available_input_budget;
use crate::compact::state::CompactState;
use crate::confirm::ToolConfirmer;
use crate::context_usage::{
    ContextState, ContextStatus, PromptUsage, estimate_content_tokens, estimate_messages_tokens, estimate_text_tokens,
    estimate_tool_definitions_tokens,
};
use crate::edit_journal::EditJournal;
use crate::error::AgentError;
use crate::execution::{
    ArtifactStore, ContextPolicy, ExecutionLog, ModelRequestKind, RunBudget, RunState, StallNotice, TerminationReason,
    ToolCallRecord,
};
use crate::memory_context::discover_context_sources;
use crate::orchestration::{ExecutionControl, execute_tool_calls_with_approval, execute_tool_calls_with_updates};
use crate::output::OutputSink;
use crate::plan::prompt::plan_mode_instructions;
use crate::plan::state::PlanState;
use crate::session::{Session, SessionManager};
use crate::stream::StreamOutcome;
#[cfg(test)]
use crate::tool_call::tool_call_malformed_fingerprint;
use crate::tool_call::{
    DEFAULT_MAX_TOOL_CALL_FAILURE, DEFAULT_MAX_TOOL_CALL_MALFORMED, merge_tool_results, tool_call_malformed_reason,
};
use crate::tool_policy::ToolPolicy;
use crate::tool_runtime::{ToolExposure, ToolProfile, resolve_tool_exposure};
use crate::turn::{FinalizationReason, TurnKind, TurnOutcome};
use anyhow::{Error as AnyhowError, Result as AnyhowResult};
use bbrs_compact::CompactLevel;
use bbrs_config::compact::CompactConfig;
use bbrs_config::compat::ProviderCompat;
use bbrs_config::config::Config;
use bbrs_config::hooks::HookEngine;
use bbrs_memory::context_memory::{ContextChange, ContextMemory, ContextMemoryState};
use bbrs_memory::paths::auto_memory_dir;
use bbrs_protocol::ToolApprovalManager;
use bbrs_protocol::writer::ProtocolEmitter;
use bbrs_providers::provider::{LlmProvider, create_provider};
use bbrs_tools::ToolUpdateEmitter;
use bbrs_tools::registry::ToolRegistry;
use bbrs_types::llm::{LlmEvent, LlmRequest, ThinkingConfig};
use bbrs_types::message::{
    ContentBlock, ContextNotice, ContextNoticeChange, ImageInputCapability, Message, MessageOrigin, Role, StopReason,
    TokenUsage,
};
use bbrs_types::skill_types::{ContextModifier, PlanModeTransition, effort_to_string};
use bbrs_types::todo::{TodoList, TodoStatus};
use bbrs_types::tool::ToolDef;
use chrono::Utc;
use serde_json::to_string;
use tokio::sync::mpsc::Receiver;
use tracing::{Instrument, debug, error, info, info_span, warn};
use uuid::Uuid;

mod run_support;

#[derive(Debug)]
pub struct AgentResult {
    pub text: String,
    pub stop_reason: StopReason,
    pub usage: TokenUsage,
    pub turns: usize,
}

/// Corrective prompt injected before the single tool-enabled retry that
/// follows an empty final response. Some models put the intended tool call
/// (or the whole answer) inside reasoning content; a normal turn with tools
/// still available lets them recover, unlike the tool-less finalization path.
const EMPTY_FINAL_RETRY_PROMPT: &str = "The previous response contained no visible answer text. Respond again now: provide the answer as visible text, or issue the intended tool call as a proper tool call. Do not leave the answer or tool calls inside reasoning.";

pub struct AgentEngine {
    // Provider request configuration.
    /// Shared LLM provider used to issue model requests.
    provider: Arc<dyn LlmProvider>,
    /// Resolved provider compatibility and capability settings.
    compat: ProviderCompat,
    /// Optional provider-neutral thinking configuration for model requests.
    thinking: Option<ThinkingConfig>,
    /// Base system prompt sent with each model request.
    system_prompt: String,
    /// Active model identifier used for provider requests.
    model: String,
    /// Persisted reasoning effort, updated by skill context modifiers.
    /// Carried into each model turn's LlmRequest.reasoning_effort.
    reasoning_effort: Option<String>,

    // Conversation and run state.
    /// Conversation history used to build the next provider request.
    messages: Vec<Message>,
    /// Append-only facts retained separately from the projected context.
    execution_log: ExecutionLog,
    /// Immutable output artifacts referenced by execution results.
    artifacts: ArtifactStore,
    /// Non-destructive compaction and cache-invalidation policy.
    context_policy: ContextPolicy,
    /// Durable state for the active or interrupted run.
    run_state: Option<RunState>,
    /// Explicit plan published through TodoWrite.
    todo_list: TodoList,
    /// Whether workspace edits still require an explicit verification command.
    verification_pending: bool,
    /// Per-run undo journal for structured workspace edits.
    edit_journal: Option<EditJournal>,
    /// Cumulative token usage across the active session/run.
    total_usage: TokenUsage,
    /// Output message ID for the currently streaming run.
    msg_id: String,
    /// Turn id for the NEXT run, supplied by the host (e.g. bbcore passes
    /// its conversation-layer turn id so DB rows and session messages share
    /// one anchor). Consumed by `run_inner`; when absent a fresh id is minted.
    pending_turn_id: Option<String>,
    /// Turn id of the current (or most recently finished) run. Stamped on
    /// every message appended via `push_history`, including late
    /// `abort_current_turn` tool results.
    current_turn_id: Option<String>,
    /// Maximum output tokens requested from the provider per turn.
    max_tokens: Option<u32>,
    /// Optional cap on counted model turns within a single run.
    max_turns_per_run: Option<usize>,
    /// Consecutive malformed tool-call round limit before aborting.
    max_tool_call_malformed_turns: usize,
    /// Consecutive failed tool-call round limit before aborting.
    max_tool_call_failure_turns: usize,

    // Tool execution policy.
    /// Registry of tools available to the engine.
    tools: ToolRegistry,
    /// Runtime authorization applied to tool advertisement and execution.
    tool_policy: ToolPolicy,
    /// Product-level set of tools exposed to the model.
    tool_profile: ToolProfile,
    /// Deferred tools enabled during the current run.
    active_tools: BTreeSet<String>,
    /// Background jobs that require process-control tools.
    background_jobs: BTreeSet<String>,
    /// Shared tool confirmer used for approval policy decisions.
    confirmer: Arc<Mutex<ToolConfirmer>>,
    /// Tool names currently allowed without additional approval.
    allow_list: Vec<String>,
    /// Optional hook engine for lifecycle and tool hooks.
    hooks: Option<HookEngine>,

    // Session persistence.
    /// Optional session manager used when persistence is enabled.
    session_manager: Option<SessionManager>,
    /// Active session record updated as the conversation progresses.
    current_session: Option<Session>,
    /// Keyed, content-addressed context shared with the active session.
    memory: ContextMemory,
    /// Project-specific file-backed memory directory.
    memory_directory: Option<PathBuf>,
    /// Workspace used to discover instruction and memory sources.
    memory_workspace: PathBuf,
    /// Context epoch whose workspace instructions were injected into history.
    instructions_epoch: Option<u64>,
    /// Stable context snapshot injected at the start of the current epoch.
    context_baseline: String,
    /// Per-workspace environment facts kept after the cacheable system prefix.
    runtime_context: String,

    // Output and host protocol integration.
    /// Sink for user-visible and host-visible output events.
    output: Arc<dyn OutputSink>,
    /// Optional host approval manager for JSON stream tool approvals.
    approval_manager: Option<Arc<ToolApprovalManager>>,
    /// Optional protocol emitter used to send structured host events.
    protocol_writer: Option<Arc<dyn ProtocolEmitter>>,

    // Compaction and plan-mode state.
    /// Static compaction thresholds, flags, and sizing configuration.
    compact_config: CompactConfig,
    /// Runtime context-size and compaction circuit-breaker state.
    compact_state: CompactState,
    /// Persisted usage, source, and successful compaction counters.
    context_state: ContextState,
    /// Estimated category metadata for the system prompt.
    prompt_usage: PromptUsage,
    /// Active compaction strategy level.
    compact_level: CompactLevel,
    /// Whether TOON-formatted compaction output is enabled.
    toon_enabled: bool,
    /// Runtime plan mode state and restoration data.
    plan_state: PlanState,
    /// Shared flag read by EnterPlanMode/ExitPlanMode tools to validate transitions.
    /// Updated by the engine when processing PlanModeTransition modifiers.
    plan_active_flag: Option<Arc<AtomicBool>>,

    // Diagnostics and command handling.
    /// Prompt cache break detector for diagnostics.
    cache_detector: CacheBreakDetector,
    /// Slash command registry used before normal model execution.
    commands: CommandRegistry,
}

impl AgentEngine {
    pub fn new(config: Config, tools: ToolRegistry, output: Arc<dyn OutputSink>, cwd: PathBuf) -> Self {
        let provider = create_provider(&config);
        Self::new_with_provider(provider, config, tools, output, cwd)
    }

    /// Create an engine with an externally-provided provider (for sub-agent sharing)
    pub fn new_with_provider(
        provider: Arc<dyn LlmProvider>,
        config: Config,
        tools: ToolRegistry,
        output: Arc<dyn OutputSink>,
        cwd: PathBuf,
    ) -> Self {
        Self::new_with_provider_and_env(provider, config, tools, output, cwd, Vec::new())
    }

    pub fn new_with_provider_and_env(
        provider: Arc<dyn LlmProvider>,
        config: Config,
        tools: ToolRegistry,
        output: Arc<dyn OutputSink>,
        cwd: PathBuf,
        runtime_env: Vec<(String, String)>,
    ) -> Self {
        let system_prompt = config.system_prompt.clone().unwrap_or_default();
        let confirmer = ToolConfirmer::new(config.tools.auto_approve, config.tools.allow_list.clone());

        let session_manager = if config.session.enabled {
            Some(SessionManager::new(
                config.session.directory.clone().into(),
                config.session.max_sessions,
            ))
        } else {
            None
        };

        let allow_list = config.tools.allow_list.clone();
        let compact_config = config.compact.clone();
        let memory_directory = auto_memory_dir(&cwd);
        let memory_workspace = cwd.clone();

        let prompt_usage = PromptUsage::from_system_prompt(&system_prompt);
        let mut engine = Self {
            provider,
            model: config.model,
            max_tokens: config.max_tokens,
            thinking: config.thinking,
            compat: config.compat.clone(),
            system_prompt,
            reasoning_effort: None,
            messages: Vec::new(),
            execution_log: ExecutionLog::default(),
            artifacts: ArtifactStore::default(),
            context_policy: ContextPolicy::default(),
            run_state: None,
            todo_list: TodoList::default(),
            verification_pending: false,
            edit_journal: None,
            total_usage: TokenUsage::default(),
            msg_id: String::new(),
            pending_turn_id: None,
            current_turn_id: None,
            max_turns_per_run: config.max_turns,
            max_tool_call_malformed_turns: config
                .max_tool_call_malformed_turns
                .unwrap_or(DEFAULT_MAX_TOOL_CALL_MALFORMED),
            max_tool_call_failure_turns: config
                .max_tool_call_failure_turns
                .unwrap_or(DEFAULT_MAX_TOOL_CALL_FAILURE),
            tools,
            tool_policy: ToolPolicy::default(),
            tool_profile: ToolProfile::Full,
            active_tools: BTreeSet::new(),
            background_jobs: BTreeSet::new(),
            confirmer: Arc::new(Mutex::new(confirmer)),
            allow_list,
            hooks: Some(HookEngine::new_with_env(config.hooks.clone(), cwd.clone(), runtime_env)),
            session_manager,
            current_session: None,
            memory: ContextMemory::in_memory(),
            memory_directory,
            memory_workspace,
            instructions_epoch: None,
            context_baseline: String::new(),
            runtime_context: String::new(),
            output,
            approval_manager: None,
            protocol_writer: None,
            compact_config,
            compact_state: CompactState::new(),
            context_state: ContextState::default(),
            prompt_usage,
            compact_level: config.compact.compaction,
            toon_enabled: config.compact.toon,
            plan_state: PlanState::default(),
            plan_active_flag: None,
            cache_detector: CacheBreakDetector::new(),
            commands: default_registry(),
        };
        engine.refresh_local_context_estimate();
        engine
    }

    /// Create from a resumed session
    pub fn resume(
        config: Config,
        tools: ToolRegistry,
        output: Arc<dyn OutputSink>,
        session: Session,
        cwd: PathBuf,
    ) -> Self {
        let provider = create_provider(&config);
        Self::resume_with_provider(provider, config, tools, output, session, cwd)
    }

    /// Create from a resumed session with an externally-provided provider
    pub fn resume_with_provider(
        provider: Arc<dyn LlmProvider>,
        config: Config,
        tools: ToolRegistry,
        output: Arc<dyn OutputSink>,
        session: Session,
        cwd: PathBuf,
    ) -> Self {
        Self::resume_with_provider_and_env(provider, config, tools, output, session, cwd, Vec::new())
    }

    pub fn resume_with_provider_and_env(
        provider: Arc<dyn LlmProvider>,
        config: Config,
        tools: ToolRegistry,
        output: Arc<dyn OutputSink>,
        session: Session,
        cwd: PathBuf,
        runtime_env: Vec<(String, String)>,
    ) -> Self {
        let system_prompt = config.system_prompt.clone().unwrap_or_default();
        let confirmer = ToolConfirmer::new(config.tools.auto_approve, config.tools.allow_list.clone());

        let session_manager = if config.session.enabled {
            Some(SessionManager::new(
                config.session.directory.clone().into(),
                config.session.max_sessions,
            ))
        } else {
            None
        };

        let allow_list = config.tools.allow_list.clone();
        let compact_config = config.compact.clone();

        let prompt_usage = PromptUsage::from_system_prompt(&system_prompt);
        let context_state = session.context_state.clone();
        let mut compact_state = CompactState::new();
        compact_state.last_input_tokens = context_state.context_usage;
        let mut execution_log = session.execution_log.clone();
        let mut artifacts = session.artifacts.clone();
        execution_log.import_legacy(&session.messages, &mut artifacts);
        let memory = session_manager
            .as_ref()
            .map(|manager| ContextMemory::open(manager.context_blob_dir(), session.context_memory.clone()))
            .unwrap_or_else(ContextMemory::in_memory);
        let memory_directory = auto_memory_dir(&cwd);
        let memory_workspace = cwd.clone();
        let mut engine = Self {
            provider,
            model: config.model.clone(),
            max_tokens: config.max_tokens,
            thinking: config.thinking,
            compat: config.compat.clone(),
            system_prompt,
            reasoning_effort: None,
            messages: session.messages.clone(),
            execution_log,
            artifacts,
            context_policy: session.context_policy.clone(),
            run_state: session.run_state.clone(),
            todo_list: session.todo_list.clone(),
            verification_pending: session.verification_pending,
            edit_journal: None,
            total_usage: session.total_usage.clone(),
            msg_id: String::new(),
            pending_turn_id: None,
            current_turn_id: None,
            max_turns_per_run: config.max_turns,
            max_tool_call_malformed_turns: config
                .max_tool_call_malformed_turns
                .unwrap_or(DEFAULT_MAX_TOOL_CALL_MALFORMED),
            max_tool_call_failure_turns: config
                .max_tool_call_failure_turns
                .unwrap_or(DEFAULT_MAX_TOOL_CALL_FAILURE),
            tools,
            tool_policy: ToolPolicy::default(),
            tool_profile: ToolProfile::Full,
            active_tools: BTreeSet::new(),
            background_jobs: BTreeSet::new(),
            confirmer: Arc::new(Mutex::new(confirmer)),
            allow_list,
            hooks: Some(HookEngine::new_with_env(config.hooks.clone(), cwd, runtime_env)),
            session_manager,
            current_session: Some(session),
            memory,
            memory_directory,
            memory_workspace,
            instructions_epoch: None,
            context_baseline: String::new(),
            runtime_context: String::new(),
            output,
            approval_manager: None,
            protocol_writer: None,
            compact_config,
            compact_state,
            context_state,
            prompt_usage,
            compact_level: config.compact.compaction,
            toon_enabled: config.compact.toon,
            plan_state: PlanState::default(),
            plan_active_flag: None,
            cache_detector: CacheBreakDetector::new(),
            commands: default_registry(),
        };
        if engine.context_state.context_usage == 0 {
            engine.refresh_local_context_estimate();
        }
        engine.instructions_epoch = engine.injected_instruction_epoch();
        if let Err(error) = engine.refresh_context_baseline() {
            error!(
                target: "bbrs_agent",
                error = %error,
                "failed to restore context memory baseline"
            );
        }
        engine
    }

    pub fn compaction_level(&self) -> CompactLevel {
        self.compact_level
    }

    /// Get a reference to the shared provider
    pub fn provider(&self) -> &Arc<dyn LlmProvider> {
        &self.provider
    }

    /// Get a reference to the resolved compat settings
    pub fn compat(&self) -> &ProviderCompat {
        &self.compat
    }

    pub fn tool_names(&self) -> Vec<String> {
        self.tools.tool_names()
    }

    pub fn registry_mut(&mut self) -> &mut ToolRegistry {
        &mut self.tools
    }

    /// Replace the runtime authorization policy for registered tools.
    pub(crate) fn set_tool_policy(&mut self, tool_policy: ToolPolicy) {
        let changed = self.tool_policy != tool_policy;
        self.tool_policy = tool_policy;
        if changed {
            self.refresh_local_context_estimate();
        }
    }

    pub(crate) fn set_tool_profile(&mut self, tool_profile: ToolProfile) {
        if self.tool_profile != tool_profile {
            self.tool_profile = tool_profile;
            self.refresh_local_context_estimate();
        }
    }

    fn tool_exposure(&self) -> ToolExposure {
        resolve_tool_exposure(
            &self.tools,
            self.tool_profile,
            &self.tool_policy,
            self.plan_state.is_active,
            self.compat.image_input().supports_images(),
            &self.active_tools,
            &self.background_jobs,
        )
    }

    /// Replace bootstrap-derived prompt category metadata.
    pub(crate) fn set_prompt_usage(&mut self, prompt_usage: PromptUsage) {
        self.prompt_usage = prompt_usage;
    }

    pub(crate) fn set_runtime_context(&mut self, runtime_context: String) {
        self.runtime_context = runtime_context;
    }

    /// Get the current session ID (if sessions are enabled and initialized)
    pub fn current_session_id(&self) -> Option<String> {
        self.current_session.as_ref().map(|s| s.id.clone())
    }

    /// Return the current context accounting status for SDK hosts.
    pub fn context_status(&self) -> ContextStatus {
        ContextStatus {
            schema_version: self.context_state.schema_version,
            model: self.model.clone(),
            context_window: self.compact_config.context_window as u64,
            context_usage: self.context_state.context_usage,
            source: self.context_state.source,
            compact_count: self.context_state.compact_count,
            microcompact_count: self.context_state.microcompact_count,
            updated_at: self.context_state.updated_at,
        }
    }

    /// Get a reference to the output sink
    pub fn output(&self) -> &dyn OutputSink {
        self.output.as_ref()
    }

    pub fn set_approval_manager(&mut self, mgr: Arc<ToolApprovalManager>) {
        self.approval_manager = Some(mgr);
    }

    pub fn set_protocol_writer(&mut self, writer: Arc<dyn ProtocolEmitter>) {
        self.protocol_writer = Some(writer);
    }

    /// Set the initial reasoning effort override (used by sub-agents spawned with an effort override).
    pub fn set_initial_reasoning_effort(&mut self, effort: Option<String>) {
        self.reasoning_effort = effort;
    }

    /// Set the shared plan-mode active flag.
    ///
    /// This flag is shared with EnterPlanMode/ExitPlanMode tools so they can
    /// validate transitions (e.g. reject double-entry).  The engine updates
    /// the flag when processing `PlanModeTransition` context modifiers.
    pub fn set_plan_active_flag(&mut self, flag: Arc<AtomicBool>) {
        self.plan_active_flag = Some(flag);
    }
}

impl AgentEngine {
    /// Run the agent loop with plain user input.
    ///
    /// This entry point is text-only: the input is wrapped in a single
    /// `ContentBlock::Text` and no markers are parsed. Slash commands are
    /// intercepted before any LLM call.
    pub async fn run(&mut self, user_input: &str, msg_id: &str) -> Result<AgentResult, AgentError> {
        // Slash command interception — before any LLM call.
        if let Some(result) = self.handle_command(user_input).await? {
            return Ok(result);
        }
        let blocks = vec![ContentBlock::Text {
            text: user_input.to_string(),
        }];
        self.run_with_blocks(blocks, msg_id).await
    }

    /// Run the agent loop with structured content blocks.
    ///
    /// This is the host-integration entry point for multimodal input such as
    /// text and images. A single text block containing a recognized slash
    /// command is handled locally; multimodal inputs are never interpreted as
    /// commands.
    pub async fn run_with_blocks(
        &mut self,
        content_blocks: Vec<ContentBlock>,
        msg_id: &str,
    ) -> Result<AgentResult, AgentError> {
        let command_input = match content_blocks.as_slice() {
            [ContentBlock::Text { text }] => Some(text.clone()),
            _ => None,
        };
        if let Some(input) = command_input
            && let Some(result) = self.handle_command(&input).await?
        {
            return Ok(result);
        }

        let session_id = self.current_session.as_ref().map(|s| s.id.clone()).unwrap_or_default();
        let span = info_span!(
            target: "bbrs_agent",
            "agent_run",
            session_id = %session_id,
            msg_id = %msg_id,
        );
        self.run_inner(content_blocks, msg_id).instrument(span).await
    }

    /// Set the turn id for the NEXT run. Hosts that mint their own turn ids
    /// (e.g. bbcore) pass them in so the session-side anchor matches their
    /// message store; without a pending id the engine mints one per run.
    pub fn set_next_turn_id(&mut self, turn_id: Option<String>) {
        self.pending_turn_id = turn_id;
    }

    /// Turn id of the current (or most recently finished) run.
    pub fn current_turn_id(&self) -> Option<&str> {
        self.current_turn_id.as_deref()
    }

    /// Append a message to the conversation history, stamped with the
    /// current run's turn id (the session-side fork anchor).
    fn push_history(&mut self, role: Role, content: Vec<ContentBlock>) {
        self.push_history_with_artifacts(role, content, &BTreeMap::new());
    }

    fn push_history_with_artifacts(
        &mut self,
        role: Role,
        content: Vec<ContentBlock>,
        artifact_contents: &BTreeMap<String, String>,
    ) {
        let mut message = Message::now(role, content);
        message.turn_id = self.current_turn_id.clone();
        self.execution_log
            .append_message_with_artifacts(message.clone(), &mut self.artifacts, artifact_contents);
        self.messages.push(message);
    }

    fn push_runtime_control(&mut self, kind: crate::execution::RuntimeControlKind, text: String) {
        let mut message =
            Message::now(Role::User, vec![ContentBlock::Text { text }]).with_origin(MessageOrigin::RuntimeControl);
        message.turn_id = self.current_turn_id.clone();
        self.execution_log.append_control(kind, message.clone());
    }

    fn push_context_history(&mut self, text: String, changes: &[ContextChange]) {
        let mut message =
            Message::now(Role::User, vec![ContentBlock::Text { text }]).with_origin(MessageOrigin::Context);
        message.turn_id = self.current_turn_id.clone();
        message.context = Some(ContextNotice {
            epoch: self.memory.state().epoch(),
            changes: changes
                .iter()
                .map(|change| match change {
                    ContextChange::Upsert { key, scope, hash } => ContextNoticeChange::Upsert {
                        key: key.as_str().to_string(),
                        scope: scope.as_str().to_string(),
                        hash: hash.as_str().to_string(),
                    },
                    ContextChange::Remove { key } => ContextNoticeChange::Remove {
                        key: key.as_str().to_string(),
                    },
                })
                .collect(),
        });
        self.execution_log.append_message(message.clone(), &mut self.artifacts);
        self.messages.push(message);
    }

    fn sync_context_memory(&mut self) -> Result<(), AgentError> {
        let sources = discover_context_sources(&self.memory_workspace, self.memory_directory.as_deref())?;
        let seq = self.messages.len() as u64 + 1;
        let changes = self.memory.sync(sources, seq)?;
        if !changes.is_empty() {
            let notice = self.memory.render_changes(&changes)?;
            self.push_context_history(notice, &changes);
        }
        self.refresh_context_baseline()?;
        self.ensure_instruction_reminder()?;
        self.refresh_local_context_estimate();
        Ok(())
    }

    fn refresh_context_baseline(&mut self) -> Result<(), AgentError> {
        self.context_baseline = self.memory.render_initial_memory()?;
        self.prompt_usage.memory_tokens = estimate_text_tokens(&self.context_baseline);
        self.prompt_usage.memory_files = self
            .memory
            .state()
            .initial()
            .keys()
            .filter(|key| !key.as_str().starts_with("instruction/"))
            .map(|key| key.as_str().to_string())
            .collect();
        Ok(())
    }

    fn ensure_instruction_reminder(&mut self) -> Result<(), AgentError> {
        let epoch = self.memory.state().epoch();
        if self.instructions_epoch == Some(epoch) {
            return Ok(());
        }
        let reminder = self.memory.render_current_instructions()?;
        if !reminder.is_empty() {
            self.push_context_history(reminder, &[]);
        }
        self.instructions_epoch = Some(epoch);
        Ok(())
    }

    fn injected_instruction_epoch(&self) -> Option<u64> {
        let epoch = self.memory.state().epoch();
        self.messages.iter().rev().find_map(|message| {
            let notice = message.context.as_ref()?;
            (message.origin == MessageOrigin::Context && notice.epoch == epoch && notice.changes.is_empty())
                .then_some(epoch)
        })
    }

    fn completion_blockers(&self) -> Vec<String> {
        let mut blockers = Vec::new();
        if self.todo_list.has_unfinished() {
            let items = self
                .todo_list
                .unfinished()
                .map(|item| {
                    format!(
                        "{} [{}]",
                        item.content,
                        match item.status {
                            TodoStatus::Pending => "pending",
                            TodoStatus::InProgress => "in_progress",
                            TodoStatus::Completed => "completed",
                            TodoStatus::Blocked => "blocked",
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            blockers.push(format!("The explicit todo list still has unfinished items: {items}."));
        }
        if self.verification_pending {
            blockers.push(
                "Workspace files were modified after the last successful verification. Run a relevant \
                 check with ExecCommand and verify=true, or fix it and mark the work blocked."
                    .to_string(),
            );
        }
        blockers
    }

    async fn run_inner(&mut self, content_blocks: Vec<ContentBlock>, msg_id: &str) -> Result<AgentResult, AgentError> {
        self.edit_journal = Some(
            EditJournal::new(&self.memory_workspace)
                .map_err(|error| AgentError::WorkspaceSafety(format!("failed to start edit journal: {error}")))?,
        );
        let result = self.run_inner_transaction(content_blocks, msg_id).await;
        self.finish_run_transaction(result)
    }

    fn finish_run_transaction(&mut self, result: Result<AgentResult, AgentError>) -> Result<AgentResult, AgentError> {
        let Some(mut journal) = self.edit_journal.take() else {
            return result;
        };
        match result {
            Ok(result) => {
                let blockers = self.completion_blockers();
                if !blockers.is_empty() {
                    let rollback_error = journal.rollback().err();
                    let message = format!(
                        "Run stopped with unfinished obligations: {}{}",
                        blockers.join(" "),
                        rollback_error
                            .map(|error| format!(" Rollback also failed: {error}."))
                            .unwrap_or_else(|| " Workspace edits were rolled back.".to_string())
                    );
                    self.output.emit_error(&message);
                    return Err(AgentError::WorkspaceSafety(message));
                }
                if let Err(error) = journal.validate_utf8() {
                    let _ = journal.rollback();
                    let message = format!("Workspace validation failed; edits were rolled back: {error}");
                    self.output.emit_error(&message);
                    return Err(AgentError::WorkspaceSafety(message));
                }
                journal.commit();
                Ok(result)
            }
            Err(error) => {
                match journal.rollback() {
                    Ok(restored) if !restored.is_empty() => {
                        self.output.emit_info(&format!(
                            "Rolled back {} workspace file(s) after the run failed.",
                            restored.len()
                        ));
                    }
                    Ok(_) => {}
                    Err(rollback_error) => {
                        self.output
                            .emit_error(&format!("Failed to roll back workspace edits: {rollback_error}"));
                    }
                }
                Err(error)
            }
        }
    }

    async fn run_inner_transaction(
        &mut self,
        content_blocks: Vec<ContentBlock>,
        msg_id: &str,
    ) -> Result<AgentResult, AgentError> {
        self.msg_id = msg_id.to_string();
        self.active_tools.clear();
        self.current_turn_id = Some(
            self.pending_turn_id
                .take()
                .unwrap_or_else(|| Uuid::now_v7().to_string()),
        );
        self.recover_pending_tool_round()?;
        self.sync_context_memory()?;
        self.output.emit_stream_start(msg_id);

        let user_tokens = estimate_content_tokens(&content_blocks);
        self.push_history(Role::User, content_blocks);
        self.record_local_context_addition(user_tokens);

        let turn_id = self.current_turn_id.clone().unwrap_or_default();
        let reserve = usize::from(self.max_turns_per_run.is_some());
        let mut state = RunState::new(
            Uuid::now_v7().to_string(),
            turn_id,
            RunBudget {
                max_model_requests: self.max_turns_per_run,
                finalization_reserve: reserve,
                max_consecutive_failed_rounds: self.max_tool_call_failure_turns,
                max_consecutive_malformed_rounds: self.max_tool_call_malformed_turns,
                stall_after_rounds: 2,
                input_token_budget: available_input_budget(&self.compact_config).min(usize::MAX as u64) as usize,
            },
        );
        self.run_state = Some(state.clone());
        self.save_session();

        let mut convergence_next = false;
        let mut completion_guard_reminded = false;
        'run: loop {
            if state.begin_model_request(ModelRequestKind::Normal).is_err() {
                return self.stop_run(&mut state, TerminationReason::MaxTurns);
            }
            self.run_state = Some(state.clone());
            // Persist the fact that a model request was counted before making
            // the potentially expensive provider call.
            self.save_session();

            let turn_kind = if std::mem::take(&mut convergence_next) {
                TurnKind::Convergence
            } else {
                TurnKind::Normal
            };
            let outcome = match self.run_turn(turn_kind).await {
                Ok(outcome) => outcome,
                Err(error) => {
                    let _ = state.terminate(TerminationReason::ProviderFailure);
                    self.run_state = Some(state);
                    self.save_session();
                    return Err(error);
                }
            };
            let outcome = if turn_kind.disable_tools() && !outcome.tool_calls.is_empty() {
                warn!(
                    target: "bbrs_agent",
                    tool_call_count = outcome.tool_calls.len(),
                    "discarding tool calls emitted while tools were disabled"
                );
                let mut sanitized = outcome;
                sanitized.tool_calls.clear();
                sanitized.stop_reason = StopReason::EndTurn;
                sanitized
            } else {
                outcome
            };
            let tool_calls = match TurnOutcome::from_stream(outcome) {
                TurnOutcome::ToolRound(outcome) => {
                    self.emit_deferred_output(&outcome);
                    let tool_calls = outcome.tool_calls.clone();
                    let assistant_content = build_assistant_content(&outcome);
                    self.push_history(Role::Assistant, assistant_content);
                    tool_calls
                }
                TurnOutcome::Final(outcome) => {
                    let blockers = self.completion_blockers();
                    if !blockers.is_empty() && !completion_guard_reminded {
                        completion_guard_reminded = true;
                        state
                            .retry_after_rejected_final()
                            .map_err(|error| AgentError::InvalidRunState(error.to_string()))?;
                        self.run_state = Some(state.clone());
                        let guard = format!(
                            "[Completion guard: do not finalize yet. {} Continue the active work now. \
                             Do not ask the user to confirm a task that is already in progress. If an item \
                             is genuinely blocked, mark it blocked with a concrete reason before answering.]",
                            blockers.join(" ")
                        );
                        self.record_local_context_addition(estimate_text_tokens(&guard));
                        self.push_runtime_control(crate::execution::RuntimeControlKind::CompletionGuard, guard);
                        self.save_session();
                        continue 'run;
                    }
                    let assistant_content = build_assistant_content(&outcome);
                    self.push_history(Role::Assistant, assistant_content);
                    state
                        .complete()
                        .map_err(|error| AgentError::InvalidRunState(error.to_string()))?;
                    self.run_state = Some(state.clone());
                    self.save_session();
                    self.emit_deferred_output(&outcome);
                    return Ok(AgentResult {
                        text: outcome.assistant_text,
                        stop_reason: outcome.stop_reason,
                        usage: self.total_usage.clone(),
                        turns: state.model_turns,
                    });
                }
                TurnOutcome::EmptyFinal(outcome) => {
                    warn!(
                        target: "bbrs_agent",
                        stop_reason = ?outcome.stop_reason,
                        assistant_text_bytes = outcome.assistant_text.len(),
                        thinking_text_bytes = outcome.thinking_text.len(),
                        tool_call_count = outcome.tool_calls.len(),
                        retried = false,
                        "provider turn produced no valid final answer"
                    );
                    let retry_allowed = state
                        .retry_after_empty_final()
                        .map_err(|error| AgentError::InvalidRunState(error.to_string()))?;
                    if !retry_allowed {
                        return self.stop_run(&mut state, TerminationReason::EmptyFinal);
                    }
                    self.run_state = Some(state.clone());
                    self.record_local_context_addition(estimate_text_tokens(EMPTY_FINAL_RETRY_PROMPT));
                    self.push_runtime_control(
                        crate::execution::RuntimeControlKind::EmptyFinalRetry,
                        EMPTY_FINAL_RETRY_PROMPT.to_string(),
                    );
                    self.save_session();
                    continue;
                }
                TurnOutcome::Truncated(outcome) => {
                    self.emit_deferred_output(&outcome);
                    let assistant_content = build_assistant_content(&outcome);
                    self.push_history(Role::Assistant, assistant_content);
                    if state.request_finalization().is_err() {
                        return self.stop_run(&mut state, TerminationReason::MaxTokens);
                    }
                    self.run_state = Some(state.clone());
                    self.save_session();
                    let finalized = self
                        .finalize_once(
                            FinalizationReason::MaxTokens,
                            outcome.assistant_text,
                            state.model_turns,
                            StopReason::MaxTokens,
                        )
                        .await;
                    let _ = state.terminate(TerminationReason::MaxTokens);
                    self.run_state = Some(state);
                    self.save_session();
                    return finalized;
                }
            };

            let call_records = tool_calls
                .iter()
                .filter_map(|call| {
                    let ContentBlock::ToolUse { id, name, input, .. } = call else {
                        return None;
                    };
                    Some(ToolCallRecord::new(id.clone(), name.clone(), input.clone()))
                })
                .collect::<Vec<_>>();
            if state.begin_tool_round(call_records).is_err() {
                return self.stop_run(&mut state, TerminationReason::MaxTurns);
            }
            self.run_state = Some(state.clone());
            // Write-ahead checkpoint: persistence precedes every tool side
            // effect. A resumed session therefore cannot confuse "started"
            // with "safe to execute again".
            self.save_session();

            let restricted_read_versions = state.restricted_read_versions();
            let ToolRoundOutput {
                tool_results,
                tool_modifiers,
                follow_up_blocks,
                artifact_contents,
                all_tool_calls_malformed,
                runtime_blocked_reads,
            } = self.execute_tool_round(&tool_calls, &restricted_read_versions).await?;

            self.apply_context_modifiers(&tool_modifiers);

            self.emit_tool_results(&tool_calls, &tool_results);
            self.record_tool_context_estimate(&tool_results, &follow_up_blocks);

            self.push_history_with_artifacts(Role::User, tool_results, &artifact_contents);
            if !follow_up_blocks.is_empty() {
                self.push_history(Role::User, follow_up_blocks);
            }
            let visible_messages = self.messages.clone();
            let result_records = self.structured_tool_results(
                &tool_calls,
                &visible_messages,
                &artifact_contents,
                all_tool_calls_malformed,
            );
            let retrieval_artifacts: BTreeSet<String> = result_records
                .iter()
                .filter(|result| result.observation.is_some())
                .filter_map(|result| result.artifact.as_ref().map(|artifact| artifact.id.clone()))
                .collect();
            let transition = state
                .commit_tool_round(result_records)
                .map_err(|error| AgentError::InvalidRunState(error.to_string()))?;
            for result in state.completed_results.iter().rev().take(tool_calls.len()) {
                if let Some(artifact) = &result.artifact {
                    if result.semantics == bbrs_types::tool::ToolResultSemantics::NoChange
                        && !retrieval_artifacts.contains(&artifact.id)
                    {
                        self.context_policy.refresh_artifacts.insert(artifact.id.clone());
                    } else {
                        self.context_policy.refresh_artifacts.remove(&artifact.id);
                    }
                }
            }
            if let crate::execution::RoundTransition::Continue {
                stall_notice: Some(notice),
            } = &transition
            {
                let steer = stall_guidance(notice);
                self.record_local_context_addition(estimate_text_tokens(&steer));
                let kind = match notice.level {
                    1 => crate::execution::RuntimeControlKind::StallSteer,
                    2 => crate::execution::RuntimeControlKind::StallRestrict,
                    _ => crate::execution::RuntimeControlKind::StallConverge,
                };
                self.push_runtime_control(kind, steer);
                convergence_next = notice.level >= 3;
            }
            if matches!(transition, crate::execution::RoundTransition::Continue { .. })
                && state.budget.max_consecutive_failed_rounds > 2
                && state.retries.consecutive_failed_rounds == 2
            {
                let guidance = format!(
                    "[Tool recovery required: the same tool call has failed 2/{} times. Do not repeat it unchanged. \
                     Inspect the latest error, change arguments or strategy, use another tool, or explain the blocker \
                     in the final answer.]",
                    state.budget.max_consecutive_failed_rounds
                );
                self.record_local_context_addition(estimate_text_tokens(&guidance));
                self.push_runtime_control(crate::execution::RuntimeControlKind::ToolRecovery, guidance);
            }
            if !runtime_blocked_reads.is_empty() && !convergence_next {
                let paths = runtime_blocked_reads.join(", ");
                let steer = format!(
                    "[Runtime convergence: attempted to continue reading saturated target(s): {paths}. \
                     Tool use is disabled for the next response. Report confirmed findings, unresolved items, \
                     and the next concrete action.]"
                );
                self.record_local_context_addition(estimate_text_tokens(&steer));
                self.push_runtime_control(crate::execution::RuntimeControlKind::StallConverge, steer);
                convergence_next = true;
            }

            self.run_state = Some(state.clone());
            self.save_session();

            match transition {
                crate::execution::RoundTransition::Continue { .. } => {
                    let remaining = self
                        .max_turns_per_run
                        .map(|limit| limit.saturating_sub(state.model_turns));
                    if remaining.is_some_and(|remaining| remaining <= reserve) {
                        return self.stop_run(&mut state, TerminationReason::MaxTurns);
                    }
                }
                crate::execution::RoundTransition::Stop { termination } => {
                    if termination.reason == TerminationReason::RepeatedMalformedToolCall {
                        let _ = state.terminate(termination.reason.clone());
                        self.run_state = Some(state.clone());
                        self.save_session();
                        return Err(AgentError::ToolCallMalformed {
                            count: state.retries.consecutive_malformed_rounds,
                            limit: self.max_tool_call_malformed_turns,
                        });
                    }
                    if termination.reason == TerminationReason::RepeatedToolFailure {
                        let turns = state.model_turns;
                        return self
                            .finalize_once(
                                FinalizationReason::ToolFailure,
                                String::new(),
                                turns,
                                StopReason::EndTurn,
                            )
                            .await;
                    }
                    return self.stop_run(&mut state, termination.reason);
                }
            }
        }
    }

    /// Build the next provider request, applying plan-mode tool/system filtering
    /// and recording the prompt state for cache diagnostics.
    fn request_runtime_context(&self) -> String {
        let mut sections = Vec::new();
        if !self.runtime_context.is_empty() {
            sections.push(self.runtime_context.clone());
        }
        let todo_context = self.todo_list.render_context();
        if !todo_context.is_empty() {
            sections.push(todo_context);
        }
        if self.verification_pending {
            sections.push(
                "# Pending verification\nWorkspace files changed after the last successful check. \
                 Run a relevant test, build, lint, or typecheck with ExecCommand verify=true before \
                 claiming completion."
                    .to_string(),
            );
        }
        sections.join("\n\n")
    }

    fn build_request(&mut self, kind: TurnKind) -> LlmRequest {
        let image_input = self.compat.image_input();
        let tools = self.tool_definitions_for_turn(kind);

        // The context baseline stays stable inside an epoch. Mid-epoch changes
        // are appended once as context-origin messages instead of rebuilding
        // this system prompt and invalidating the prompt cache.
        let mut system_sections = vec![self.system_prompt.clone()];
        if !self.context_baseline.is_empty() {
            system_sections.push(self.context_baseline.clone());
        }
        if self.plan_state.is_active {
            system_sections.push(plan_mode_instructions().to_string());
        }
        let system = system_sections.join("\n\n");

        let mut messages = self.project_context(&system, &tools);
        let runtime_context = self.request_runtime_context();
        if !runtime_context.is_empty() {
            let mut environment = Message::now(Role::User, vec![ContentBlock::Text { text: runtime_context }])
                .with_origin(MessageOrigin::Context);
            environment.turn_id = self.current_turn_id.clone();
            // Keep mandatory context and the original task first, then place
            // environment facts at a fixed position inside the first turn.
            // Appending them to every request would move the message after
            // later conversation turns and break prefix caching.
            let insert_at = messages
                .iter()
                .position(|message| message.role == Role::User && message.origin != MessageOrigin::Context)
                .map_or(messages.len(), |index| index.saturating_add(1));
            messages.insert(insert_at, environment);
        }
        if let Some(prompt) = kind.control_prompt() {
            messages.push(
                Message::now(
                    Role::User,
                    vec![ContentBlock::Text {
                        text: prompt.to_string(),
                    }],
                )
                .with_origin(MessageOrigin::RuntimeControl),
            );
        }
        project_image_input(&mut messages, image_input, &self.model);
        self.cache_detector
            .record_request_with_messages(&system, &tools, &messages);

        LlmRequest {
            model: self.model.clone(),
            system,
            messages,
            tools,
            max_tokens: self.max_tokens,
            thinking: self.thinking.clone(),
            reasoning_effort: self.reasoning_effort.clone(),
        }
    }

    fn tool_definitions_for_turn(&self, kind: TurnKind) -> Vec<ToolDef> {
        if kind.disable_tools() {
            Vec::new()
        } else {
            let exposure = self.tool_exposure();
            let mut definitions = self
                .tools
                .to_tool_defs_filtered(|tool| exposure.advertised.contains(tool.name()));
            for definition in &mut definitions {
                definition.deferred = false;
            }
            definitions
        }
    }

    /// Classify, execute and re-merge one model turn's tool calls.
    ///
    /// Malformed calls get synthetic error results; the rest are executed via
    /// the approval (JSON stream) or interactive (terminal) path. Results and
    /// skill modifiers are interleaved back into the original call order.
    ///
    /// A `Quit` from tool execution is surfaced as `AgentError::UserAborted`
    /// after saving the session.
    async fn execute_tool_round(
        &mut self,
        tool_calls: &[ContentBlock],
        restricted_read_versions: &std::collections::BTreeMap<String, String>,
    ) -> Result<ToolRoundOutput, AgentError> {
        let tool_call_malformed_reasons: Vec<_> = tool_calls
            .iter()
            .map(|call| {
                let ContentBlock::ToolUse { id, name, .. } = call else {
                    return None;
                };
                tool_call_malformed_reason(id, name)
            })
            .collect();
        let all_tool_calls_malformed =
            !tool_calls.is_empty() && tool_call_malformed_reasons.iter().all(Option::is_some);
        let exposure = self.tool_exposure();
        let policy_denied_tool_names: Vec<_> = tool_calls
            .iter()
            .zip(&tool_call_malformed_reasons)
            .map(|(call, malformed_reason)| {
                if malformed_reason.is_some() {
                    return None;
                }
                let ContentBlock::ToolUse { name, .. } = call else {
                    return None;
                };
                (!exposure.advertised.contains(name)).then(|| name.clone())
            })
            .collect();
        let runtime_block_reasons: Vec<_> = tool_calls
            .iter()
            .map(|call| {
                let ContentBlock::ToolUse { name, input, .. } = call else {
                    return None;
                };
                if name != "Read" {
                    return None;
                }
                let path = input.get("file_path").and_then(serde_json::Value::as_str)?;
                let blocked_version = restricted_read_versions.get(path)?;
                if current_file_version(path).as_deref() != Some(blocked_version.as_str()) {
                    return None;
                }
                Some(format!(
                    "Read blocked: `{path}` is saturated after repeated low-yield reads at its current version. \
                     Choose another target, use available evidence, or summarize confirmed findings and gaps."
                ))
            })
            .collect();
        let runtime_blocked_reads: Vec<_> = tool_calls
            .iter()
            .zip(&runtime_block_reasons)
            .filter_map(|(call, reason)| {
                reason.as_ref()?;
                let ContentBlock::ToolUse { input, .. } = call else {
                    return None;
                };
                input
                    .get("file_path")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        let combined_denied_tool_names: Vec<_> = tool_calls
            .iter()
            .zip(&policy_denied_tool_names)
            .zip(&runtime_block_reasons)
            .map(|((call, policy_denied), runtime_blocked)| {
                if policy_denied.is_some() {
                    return policy_denied.clone();
                }
                let ContentBlock::ToolUse { name, .. } = call else {
                    return None;
                };
                runtime_blocked.as_ref().map(|_| name.clone())
            })
            .collect();
        let executable_tool_calls: Vec<_> = tool_calls
            .iter()
            .zip(&tool_call_malformed_reasons)
            .zip(&combined_denied_tool_names)
            .filter(|((_, malformed_reason), denied_name)| malformed_reason.is_none() && denied_name.is_none())
            .map(|((call, _), _)| call.clone())
            .collect();
        self.capture_edit_targets(&executable_tool_calls)?;

        let (executable_results, executable_modifiers, follow_up_blocks, artifact_contents) =
            if executable_tool_calls.is_empty() {
                (Vec::new(), Vec::new(), Vec::new(), BTreeMap::new())
            } else if let Some(ref approval_mgr) = self.approval_manager {
                // JSON stream mode: use protocol-based approval
                let writer = self
                    .protocol_writer
                    .as_ref()
                    .expect("protocol writer required for approval");
                let auto_approve = self.confirmer.lock().unwrap().is_auto_approve();
                match execute_tool_calls_with_approval(
                    &self.tools,
                    &executable_tool_calls,
                    approval_mgr,
                    writer,
                    &self.msg_id,
                    auto_approve,
                    &self.allow_list,
                    self.hooks.as_mut(),
                    self.compact_level,
                    self.toon_enabled,
                    None,
                )
                .await
                {
                    Ok(o) => (o.results, o.modifiers, o.follow_up_blocks, o.artifact_contents),
                    Err(ExecutionControl::Quit) => {
                        self.save_session();
                        return Err(AgentError::UserAborted);
                    }
                }
            } else {
                // Terminal mode: use interactive confirmation
                let output = Arc::clone(&self.output);
                let update_emitter: ToolUpdateEmitter = Arc::new(move |call_id, tool_name, text| {
                    output.emit_tool_update(call_id, tool_name, text);
                });
                match execute_tool_calls_with_updates(
                    &self.tools,
                    &executable_tool_calls,
                    &self.confirmer,
                    self.hooks.as_mut(),
                    self.compact_level,
                    self.toon_enabled,
                    Some(&update_emitter),
                    None,
                )
                .await
                {
                    Ok(o) => (o.results, o.modifiers, o.follow_up_blocks, o.artifact_contents),
                    Err(ExecutionControl::Quit) => {
                        self.save_session();
                        return Err(AgentError::UserAborted);
                    }
                }
            };

        let (mut tool_results, tool_modifiers) = merge_tool_results(
            tool_calls,
            &tool_call_malformed_reasons,
            &combined_denied_tool_names,
            executable_results,
            executable_modifiers,
        );
        for (result, reason) in tool_results.iter_mut().zip(runtime_block_reasons) {
            if let (Some(reason), ContentBlock::ToolResult { content, is_error, .. }) = (reason, result) {
                *content = reason;
                *is_error = true;
            }
        }
        self.observe_tool_runtime(tool_calls, &tool_results);

        Ok(ToolRoundOutput {
            tool_results,
            tool_modifiers,
            follow_up_blocks,
            artifact_contents,
            all_tool_calls_malformed,
            runtime_blocked_reads,
        })
    }

    fn capture_edit_targets(&mut self, calls: &[ContentBlock]) -> Result<(), AgentError> {
        for call in calls {
            let ContentBlock::ToolUse { name, input, .. } = call else {
                continue;
            };
            if !matches!(name.as_str(), "Edit" | "Write") {
                continue;
            }
            let Some(path) = input.get("file_path").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let journal = self
                .edit_journal
                .as_mut()
                .ok_or_else(|| AgentError::WorkspaceSafety("workspace edit journal is not active".to_string()))?;
            journal.capture(Path::new(path)).map_err(|error| {
                AgentError::WorkspaceSafety(format!("failed to snapshot '{path}' before {name}: {error}"))
            })?;
        }
        Ok(())
    }

    /// Emit each tool result to the output sink, resolving the tool name from
    /// the originating `tool_calls` for display and logging.
    fn emit_tool_results(&self, tool_calls: &[ContentBlock], tool_results: &[ContentBlock]) {
        for result in tool_results {
            if let ContentBlock::ToolResult {
                tool_use_id,
                content,
                is_error,
            } = result
            {
                let tool_name = tool_calls
                    .iter()
                    .find_map(|c| {
                        if let ContentBlock::ToolUse { id, name, .. } = c
                            && id == tool_use_id
                        {
                            return Some(name.as_str());
                        }
                        None
                    })
                    .unwrap_or("unknown");
                let status = if *is_error { "error" } else { "completed" };
                if tool_use_id.trim().is_empty() {
                    error!(
                        target: "bbrs_agent",
                        tool = %tool_name,
                        status,
                        "tool result has empty tool_use_id"
                    );
                } else {
                    debug!(
                        target: "bbrs_agent",
                        tool_use_id = %tool_use_id,
                        tool = %tool_name,
                        status,
                        "tool result emitted"
                    );
                }
                self.output.emit_tool_result(tool_use_id, tool_name, *is_error, content);
            }
        }
    }

    fn observe_tool_runtime(&mut self, tool_calls: &[ContentBlock], tool_results: &[ContentBlock]) {
        for call in tool_calls {
            let ContentBlock::ToolUse { id, name, input, .. } = call else {
                continue;
            };
            let Some((content, is_error)) = tool_results.iter().find_map(|result| {
                if let ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } = result
                    && tool_use_id == id
                {
                    Some((content.as_str(), *is_error))
                } else {
                    None
                }
            }) else {
                continue;
            };
            match name.as_str() {
                "TodoWrite" if !is_error => {
                    if let Ok(list) = TodoList::parse_input(input) {
                        let has_blocked = list.items().iter().any(|item| item.status == TodoStatus::Blocked);
                        if has_blocked && !list.has_unfinished() {
                            // A closed plan with an explicit blocker is the
                            // model's auditable path for returning an
                            // unverified result without pretending success.
                            self.verification_pending = false;
                        }
                        self.todo_list = list;
                    }
                }
                "Edit" | "Write" if !is_error => {
                    self.verification_pending = true;
                }
                "ExecCommand"
                    if !is_error
                        && input.get("verify").and_then(serde_json::Value::as_bool) == Some(true)
                        && input.get("background").and_then(serde_json::Value::as_bool) != Some(true) =>
                {
                    self.verification_pending = false;
                }
                "ToolSearch" => {
                    if let Ok(matches) = serde_json::from_str::<Vec<serde_json::Value>>(content) {
                        self.active_tools.extend(matches.into_iter().filter_map(|entry| {
                            entry
                                .get("name")
                                .and_then(serde_json::Value::as_str)
                                .map(str::to_string)
                        }));
                    }
                }
                "ExecCommand" if !is_error && content.contains("Command started in the background") => {
                    if let Some(job_id) = content
                        .lines()
                        .find_map(|line| line.strip_prefix("JOB ID: "))
                        .map(str::trim)
                        .filter(|job_id| !job_id.is_empty())
                    {
                        self.background_jobs.insert(job_id.to_string());
                    }
                }
                "ExecStop" => {
                    if let Some(job_id) = input.get("job_id").and_then(serde_json::Value::as_str) {
                        self.background_jobs.remove(job_id);
                    }
                }
                _ => {}
            }
        }
    }

    async fn run_turn(&mut self, kind: TurnKind) -> Result<StreamOutcome, AgentError> {
        let span = info_span!(
            target: "bbrs_agent",
            "llm_generation",
            generation_phase = kind.diagnostic_phase(),
            tools_disabled = kind.disable_tools(),
        );
        async {
            // Run multi-level compaction before each API call.
            // On the first model turn context_tokens is 0 so neither
            // autocompact nor emergency will fire.
            self.run_compaction().await?;
            let request = self.build_request(kind);
            let mut rx = self.provider.stream(&request).await?;
            let outcome = self.consume_stream(&mut rx, kind.disable_tools()).await?;
            let has_provider_usage = self.record_turn_usage(&outcome.usage);
            if has_provider_usage {
                let usage = self.total_usage.clone();
                self.output.emit_usage(&self.msg_id, &usage);
            } else {
                let assistant_content = build_assistant_content(&outcome);
                self.record_local_context_addition(estimate_content_tokens(&assistant_content));
            }
            Ok(outcome)
        }
        .instrument(span)
        .await
    }

    async fn finalize_once(
        &mut self,
        reason: FinalizationReason,
        prefix_text: String,
        counted_turns: usize,
        fallback_stop_reason: StopReason,
    ) -> Result<AgentResult, AgentError> {
        let outcome = self.run_turn(TurnKind::Finalization(reason)).await?;
        let combined_text = format!("{}{}", prefix_text, outcome.assistant_text);
        let is_success = outcome.tool_calls.is_empty()
            && outcome.stop_reason == StopReason::EndTurn
            && !outcome.assistant_text.trim().is_empty();

        if is_success {
            self.emit_deferred_output(&outcome);
            let assistant_content = build_assistant_content(&outcome);
            self.push_history(Role::Assistant, assistant_content);
            self.save_session();
            return Ok(AgentResult {
                text: combined_text,
                stop_reason: StopReason::EndTurn,
                usage: self.total_usage.clone(),
                turns: counted_turns,
            });
        }

        warn!(
            target: "bbrs_agent",
            finalization_reason = ?reason,
            stop_reason = ?outcome.stop_reason,
            assistant_text_bytes = outcome.assistant_text.len(),
            thinking_text_bytes = outcome.thinking_text.len(),
            tool_call_count = outcome.tool_calls.len(),
            "provider finalization did not produce a valid final answer"
        );
        let fallback = reason.fallback_prompt();
        self.output.emit_error(fallback);
        let fallback_text = if combined_text.trim().is_empty() {
            fallback.to_string()
        } else {
            combined_text
        };

        self.push_history(
            Role::Assistant,
            vec![ContentBlock::Text {
                text: fallback_text.clone(),
            }],
        );
        self.save_session();
        Ok(AgentResult {
            text: fallback_text,
            stop_reason: fallback_stop_reason,
            usage: self.total_usage.clone(),
            turns: counted_turns,
        })
    }

    /// Drain one provider stream into a [`StreamOutcome`].
    ///
    /// Emits events as they arrive unless the completion gate must inspect the
    /// turn before any final text becomes user-visible. Returns early on
    /// `LlmEvent::Error`.
    async fn consume_stream(
        &self,
        rx: &mut Receiver<LlmEvent>,
        defer_output: bool,
    ) -> Result<StreamOutcome, AgentError> {
        let mut assistant_text = String::new();
        let mut deferred_text = Vec::new();
        let mut thinking_text = String::new();
        let mut thinking_signature: Option<String> = None;
        let mut provider_items: Vec<ContentBlock> = Vec::new();
        let mut tool_calls: Vec<ContentBlock> = Vec::new();
        let mut stop_reason = StopReason::EndTurn;
        let mut usage = TokenUsage::default();

        while let Some(event) = rx.recv().await {
            match event {
                LlmEvent::TextDelta(text) => {
                    if defer_output {
                        deferred_text.push(text.clone());
                    } else {
                        self.output.emit_text_delta(&text, &self.msg_id);
                    }
                    assistant_text.push_str(&text);
                }
                LlmEvent::ToolUse { id, name, input, extra } => {
                    if id.trim().is_empty() {
                        error!(
                            target: "bbrs_agent",
                            tool = %name,
                            "provider emitted tool call with empty tool_use_id"
                        );
                    } else {
                        debug!(
                            target: "bbrs_agent",
                            tool_use_id = %id,
                            tool = %name,
                            "provider tool call received"
                        );
                    }
                    let input_str = to_string(&input).unwrap_or_default();
                    if !defer_output {
                        self.output.emit_tool_call(&id, &name, &input_str);
                    }
                    tool_calls.push(ContentBlock::ToolUse { id, name, input, extra });
                }
                LlmEvent::ThinkingDelta(text) => {
                    self.output.emit_thinking(&text, &self.msg_id);
                    thinking_text.push_str(&text);
                }
                LlmEvent::ThinkingSignature(signature) => {
                    thinking_signature = Some(signature);
                }
                LlmEvent::ProviderItem { provider, item } => {
                    provider_items.push(ContentBlock::ProviderItem { provider, item });
                }
                LlmEvent::Done {
                    stop_reason: sr,
                    usage: u,
                } => {
                    stop_reason = sr;
                    usage = u;
                }
                LlmEvent::Error(e) => {
                    return Err(AgentError::ApiError(e));
                }
            }
        }

        Ok(StreamOutcome {
            assistant_text,
            thinking_text,
            thinking_signature,
            provider_items,
            tool_calls,
            stop_reason,
            usage,
            output_deferred: defer_output,
            deferred_text,
        })
    }

    fn emit_deferred_output(&self, outcome: &StreamOutcome) {
        if !outcome.output_deferred {
            return;
        }
        for text in &outcome.deferred_text {
            self.output.emit_text_delta(text, &self.msg_id);
        }
        for call in &outcome.tool_calls {
            if let ContentBlock::ToolUse { id, name, input, .. } = call {
                self.output
                    .emit_tool_call(id, name, &to_string(input).unwrap_or_default());
            }
        }
    }

    /// Fold one turn's token usage into the running totals and replace the
    /// best-known context size with the provider's exact turn total.
    fn record_turn_usage(&mut self, turn_usage: &TokenUsage) -> bool {
        self.total_usage.input_tokens += turn_usage.input_tokens;
        self.total_usage.output_tokens += turn_usage.output_tokens;
        self.total_usage.cache_creation_tokens += turn_usage.cache_creation_tokens;
        self.total_usage.cache_read_tokens += turn_usage.cache_read_tokens;

        let context_usage = turn_usage.input_tokens.saturating_add(turn_usage.output_tokens);
        if context_usage == 0 {
            debug!(target: "bbrs_agent", "provider omitted turn usage; retaining local context projection");
            return false;
        }

        self.context_state.replace_with_provider_usage(context_usage);
        self.sync_compact_watermark();

        // Cache break detection
        let cache_stats = CacheStats {
            input_tokens: turn_usage.input_tokens,
            cache_read_tokens: turn_usage.cache_read_tokens,
            cache_creation_tokens: turn_usage.cache_creation_tokens,
        };
        if let Some(diagnostic) = self.cache_detector.check_response(cache_stats) {
            match &diagnostic {
                CacheDiagnostic::FullMiss { cause } => {
                    self.output.emit_info(&format!("Cache full miss: {cause:?}"));
                }
                CacheDiagnostic::PartialMiss { hit_rate, cause } => {
                    if self.compact_config.cache_diagnostics {
                        self.output
                            .emit_info(&format!("Cache: {:.0}% hit rate (cause: {cause:?})", hit_rate * 100.0));
                    }
                }
                CacheDiagnostic::Healthy { hit_rate } => {
                    if self.compact_config.cache_diagnostics {
                        self.output
                            .emit_info(&format!("Cache: {:.0}% hit rate", hit_rate * 100.0));
                    }
                }
            }
        }
        true
    }

    /// Add content produced after the provider usage snapshot. Every final
    /// tool result is estimated once; tool-emitted images are counted because
    /// they are also sent in the next provider request.
    fn record_tool_context_estimate(&mut self, tool_results: &[ContentBlock], tool_images: &[ContentBlock]) {
        let tool_result_tokens = tool_results.iter().fold(0_u64, |total, result| {
            total.saturating_add(estimate_tokens_from_tool_result(result))
        });
        let tool_image_tokens = tool_images.iter().fold(0_u64, |total, image| {
            total.saturating_add(estimate_tokens_from_tool_image(image))
        });
        let added_tokens = tool_result_tokens.saturating_add(tool_image_tokens);

        self.record_local_context_addition(added_tokens);
        debug!(
            target: "bbrs_agent",
            tool_result_tokens,
            tool_image_tokens,
            context_tokens = self.compact_state.last_input_tokens,
            "tool results added to context token estimate"
        );
    }

    fn record_local_context_addition(&mut self, tokens: u64) {
        self.context_state.add_local_estimate(tokens);
        self.sync_compact_watermark();
    }

    fn sync_compact_watermark(&mut self) {
        self.compact_state.last_input_tokens = self.context_state.context_usage;
    }

    fn refresh_local_context_estimate(&mut self) {
        let tools = self.tool_definitions_for_turn(TurnKind::Normal);
        let dynamic_system_tokens = self.dynamic_system_tokens();
        let context_usage = self
            .prompt_usage
            .total_tokens()
            .saturating_add(dynamic_system_tokens)
            .saturating_add(estimate_tool_definitions_tokens(&tools))
            .saturating_add(estimate_messages_tokens(&self.messages));
        self.context_state.replace_with_local_estimate(context_usage);
        self.sync_compact_watermark();
    }

    fn dynamic_system_tokens(&self) -> u64 {
        if self.plan_state.is_active {
            estimate_text_tokens(plan_mode_instructions())
        } else {
            0
        }
    }

    /// Run the multi-level compaction pipeline before each API call.
    ///
    /// Execution order: autocompact → microcompact fallback → emergency check.
    /// When an LLM summary is due, it must see the original tool results:
    /// clearing those results first makes the facts unavailable to the
    /// summarizer and forces the agent to rediscover them after compaction.
    /// Microcompaction remains as a no-LLM fallback when autocompact is not
    /// due, fails, or is disabled by its circuit breaker.
    async fn run_compaction(&mut self) -> Result<(), AgentError> {
        // 1. Autocompact (LLM summarization). This runs before destructive
        // tool-result clearing so the summary can preserve observed facts.
        let mut compacted = false;
        let pressure_tokens = self.compact_state.last_input_tokens;
        let should_compact = should_autocompact(self.compact_state.last_input_tokens, &self.compact_config);
        if should_compact {
            info!(target: "bbrs_agent", context_tokens = self.compact_state.last_input_tokens, "context compaction triggered");
        }
        if should_compact && !self.compact_state.is_circuit_broken(&self.compact_config) {
            let provider = Arc::clone(&self.provider);
            let mut compact_messages = self.messages.clone();
            project_image_input(&mut compact_messages, self.compat.image_input(), &self.model);
            match autocompact(
                provider.as_ref(),
                &compact_messages,
                &self.model,
                &self.compact_config,
                &mut self.compact_state,
            )
            .await
            {
                Ok(result) => {
                    self.output.emit_info(&format!(
                        "Autocompact: summarized {} messages ({} tokens → compact)",
                        result.messages_summarized, result.pre_compact_tokens
                    ));
                    self.messages = result.messages;
                    self.context_policy.summary_checkpoint = Some(crate::execution::ContextSummaryCheckpoint {
                        through_record: self.execution_log.len(),
                        messages: self.messages.clone(),
                    });
                    self.invalidate_all_projected_result_caches();
                    self.memory.begin_epoch(self.messages.len() as u64);
                    self.instructions_epoch = None;
                    self.refresh_context_baseline()?;
                    self.ensure_instruction_reminder()?;
                    self.context_state.record_compact();
                    self.refresh_local_context_estimate();
                    self.save_session();
                    compacted = true;
                }
                Err(CompactError::CircuitBroken { .. }) => {
                    // Already tripped; logged at circuit-breaker level
                }
                Err(e) => {
                    self.output.emit_error(&format!("Autocompact failed: {}", e));
                }
            }
        } else if should_compact {
            self.output.emit_info(&format!(
                "Autocompact: skipped (circuit breaker tripped after {} consecutive failures, \
                 context_tokens={})",
                self.compact_state.consecutive_failures, self.compact_state.last_input_tokens
            ));
        } else if !self.compact_config.enabled {
            let threshold = if let Some(pct) = self.compact_config.autocompact_threshold_pct {
                self.compact_config.context_window * pct as usize / 100
            } else {
                self.compact_config
                    .context_window
                    .saturating_sub(self.compact_config.output_reserve)
                    .saturating_sub(self.compact_config.autocompact_buffer)
            };
            if self.compact_state.last_input_tokens as usize >= threshold {
                self.output.emit_info(&format!(
                    "Autocompact: disabled (compact.enabled=false, \
                     context_tokens={}, threshold={})",
                    self.compact_state.last_input_tokens, threshold
                ));
            }
        }

        // Microcompaction is a projection decision, not an edit to execution
        // facts. `project_context` omits old artifact bodies before the API
        // request and invalidates their producer caches at the same boundary.

        // 3. Emergency check (skip if autocompact just succeeded)
        if !compacted && is_at_emergency_limit(pressure_tokens, &self.compact_config) {
            return Err(AgentError::ContextTooLong {
                input_tokens: pressure_tokens,
                limit: self
                    .compact_config
                    .context_window
                    .saturating_sub(self.compact_config.emergency_buffer),
            });
        }

        Ok(())
    }
}

fn project_image_input(messages: &mut [Message], capability: ImageInputCapability, model: &str) {
    for message in messages {
        let mut removed_image = false;
        message.content.retain(|block| {
            let ContentBlock::Image { image_url } = block else {
                return true;
            };

            if !capability.supports_images() {
                removed_image = true;
                return false;
            }
            if let Err(error) = image_url.validate() {
                warn!(
                    target: "bbrs_agent",
                    model,
                    error = %error,
                    "omitting invalid historical image from provider request"
                );
                removed_image = true;
                return false;
            }
            true
        });

        if removed_image {
            let text = match capability {
                ImageInputCapability::Supported => "[Image unavailable: the stored image payload is invalid.]",
                ImageInputCapability::Unsupported => "[Image omitted: the selected model does not support vision.]",
                ImageInputCapability::Unknown => {
                    "[Image omitted: image-input support is unknown for the selected model.]"
                }
            };
            message.content.push(ContentBlock::Text { text: text.to_owned() });
        }
    }
}

impl AgentEngine {
    /// Initialize a new session for this engine run
    pub fn init_session(&mut self, provider_name: &str, cwd: &str, session_id: Option<&str>) -> AnyhowResult<()> {
        if let Some(mgr) = &self.session_manager {
            let mut session = mgr.create(provider_name, &self.model, cwd, session_id)?;
            session.context_state = self.context_state.clone();
            mgr.save(&session)?;
            info!(target: "bbrs_agent", session_id = %session.id, provider = %provider_name, model = %self.model, "session started");
            self.memory = ContextMemory::open(mgr.context_blob_dir(), ContextMemoryState::default());
            self.instructions_epoch = None;
            self.context_baseline.clear();
            self.current_session = Some(session);
        }
        Ok(())
    }

    /// Default thinking budget when "enabled" is requested without a specific budget.
    const DEFAULT_THINKING_BUDGET: u32 = 10_000;

    /// Apply a runtime config update received from the protocol layer.
    ///
    /// Returns a list of human-readable change descriptions for the Info event.
    /// Empty list means no fields were changed.
    pub fn apply_config_update(
        &mut self,
        model: Option<String>,
        image_input: Option<ImageInputCapability>,
        thinking: Option<String>,
        thinking_budget: Option<u32>,
        effort: Option<String>,
        compaction: Option<String>,
    ) -> Vec<String> {
        let mut changes = Vec::new();
        let model_changed = model.is_some();

        if let Some(new_model) = model {
            let old = replace(&mut self.model, new_model.clone());
            changes.push(format!("model: {old} → {new_model}"));
        }

        if let Some(new_capability) = image_input {
            let old = self.compat.image_input();
            self.compat.image_input = Some(new_capability);
            changes.push(format!("image input: {old:?} → {new_capability:?}"));
        } else if model_changed {
            let old = self.compat.image_input();
            self.compat.image_input = None;
            if old != ImageInputCapability::Unknown {
                changes.push(format!("image input: {old:?} → Unknown"));
            }
        }

        if let Some(thinking_str) = thinking {
            match thinking_str.as_str() {
                "enabled" => {
                    let budget = thinking_budget.unwrap_or(Self::DEFAULT_THINKING_BUDGET);
                    self.thinking = Some(ThinkingConfig::Enabled { budget_tokens: budget });
                    changes.push(format!("thinking: enabled (budget: {budget})"));
                }
                "disabled" => {
                    self.thinking = Some(ThinkingConfig::Disabled);
                    changes.push("thinking: disabled".to_string());
                }
                other => {
                    changes.push(format!("thinking: ignored invalid value \"{other}\""));
                }
            }
        } else if let Some(new_budget) = thinking_budget
            && let Some(ThinkingConfig::Enabled { budget_tokens }) = &mut self.thinking
        {
            *budget_tokens = new_budget;
            changes.push(format!("thinking budget: {new_budget}"));
        }

        if let Some(new_effort) = effort {
            if new_effort.is_empty() {
                self.reasoning_effort = None;
                changes.push("effort: cleared".to_string());
            } else if !self.compat.supports_effort() {
                changes.push("effort: not supported by current provider".to_string());
            } else {
                let levels = self.compat.effort_levels();
                if !levels.is_empty() && !levels.iter().any(|l| l == &new_effort) {
                    changes.push(format!(
                        "effort: invalid level \"{}\" (valid: {})",
                        new_effort,
                        levels.join(", ")
                    ));
                } else {
                    let old = self
                        .reasoning_effort
                        .replace(new_effort.clone())
                        .unwrap_or_else(|| "none".to_string());
                    changes.push(format!("effort: {old} → {new_effort}"));
                }
            }
        }

        if let Some(ref level_str) = compaction {
            match level_str.parse::<CompactLevel>() {
                Ok(new_level) => {
                    let old = self.compact_level.to_string();
                    self.compact_level = new_level;
                    changes.push(format!("compaction: {old} → {new_level}"));
                }
                Err(e) => {
                    changes.push(format!("compaction: invalid ({e})"));
                }
            }
        }

        changes
    }

    /// Handle a slash command. Returns `None` if input is not a recognized command.
    async fn handle_command(&mut self, input: &str) -> Result<Option<AgentResult>, AgentError> {
        let Some(command) = parse_command_input(input) else {
            return Ok(None);
        };
        let Some(result) = self.execute_command(command).await else {
            return Ok(None);
        };

        match result {
            Ok(CommandResult::Continue) => {
                info!(command = command.display_name, "Slash command executed");
                Ok(Some(AgentResult {
                    text: String::new(),
                    stop_reason: StopReason::EndTurn,
                    usage: TokenUsage::default(),
                    turns: 0,
                }))
            }
            Ok(CommandResult::ContextChanged) => {
                self.refresh_local_context_estimate();
                self.save_session();
                info!(
                    command = command.display_name,
                    "Slash command executed and context persisted"
                );
                Ok(Some(AgentResult {
                    text: String::new(),
                    stop_reason: StopReason::EndTurn,
                    usage: TokenUsage::default(),
                    turns: 0,
                }))
            }
            Ok(CommandResult::Exit) => {
                info!(command = command.display_name, "Slash command executed: exit");
                Err(AgentError::UserAborted)
            }
            Err(e) => {
                error!(command = command.display_name, error = %e, "Slash command failed");
                Err(AgentError::ApiError(e.to_string()))
            }
        }
    }

    async fn execute_command(&mut self, command: ParsedSlashCommand<'_>) -> Option<Result<CommandResult, AnyhowError>> {
        let cmd = self.commands.find(command.name)?;
        let context_tools = self.tool_definitions_for_turn(TurnKind::Normal);
        let dynamic_system_tokens = self.dynamic_system_tokens();

        // We need to borrow self mutably for CommandContext while also
        // borrowing self.commands immutably (already done above via find()).
        // Use a raw pointer to break the borrow conflict — safe because
        // the command is not modified during execution.
        let cmd_ptr = cmd as *const dyn SlashCommand;

        let mut ctx = CommandContext {
            messages: &mut self.messages,
            compact_state: &mut self.compact_state,
            compact_config: &self.compact_config,
            provider: Arc::clone(&self.provider),
            model: &self.model,
            output: self.output.as_ref(),
            registry: &self.commands,
            context_state: &mut self.context_state,
            prompt_usage: &self.prompt_usage,
            context_tools: &context_tools,
            dynamic_system_tokens,
        };

        // SAFETY: cmd_ptr points to a command inside self.commands which is only
        // borrowed immutably and not mutated during execute().
        let result = unsafe { &*cmd_ptr }.execute(&mut ctx, command.args).await;
        Some(result)
    }

    /// Return metadata for all registered slash commands.
    pub fn slash_command_list(&self) -> Vec<(String, String)> {
        self.commands
            .all()
            .iter()
            .map(|cmd| (cmd.name().to_string(), cmd.description().to_string()))
            .collect()
    }

    /// Apply context modifiers collected from skill tool executions.
    fn apply_context_modifiers(&mut self, modifiers: &[Option<ContextModifier>]) {
        let mut request_shape_changed = false;
        for modifier in modifiers.iter().flatten() {
            if let Some(ref model) = modifier.model {
                self.model = model.clone();
            }
            if let Some(effort) = modifier.effort {
                self.reasoning_effort = Some(effort_to_string(effort));
            }
            for tool_name in &modifier.allowed_tools {
                if !self.allow_list.contains(tool_name) {
                    self.allow_list.push(tool_name.clone());
                }
                self.confirmer.lock().unwrap().add_to_allow_list(tool_name);
            }

            // Handle plan mode transitions
            if let Some(ref transition) = modifier.plan_mode_transition {
                match transition {
                    PlanModeTransition::Enter => {
                        self.plan_state.pre_plan_allow_list = self.allow_list.clone();
                        self.plan_state.is_active = true;
                        if let Some(ref flag) = self.plan_active_flag {
                            flag.store(true, Ordering::Release);
                        }
                        request_shape_changed = true;
                    }
                    PlanModeTransition::Exit { .. } => {
                        self.plan_state.is_active = false;
                        self.allow_list = self.plan_state.pre_plan_allow_list.clone();
                        if let Some(ref flag) = self.plan_active_flag {
                            flag.store(false, Ordering::Release);
                        }
                        request_shape_changed = true;
                    }
                }
            }
        }
        if request_shape_changed {
            self.refresh_local_context_estimate();
        }
    }

    fn save_session(&mut self) {
        if let (Some(mgr), Some(session)) = (&self.session_manager, &mut self.current_session) {
            session.messages = self.messages.clone();
            session.total_usage = self.total_usage.clone();
            session.context_state = self.context_state.clone();
            session.context_memory = self.memory.state().clone();
            session.execution_log = self.execution_log.clone();
            session.artifacts = self.artifacts.clone();
            session.context_policy = self.context_policy.clone();
            session.run_state = self.run_state.clone();
            session.todo_list = self.todo_list.clone();
            session.verification_pending = self.verification_pending;
            session.updated_at = Utc::now();
            if let Err(e) = mgr.save(session) {
                self.output.emit_error(&format!("Failed to save session: {}", e));
            }
        }
    }

    /// Close a partially recorded turn after the host cancels execution.
    ///
    /// Providers in the Anthropic family require every assistant `tool_use` to
    /// be followed immediately by user `tool_result` blocks. If the host drops
    /// `run()` while tools are executing, the assistant `tool_use` message may
    /// already be in memory without its matching results. Add synthetic error
    /// results so the next request can safely reuse this history.
    pub fn abort_current_turn(&mut self, reason: &str) -> Vec<(String, String)> {
        if let Some(mut journal) = self.edit_journal.take() {
            match journal.rollback() {
                Ok(restored) if !restored.is_empty() => {
                    self.output.emit_info(&format!(
                        "Rolled back {} workspace file(s) after cancellation.",
                        restored.len()
                    ));
                }
                Ok(_) => {}
                Err(error) => {
                    self.output.emit_error(&format!(
                        "Failed to roll back workspace edits after cancellation: {error}"
                    ));
                }
            }
        }
        if let Some(state) = &self.run_state
            && let Some(pending) = state.pending_tool_round()
        {
            let pending = pending
                .calls
                .iter()
                .map(|call| (call.id.clone(), call.name.clone()))
                .collect::<Vec<_>>();
            if let Err(error) = self.recover_pending_tool_round() {
                error!(target: "bbrs_agent", error = %error, "failed to reconcile interrupted tool round");
            }
            return pending;
        }
        let Some(last_message) = self.messages.last() else {
            return Vec::new();
        };
        if last_message.role != Role::Assistant {
            return Vec::new();
        }

        let pending_results: Vec<_> = last_message
            .content
            .iter()
            .filter_map(|block| {
                let ContentBlock::ToolUse { id, name, .. } = block else {
                    return None;
                };
                Some((id.clone(), name.clone()))
            })
            .collect();

        if pending_results.is_empty() {
            return Vec::new();
        }

        let result_blocks: Vec<ContentBlock> = pending_results
            .iter()
            .map(|(tool_use_id, name)| {
                info!(
                    target: "bbrs_agent",
                    tool_use_id = %tool_use_id,
                    tool = %name,
                    "closing pending tool_use after abort"
                );
                self.output.emit_tool_result(tool_use_id, name, true, reason);
                ContentBlock::ToolResult {
                    tool_use_id: tool_use_id.clone(),
                    content: reason.to_string(),
                    is_error: true,
                }
            })
            .collect();

        self.record_tool_context_estimate(&result_blocks, &[]);
        self.push_history(Role::User, result_blocks);
        self.save_session();
        pending_results
    }

    /// Run stop hooks when the agent session ends
    pub async fn run_stop_hooks(&self) {
        if let Some(hook_engine) = &self.hooks {
            let messages = hook_engine.run_stop().await;
            for msg in messages {
                info!(target: "bbrs_agent", hook_message = %msg, "stop hook output");
            }
        }
    }
}

fn stall_guidance(notice: &StallNotice) -> String {
    if notice.path == "workspace" {
        return "No new workspace state or useful observation was produced in the last tool rounds. \
                Use the information already available to make a concrete change, run a materially \
                different verification step, or explain the blocker."
            .to_string();
    }
    let metrics = format!(
        "`{}` is {:.0}% covered; the latest reads were {:.0}% overlap across {} low-yield round(s)",
        notice.path, notice.coverage_percent, notice.recent_overlap_percent, notice.low_yield_rounds
    );
    match notice.level {
        1 => format!(
            "[Runtime convergence: {metrics}. Stop rereading covered ranges. Use current evidence, read only uncovered ranges, or summarize the result and remaining gaps.]"
        ),
        2 => format!(
            "[Runtime convergence: {metrics}. Further reads of this saturated file will be rejected. Choose a new target, use available evidence, or summarize the result and remaining gaps.]"
        ),
        _ => format!(
            "[Runtime convergence: {metrics}. Investigation is closed for this turn. Do not call tools; report confirmed findings, unresolved items, and the next concrete action.]"
        ),
    }
}

fn current_file_version(path: &str) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let mtime_ms = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64;
    Some(format!("{mtime_ms}:{}", metadata.len()))
}

/// Result of running one model turn's tool calls: the per-call results and
/// skill modifiers (aligned 1:1 with the originating `tool_calls`), plus the
/// loop-guard signals derived from this round.
struct ToolRoundOutput {
    tool_results: Vec<ContentBlock>,
    tool_modifiers: Vec<Option<ContextModifier>>,
    follow_up_blocks: Vec<ContentBlock>,
    artifact_contents: BTreeMap<String, String>,
    /// True only when every call was syntactically malformed.
    all_tool_calls_malformed: bool,
    runtime_blocked_reads: Vec<String>,
}

/// Assemble the assistant message content blocks (thinking, text, tool calls)
/// from a completed [`StreamOutcome`], preserving the canonical block order.
fn build_assistant_content(outcome: &StreamOutcome) -> Vec<ContentBlock> {
    let mut content = outcome.provider_items.clone();
    if !outcome.thinking_text.is_empty() || outcome.thinking_signature.is_some() {
        content.push(ContentBlock::Thinking {
            thinking: outcome.thinking_text.clone(),
            signature: outcome.thinking_signature.clone(),
        });
    }
    if !outcome.assistant_text.is_empty() {
        content.push(ContentBlock::Text {
            text: outcome.assistant_text.clone(),
        });
    }
    content.extend(outcome.tool_calls.iter().cloned());
    content
}

#[derive(Debug, Clone, Copy)]
struct ParsedSlashCommand<'a> {
    display_name: &'a str,
    name: &'a str,
    args: &'a str,
}

fn parse_command_input(input: &str) -> Option<ParsedSlashCommand<'_>> {
    let input = input.trim();
    let display_name = input.split_whitespace().next().unwrap_or(input);
    let without_slash = input.strip_prefix('/')?;
    let (name, args) = match without_slash.split_once(|c: char| c.is_whitespace()) {
        Some((name, rest)) => (name, rest.trim()),
        None => (without_slash, ""),
    };

    Some(ParsedSlashCommand {
        display_name,
        name,
        args,
    })
}

#[cfg(test)]
#[path = "engine_test.rs"]
mod engine_test;
