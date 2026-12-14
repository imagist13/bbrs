# bbrs

A Rust-based LLM tool-use agent. It runs as a standalone CLI and as the embedded engine of the Buckyball AI workbench (BBUI). It connects to LLM APIs, autonomously invokes local tools (file I/O, shell, search, etc.), and completes tasks end-to-end.

> **Fork notice:** bbrs is a fork of [iOfficeAI/aionrs](https://github.com/iOfficeAI/aionrs)
> at tag `v0.2.11` (commit `8e61a90`), maintained for the Buckyball vertical agent.
> Licensed under Apache-2.0; upstream attribution and history are preserved.

## Role in BBUI

[BBUI](https://github.com/imagist13/bb-studio) is the desktop shell. It spawns
[`bb-agent-core`](https://github.com/imagist13/bb-agent-core) (`bbcore`), which links the
`bbrs-*` crates and exposes the engine to the UI as the `bbdev` agent.

- **`bb-studio`** — Electron desktop shell: chat, EDA workbench, ACP host.
- **`bb-agent-core`** — local runtime (`bbcore`): REST + WebSocket, MCP, skills, assistants, teams.
- **`bbrs`** (this repo) — agent engine: loop, providers, tools, MCP client, sessions.
- **[Buckyball](https://github.com/DangoSys/buckyball)** — chip framework and toolchain; supplies the `bbdev_*` MCP tools the agent drives.

`bb-agent-core` pins this repository by git tag `v0.1.0` and depends directly on
`bbrs-agent`, `bbrs-providers`, `bbrs-types`, `bbrs-protocol`, `bbrs-config`, and
`bbrs-mcp`; the remaining engine crates come in transitively (11 total, `bbrs-cli`
excluded). The crate `version` fields still read `0.2.11` from the upstream baseline —
the git tag is what pins the source. In BBUI, the engine's persisted identifier is
`bbrs` and its display name is `bbdev`.

The host, not the engine, supplies the Buckyball-specific content: the `buckyball`
assistant and its rules, the 17 Buckyball skills, and the `bbdev` / `waveform` MCP
servers. For host integration, see [JSON Stream Protocol](docs/json-stream-protocol.md).

## Features

- **Multi-provider** — Anthropic, OpenAI (and compatibles like DeepSeek/Ollama/Gemini), AWS Bedrock, Google Vertex AI
- **ProviderCompat layer** — Configuration-driven compatibility for provider quirks (no hardcoded conditionals)
- **Reasoning model support** — Configurable thinking and reasoning effort for supported models
- **Local tool suite** — Read, Write, Edit, ExecCommand, Grep, Glob, ViewImage, and Spawn (sub-agents), plus Skills, plan mode, and deferred tool discovery
- **OpenAI Responses API** — Use either Chat Completions or Responses through the compatibility layer
- **MCP client** — Connect to any [Model Context Protocol](https://modelcontextprotocol.io/) server (stdio / SSE / streamable-http)
- **Dynamic MCP injection** — Host clients can inject MCP servers at runtime via the [JSON stream protocol](docs/json-stream-protocol.md)
- **Skills** — Named prompt snippets with variable substitution, shell expansion, conditional activation, and per-skill model/permission overrides (see [docs/skills.md](docs/skills.md))
- **Hook system** — Event-driven automation on tool lifecycle (auto-format, lint, audit)
- **Sub-agent spawning** — Parallel task execution via the Spawn tool
- **Session persistence** — Save and resume conversation history
- **Persistent memory** — Project-specific memory with auto-indexing across sessions (see [docs/advanced.md](docs/advanced.md#memory-system))
- **Plan mode** — Read-only exploration mode for designing implementation plans before coding (see [docs/advanced.md](docs/advanced.md#plan-mode))
- **Context compression** — Three-tier automatic compaction: microcompact, autocompact, emergency (see [docs/advanced.md](docs/advanced.md#context-compression))
- **Output compaction** — Configurable output compression (off/safe/full) with TOON encoding (see [docs/advanced.md](docs/advanced.md#output-compaction))
- **File state cache** — LRU cache with read deduplication and write tracking
- **Prompt caching** — Anthropic cache_control for up to 90% cost reduction
- **Profile inheritance** — Named profiles with `extends` for quick provider/model switching
- **OAuth login** — Use Claude.ai subscription directly, no API key needed
- **AGENTS.md injection** — Hierarchical loading of project instructions with @include support

## Quick Start

```bash
# Build from source
cargo build --release

# Generate default config, then add your API key
./target/release/bbrs config init
# Edit the generated config (run `bbrs config path` to find it)

# Single-shot mode
bbrs "Read Cargo.toml and explain the dependencies"

# Interactive REPL
bbrs

# Full CLI reference
bbrs --help
```

### Package the complete terminal application

The distributable application includes both the terminal interface and its
Rust engine:

```bash
bun run tui/scripts/package.ts
```

On Windows this writes `dist/buckyball-v<version>-win32-x64.zip`; Linux and
macOS write a matching `.tar.gz`. Extract the archive, then install it once:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

On Linux and macOS run `./install.sh` instead. Open a new terminal and run
`buckyball` from any directory. The installed launcher starts the bundled
`buckyball-core` automatically. The installer adds the Windows application
directory to the user PATH; on Linux and macOS it installs a `buckyball`
command in `~/.local/bin`. Rust and Bun are needed only for packaging, not on
the target machine.

The GitHub Release workflow uses the same packager for all supported targets.

## Runtime Limits

`max_turns` is the broad model-turn limit per run. It is unset by default,
so runs have no broad model-turn limit unless you configure one. Set it to
`0` to explicitly disable the broad limit. `max_tool_call_malformed_turns`
stops repeated same tool-call-malformed rounds earlier; it defaults to `3`.
`max_tool_call_failure_turns` finalizes repeated failed tool-call patterns
based on failed tool names and inputs, regardless of assistant text or
successful sibling calls in the same round; it also defaults to `3`. The
failure guard additionally detects consecutive all-error rounds and short
repeating call cycles. Set either guard to `0` to disable that breaker and
rely on `max_turns` if a broad turn limit is configured.

See [Core Concepts](docs/core-concepts.md) for the distinction between runs,
turns, tool rounds, and tool calls.

```toml
[default]
max_turns = 20  # optional broad model-turn limit
max_tool_call_malformed_turns = 3
max_tool_call_failure_turns = 3

# Profile names are user-defined; this is not a built-in profile.
[profiles.my-weak-provider]
max_turns = 10
max_tool_call_malformed_turns = 2
max_tool_call_failure_turns = 2
```

CLI override:

```bash
bbrs --max-turns 10 "Run the task"
bbrs --max-tool-call-malformed-turns 2 "Run the task"
bbrs --max-tool-call-failure-turns 2 "Run the task"
```

## Architecture

```
┌──────────────────────────────────────────────────────────────┐
│                      main.rs (CLI / REPL)                    │
├──────────────────────────────────────────────────────────────┤
│  Config          │  Engine (agent loop)  │  Session Manager  │
│  (3-level merge) │  streaming + tools    │  save / resume    │
├──────────────────┼───────────────────────┼───────────────────┤
│  Providers       │  Tool Registry        │  Hook Executor    │
│  ├ Anthropic     │  ├ Local + agent tools│  ├ pre_tool_use   │
│  ├ OpenAI        │  ├ MCP tools (N)      │  ├ post_tool_use  │
│  ├ Bedrock       │  └ Plan Mode tools    │  └ stop           │
│  └ Vertex AI     │                       │                   │
│                  │  MCP Client           │  Memory System    │
│  ProviderCompat  │  ├ Stdio transport    │  (per-project)    │
│  (compat layer)  │  ├ SSE transport      │                   │
│                  │  └ HTTP transport     │  Sub-Agent        │
│  Compact Engine  │                       │  Spawner          │
│  ├ Microcompact  │  File State Cache     │                   │
│  ├ Autocompact   │  (LRU)                │  Output Compactor │
│  └ Emergency     │                       │  (off/safe/full)  │
└──────────────────┴───────────────────────┴───────────────────┘
```

## Documentation

| Document | Description |
|----------|-------------|
| [Getting Started](docs/getting-started.md) | Installation, CLI reference, configuration, usage examples |
| [Built-in Tools](docs/tools.md) | Detailed reference for bundled local and agent tools |
| [MCP Integration](docs/mcp.md) | Model Context Protocol client setup and usage |
| [Providers & Auth](docs/providers.md) | Multi-provider config, profiles, Bedrock, Vertex, OAuth |
| [Advanced Features](docs/advanced.md) | Sub-agents, hooks, prompt caching, VCR, AGENTS.md |
| [Troubleshooting](docs/troubleshooting.md) | Common errors and solutions |
| [JSON Stream Protocol](docs/json-stream-protocol.md) | Host integration protocol (`--json-stream` mode) |

## Supported Providers

| Provider | Auth | Notes |
|----------|------|-------|
| Anthropic | API Key / OAuth | Prompt caching, streaming, vision |
| OpenAI | API Key | Reasoning models (`o1`/`o3`), compatible with DeepSeek, Qwen, Ollama, Gemini, vLLM |
| AWS Bedrock | SigV4 | Regional endpoints, AWS credential chain, schema sanitization, actionable error hints |
| Google Vertex AI | GCP OAuth2 / Service Account | Metadata server auto-detection |

## ProviderCompat

All provider-specific behaviors are driven by the `ProviderCompat` configuration layer — no hardcoded URL or model-name checks. Each provider type has sensible defaults; override any field via config:

```toml
[providers.my-openai.compat]
max_tokens_field = "max_completion_tokens"   # Field name for max tokens
merge_assistant_messages = true              # Merge consecutive assistant messages
clean_orphan_tool_calls = true               # Remove tool_use without tool_result
dedup_tool_results = true                    # Deduplicate same tool_call_id results
ensure_alternation = false                   # Insert filler for user/assistant alternation
merge_same_role = false                      # Merge consecutive same-role messages
sanitize_schema = false                      # Bedrock-style schema sanitization
strip_patterns = ["<think>", "</think>"]     # Strip text patterns from history
auto_tool_id = false                         # Auto-generate missing tool IDs
api_path = "/v1/chat/completions"            # Custom chat completions endpoint path
```

Provider defaults: **Anthropic/Vertex** — alternation, merge, auto tool ID; **Bedrock** — same + schema sanitization; **OpenAI** — assistant merge, orphan cleanup, dedup.

## License

Apache-2.0
