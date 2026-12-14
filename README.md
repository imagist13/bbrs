<div align="center">

# bbrs

**A Rust multi-provider AI coding agent, and the agent engine behind Buckyball.**

bbrs runs as a standalone CLI and as an embeddable SDK. It connects to modern
LLM providers, works with real local tools, and completes coding tasks in a
repeatable agent loop.

[![CI](https://github.com/imagist13/bbrs/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/imagist13/bbrs/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · [Quick start](#quick-start) · [Documentation](#documentation)

</div>

## bbrs in the Buckyball stack

[BBUI](https://github.com/imagist13/bb-studio) is the desktop shell. It uses
[`bb-agent-core`](https://github.com/imagist13/bb-agent-core) (`bbcore`), which
links the bbrs crates and exposes the agent to the UI as `bbdev`.

[Buckyball](https://github.com/DangoSys/buckyball) supplies the chip framework
and toolchain. The host provides Buckyball-specific assistants, rules, skills,
and MCP servers; bbrs supplies the reusable agent engine underneath them. For
embedding bbrs in another host, use the
[JSON Stream Protocol](docs/json-stream-protocol.md).

## bbrs TUI

![bbrs terminal interface](docs/assets/tui-preview.svg)

<p align="center"><sub>The bbrs TUI in mock mode, showing streamed output and an edit approval request.</sub></p>

The TUI turns bbrs events into a focused terminal workspace. It shows the
conversation, tool activity, and file changes together, and asks for approval
before protected actions.

Use it directly from the repository with a locally built engine:

```bash
cd tui
bun install --frozen-lockfile
bun run start -- --bbrs-bin ../target/release/bbrs
```

Or use the packaged `buckyball` application, which starts its bundled bbrs
engine as `buckyball-core`. Both forms use the same Rust engine and JSON stream
protocol.

## Quick start

### Use the bbrs CLI

The repository pins Rust 1.96.1 for source builds.

```bash
cargo build --release -p bbrs-cli
./target/release/bbrs config init
./target/release/bbrs config path
```

Run a task or start the interactive REPL:

```bash
./target/release/bbrs "Inspect this repository and explain its architecture"
./target/release/bbrs
```

See [Getting Started](docs/getting-started.md) for configuration and the full
CLI reference.

### Run the TUI from source

The TUI requires Bun 1.4.4.

```bash
cd tui
bun install --frozen-lockfile
bun run start -- --bbrs-bin ../target/release/bbrs
```

On Windows, point `BBRS_BIN` to the built executable:

```powershell
$env:BBRS_BIN = "D:\path\to\bbrs\target\release\bbrs.exe"
bun run start
```

Use `bun run mock` to explore the interface without configuring a model
provider.

### Install the integrated terminal application

Download the platform archive from
[GitHub Releases](https://github.com/imagist13/bbrs/releases), extract it, and
run `install.ps1` on Windows or `install.sh` on Linux and macOS. The installed
`buckyball` command includes the bbrs TUI and engine; Rust and Bun are not
needed on the target machine.

To build that archive from source:

```bash
bun run tui/scripts/package.ts
```

## Capabilities

- Anthropic, OpenAI-compatible APIs, AWS Bedrock, and Google Vertex AI
- Streaming agent loops with local tools, sub-agents, plan mode, and hooks
- File editing, shell execution, code search, image viewing, and MCP tools
- Skills, project instructions, persistent memory, and cascading configuration
- Session save/resume and multi-stage context compaction
- Provider behavior configured through `ProviderCompat`
- Standalone CLI, JSON stream host protocol, and the companion TUI

## Documentation

- [Getting Started](docs/getting-started.md) — installation, commands, and configuration
- [Providers & Auth](docs/providers.md) — providers, profiles, OAuth, Bedrock, and Vertex AI
- [Built-in Tools](docs/tools.md) — local and agent tools
- [MCP Integration](docs/mcp.md) — external tool servers and transports
- [Skills](docs/skills.md) — reusable prompts, substitution, activation, and permissions
- [Advanced Features](docs/advanced.md) — sub-agents, hooks, memory, plan mode, and compaction
- [JSON Stream Protocol](docs/json-stream-protocol.md) — host integration
- [Troubleshooting](docs/troubleshooting.md) — common errors and recovery

## Development and CI

<details>
<summary>Tests, type-checks, and builds</summary>

```bash
just test-ci

cd tui
bun install --frozen-lockfile
bun run lint
bun run test
bun run build
```

GitHub Actions runs the Rust checks, the complete TUI test suite, and the TUI
production build on Linux, macOS, and Windows for pull requests and pushes to
`main`. The workflow can also be started manually.

</details>

## License

bbrs is licensed under [Apache-2.0](LICENSE). The TUI is licensed under MIT;
see [tui/LICENSE](tui/LICENSE).
