use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use async_trait::async_trait;
use bbrs_sandbox::{ChildKill, Sandbox};
use tokio::sync::{Mutex, mpsc as tokio_mpsc};

use super::{McpError, McpTransport};
use crate::protocol::{JsonRpcRequest, JsonRpcResponse};

/// Stdio transport: communicates with MCP server via child process stdin/stdout
pub struct StdioTransport {
    stdin: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    stdout: Mutex<tokio_mpsc::UnboundedReceiver<String>>,
    waiter: Mutex<Option<std::thread::JoinHandle<()>>>,
    kill: ChildKill,
    next_id: AtomicU64,
}

impl StdioTransport {
    /// Spawn a child process and return the transport
    pub async fn spawn(command: &str, args: &[String], env: &HashMap<String, String>) -> Result<Self, McpError> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut builder = bbrs_sandbox::bbrs::workspace_builder(&cwd, None)
            .host_network()
            .no_wall_time_limit();
        for (key, value) in env {
            builder = builder.env(key.clone(), value.clone());
        }
        let sandbox = builder
            .build()
            .map_err(|error| McpError::Transport(format!("Failed to build MCP sandbox: {error}")))?;
        Self::spawn_in_sandbox(&sandbox, command, args)
    }

    fn spawn_in_sandbox(sandbox: &Sandbox, command: &str, args: &[String]) -> Result<Self, McpError> {
        let arg_refs = args.iter().map(String::as_str).collect::<Vec<_>>();
        let mut child = sandbox
            .spawn(command, &arg_refs)
            .map_err(|error| McpError::Transport(format!("Failed to spawn '{command}': {error}")))?;
        let kill = child.kill_handle();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Transport("Failed to capture child stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Transport("Failed to capture child stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| McpError::Transport("Failed to capture child stderr".into()))?;

        let (stdin_tx, stdin_rx) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new()
            .name("bbrs-mcp-stdin".into())
            .spawn(move || {
                let mut stdin = stdin;
                while let Ok(data) = stdin_rx.recv() {
                    if stdin.write_all(&data).is_err() || stdin.flush().is_err() {
                        return;
                    }
                }
            })
            .map_err(|error| McpError::Transport(format!("Failed to start MCP stdin writer: {error}")))?;

        let (stdout_tx, stdout_rx) = tokio_mpsc::unbounded_channel::<String>();
        std::thread::Builder::new()
            .name("bbrs-mcp-stdout".into())
            .spawn(move || {
                let mut stdout = BufReader::new(stdout);
                loop {
                    let mut line = String::new();
                    match stdout.read_line(&mut line) {
                        Ok(0) | Err(_) => return,
                        Ok(_) if stdout_tx.send(line).is_err() => return,
                        Ok(_) => {}
                    }
                }
            })
            .map_err(|error| McpError::Transport(format!("Failed to start MCP stdout reader: {error}")))?;

        let server_name = command.to_string();
        std::thread::Builder::new()
            .name("bbrs-mcp-stderr".into())
            .spawn(move || {
                let mut stderr = stderr;
                let bytes = std::io::copy(&mut stderr, &mut std::io::sink()).unwrap_or(0);
                tracing::debug!(
                    target: "bbrs_mcp::stdio",
                    command = %server_name,
                    bytes,
                    "MCP server stderr drained"
                );
            })
            .map_err(|error| McpError::Transport(format!("Failed to start MCP stderr drain: {error}")))?;

        let waiter = std::thread::Builder::new()
            .name("bbrs-mcp-wait".into())
            .spawn(move || {
                let _ = child.wait();
            })
            .map_err(|error| McpError::Transport(format!("Failed to start MCP process waiter: {error}")))?;

        Ok(Self {
            stdin: Mutex::new(Some(stdin_tx)),
            stdout: Mutex::new(stdout_rx),
            waiter: Mutex::new(Some(waiter)),
            kill,
            next_id: AtomicU64::new(1),
        })
    }

    /// Get the next request ID
    pub fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Send a JSON-RPC message (request or notification) via stdin
    async fn send(&self, req: &JsonRpcRequest) -> Result<(), McpError> {
        let json =
            serde_json::to_string(req).map_err(|e| McpError::Transport(format!("JSON serialize error: {}", e)))?;

        let stdin = self.stdin.lock().await;
        let sender = stdin
            .as_ref()
            .ok_or_else(|| McpError::Transport("MCP stdin is closed".into()))?;
        sender
            .send(format!("{json}\n").into_bytes())
            .map_err(|e| McpError::Transport(format!("Write to stdin failed: {}", e)))?;
        Ok(())
    }

    /// Read a single JSON-RPC response from stdout
    async fn read_response(&self) -> Result<JsonRpcResponse, McpError> {
        let mut stdout = self.stdout.lock().await;

        // Read lines until we get a non-empty one (skip blank lines)
        loop {
            let line = stdout
                .recv()
                .await
                .ok_or_else(|| McpError::Transport("Child process stdout closed".into()))?;

            let trimmed = line.trim();
            if !trimmed.is_empty() {
                let response: JsonRpcResponse = serde_json::from_str(trimmed).map_err(|e| {
                    McpError::Transport(format!("Failed to parse JSON-RPC response: {} — raw: {}", e, trimmed))
                })?;
                return Ok(response);
            }
        }
    }
}

#[async_trait]
impl McpTransport for StdioTransport {
    async fn request(&self, req: &JsonRpcRequest) -> Result<JsonRpcResponse, McpError> {
        self.send(req).await?;
        let response = self.read_response().await?;

        // Check for JSON-RPC error in response
        if let Some(err) = &response.error {
            return Err(McpError::JsonRpc {
                code: err.code,
                message: err.message.clone(),
            });
        }

        Ok(response)
    }

    async fn notify(&self, req: &JsonRpcRequest) -> Result<(), McpError> {
        self.send(req).await
    }

    async fn close(&self) -> Result<(), McpError> {
        self.stdin.lock().await.take();
        self.kill
            .kill()
            .map_err(|error| McpError::Transport(format!("Failed to stop MCP server: {error}")))?;
        if let Some(waiter) = self.waiter.lock().await.take() {
            tokio::task::spawn_blocking(move || waiter.join())
                .await
                .map_err(|error| McpError::Transport(format!("MCP process waiter task failed: {error}")))?
                .map_err(|_| McpError::Transport("MCP process waiter panicked".into()))?;
        }
        Ok(())
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        let _ = self.kill.kill();
    }
}
