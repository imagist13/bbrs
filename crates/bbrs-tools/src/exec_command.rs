use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_config::shell::resolve_shell;
use bbrs_protocol::events::ToolCategory;
use bbrs_sandbox::bbrs::workspace_builder;
use bbrs_sandbox::{JobStatus, OutputStream, ProcessManager, ProcessManagerConfig, StartOptions};
use bbrs_types::tool::{JsonSchema, ToolResult, ToolResultSemantics};

use crate::managed_process::{render_foreground_result, render_running, render_terminal};
use crate::terminal_output::TerminalOutputFilter;
use crate::{Tool, ToolExecutionOutput, ToolUpdateCallback};

const MAX_RUNTIME_MS: u64 = 600_000;
const STREAM_POLL_INTERVAL: Duration = Duration::from_millis(100);

pub struct ExecCommandTool {
    cwd: PathBuf,
    runtime_env: HashMap<String, String>,
    manager: Arc<ProcessManager>,
}

impl ExecCommandTool {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            runtime_env: HashMap::new(),
            manager: Arc::new(ProcessManager::new(ProcessManagerConfig::default())),
        }
    }

    pub fn new_with_env(cwd: PathBuf, runtime_env: Vec<(String, String)>) -> Self {
        Self {
            cwd,
            runtime_env: runtime_env.into_iter().collect(),
            manager: Arc::new(ProcessManager::new(ProcessManagerConfig::default())),
        }
    }

    pub fn new_with_manager(cwd: PathBuf, runtime_env: Vec<(String, String)>, manager: Arc<ProcessManager>) -> Self {
        Self {
            cwd,
            runtime_env: runtime_env.into_iter().collect(),
            manager,
        }
    }

    async fn execute_command(&self, input: Value, on_update: Option<ToolUpdateCallback>) -> ToolResult {
        let Some(command) = input["cmd"].as_str() else {
            return ToolResult {
                content: "Missing required parameter: cmd".to_string(),
                is_error: true,
            };
        };

        let shell = match resolve_shell(input["shell"].as_str()) {
            Ok(shell) => shell,
            Err(err) => {
                return ToolResult {
                    content: format!("Invalid shell: {}", err),
                    is_error: true,
                };
            }
        };

        tracing::info!(
            cwd = %self.cwd.display(),
            shell_kind = shell.kind.name(),
            shell_path = %shell.path.display(),
            "ExecCommandTool executing"
        );

        let hard_timeout_ms = input["max_runtime_ms"].as_u64().map(|value| value.min(MAX_RUNTIME_MS));
        let background = input["background"].as_bool().unwrap_or(false);
        let wall_time = hard_timeout_ms.map(Duration::from_millis);
        let mut builder = workspace_builder(&self.cwd, wall_time);
        for (key, value) in &self.runtime_env {
            builder = builder.env(key.clone(), value.clone());
        }
        let sandbox = match builder.build() {
            Ok(sandbox) => Arc::new(sandbox),
            Err(error) => {
                return ToolResult {
                    content: format!("Failed to build bbrs OS sandbox: {error}"),
                    is_error: true,
                };
            }
        };

        let program = shell.path.to_string_lossy().to_string();
        let args = shell.derive_exec_args(command, false);
        let job_id = match self.manager.start(
            sandbox,
            &program,
            &args,
            StartOptions {
                hard_timeout: hard_timeout_ms.map(Duration::from_millis),
            },
        ) {
            Ok(job_id) => job_id,
            Err(error) => {
                return ToolResult {
                    content: format!("Failed to execute command in bbrs OS sandbox: {error}"),
                    is_error: true,
                };
            }
        };

        if background {
            return match self.manager.wait(&job_id, Duration::ZERO).await {
                Ok(snapshot) if snapshot.status == JobStatus::Running => render_running(&snapshot),
                Ok(snapshot) => render_terminal(&snapshot),
                Err(error) => ToolResult {
                    content: format!("Failed to observe background command: {error}"),
                    is_error: true,
                },
            };
        }

        let mut cancellation = ForegroundCancellation {
            manager: Arc::clone(&self.manager),
            job_id: Some(job_id.clone()),
        };
        let mut cursor = 0_u64;
        let mut display_filters = [TerminalOutputFilter::new(), TerminalOutputFilter::new()];
        loop {
            let snapshot = match self.manager.output(&job_id, Some(cursor), STREAM_POLL_INTERVAL).await {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    return ToolResult {
                        content: format!("Failed to observe command: {error}"),
                        is_error: true,
                    };
                }
            };
            if let Some(update) = &on_update {
                for chunk in &snapshot.output {
                    let index = match chunk.stream {
                        OutputStream::Stdout => 0,
                        OutputStream::Stderr => 1,
                    };
                    let text = display_filters[index].feed(&chunk.bytes);
                    if !text.is_empty() {
                        update(text.as_str());
                    }
                }
            }
            cursor = cursor.max(snapshot.next_cursor);
            if snapshot.status.is_terminal() {
                cancellation.disarm();
                if let Some(update) = &on_update {
                    for filter in &mut display_filters {
                        let text = filter.finish();
                        if !text.is_empty() {
                            update(text.as_str());
                        }
                    }
                }
                return match self.manager.wait(&job_id, Duration::ZERO).await {
                    Ok(final_snapshot) => render_foreground_result(&final_snapshot),
                    Err(error) => ToolResult {
                        content: format!("Failed to collect command result: {error}"),
                        is_error: true,
                    },
                };
            }
        }
    }
}

