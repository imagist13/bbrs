<div align="center">

# bbrs

**一个 Rust 多模型 AI 编码智能体，也是 Buckyball 背后的 agent 引擎。**

bbrs 既可以作为独立 CLI 运行，也可以作为 SDK 嵌入宿主应用。它连接多种现代模型提供商，
调用真实的本地工具，并通过可重复的智能体循环完成编码任务。

[![CI](https://github.com/imagist13/bbrs/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/imagist13/bbrs/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · [快速开始](#快速开始) · [文档](#文档)

</div>

## bbrs 在 Buckyball 中的位置

[BBUI](https://github.com/imagist13/bb-studio) 是桌面壳，它使用
[`bb-agent-core`](https://github.com/imagist13/bb-agent-core)（`bbcore`）链接
bbrs 的各个 crate，并以 `bbdev` 身份把智能体提供给界面。

[Buckyball](https://github.com/DangoSys/buckyball) 提供芯片框架和工具链。宿主负责
Buckyball 专属的助手、规则、Skills 和 MCP 服务；bbrs 提供下面可复用的 agent 引擎。
如果要把 bbrs 嵌入其他宿主，请从
[JSON Stream Protocol](docs/json-stream-protocol.md) 开始。

## bbrs TUI

![bbrs 终端界面](docs/assets/tui-preview.svg)

<p align="center"><sub>bbrs TUI 的 mock 模式，展示流式输出和文件修改授权。</sub></p>

TUI 把 bbrs 事件组织成一个专注的终端工作区。对话、工具活动和文件修改会一起呈现，
受保护的操作执行前会请求确认。

可以直接使用仓库中的界面连接本地构建的引擎：

```bash
cd tui
bun install --frozen-lockfile
bun run start -- --bbrs-bin ../target/release/bbrs
```

也可以使用打包后的 `buckyball` 应用，由它启动内置的 `buckyball-core`，也就是 bbrs
引擎。两种方式使用同一个 Rust 引擎和 JSON 流协议。

## 快速开始

### 使用 bbrs CLI

仓库为源码构建固定使用 Rust 1.96.1。

```bash
cargo build --release -p bbrs-cli
./target/release/bbrs config init
./target/release/bbrs config path
```

执行任务，或进入交互式 REPL：

```bash
./target/release/bbrs "检查这个仓库并说明它的架构"
./target/release/bbrs
```

配置格式和完整命令行参数见 [快速开始](docs/getting-started.md)。

### 从源码运行 TUI

TUI 需要 Bun 1.4.4。

```bash
cd tui
bun install --frozen-lockfile
bun run start -- --bbrs-bin ../target/release/bbrs
```

Windows 下可以指定可执行文件：

```powershell
$env:BBRS_BIN = "D:\path\to\bbrs\target\release\bbrs.exe"
bun run start
```

运行 `bun run mock` 可以在不配置模型提供商的情况下查看界面。

### 安装完整终端应用

从 [GitHub Releases](https://github.com/imagist13/bbrs/releases) 下载对应平台的
压缩包并解压，Windows 运行 `install.ps1`，Linux 和 macOS 运行 `install.sh`。
安装后的 `buckyball` 包含 bbrs TUI 和引擎，目标机器不需要安装 Rust 或 Bun。

从源码生成这个安装包：

```bash
bun run tui/scripts/package.ts
```

## 能力

- Anthropic、OpenAI 兼容接口、AWS Bedrock 和 Google Vertex AI
- 流式智能体循环、本地工具、子智能体、计划模式和 Hooks
- 文件编辑、命令执行、代码搜索、图片查看和 MCP 工具
- Skills、项目指令、长期记忆和分层配置
- 会话保存与恢复，以及多阶段上下文压缩
- 通过 `ProviderCompat` 配置不同模型提供商的行为
- 独立 CLI、JSON 流宿主协议和配套 TUI

## 文档

- [快速开始](docs/getting-started.md) — 安装、命令和配置
- [模型提供商与认证](docs/providers.md) — 提供商、profile、OAuth、Bedrock 和 Vertex AI
- [内置工具](docs/tools.md) — 本地工具和智能体工具
- [MCP](docs/mcp.md) — 外部工具服务和传输方式
- [Skills](docs/skills.md) — 可复用指令、变量替换、激活条件和权限
- [高级功能](docs/advanced.md) — 子智能体、Hooks、记忆、计划模式和上下文压缩
- [JSON Stream Protocol](docs/json-stream-protocol.md) — 宿主集成协议
- [故障排查](docs/troubleshooting.md) — 常见问题和恢复方式

## 开发与 CI

<details>
<summary>测试、类型检查和构建</summary>

```bash
just test-ci

cd tui
bun install --frozen-lockfile
bun run lint
bun run test
bun run build
```

每次拉取请求和推送到 `main` 时，GitHub Actions 都会在 Linux、macOS 和 Windows
上运行 Rust 检查、完整的 TUI 测试集以及 TUI 生产构建。工作流也可以手动启动。

</details>

## 许可证

bbrs 使用 [Apache-2.0](LICENSE) 许可证。TUI 使用 MIT 许可证，见
[tui/LICENSE](tui/LICENSE)。
