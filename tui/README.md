# bbrs TUI

This directory contains the React + Ink terminal UI for bbrs.

The terminal presentation is an Ink-based fork adapted from the MIT-licensed
mini-kode UI. See `THIRD_PARTY_NOTICES.md`.

```text
tui/
├── package.json
├── bun.lock
├── tsconfig.json
├── src/
│   ├── main.tsx
│   ├── app.tsx
│   ├── protocol/
│   ├── runtime/
│   ├── state/
│   ├── services/
│   ├── components/
│   └── theme/
└── tests/
    ├── components/
    ├── protocol/
    ├── runtime/
    └── state/
```

The UI never imports provider, tool, MCP, or agent internals. It communicates
with `bbrs --json-stream` over NDJSON.

`src/components` and `src/theme` form the reusable presentation layer. They
receive view models and callbacks and do not know about child processes or the
Rust Agent internals.

## Development

```bash
cd tui
bun install
bun run mock
```

The mock runtime exercises streaming text, tool approvals, Markdown, and
terminal keyboard handling without requiring an API key.

Run against the local Rust binary:

```bash
cd tui
BBRS_BIN=/path/to/bbrs bun run start
```

PowerShell:

```powershell
$env:BBRS_BIN = "D:\path\to\bbrs.exe"
bun run start
```

Pass normal bbrs launch arguments after the script delimiter:

```bash
bun run start -- --resume latest
```

## Checks

```bash
bun run typecheck
bun test
bun run build
```

All TypeScript tests live under `tests/`.