struct ForegroundCancellation {
    manager: Arc<ProcessManager>,
    job_id: Option<String>,
}

impl ForegroundCancellation {
    fn disarm(&mut self) {
        self.job_id = None;
    }
}

impl Drop for ForegroundCancellation {
    fn drop(&mut self) {
        if let Some(job_id) = self.job_id.take()
            && let Err(error) = self.manager.stop(&job_id)
        {
            tracing::warn!(
                target: "bbrs_tools::exec_command",
                %job_id,
                %error,
                "failed to cancel foreground sandbox command"
            );
        }
    }
}

#[async_trait]
impl Tool for ExecCommandTool {
    fn name(&self) -> &str {
        "ExecCommand"
    }

    fn description(&self) -> &str {
        "Executes a shell command and returns its output.\n\n\
         IMPORTANT: Do NOT use ExecCommand when a dedicated tool is available:\n\
         - File search: use Glob (not find or ls)\n\
         - Content search: use Grep (not grep or rg)\n\
         - Read files: use Read (not cat, head, or tail)\n\
         - Edit files: use Edit (not sed or awk)\n\
         - Write files: use Write (not echo or cat with heredoc)\n\n\
         # Instructions\n\
         - Use absolute paths to avoid working directory confusion.\n\
         - When issuing multiple independent commands, make parallel tool calls \
         instead of chaining them. Use `&&` only when commands depend on each other.\n\
         - Commands run in the foreground until they exit. While running, output streams \
         to the user but is returned to you only after completion. The user may interrupt \
         the command, which terminates its process tree.\n\
         - Commands are non-interactive: stdin is closed. If a tool asks for interactive \
         input or confirmation, stop it and rerun with a non-interactive flag or pipe input \
         from a file.\n\
         - Set background=true only when the user explicitly wants a persistent background \
         task. It returns a job_id immediately; use ExecOutput and ExecStop for that job. \
         Do not use background mode to wait for an ordinary long-running command.\n\
         - max_runtime_ms is an optional hard process lifetime limit in milliseconds (max 600000). \
         Omit it for normal commands: reaching it terminates the process.\n\
         - Set verify=true only for a test, build, lint, typecheck, or focused check that validates \
         workspace changes. A successful verify command clears the pending verification obligation.\n\
         - Shell syntax must match the resolved shell. In PowerShell use `2>$null` and \
         `$env:NAME`, not `/dev/null` or `$NAME`.\n\n\
         # Git safety\n\
         - Never force push, reset --hard, or use --no-verify unless explicitly asked.\n\
         - Prefer creating new commits over amending existing ones."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "cmd": {
                    "type": "string",
                    "description": "The command to execute"
                },
                "shell": {
                    "type": "string",
                    "description": "Optional shell override: auto, powershell, pwsh, cmd, bash, zsh, sh, or an executable path"
                },
                "max_runtime_ms": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Optional hard process lifetime in milliseconds (max 600000). Omit for normal commands; reaching it terminates the process"
                },
                "background": {
                    "type": "boolean",
                    "description": "Start a persistent background job and return a job_id immediately. Omit for normal foreground commands."
                },
                "verify": {
                    "type": "boolean",
                    "description": "Mark this foreground command as verification for the latest workspace changes."
                }
            },
            "required": ["cmd"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        false
    }

    async fn execute(&self, input: Value) -> ToolResult {
        self.execute_command(input, None).await
    }

    async fn execute_with_update(&self, input: Value, on_update: Option<ToolUpdateCallback>) -> ToolExecutionOutput {
        self.execute_command(input, on_update).await.into()
    }

    fn result_semantics(&self, input: &Value, result: &ToolResult) -> ToolResultSemantics {
        if result.is_error {
            ToolResultSemantics::Failure
        } else if input.get("verify").and_then(Value::as_bool) == Some(true)
            && input.get("background").and_then(Value::as_bool) != Some(true)
        {
            ToolResultSemantics::Verification
        } else {
            ToolResultSemantics::NewEvidence
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Exec
    }

    fn describe(&self, input: &Value) -> String {
        let cmd = input.get("cmd").and_then(|v| v.as_str()).unwrap_or("");
        format!("Execute: {}", crate::truncate_utf8(cmd, 80))
    }
}

#[cfg(test)]
#[path = "exec_command_test.rs"]
mod exec_command_test;
