# Context Memory

`context_memory` is bbrs's single memory subsystem. Its model follows
OpenCode's keyed, versioned instruction state:

- memory sources have stable keys and scopes;
- content is stored once in a content-addressed blob store;
- a session stores only the baseline and current key-to-hash maps;
- changes are rendered as keyed upserts and removals;
- compaction starts a new epoch and replaces the old baseline.

The module deliberately does not know about conversations, tools, completion
checks, or compaction thresholds. The agent layer discovers `AGENTS.md` and
Markdown memory files, calls `sync`, and decides where the initial baseline
and update notices belong in a provider request.

## Modules

| File | Responsibility |
|---|---|
| `model.rs` | keys, scopes, sources, hashes, and changes |
| `state.rs` | session baseline, current snapshot, and epoch transitions |
| `session.rs` | synchronization and rendering facade |
| `store.rs` | persistent or in-memory content-addressed blobs |
| `error.rs` | public error type |

Long-lived Markdown files remain the authoring format. No Frame store, Card
store, `CompleteTask` evidence protocol, or model-callable `Memory` tool is
part of this subsystem.
