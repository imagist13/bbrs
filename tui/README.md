# bbrs-tui

`bbrs-tui` is the Ink terminal interface for the bbrs coding agent.

The project is forked from the MIT-licensed
[mini-kode](https://github.com/minmaxflow/mini-kode) project and adapted so
the presentation layer talks to `bbrs --json-stream` instead of using
mini-kode's OpenAI agent implementation.

The original mini-kode copyright and license remain in `LICENSE`.

## Run

```bash
bun install
bun run mock
```

Use a locally built bbrs binary:

```powershell
$env:BBRS_BIN = "D:\path\to\bbrs.exe"
bun run start
```

Additional arguments are forwarded to the bbrs child process:

```powershell
bun run start -- --bbrs-bin D:\path\to\bbrs.exe --provider openai --model gpt-5
```

## Package

Package the terminal interface together with the Rust engine:

```powershell
bun run scripts/package.ts
```

The archive in the repository's `dist/` directory contains the public
`buckyball` launcher and its internal `buckyball-core` engine. The compiled
launcher locates the engine beside itself, so users do not need Node, Bun,
Rust, or a separate `BBRS_BIN` setting. `--bbrs-bin` and `BBRS_BIN` remain
available for development and troubleshooting.

## Development

```bash
bun install --frozen-lockfile
bun run lint
bun run test
bun run build
```

`bun run test` runs all Vitest suites, including the UI component tests under
`src/`. The same type-check, test, and build commands run in GitHub Actions on
Windows, macOS, and Linux.

The bbrs integration lives under `src/bbrs`. The Ink components in `src/ui`
remain close to their upstream mini-kode structure so future upstream fixes
are easier to compare and port.
