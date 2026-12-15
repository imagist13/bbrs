use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_process::{JobSnapshot, JobStatus, OutputStream, ProcessManager};
use bbrs_protocol::events::ToolCategory;
use bbrs_types::tool::{JsonSchema, ToolResult};

use crate::Tool;
use crate::terminal_output::sanitize_terminal_bytes;

const DEFAULT_WAIT_MS: u64 = 10_000;
const MAX_WAIT_MS: u64 = 30_000;
const STOP_WAIT: Duration = Duration::from_secs(1);

pub(crate) fn parse_wait_ms(input: &Value) -> u64 {
    input["wait_ms"].as_u64().unwrap_or(DEFAULT_WAIT_MS).min(MAX_WAIT_MS)
}

pub(crate) fn render_streams(snapshot: &JobSnapshot) -> String {
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    for chunk in &snapshot.output {
        match chunk.stream {
            OutputStream::Stdout => stdout.extend_from_slice(&chunk.bytes),
            OutputStream::Stderr => stderr.extend_from_slice(&chunk.bytes),
        }
    }

    let mut sections = Vec::new();
    if snapshot.truncated {
        sections.push(format!(
            "[Earlier output was omitted; retained output starts at cursor {}.]",
            snapshot.earliest_cursor
        ));
    }
    sections.push(format!("STDOUT:\n{}", sanitize_terminal_bytes(&stdout)));
    sections.push(format!("STDERR:\n{}", sanitize_terminal_bytes(&stderr)));
    sections.join("\n")
}

pub(crate) fn render_running(snapshot: &JobSnapshot) -> ToolResult {
    let more = if snapshot.has_more {
        "\nMore output is already retained; call ExecOutput with the next cursor to continue."
    } else {
        ""
    };
    let content = format!(
        "Command started in the background and is still running (elapsed {}ms).{more}\nJOB ID: {}\nNEXT CURSOR: {}\nUse ExecOutput with this job_id and cursor to read new output or wait again. Use ExecStop to terminate it.\n{}",
        snapshot.elapsed_ms,
        snapshot.job_id,
        snapshot.next_cursor,
        render_streams(snapshot)
    );
    ToolResult {
        content,
        is_error: false,
    }
}

fn terminal_head(snapshot: &JobSnapshot) -> (String, bool) {
    match snapshot.status {
        JobStatus::Running => (
            format!(
                "Job {} is still running (elapsed {}ms).",
                snapshot.job_id, snapshot.elapsed_ms
            ),
            false,
        ),
        JobStatus::Completed { exit_code: Some(code) } => (format!("Exit code: {code}"), code != 0),
        JobStatus::Completed { exit_code: None } => (
            "Exit code unavailable (process terminated by a signal).".to_string(),
            true,
        ),
        JobStatus::Stopped => ("Command stopped.".to_string(), false),
        JobStatus::TimedOut => {
            let timeout = snapshot
                .hard_timeout_ms
                .map(|ms| format!(" after {ms}ms"))
                .unwrap_or_default();
            (format!("Command timed out{timeout}."), true)
        }
    }
}

pub(crate) fn render_terminal(snapshot: &JobSnapshot) -> ToolResult {
    let (head, is_error) = terminal_head(snapshot);
    let more = if snapshot.has_more {
        "\nMore output is retained; call ExecOutput with the next cursor to continue."
    } else {
        ""
    };
    ToolResult {
        content: format!(
            "{head}\nJOB ID: {}\nNEXT CURSOR: {}{more}\n{}",
            snapshot.job_id,
            snapshot.next_cursor,
            render_streams(snapshot)
        ),
        is_error,
    }
}

pub(crate) fn render_foreground_result(snapshot: &JobSnapshot) -> ToolResult {
    let (head, is_error) = terminal_head(snapshot);
    let continuation = if snapshot.has_more {
        format!(
            "\n[Output exceeds one result page. JOB ID: {}; NEXT CURSOR: {}.]",
            snapshot.job_id, snapshot.next_cursor
        )
    } else {
        String::new()
    };
    ToolResult {
        content: format!("{head}{continuation}\n{}", render_streams(snapshot)),
        is_error,
    }
}

