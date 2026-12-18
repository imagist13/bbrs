//! Windows child process owned by a Job Object.

use std::io::{Read, Write};
use std::process::{ChildStderr as StdChildStderr, ChildStdin as StdChildStdin, ChildStdout as StdChildStdout};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::job::{Job, MSG_END_OF_JOB_TIME, MSG_JOB_MEMORY_LIMIT};
use crate::audit::AuditHook;
use crate::builder::SandboxConfig;
use crate::error::{Result, SandboxError};
use crate::platform::output::Captured;
use crate::result::ExecutionResult;

pub type ChildStdin = StdChildStdin;
pub type ChildStdout = StdChildStdout;
pub type ChildStderr = StdChildStderr;

const KILLED_EXIT_CODE: u32 = 1;
const POLL: Duration = Duration::from_millis(20);

/// A cloneable handle that terminates the complete Job Object.
#[derive(Clone)]
pub struct ChildKill {
    job: Arc<Job>,
}

impl ChildKill {
    pub fn kill(&self) -> Result<()> {
        self.job.terminate(KILLED_EXIT_CODE).map_err(SandboxError::Io)
    }
}

/// A running Windows command. Dropping it terminates its Job Object and waits for the root
/// process to be reaped.
pub struct Child {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
    process: Option<std::process::Child>,
    job: Arc<Job>,
    config: Arc<SandboxConfig>,
    start: Instant,
    status: Option<std::process::ExitStatus>,
    finished: Option<ExecutionResult>,
    audit: Option<(AuditHook, String, u64)>,
    killed_by_timeout: bool,
    killed_by_oom: bool,
    killed_by_cpu_limit: bool,
    seen_memory: u64,
}

impl Child {
    pub(super) fn new(
        mut process: std::process::Child,
        job: Arc<Job>,
        config: Arc<SandboxConfig>,
        start: Instant,
    ) -> Self {
        Self {
            stdin: process.stdin.take(),
            stdout: process.stdout.take(),
            stderr: process.stderr.take(),
            process: Some(process),
            job,
            config,
            start,
            status: None,
            finished: None,
            audit: None,
            killed_by_timeout: false,
            killed_by_oom: false,
            killed_by_cpu_limit: false,
            seen_memory: 0,
        }
    }

    pub(crate) fn set_audit(&mut self, audit: (AuditHook, String, u64)) {
        self.audit = Some(audit);
    }

    pub fn id(&self) -> u32 {
        self.process.as_ref().map(std::process::Child::id).unwrap_or(0)
    }

    pub fn kill(&mut self) -> Result<()> {
        self.kill_handle().kill()
    }

    pub fn kill_handle(&self) -> ChildKill {
        ChildKill {
            job: Arc::clone(&self.job),
        }
    }

    pub fn try_wait(&mut self) -> Result<Option<ExecutionResult>> {
        if let Some(result) = &self.finished {
            return Ok(Some(result.clone()));
        }
        self.poll()?;
        if self.is_done() {
            let result = self.result(None, None)?;
            self.finish_result(&result)?;
            return Ok(Some(result));
        }
        Ok(None)
    }

    pub fn wait(mut self) -> Result<ExecutionResult> {
        self.end(None, 0)
    }

    pub fn wait_with_output(mut self) -> Result<ExecutionResult> {
        let limit = self.config.max_output;
        self.end(None, limit)
    }

    pub(crate) fn wait_with_input(mut self, input: Option<&[u8]>, max_output: u64) -> Result<ExecutionResult> {
        self.end(input, max_output)
    }

    fn end(&mut self, input: Option<&[u8]>, max_output: u64) -> Result<ExecutionResult> {
        if let Some(result) = &self.finished {
            return Ok(result.clone());
        }

        let feeder = self.stdin.take().map(|mut pipe| {
            let data = input.unwrap_or(&[]).to_vec();
            thread::spawn(move || {
                let _ = pipe.write_all(&data);
            })
        });
        let stdout = self.stdout.take().map(|pipe| drain(pipe, max_output));
        let stderr = self.stderr.take().map(|pipe| drain(pipe, max_output));

        while !self.is_done() {
            self.poll()?;
            if !self.is_done() {
                thread::sleep(POLL);
            }
        }
        if let Some(feeder) = feeder {
            let _ = feeder.join();
        }

        let stdout = join(stdout)?;
        let stderr = join(stderr)?;
        let result = self.result(Some(stdout), Some(stderr))?;
        self.finish_result(&result)?;
        Ok(result)
    }

