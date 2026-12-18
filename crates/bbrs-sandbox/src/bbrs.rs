//! bbrs-specific construction policy for the OS sandbox.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::managed_process::{
    JobStatus, OutputStream, ProcessError, ProcessManager, ProcessManagerConfig, StartOptions,
};
use crate::{Sandbox, SandboxBuilder};

pub const DEFAULT_WORKSPACE_WALL_TIME: Duration = Duration::from_secs(600);

#[derive(Debug, Clone)]
pub struct WorkspaceCommandResult {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub output_truncated: bool,
}

/// Build the platform-appropriate sandbox for one bbrs agent workspace.
pub fn workspace_builder(workspace: &Path, wall_time: Option<Duration>) -> SandboxBuilder {
    #[cfg(unix)]
    let mut builder = Sandbox::bbrs_workspace(workspace);
    #[cfg(windows)]
    let mut builder = Sandbox::builder()
        .working_dir(workspace)
        .host_network()
        .memory_limit(4 * 1024 * 1024 * 1024)
        .max_pids(256)
        .wall_time_limit(DEFAULT_WORKSPACE_WALL_TIME);
    builder = builder.wall_time_limit(wall_time.unwrap_or(DEFAULT_WORKSPACE_WALL_TIME));
    #[cfg(windows)]
    {
        builder = builder.env("PYTHONIOENCODING", "utf-8");
        for (key, value) in safe_windows_env() {
            builder = builder.env(key, value);
        }
    }
    builder
}

#[cfg(windows)]
fn safe_windows_env() -> Vec<(String, String)> {
    const SAFE_KEYS: &[&str] = &[
        "PATH",
        "PATHEXT",
        "SystemRoot",
        "SystemDrive",
        "windir",
        "ComSpec",
        "TEMP",
        "TMP",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMDATA",
        "PROGRAMW6432",
        "COMMONPROGRAMFILES",
        "COMMONPROGRAMFILES(X86)",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
    ];

    SAFE_KEYS
        .iter()
        .filter_map(|key| std::env::var(key).ok().map(|value| ((*key).to_string(), value)))
        .collect()
}

/// Run a non-interactive command to completion inside a workspace sandbox.
///
/// This is the one-shot API used by hooks, skill preprocessing, and internal CLI helpers. It
/// uses the same sandbox policy and process-tree lifetime as [`crate::ProcessManager`].
pub async fn run_workspace_command(
    workspace: &Path,
    program: &str,
    args: &[String],
    env: &[(String, String)],
    wall_time: Option<Duration>,
) -> std::result::Result<WorkspaceCommandResult, ProcessError> {
    let mut builder = workspace_builder(workspace, wall_time);
    for (key, value) in env {
        builder = builder.env(key.clone(), value.clone());
    }
    let sandbox = Arc::new(builder.build().map_err(ProcessError::Spawn)?);
    let manager = ProcessManager::new(ProcessManagerConfig {
        max_snapshot_bytes: 4 * 1024 * 1024,
        ..ProcessManagerConfig::default()
    });
    let job_id = manager.start(
        sandbox,
        program,
        args,
        StartOptions {
            hard_timeout: wall_time,
        },
    )?;
    let mut cancellation = CommandCancellation {
        manager: manager.clone(),
        job_id: Some(job_id.clone()),
    };

    let budget = wall_time.unwrap_or(DEFAULT_WORKSPACE_WALL_TIME) + Duration::from_secs(2);
    let mut snapshot = manager.wait(&job_id, budget).await?;
    if snapshot.status == JobStatus::Running {
        let _ = manager.stop(&job_id);
        snapshot = manager.wait(&job_id, Duration::from_secs(2)).await?;
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    for chunk in &snapshot.output {
        match chunk.stream {
            OutputStream::Stdout => stdout.extend_from_slice(&chunk.bytes),
            OutputStream::Stderr => stderr.extend_from_slice(&chunk.bytes),
        }
    }
    let (exit_code, timed_out) = match snapshot.status {
        JobStatus::Completed { exit_code } => (exit_code, false),
        JobStatus::TimedOut => (None, true),
        JobStatus::Running | JobStatus::Stopped => (None, false),
    };
    if snapshot.status.is_terminal() {
        cancellation.disarm();
    }
    Ok(WorkspaceCommandResult {
        stdout,
        stderr,
        exit_code,
        timed_out,
        output_truncated: snapshot.truncated,
    })
}

struct CommandCancellation {
    manager: ProcessManager,
    job_id: Option<String>,
}

impl CommandCancellation {
    fn disarm(&mut self) {
        self.job_id = None;
    }
}

impl Drop for CommandCancellation {
    fn drop(&mut self) {
        if let Some(job_id) = self.job_id.take() {
            let _ = self.manager.stop(&job_id);
        }
    }
}