pub struct ExecOutputTool {
    manager: Arc<ProcessManager>,
}

impl ExecOutputTool {
    pub fn new(manager: Arc<ProcessManager>) -> Self {
        Self { manager }
    }
}

#[async_trait]
impl Tool for ExecOutputTool {
    fn name(&self) -> &str {
        "ExecOutput"
    }

    fn description(&self) -> &str {
        "Reads incremental output from an explicitly backgrounded ExecCommand job.\n\n\
         Use the job_id and next cursor returned by ExecCommand background=true. The optional wait_ms \
         lets this call wait for new output or completion without terminating the process \
         (default 10000, max 30000). Calling again after completion, or with an older \
         cursor, returns retained output and the final status."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "job_id": {
                    "type": "string",
                    "description": "Job identifier returned by ExecCommand"
                },
                "cursor": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Next cursor from the previous result; omit to read all retained output"
                },
                "wait_ms": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "How long to wait for new output or completion (default 10000, max 30000)"
                }
            },
            "required": ["job_id"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true
    }

    async fn execute(&self, input: Value) -> ToolResult {
        let Some(job_id) = input["job_id"].as_str().filter(|value| !value.is_empty()) else {
            return error_result("Missing required parameter: job_id");
        };
        let cursor = match input.get("cursor") {
            None | Some(Value::Null) => None,
            Some(value) => match value.as_u64() {
                Some(cursor) => Some(cursor),
                None => return error_result("Parameter cursor must be a non-negative integer"),
            },
        };
        let wait = Duration::from_millis(parse_wait_ms(&input));

        match self.manager.output(job_id, cursor, wait).await {
            Ok(snapshot) => render_terminal(&snapshot),
            Err(error) => error_result(error.to_string()),
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }

    fn describe(&self, input: &Value) -> String {
        format!(
            "Read managed command output: {}",
            input["job_id"].as_str().unwrap_or("unknown")
        )
    }
}

pub struct ExecStopTool {
    manager: Arc<ProcessManager>,
}

impl ExecStopTool {
    pub fn new(manager: Arc<ProcessManager>) -> Self {
        Self { manager }
    }
}

#[async_trait]
impl Tool for ExecStopTool {
    fn name(&self) -> &str {
        "ExecStop"
    }

    fn description(&self) -> &str {
        "Stops a running ExecCommand job and its child processes. Stopping an already completed job has no effect."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "job_id": {
                    "type": "string",
                    "description": "Job identifier returned by ExecCommand"
                }
            },
            "required": ["job_id"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true
    }

    async fn execute(&self, input: Value) -> ToolResult {
        let Some(job_id) = input["job_id"].as_str().filter(|value| !value.is_empty()) else {
            return error_result("Missing required parameter: job_id");
        };

        if let Err(error) = self.manager.stop(job_id) {
            return error_result(error.to_string());
        }
        match self.manager.wait(job_id, STOP_WAIT).await {
            Ok(snapshot) if !snapshot.status.is_terminal() => ToolResult {
                content: format!(
                    "Stop requested, but the command has not exited yet.\nJOB ID: {}\nNEXT CURSOR: {}\n{}",
                    snapshot.job_id,
                    snapshot.next_cursor,
                    render_streams(&snapshot)
                ),
                is_error: false,
            },
            Ok(snapshot) => render_terminal(&snapshot),
            Err(error) => error_result(error.to_string()),
        }
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Exec
    }

    fn describe(&self, input: &Value) -> String {
        format!(
            "Stop managed command: {}",
            input["job_id"].as_str().unwrap_or("unknown")
        )
    }
}

fn error_result(message: impl Into<String>) -> ToolResult {
    ToolResult {
        content: message.into(),
        is_error: true,
    }
}