    fn poll(&mut self) -> Result<()> {
        if self.status.is_none()
            && let Some(process) = self.process.as_mut()
            && let Some(status) = process.try_wait()?
        {
            self.status = Some(status);
            // The shell may have exited after orphaning descendants that still belong to the Job.
            self.terminate();
            return Ok(());
        }

        let now = Instant::now();
        let deadline = self.start + self.config.wall_time_limit.unwrap_or(Duration::from_secs(3600));
        if now >= deadline {
            self.killed_by_timeout = true;
            self.terminate();
            return Ok(());
        }

        let timeout = POLL.min(deadline.saturating_duration_since(now));
        let message = self.job.next_message(timeout);
        self.seen_memory = self.seen_memory.max(self.job.memory().unwrap_or(0));
        match message {
            Some(MSG_JOB_MEMORY_LIMIT) => {
                self.killed_by_oom = true;
                self.terminate();
            }
            Some(MSG_END_OF_JOB_TIME) => {
                self.killed_by_cpu_limit = true;
                self.terminate();
            }
            _ => {}
        }
        if !self.killed_by_oom
            && self
                .config
                .memory_limit
                .is_some_and(|limit| self.job.memory().is_some_and(|used| used > limit))
        {
            self.killed_by_oom = true;
            self.terminate();
        }
        if self
            .config
            .cpu_time_limit
            .is_some_and(|limit| self.job.cpu_time().is_some_and(|used| used > limit))
        {
            self.killed_by_cpu_limit = true;
            self.terminate();
        }
        Ok(())
    }

    fn terminate(&self) {
        if let Err(error) = self.job.terminate(KILLED_EXIT_CODE) {
            tracing::debug!(
                target: "bbrs_sandbox::windows",
                error = %error,
                "failed to terminate Windows sandbox Job Object"
            );
        }
    }

    fn is_done(&mut self) -> bool {
        if self.status.is_some() {
            return true;
        }
        if self.process.is_none() {
            return true;
        }
        if let Some(process) = self.process.as_mut()
            && let Ok(Some(status)) = process.try_wait()
        {
            self.status = Some(status);
            self.terminate();
        }
        self.status.is_some()
    }

    fn result(&self, stdout: Option<Captured>, stderr: Option<Captured>) -> Result<ExecutionResult> {
        let stdout = stdout.unwrap_or_else(|| Captured::new(0));
        let stderr = stderr.unwrap_or_else(|| Captured::new(0));
        let peak = self.job.peak_memory().map(|peak| match self.config.memory_limit {
            Some(limit) if peak > limit => self.seen_memory.min(limit),
            _ => peak,
        });
        Ok(ExecutionResult {
            output_truncated: stdout.truncated() || stderr.truncated(),
            stdout: stdout.into_string(),
            stderr: stderr.into_string(),
            exit_code: self.status.and_then(|status| status.code()).unwrap_or(-1),
            duration: self.start.elapsed(),
            killed_by_timeout: self.killed_by_timeout,
            killed_by_oom: self.killed_by_oom,
            killed_by_tmp_limit: false,
            killed_by_cpu_limit: self.killed_by_cpu_limit,
            signal: None,
            peak_memory: peak,
            cpu_time: self.job.cpu_time(),
            blocked_hosts: Vec::new(),
            network_refusals: Vec::new(),
            denied_paths: Vec::new(),
            proc_isolated: true,
        })
    }

    fn finish_result(&mut self, result: &ExecutionResult) -> Result<()> {
        self.finished = Some(result.clone());
        if self.status.is_some() {
            self.process = None;
        }
        if let Some((hook, id, run)) = self.audit.take() {
            crate::audit::end(&hook, &id, run, &Ok(result.clone()));
        }
        Ok(())
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if self.finished.is_some() {
            return;
        }
        self.terminate();
        self.stdin = None;
        if let Some(process) = self.process.as_mut() {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match process.try_wait() {
                    Ok(Some(status)) => {
                        self.status = Some(status);
                        break;
                    }
                    Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
        if let Ok(result) = self.result(None, None) {
            let _ = self.finish_result(&result);
        }
    }
}

fn drain(mut pipe: impl Read + Send + 'static, limit: u64) -> JoinHandle<Captured> {
    thread::spawn(move || {
        let mut out = Captured::new(limit);
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => out.push(&buf[..n]),
            }
        }
        out
    })
}

fn join(reader: Option<JoinHandle<Captured>>) -> Result<Captured> {
    match reader {
        None => Ok(Captured::new(0)),
        Some(reader) => reader.join().map_err(|_| SandboxError::ExecutionFailed {
            context: "collect output".into(),
            source: Box::new(std::io::Error::other("output reader panicked")),
        }),
    }
}
