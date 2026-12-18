# Bundled Tools

The agent includes a core local tool suite and agent-level helpers. The LLM automatically selects and invokes them based on the task. MCP servers can add more tools at runtime.

| Tool | Function | Concurrent |
|------|----------|------------|
| **Read** | Read file contents (with line numbers) | Yes |
| **Write** | Write files (auto-creates directories) | No |
| **Edit** | Precise string replacement | No |
| **ExecCommand** | Execute shell commands | No |
| **ExecOutput** | Read incremental output from a managed command | Yes |
| **ExecStop** | Stop a managed command and its children | Yes |
| **Grep** | Regex search file contents (via ripgrep) | Yes |
| **Glob** | Find files by pattern matching | Yes |
| **TodoWrite** | Publish the explicit task plan and statuses | No |
| **ViewImage** | Load a local JPEG, PNG, GIF, or WebP image for model inspection | Yes |
| **Spawn** | Spawn sub-agents for parallel tasks | No |
| **ToolSearch** | Load schemas for deferred tools | Yes |

---

## Read

Read file contents with line numbers, similar to `cat -n`.

- Supports `offset` and `limit` parameters for reading file slices
- Auto-detects binary files
- Output format: line-numbered text

## Write

Write content to a file atomically.

- Atomic write: writes to a temp file first, then renames
- Auto-creates parent directories

## Edit

Find and replace exact strings in a file.

- Matches `old_string` exactly and replaces with `new_string`
- Requires a unique match by default; errors on multiple matches
- Use `replace_all` to replace all occurrences

## ExecCommand

Execute a shell command and return the result.

- Runs in the foreground until the process exits. stdout and stderr stream to
  the user while it runs but are returned to the model only as the final tool
  result.
- Interrupting the tool call terminates the command and its child processes.
- An optional hard `max_runtime_ms` (max 600 seconds) terminates the process
  when its lifetime limit is reached. Omit it for normal commands.
- `background: true` is only for processes the user explicitly wants to keep
  running. It returns a `job_id` immediately for use with `ExecOutput` and
  `ExecStop`.
- `verify: true` marks a successful foreground test, build, lint, typecheck,
  or focused check as verification for the latest workspace edits.

## ExecOutput

Read new output from an explicitly backgrounded managed command.

- Pass the `job_id` and the previous `NEXT CURSOR`
- `wait_ms` waits for new output or completion without terminating the process
- Final status, exit code, and retained output remain available after completion
- Output omitted because of retention limits is reported explicitly

## ExecStop

Stop a running managed command and its child processes.

- Terminates the process tree using the platform process-group or job object
- Stopping an already completed job has no effect

## Grep

Search file contents with regular expressions.

- Uses `rg` (ripgrep) when available, falls back to `grep -rn`
- Supports glob filtering and case-insensitive search
- Results limited to 250 lines
- Results above 12 KB are presented to the model as a bounded hit summary with
  match/file counts and source-first representative lines; tests and fixtures
  are ranked after implementation files. The complete retained output stays in
  the artifact store instead of being resent on every model turn

## Glob

Find files matching a glob pattern.

- Standard glob patterns (e.g., `**/*.rs`)
- Results sorted by modification time (newest first)
- Returns up to 100 files

## TodoWrite

Publish or replace the explicit plan for the current request.

- Each item has `content` and a status of `pending`, `in_progress`,
  `completed`, or `blocked`; at most one item may be `in_progress`.
- The list is stored in the session and injected as current runtime context,
  so it survives compaction and resume.
- Pending or in-progress items prevent a premature final response once. The
  runtime injects a completion guard and lets the model continue in the same
  run without asking the user to confirm again.
- A blocked item records a concrete blocker and does not count as unfinished.

## ViewImage

Load a supported local image and attach it to the next model turn.

- Accepts an absolute file path
- Supports JPEG, PNG, GIF, and WebP files up to 20 MB
- Validates that the file content matches its extension

## Spawn

See [Sub-Agent Spawning](advanced.md#sub-agent-spawning) in the Advanced Features guide.

## ToolSearch

Load full schemas for deferred tools so the LLM can invoke them. Deferred bundled or MCP tools are registered without their full parameter schemas until the LLM calls ToolSearch.

- Search by tool name or a keyword from its description
- Returns the full schemas of all matching deferred tools

Skills are exposed through the **Skill** tool. When plan mode is enabled, **EnterPlanMode** and **ExitPlanMode** are also registered. See [Skills](skills.md) and [Plan Mode](advanced.md#plan-mode) for details.

---

## How It Works

```
User input → Build request (system prompt + history + tool definitions)
           → Stream LLM API response
           → Output text to stdout in real-time
           → If LLM returns tool_use → confirm → execute → send result back
           → Loop until LLM stops calling tools
           → Output final reply → save session
```

- Concurrent-safe tools (Read, Grep, Glob, ViewImage) execute in parallel
- Non-concurrent tools (Write, Edit, ExecCommand) execute sequentially
- Tool output is auto-truncated to prevent context window overflow
- Tool output can be compacted (see [Output Compaction](advanced.md#output-compaction))

## Tool Descriptions

Each built-in tool includes a detailed description and usage guidance that is injected into the system prompt. These descriptions help the LLM select the right tool and use it effectively — for example, preferring Grep over ExecCommand for content search, or using Edit instead of Write for modifications.
