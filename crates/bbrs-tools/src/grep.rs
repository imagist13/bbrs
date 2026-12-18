use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde_json::{Value, json};

use bbrs_protocol::events::ToolCategory;
use bbrs_types::tool::{JsonSchema, ToolResult, ToolResultSemantics};

use crate::{Tool, ToolExecutionOutput, truncate_utf8};

const GREP_MODEL_RESULT_LIMIT: usize = 12_000;
const GREP_ARTIFACT_MAX_BYTES: usize = 200_000;
const GREP_MAX_FILES: usize = 8;
const GREP_MAX_FILE_SUMMARY: usize = 32;
const GREP_SNIPPETS_PER_FILE: usize = 4;
const GREP_SNIPPET_MAX_CHARS: usize = 180;
const EXTERNAL_GREP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

pub struct GrepTool {
    cwd: PathBuf,
}

impl GrepTool {
    pub fn new(cwd: PathBuf) -> Self {
        Self { cwd }
    }
}

#[async_trait]
impl Tool for GrepTool {
    fn name(&self) -> &str {
        "Grep"
    }

    fn description(&self) -> &str {
        "Searches file contents using regex patterns (powered by ripgrep).\n\n\
         IMPORTANT: ALWAYS use this Grep tool for content search. \
         NEVER run grep or rg as a ExecCommand command.\n\n\
         - Supports full regex syntax (e.g., \"log.*Error\", \"fn\\\\s+\\\\w+\").\n\
         - Use the glob parameter to filter by file pattern (e.g., \"*.rs\").\n\
         - Output is truncated to 250 lines.\n\
         - Set case_insensitive to true for case-insensitive search."
    }

    fn input_schema(&self) -> JsonSchema {
        json!({
            "type": "object",
            "properties": {
                "pattern": {
                    "type": "string",
                    "description": "The regex pattern to search for"
                },
                "path": {
                    "type": "string",
                    "description": "Directory to search in (default: cwd)"
                },
                "glob": {
                    "type": "string",
                    "description": "File filter pattern, e.g. \"*.rs\""
                },
                "case_insensitive": {
                    "type": "boolean",
                    "description": "Case insensitive search"
                }
            },
            "required": ["pattern"]
        })
    }

    fn is_concurrency_safe(&self, _input: &Value) -> bool {
        true
    }

    async fn execute(&self, input: Value) -> ToolResult {
        let Some(pattern) = input["pattern"].as_str() else {
            return ToolResult {
                content: "Missing required parameter: pattern".to_string(),
                is_error: true,
            };
        };

        let raw_path = input["path"].as_str().unwrap_or(".");
        let path = if std::path::Path::new(raw_path).is_relative() {
            self.cwd.join(raw_path).to_string_lossy().into_owned()
        } else {
            raw_path.to_owned()
        };

        tracing::debug!(cwd = %self.cwd.display(), resolved_path = %path, pattern = %pattern, "GrepTool searching");

        let glob_pattern = input["glob"].as_str();
        let case_insensitive = input["case_insensitive"].as_bool().unwrap_or(false);

        // Try ripgrep first, fallback to grep
        let result = try_ripgrep(&self.cwd, pattern, &path, glob_pattern, case_insensitive).await;

        match result {
            Ok(output) => output,
            Err(_) => {
                // Fallback to grep
                try_grep(&self.cwd, pattern, &path, case_insensitive).await
            }
        }
    }

    async fn execute_with_follow_up(&self, input: Value) -> ToolExecutionOutput {
        let full = self.execute(input).await;
        if full.is_error || full.content == "No matches found" {
            return full.into();
        }

        let retained = truncate_utf8(&full.content, GREP_ARTIFACT_MAX_BYTES).to_string();
        let view = compact_grep_output(&retained, &self.cwd);
        if view == retained {
            return full.into();
        }

        ToolExecutionOutput {
            result: ToolResult {
                content: view,
                is_error: false,
            },
            artifact_content: Some(retained),
            follow_up_blocks: Vec::new(),
            presentations: Vec::new(),
        }
    }

    fn result_semantics(&self, _input: &Value, result: &ToolResult) -> ToolResultSemantics {
        if result.is_error {
            ToolResultSemantics::Failure
        } else if result.content.contains("No matches found") {
            ToolResultSemantics::NoChange
        } else {
            ToolResultSemantics::NewEvidence
        }
    }

    fn max_result_size(&self) -> usize {
        20_000
    }

    fn category(&self) -> ToolCategory {
        ToolCategory::Info
    }

    fn describe(&self, input: &Value) -> String {
        let pattern = input.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
        let raw_path = input.get("path").and_then(|v| v.as_str()).unwrap_or(".");
        format!("Grep '{}' in {}", pattern, raw_path)
    }
}

