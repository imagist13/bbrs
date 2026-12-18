use std::path::Path;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_protocol::events::ToolCategory;
use bbrs_types::file_state::FileState;
use bbrs_types::tool::{JsonSchema, ReadObservation, ToolResult, ToolResultSemantics};

use crate::Tool;
use crate::file_cache::{FileStateCache, file_mtime_ms};

/// Stub returned when a file has not changed since the model last read it.
/// Saves tokens by avoiding re-sending identical content.
const FILE_UNCHANGED_STUB: &str = "File unchanged since last read. The content from the earlier Read \
     tool_result in this conversation is still current — refer to that \
     instead of re-reading.";

/// Keep one unbounded file read from consuming a small-context model's whole
/// request. Callers can request additional line ranges when more is needed.
const READ_MODEL_RESULT_LIMIT: usize = 32_000;

pub struct ReadTool {
    file_cache: Option<Arc<RwLock<FileStateCache>>>,
}

impl ReadTool {
    /// Create a ReadTool with optional file state cache for dedup.
    ///
    /// Pass `None` to disable caching (all reads return full content).
    pub fn new(file_cache: Option<Arc<RwLock<FileStateCache>>>) -> Self {
        Self { file_cache }
    }
}

#[async_trait]
impl Tool for ReadTool {
    fn name(&self) -> &str {
        "Read"
    }

    fn description(&self) -> &str {
        "Reads a file from the local filesystem. Returns content with line numbers.\n\n\
         Usage:\n\
         - The file_path parameter must be an absolute path, not a relative path.\n\
         - By default, it reads the entire file. Use offset and limit for partial reads on large files.\n\
         - Read a coherent file range once instead of tiling it with overlapping small reads.\n\
         - When several independent files or ranges are needed, issue multiple Read calls in one assistant turn.\n\
         - For large files, use Grep to locate the relevant area, then read one bounded surrounding range.\n\
         - Results are returned with line numbers (1-based) followed by a tab and the line content.\n\
         - Binary files return \"(binary file, N bytes)\" instead of content.\n\
         - This tool can only read files, not directories. To list a directory, use ExecCommand with ls."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "file_path": {
                    "type": "string",
                    "description": "The absolute path to the file to read"
                },
                "offset": {
                    "type": "integer",
                    "description": "Line number to start reading from (0-based)"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of lines to read"
                }
            },
            "required": ["file_path"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true
    }

    async fn execute(&self, input: Value) -> ToolResult {
        let Some(file_path) = input["file_path"].as_str() else {
            return ToolResult {
                content: "Missing required parameter: file_path".to_string(),
                is_error: true,
            };
        };

        let offset = input["offset"].as_u64().map(|v| v as usize);
        let limit = input["limit"].as_u64().map(|v| v as usize);

        // Get file mtime for dedup and cache.
        let mtime_ms = file_mtime_ms(Path::new(file_path));

        // Dedup check: if cache has the same file with matching offset/limit and mtime,
        // return a short stub instead of full content.
        if let (Some(cache_arc), Some(current_mtime)) = (&self.file_cache, mtime_ms)
            && let Ok(mut cache) = cache_arc.write()
            && let Some(cached) = cache.get(Path::new(file_path))
            && cached.offset == offset
            && cached.limit == limit
            && cached.mtime_ms == current_mtime
        {
            return ToolResult {
                content: FILE_UNCHANGED_STUB.to_string(),
                is_error: false,
            };
        }

        // Read file from disk.
        let content = match std::fs::read(file_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                return ToolResult {
                    content: format!("Failed to read file {}: {}", file_path, e),
                    is_error: true,
                };
            }
        };

        // Check if binary.
        if content.iter().take(8192).any(|&b| b == 0) {
            return ToolResult {
                content: format!("(binary file, {} bytes)", content.len()),
                is_error: false,
            };
        }

        let text = String::from_utf8_lossy(&content);
        let lines: Vec<&str> = text.lines().collect();

        let effective_offset = offset.unwrap_or(0);
        let effective_limit = limit.unwrap_or(lines.len());

        let end = (effective_offset + effective_limit).min(lines.len());
        let slice = &lines[effective_offset.min(lines.len())..end];

        let numbered: Vec<String> = slice
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{:>6}\t{}", effective_offset + i + 1, line))
            .collect();

        let result_content = numbered.join("\n");

        // Update cache after successful read.
        if let Some(cache_arc) = &self.file_cache
            && let (Ok(mut cache), Some(mtime)) = (cache_arc.write(), mtime_ms)
        {
            cache.insert(
                file_path.into(),
                FileState {
                    content: result_content.clone(),
                    mtime_ms: mtime,
                    offset,
                    limit,
                },
            );
        }

        ToolResult {
            content: result_content,
            is_error: false,
        }
    }

    fn result_semantics(&self, _input: &Value, result: &ToolResult) -> ToolResultSemantics {
        if result.is_error {
            ToolResultSemantics::Failure
        } else if result.content.contains(FILE_UNCHANGED_STUB) {
            ToolResultSemantics::NoChange
        } else {
            ToolResultSemantics::NewEvidence
        }
    }

    fn read_observation(&self, input: &Value, result: &ToolResult) -> Option<ReadObservation> {
        if result.is_error || result.content.starts_with("(binary file,") {
            return None;
        }
        let path = input.get("file_path").and_then(Value::as_str)?;
        let metadata = std::fs::metadata(path).ok()?;
        let mtime_ms = file_mtime_ms(Path::new(path))?;
        let file_version = format!("{mtime_ms}:{}", metadata.len());
        let bytes = std::fs::read(path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        let total_lines = text.lines().count();
        let requested_start = input.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;

        let (start_line, end_line) = if result.content.starts_with("File unchanged since last read.") {
            let start = requested_start.min(total_lines).saturating_add(1);
            let requested_limit = input
                .get("limit")
                .and_then(Value::as_u64)
                .map_or(total_lines, |limit| limit as usize);
            let end = start.saturating_add(requested_limit).saturating_sub(1).min(total_lines);
            (start, end)
        } else {
            let mut line_numbers = result.content.lines().filter_map(|line| {
                line.split_once('\t')
                    .and_then(|(number, _)| number.trim().parse::<usize>().ok())
            });
            match (line_numbers.next(), line_numbers.next_back()) {
                (Some(start), Some(end)) => (start, end),
                (Some(start), None) => (start, start),
                _ => (requested_start.saturating_add(1), requested_start),
            }
        };

        Some(ReadObservation {
            path: path.to_string(),
            file_version,
            start_line,
            end_line,
            total_lines,
            artifact_id: None,
        })
    }

    fn invalidate_context_result(&self, input: &Value) {
        let Some(path) = input.get("file_path").and_then(Value::as_str) else {
            return;
        };
        if let Some(cache) = &self.file_cache
            && let Ok(mut cache) = cache.write()
        {
            cache.remove(Path::new(path));
        }
    }

    fn max_result_size(&self) -> usize {
        READ_MODEL_RESULT_LIMIT
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }

    fn describe(&self, input: &Value) -> String {
        let path = input.get("file_path").and_then(|v| v.as_str()).unwrap_or("unknown");
        format!("Read {}", path)
    }
}

#[cfg(test)]
#[path = "read_test.rs"]
mod read_test;
