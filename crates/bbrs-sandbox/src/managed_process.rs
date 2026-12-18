//! Sandbox-backed managed processes for persistent jobs and incremental output.

use std::collections::{HashMap, VecDeque};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tokio::sync::watch;
use tokio::time::{Instant as TokioInstant, timeout_at};

use crate::Sandbox;
use crate::child::ChildKill;

const OUTPUT_READ_BUFFER_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct ProcessManagerConfig {
    pub max_jobs: usize,
    pub max_output_bytes: usize,
    pub max_snapshot_bytes: usize,
    pub completed_retention: Duration,
}

impl Default for ProcessManagerConfig {
    fn default() -> Self {
        Self {
            max_jobs: 64,
            max_output_bytes: 4 * 1024 * 1024,
            max_snapshot_bytes: 32 * 1024,
            completed_retention: Duration::from_secs(10 * 60),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StartOptions {
    pub hard_timeout: Option<Duration>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobStatus {
    Running,
    Completed { exit_code: Option<i32> },
    Stopped,
    TimedOut,
}

impl JobStatus {
    pub fn is_terminal(&self) -> bool {
        !matches!(self, Self::Running)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputStream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputChunk {
    pub start: u64,
    pub stream: OutputStream,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobSnapshot {
    pub job_id: String,
    pub status: JobStatus,
    pub output: Vec<OutputChunk>,
    pub next_cursor: u64,
    pub earliest_cursor: u64,
    pub elapsed_ms: u64,
    pub hard_timeout_ms: Option<u64>,
    pub truncated: bool,
    pub has_more: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ProcessError {
    #[error("process job '{0}' was not found or has expired")]
    JobNotFound(String),
    #[error("process job limit reached ({limit}); wait for or stop a running job")]
    TooManyJobs { limit: usize },
    #[error("failed to start sandboxed process: {0}")]
    Spawn(#[source] crate::SandboxError),
    #[error("failed to stop sandboxed process: {0}")]
    Stop(#[source] crate::SandboxError),
    #[error("output cursor {cursor} is past the end of job output ({end})")]
    InvalidCursor { cursor: u64, end: u64 },
}

/// Manages commands started through [`crate::Sandbox`].
///
/// Every job owns the sandbox child and a remote kill handle. Dropping the last manager clone
/// terminates any jobs that are still running.
#[derive(Clone)]
pub struct ProcessManager {
    inner: Arc<ManagerInner>,
}

struct ManagerInner {
    config: ProcessManagerConfig,
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    next_id: AtomicU64,
}

impl Drop for ManagerInner {
    fn drop(&mut self) {
        let jobs = self.jobs.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for job in jobs.values() {
            if !job.status().is_terminal()
                && let Err(error) = job.request_stop(StopReason::Explicit)
            {
                tracing::warn!(
                    target: "bbrs_sandbox::managed_process",
                    job_id = %job.id,
                    error = %error,
                    "failed to terminate managed sandbox process while dropping manager"
                );
            }
        }
    }
}

impl ProcessManager {
    pub fn new(config: ProcessManagerConfig) -> Self {
        Self {
            inner: Arc::new(ManagerInner {
                config: ProcessManagerConfig {
                    max_jobs: config.max_jobs.max(1),
                    max_output_bytes: config.max_output_bytes.max(1),
                    max_snapshot_bytes: config.max_snapshot_bytes.max(1),
                    ..config
                },
                jobs: Mutex::new(HashMap::new()),
                next_id: AtomicU64::new(1),
            }),
        }
    }

    /// Starts a command in `sandbox` and returns its stable job identifier.
    pub fn start(
        &self,
        sandbox: Arc<Sandbox>,
        cmd: &str,
        args: &[String],
        options: StartOptions,
    ) -> Result<String, ProcessError> {
        let mut jobs = self
            .inner
            .jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        prune_jobs(&mut jobs, &self.inner.config);
        if jobs.len() >= self.inner.config.max_jobs {
            return Err(ProcessError::TooManyJobs {
                limit: self.inner.config.max_jobs,
            });
        }

        let arg_refs = args.iter().map(String::as_str).collect::<Vec<_>>();
        let mut child = sandbox.spawn(cmd, &arg_refs).map_err(ProcessError::Spawn)?;
        let kill = child.kill_handle();

        let sequence = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("job-{}-{sequence}", process::id());
        let snapshot_limit = self.inner.config.max_snapshot_bytes;
        let output_limit = self.inner.config.max_output_bytes;
        let hard_timeout = options.hard_timeout;
        let job = Arc::new(Job {
            id: job_id.clone(),
            output: Mutex::new(OutputStore::new(output_limit)),
            snapshot_limit,
            started_at: Instant::now(),
            hard_timeout,
            state: Mutex::new(JobState::default()),
            version: watch::channel(0_u64).0,
            kill,
        });

        let stdout = child
            .stdout
            .take()
            .and_then(|reader| spawn_reader(reader, OutputStream::Stdout, Arc::clone(&job)));
        let stderr = child
            .stderr
            .take()
            .and_then(|reader| spawn_reader(reader, OutputStream::Stderr, Arc::clone(&job)));
        jobs.insert(job_id.clone(), Arc::clone(&job));
        drop(jobs);

        let waiter_job = Arc::clone(&job);
        thread::Builder::new()
            .name("bbrs_sandbox-job".into())
            .spawn(move || {
                let execution = child.wait();
                if let Some(reader) = stdout {
                    let _ = reader.join();
                }
                if let Some(reader) = stderr {
                    let _ = reader.join();
                }
                waiter_job.finish(execution);
            })
            .map_err(|error| {
                let _ = job.request_stop(StopReason::Explicit);
                job.finish(Ok(crate::ExecutionResult::new()));
                ProcessError::Spawn(crate::SandboxError::Internal {
                    context: "spawn the managed process waiter".into(),
                    source: Box::new(error),
                })
            })?;

        if let Some(limit) = hard_timeout {
            let deadline_job = Arc::clone(&job);
            thread::Builder::new()
                .name("bbrs_sandbox-deadline".into())
                .spawn(move || {
                    let deadline = deadline_job.started_at + limit;
                    loop {
                        if deadline_job.status().is_terminal() {
                            return;
                        }
                        let now = Instant::now();
                        if now >= deadline {
                            let _ = deadline_job.request_stop(StopReason::HardTimeout);
                            return;
                        }
                        thread::sleep((deadline - now).min(Duration::from_millis(50)));
                    }
                })
                .map_err(|error| {
                    let _ = job.request_stop(StopReason::Explicit);
                    ProcessError::Spawn(crate::SandboxError::Internal {
                        context: "spawn the managed process deadline".into(),
                        source: Box::new(error),
                    })
                })?;
        }

        tracing::debug!(
            target: "bbrs_sandbox::managed_process",
            job_id = %job_id,
            "started managed sandbox process"
        );
        Ok(job_id)
    }

    pub async fn wait(&self, job_id: &str, wait: Duration) -> Result<JobSnapshot, ProcessError> {
        let job = self.job(job_id)?;
        job.wait_for_terminal(wait).await
    }

    pub async fn output(&self, job_id: &str, cursor: Option<u64>, wait: Duration) -> Result<JobSnapshot, ProcessError> {
        let job = self.job(job_id)?;
        job.wait_for_output(cursor, wait).await
    }

    pub fn stop(&self, job_id: &str) -> Result<(), ProcessError> {
        self.job(job_id)?.request_stop(StopReason::Explicit)
    }

    fn job(&self, job_id: &str) -> Result<Arc<Job>, ProcessError> {
        self.inner
            .jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(job_id)
            .cloned()
            .ok_or_else(|| ProcessError::JobNotFound(job_id.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopReason {
    Explicit,
    HardTimeout,
}

#[derive(Default)]
struct JobState {
    terminal: Option<JobStatus>,
    stop_reason: Option<StopReason>,
    completed_at: Option<Instant>,
}

struct Job {
    id: String,
    output: Mutex<OutputStore>,
    snapshot_limit: usize,
    started_at: Instant,
    hard_timeout: Option<Duration>,
    state: Mutex<JobState>,
    version: watch::Sender<u64>,
    kill: ChildKill,
}

impl Job {
    fn status(&self) -> JobStatus {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .terminal
            .clone()
            .unwrap_or(JobStatus::Running)
    }

    fn completed_at(&self) -> Option<Instant> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .completed_at
    }

    fn append_output(&self, stream: OutputStream, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.output
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .append(stream, bytes);
        self.bump_version();
    }

    fn finish(&self, execution: crate::Result<crate::ExecutionResult>) {
        let execution_timed_out = execution.as_ref().is_ok_and(|result| result.killed_by_timeout);
        let exit_code = match execution {
            Ok(result) if result.signal.is_none() => Some(result.exit_code),
            _ => None,
        };
        let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.terminal.is_some() {
            return;
        }
        let status = match state.stop_reason {
            Some(StopReason::Explicit) => JobStatus::Stopped,
            Some(StopReason::HardTimeout) => JobStatus::TimedOut,
            None if execution_timed_out => JobStatus::TimedOut,
            None => JobStatus::Completed { exit_code },
        };
        state.terminal = Some(status);
        state.completed_at = Some(Instant::now());
        drop(state);
        self.bump_version();
    }

    fn request_stop(&self, reason: StopReason) -> Result<(), ProcessError> {
        {
            let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if state.terminal.is_some() {
                return Ok(());
            }
            if state.stop_reason.is_none() {
                state.stop_reason = Some(reason);
            }
        }
        self.bump_version();
        if let Err(error) = self.kill.kill() {
            let mut state = self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if state.terminal.is_none() {
                state.stop_reason = None;
            }
            return Err(ProcessError::Stop(error));
        }
        Ok(())
    }

    fn snapshot(&self, cursor: Option<u64>) -> Result<JobSnapshot, ProcessError> {
        let (chunks, next_cursor, earliest_cursor, truncated, has_more) = self
            .output
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .read(cursor, self.snapshot_limit)?;
        Ok(JobSnapshot {
            job_id: self.id.clone(),
            status: self.status(),
            output: chunks,
            next_cursor,
            earliest_cursor,
            elapsed_ms: u64::try_from(self.started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
            hard_timeout_ms: self
                .hard_timeout
                .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)),
            truncated,
            has_more,
        })
    }

    async fn wait_for_terminal(self: &Arc<Self>, wait: Duration) -> Result<JobSnapshot, ProcessError> {
        let deadline = TokioInstant::now() + wait;
        loop {
            let mut version = self.version.subscribe();
            if self.status().is_terminal() || wait.is_zero() {
                return self.snapshot(None);
            }
            if timeout_at(deadline, version.changed()).await.is_err() {
                return self.snapshot(None);
            }
        }
    }

    async fn wait_for_output(
        self: &Arc<Self>,
        cursor: Option<u64>,
        wait: Duration,
    ) -> Result<JobSnapshot, ProcessError> {
        let deadline = TokioInstant::now() + wait;
        loop {
            let mut version = self.version.subscribe();
            let snapshot = self.snapshot(cursor)?;
            if snapshot.status.is_terminal() || snapshot.truncated || !snapshot.output.is_empty() || wait.is_zero() {
                return Ok(snapshot);
            }
            if timeout_at(deadline, version.changed()).await.is_err() {
                return self.snapshot(cursor);
            }
        }
    }

    fn bump_version(&self) {
        self.version.send_modify(|version| {
            *version = version.wrapping_add(1);
        });
    }
}

struct StoredChunk {
    start: u64,
    end: u64,
    stream: OutputStream,
    bytes: Vec<u8>,
}

struct OutputStore {
    chunks: VecDeque<StoredChunk>,
    retained_start: u64,
    end: u64,
    limit: usize,
}

impl OutputStore {
    fn new(limit: usize) -> Self {
        Self {
            chunks: VecDeque::new(),
            retained_start: 0,
            end: 0,
            limit,
        }
    }

    fn append(&mut self, stream: OutputStream, bytes: Vec<u8>) {
        let mut start = self.end;
        let end = start.saturating_add(bytes.len() as u64);
        self.end = end;

        if bytes.len() >= self.limit {
            let retained = &bytes[bytes.len() - self.limit..];
            start = end.saturating_sub(retained.len() as u64);
            self.chunks.clear();
            self.chunks.push_back(StoredChunk {
                start,
                end,
                stream,
                bytes: retained.to_vec(),
            });
            self.retained_start = start;
            return;
        }

        self.chunks.push_back(StoredChunk {
            start,
            end,
            stream,
            bytes,
        });

        let retained = self.end.saturating_sub(self.retained_start) as usize;
        let mut excess = retained.saturating_sub(self.limit);
        while excess > 0 {
            let Some(front) = self.chunks.front_mut() else {
                self.retained_start = self.end;
                break;
            };
            let front_len = front.bytes.len();
            if excess >= front_len {
                excess -= front_len;
                self.retained_start = front.end;
                self.chunks.pop_front();
            } else {
                front.bytes.drain(..excess);
                front.start = front.start.saturating_add(excess as u64);
                self.retained_start = front.start;
                excess = 0;
            }
        }
    }

    fn read(
        &self,
        cursor: Option<u64>,
        max_bytes: usize,
    ) -> Result<(Vec<OutputChunk>, u64, u64, bool, bool), ProcessError> {
        let requested = cursor.unwrap_or(0);
        if requested > self.end {
            return Err(ProcessError::InvalidCursor {
                cursor: requested,
                end: self.end,
            });
        }

        let truncated = requested < self.retained_start;
        let start = requested.max(self.retained_start);
        let mut output = Vec::new();
        let mut next_cursor = start;
        let mut remaining = max_bytes;
        for chunk in &self.chunks {
            if chunk.end <= start {
                continue;
            }
            let skip = start.saturating_sub(chunk.start) as usize;
            if skip >= chunk.bytes.len() {
                continue;
            }
            let available = chunk.bytes.len() - skip;
            let take = available.min(remaining);
            if take == 0 {
                break;
            }
            output.push(OutputChunk {
                start: next_cursor,
                stream: chunk.stream,
                bytes: chunk.bytes[skip..skip + take].to_vec(),
            });
            next_cursor = next_cursor.saturating_add(take as u64);
            remaining -= take;
            if remaining == 0 {
                break;
            }
        }
        Ok((
            output,
            next_cursor,
            self.retained_start,
            truncated,
            next_cursor < self.end,
        ))
    }
}

fn spawn_reader<R>(mut reader: R, stream: OutputStream, job: Arc<Job>) -> Option<thread::JoinHandle<()>>
where
    R: std::io::Read + Send + 'static,
{
    match thread::Builder::new()
        .name("bbrs_sandbox-output".into())
        .spawn(move || {
            let mut buffer = [0_u8; OUTPUT_READ_BUFFER_BYTES];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => return,
                    Ok(read) => job.append_output(stream, buffer[..read].to_vec()),
                    Err(error) => {
                        tracing::warn!(
                            target: "bbrs_sandbox::managed_process",
                            job_id = %job.id,
                            output_stream = ?stream,
                            error = %error,
                            "managed sandbox output reader stopped with an error"
                        );
                        return;
                    }
                }
            }
        }) {
        Ok(handle) => Some(handle),
        Err(error) => {
            tracing::error!(
                target: "bbrs_sandbox::managed_process",
                error = %error,
                "failed to start managed sandbox output reader"
            );
            None
        }
    }
}

fn prune_jobs(jobs: &mut HashMap<String, Arc<Job>>, config: &ProcessManagerConfig) {
    let now = Instant::now();
    jobs.retain(|_, job| {
        job.completed_at()
            .is_none_or(|completed| now.duration_since(completed) < config.completed_retention)
    });
    while jobs.len() >= config.max_jobs {
        let oldest_completed = jobs
            .iter()
            .filter_map(|(id, job)| job.completed_at().map(|completed| (id.clone(), completed)))
            .min_by_key(|(_, completed)| *completed)
            .map(|(id, _)| id);
        let Some(id) = oldest_completed else {
            break;
        };
        jobs.remove(&id);
    }
}
