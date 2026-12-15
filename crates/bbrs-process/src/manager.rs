use std::collections::{HashMap, VecDeque};
use std::io::Error;
use std::process::{self, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant as TokioInstant, timeout_at};

use crate::containment::ChildContainment;

const OUTPUT_READ_BUFFER_BYTES: usize = 8 * 1024;

#[derive(Debug, Clone)]
pub struct ProcessManagerConfig {
    pub max_jobs: usize,
    pub max_output_bytes: usize,
    pub max_snapshot_bytes: usize,
    pub completed_retention: Duration,
    pub post_process_drain: Duration,
}

impl Default for ProcessManagerConfig {
    fn default() -> Self {
        Self {
            max_jobs: 64,
            max_output_bytes: 4 * 1024 * 1024,
            max_snapshot_bytes: 32 * 1024,
            completed_retention: Duration::from_secs(10 * 60),
            post_process_drain: Duration::from_millis(250),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct StartOptions {
    /// Optional absolute lifetime limit. Waiting for a command never sets this.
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
    #[error("failed to start process: {0}")]
    Spawn(#[source] Error),
    #[error("failed to contain process: {0}")]
    Containment(String),
    #[error("failed to stop process: {0}")]
    Stop(#[source] Error),
    #[error("output cursor {cursor} is past the end of job output ({end})")]
    InvalidCursor { cursor: u64, end: u64 },
}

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
        let jobs = self
            .jobs
            .lock()
            .expect("managed process map mutex should not be poisoned");
        for job in jobs.values() {
            if !job.status().is_terminal()
                && let Err(error) = job.containment.terminate_process(job.child_id)
            {
                tracing::warn!(
                    target: "bbrs_process::manager",
                    job_id = %job.id,
                    error = %error,
                    "failed to terminate managed process while dropping manager"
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

    pub fn start(&self, mut command: Command, options: StartOptions) -> Result<String, ProcessError> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        ChildContainment::configure(&mut command);

        let mut jobs = self
            .inner
            .jobs
            .lock()
            .expect("managed process map mutex should not be poisoned");
        prune_jobs(&mut jobs, &self.inner.config);
        if jobs.len() >= self.inner.config.max_jobs {
            return Err(ProcessError::TooManyJobs {
                limit: self.inner.config.max_jobs,
            });
        }

        let mut child = command.spawn().map_err(ProcessError::Spawn)?;
        let child_id = child.id();
        let containment =
            Arc::new(ChildContainment::attach(&mut child).map_err(|error| {
                ProcessError::Containment(format!("failed to attach process containment: {error}"))
            })?);

        let sequence = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("job-{}-{sequence}", process::id());
        let output_limit = self.inner.config.max_output_bytes;
        let snapshot_limit = self.inner.config.max_snapshot_bytes;
        let hard_timeout = options.hard_timeout;
        let job = Arc::new(Job {
            id: job_id.clone(),
            output: Mutex::new(OutputStore::new(output_limit)),
            snapshot_limit,
            started_at: Instant::now(),
            hard_timeout,
            state: Mutex::new(JobState::default()),
            version: watch::channel(0_u64).0,
            containment,
            child_id,
        });
        let stdout = child
            .stdout
            .take()
            .map(|reader| spawn_reader(reader, OutputStream::Stdout, Arc::clone(&job)));
        let stderr = child
            .stderr
            .take()
            .map(|reader| spawn_reader(reader, OutputStream::Stderr, Arc::clone(&job)));
        tracing::debug!(
            target: "bbrs_process::manager",
            job_id = %job_id,
            child_id = ?child_id,
            "started managed process"
        );
        jobs.insert(job_id.clone(), Arc::clone(&job));
        drop(jobs);

        let stdout_reader = stdout;
        let stderr_reader = stderr;
        let post_process_drain = self.inner.config.post_process_drain;
        let waiter_job = Arc::clone(&job);
        tokio::spawn(async move {
            let exit_code = match child.wait().await {
                Ok(status) => status.code(),
                Err(error) => {
                    tracing::warn!(
                        target: "bbrs_process::manager",
                        job_id = %waiter_job.id,
                        error = %error,
                        "failed while waiting for managed process"
                    );
                    None
                }
            };
            await_reader(stdout_reader, post_process_drain).await;
            await_reader(stderr_reader, post_process_drain).await;
            waiter_job.finish(exit_code);
        });

        if let Some(limit) = hard_timeout {
            let deadline_job = Arc::clone(&job);
            tokio::spawn(async move {
                let _snapshot = deadline_job.wait_for_terminal(limit).await;
                if !deadline_job.status().is_terminal() {
                    let stop_result = deadline_job.request_stop(StopReason::HardTimeout);
                    if let Err(error) = stop_result {
                        tracing::error!(
                            target: "bbrs_process::manager",
                            job_id = %deadline_job.id,
                            error = %error,
                            "failed to enforce managed process deadline"
                        );
                    }
                }
            });
        }

        Ok(job_id)
    }

    pub async fn wait(&self, job_id: &str, wait: Duration) -> Result<JobSnapshot, ProcessError> {
        let job = self.job(job_id)?;
        Ok(job.wait_for_terminal(wait).await)
    }

    pub async fn output(&self, job_id: &str, cursor: Option<u64>, wait: Duration) -> Result<JobSnapshot, ProcessError> {
        let job = self.job(job_id)?;
        job.wait_for_output(cursor, wait).await
    }

    #[cfg(test)]
    fn snapshot(&self, job_id: &str, cursor: Option<u64>) -> Result<JobSnapshot, ProcessError> {
        self.job(job_id)?.snapshot(cursor)
    }

    pub fn stop(&self, job_id: &str) -> Result<(), ProcessError> {
        let job = self.job(job_id)?;
        job.request_stop(StopReason::Explicit)
    }

    fn job(&self, job_id: &str) -> Result<Arc<Job>, ProcessError> {
        self.inner
            .jobs
            .lock()
            .expect("managed process map mutex should not be poisoned")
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
    containment: Arc<ChildContainment>,
    child_id: Option<u32>,
}

impl Job {
    fn status(&self) -> JobStatus {
        self.state
            .lock()
            .expect("managed process state mutex should not be poisoned")
            .terminal
            .clone()
            .unwrap_or(JobStatus::Running)
    }

    fn completed_at(&self) -> Option<Instant> {
        self.state
            .lock()
            .expect("managed process state mutex should not be poisoned")
            .completed_at
    }

    fn append_output(&self, stream: OutputStream, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.output
            .lock()
            .expect("managed process output mutex should not be poisoned")
            .append(stream, bytes);
        self.bump_version();
    }

    fn finish(&self, exit_code: Option<i32>) {
        let mut state = self
            .state
            .lock()
            .expect("managed process state mutex should not be poisoned");
        if state.terminal.is_some() {
            return;
        }
        let status = match state.stop_reason {
            Some(StopReason::Explicit) => JobStatus::Stopped,
            Some(StopReason::HardTimeout) => JobStatus::TimedOut,
            None => JobStatus::Completed { exit_code },
        };
        tracing::debug!(
            target: "bbrs_process::manager",
            job_id = %self.id,
            status = ?status,
            "managed process finished"
        );
        state.terminal = Some(status);
        state.completed_at = Some(Instant::now());
        drop(state);
        self.bump_version();
    }

    fn request_stop(&self, reason: StopReason) -> Result<(), ProcessError> {
        {
            let mut state = self
                .state
                .lock()
                .expect("managed process state mutex should not be poisoned");
            if state.terminal.is_some() {
                return Ok(());
            }
            if state.stop_reason.is_none() {
                state.stop_reason = Some(reason);
            }
        }
        tracing::info!(
            target: "bbrs_process::manager",
            job_id = %self.id,
            reason = ?reason,
            "requested managed process stop"
        );
        self.bump_version();
        if let Err(error) = self.containment.terminate_process(self.child_id) {
            let mut state = self
                .state
                .lock()
                .expect("managed process state mutex should not be poisoned");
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
            .expect("managed process output mutex should not be poisoned")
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

    async fn wait_for_terminal(self: &Arc<Self>, wait: Duration) -> JobSnapshot {
        let deadline = TokioInstant::now() + wait;
        loop {
            let mut version = self.version.subscribe();
            if self.status().is_terminal() || wait.is_zero() {
                return self.snapshot(None).expect("a cursor of zero must always be valid");
            }
            if timeout_at(deadline, version.changed()).await.is_err() {
                return self.snapshot(None).expect("a cursor of zero must always be valid");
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

fn spawn_reader<R>(mut reader: R, stream: OutputStream, job: Arc<Job>) -> JoinHandle<()>
where
    R: AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut buffer = [0_u8; OUTPUT_READ_BUFFER_BYTES];
        loop {
            match reader.read(&mut buffer).await {
                Ok(0) => return,
                Ok(read) => job.append_output(stream, buffer[..read].to_vec()),
                Err(error) => {
                    tracing::warn!(
                        target: "bbrs_process::manager",
                        job_id = %job.id,
                        output_stream = ?stream,
                        error = %error,
                        "managed process output reader stopped with an error"
                    );
                    return;
                }
            }
        }
    })
}

async fn await_reader(reader: Option<JoinHandle<()>>, drain: Duration) {
    let Some(mut handle) = reader else {
        return;
    };
    if timeout_at(TokioInstant::now() + drain, &mut handle).await.is_err() {
        handle.abort();
        let _abort_result = handle.await;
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

#[cfg(test)]
#[path = "manager_test.rs"]
mod manager_test;