fn compact_grep_output(full: &str, cwd: &Path) -> String {
    if full.len() <= GREP_MODEL_RESULT_LIMIT {
        return full.to_string();
    }

    let mut group_index: BTreeMap<String, usize> = BTreeMap::new();
    let mut groups: Vec<(String, Vec<(usize, String)>)> = Vec::new();
    let mut total_matches = 0usize;
    for line in full.lines() {
        let Some((path, line_number, text)) = parse_grep_line(line) else {
            continue;
        };
        total_matches += 1;
        let path = display_path(path, cwd);
        let index = if let Some(index) = group_index.get(&path) {
            *index
        } else {
            let index = groups.len();
            group_index.insert(path.clone(), index);
            groups.push((path, Vec::new()));
            index
        };
        groups[index].1.push((line_number, text.to_string()));
    }

    if groups.is_empty() {
        return truncate_utf8(full, GREP_MODEL_RESULT_LIMIT).to_string();
    }

    let total_files = groups.len();
    let mut files: Vec<_> = groups.into_iter().collect();
    files.sort_by_key(|(path, matches)| (grep_file_priority(path), Reverse(matches.len())));

    let mut output = format!(
        "[Grep view compressed: {total_matches} matches in {total_files} files. \
         Full output is retained as a tool artifact.]\n\
         Files (source first):\n"
    );
    let listed_files = files.len().min(GREP_MAX_FILE_SUMMARY);
    for (path, matches) in files.iter().take(listed_files) {
        output.push_str(&format!("  {path} ({} matches)\n", matches.len()));
    }
    if total_files > listed_files {
        output.push_str(&format!("  ... {} more files\n", total_files - listed_files));
    }

    output.push_str("Representative matches:\n");
    let shown_files = files.len().min(GREP_MAX_FILES);
    for (path, matches) in files.iter().take(shown_files) {
        output.push_str(&format!("{path}\n"));
        for (line_number, text) in matches.iter().take(GREP_SNIPPETS_PER_FILE) {
            let snippet: String = text.trim().chars().take(GREP_SNIPPET_MAX_CHARS).collect();
            output.push_str(&format!("  {line_number}: {snippet}\n"));
        }
    }
    if total_files > shown_files {
        output.push_str(&format!(
            "[Showing representative matches from {shown_files} of {total_files} files. \
             Use a narrower Grep or Read selected files for details.]\n"
        ));
    }

    truncate_utf8(&output, GREP_MODEL_RESULT_LIMIT).to_string()
}

fn grep_file_priority(path: &str) -> u8 {
    let lower = path.to_ascii_lowercase();
    let file_name = lower.rsplit('/').next().unwrap_or(&lower);
    let is_test = lower.split('/').any(|part| {
        matches!(
            part,
            "test" | "tests" | "__tests__" | "fixture" | "fixtures" | "mock" | "mocks"
        )
    }) || file_name.contains(".test.")
        || file_name.contains(".spec.")
        || file_name.contains("_test.")
        || file_name.contains(".unit.");
    if is_test {
        2
    } else if lower.starts_with("docs/") || file_name.ends_with(".md") {
        1
    } else {
        0
    }
}

fn parse_grep_line(line: &str) -> Option<(&str, usize, &str)> {
    let bytes = line.as_bytes();
    for index in 0..bytes.len() {
        if bytes[index] != b':' {
            continue;
        }
        let mut end = index + 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == index + 1 || end >= bytes.len() || bytes[end] != b':' {
            continue;
        }
        let line_number = line[index + 1..end].parse().ok()?;
        return Some((&line[..index], line_number, &line[end + 1..]));
    }
    None
}

fn display_path(raw: &str, cwd: &Path) -> String {
    let path = Path::new(raw);
    let relative = path.strip_prefix(cwd).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

async fn try_ripgrep(
    cwd: &Path,
    pattern: &str,
    path: &str,
    glob_pattern: Option<&str>,
    case_insensitive: bool,
) -> Result<ToolResult, bbrs_sandbox::ProcessError> {
    let mut args = vec![pattern.to_string(), path.to_string(), "-n".to_string()];

    if let Some(g) = glob_pattern {
        args.push("--glob".to_string());
        args.push(g.to_string());
    }
    if case_insensitive {
        args.push("-i".to_string());
    }

    let output = bbrs_sandbox::bbrs::run_workspace_command(cwd, "rg", &args, &[], Some(EXTERNAL_GREP_TIMEOUT)).await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if output.exit_code == Some(1) && stdout.is_empty() {
        return Ok(ToolResult {
            content: "No matches found".to_string(),
            is_error: false,
        });
    }

    if output.exit_code != Some(0) && output.exit_code != Some(1) {
        return Ok(ToolResult {
            content: format!("rg error: {}", stderr),
            is_error: true,
        });
    }

    // Truncate to 250 lines (global limit, not per-file)
    let lines: Vec<&str> = stdout.lines().take(250).collect();
    Ok(ToolResult {
        content: lines.join("\n"),
        is_error: false,
    })
}

async fn try_grep(cwd: &Path, pattern: &str, path: &str, case_insensitive: bool) -> ToolResult {
    let (program, args) = if cfg!(windows) {
        let mut args = vec![
            "/S".to_string(),
            "/N".to_string(),
            "/R".to_string(),
            pattern.to_string(),
            format!("{}\\*", path.trim_end_matches(['\\', '/'])),
        ];
        if case_insensitive {
            args.push("/I".to_string());
        }
        ("findstr", args)
    } else {
        let mut args = vec!["-rn".to_string(), pattern.to_string(), path.to_string()];
        if case_insensitive {
            args.push("-i".to_string());
        }
        ("grep", args)
    };

    match bbrs_sandbox::bbrs::run_workspace_command(cwd, program, &args, &[], Some(EXTERNAL_GREP_TIMEOUT)).await {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            if stdout.is_empty() {
                ToolResult {
                    content: "No matches found".to_string(),
                    is_error: false,
                }
            } else {
                let lines: Vec<&str> = stdout.lines().take(250).collect();
                ToolResult {
                    content: lines.join("\n"),
                    is_error: false,
                }
            }
        }
        Err(e) => ToolResult {
            content: format!("grep failed: {}", e),
            is_error: true,
        },
    }
}

#[cfg(test)]
#[path = "grep_test.rs"]
mod grep_test;
