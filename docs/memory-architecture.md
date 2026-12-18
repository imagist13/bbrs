# Context Memory Architecture

bbrs uses one keyed context-memory subsystem for file-backed memory. The design
follows OpenCode's instruction-state model while keeping bbrs's existing
Markdown authoring format.

## Boundaries

- **Context memory** owns persistent rules, preferences, project notes, and
  explicit session context.
- **Conversation** owns user requests, assistant turns, and tool exchanges.
- **Compaction** shortens the agent-visible conversation without deleting
  context memory.

Frame logs, Cards, `RecallContent`, evidence inference, and the `CompleteTask`
protocol are not part of the memory architecture.

## Data Model

```text
ContextSource
  key      stable logical name, for example memory/project_notes.md
  scope    user | project | session
  content  UTF-8 text

ContextMemoryState
  initialized
  epoch
  epoch_start_seq
  through_seq
  initial  BTreeMap<key, ContextEntry>
  current  BTreeMap<key, ContextEntry>

ContextEntry
  scope
  hash     SHA-256 of the source content
```

Content-addressed blobs live under the session store's `context-blobs/`
directory. Session state contains hashes, not duplicate content.

## Request Lifecycle

1. Before each run, the agent scans the project memory directory and workspace
   instruction files, including descendant `AGENTS.md` files in bounded,
   non-generated directories.
2. Each Markdown file becomes a keyed source. Paths are normalized and sorted
   so rendering is deterministic across filesystems.
3. Content is written to the content-addressed blob store.
4. On the first synchronization, non-instruction memory becomes the system
   baseline. Workspace instructions are injected once per epoch as a mandatory
   context message immediately before the user request, improving recency for
   smaller models without duplicating tokens on every tool round.
5. Later synchronizations compare the new snapshot with `current`. Unchanged
   sources consume no tokens.
6. New or changed keys produce one context-origin message containing only
   those values. Removed keys produce an explicit removal notice.
7. Context notices carry their epoch and machine-readable changes so a
   historical fork can replay the exact memory state at its boundary.

The baseline stays stable within an epoch. Mid-epoch changes do not rebuild
the system prompt and therefore do not invalidate the prompt cache.

## Prompt Cache Stability

Memory optimization also preserves the provider's cacheable request prefix:

- The system prompt contains only model and configuration data that is stable
  across workspaces. Working directory, date, shell, and platform facts are
  rendered as one runtime-context message after the system/tool prefix.
- Coding tool definitions stay fixed across background-command transitions.
  Controls such as `ExecOutput` and `ExecStop` are advertised from the start
  instead of being added after work begins.
- Tool results remain verbatim while the request fits its input budget.
  Results are only replaced with artifact references when eviction is
  required; eviction then creates headroom so the prefix does not change on
  every following turn.
- Projection uses a separate working-set budget (`compact.working_set_pct`,
  default 30% of usable input) before the hard context limit. Eviction retains
  the newest protected results, drops older bodies back to 75% of that working
  set, and leaves whole-turn pruning for the hard limit. This bounds cumulative
  input tokens without sacrificing the complete artifact history.
- Context-memory changes append keyed notices. They do not rewrite the
  baseline or earlier messages inside an epoch.

Compaction and budget-driven eviction are explicit cache boundaries. Between
boundaries, new turns should extend the previous request instead of editing
its prefix.

## Compaction

Compaction and context memory remain independent:

1. Compaction replaces old agent-visible conversation messages with its
   summary.
2. A new context epoch begins.
3. `current` becomes the new `initial` baseline.
4. The next request receives the current context once in its system context.
5. Context notices from previous epochs are not replayed.

## Persistence and Recovery

The session `state.json` stores messages and `ContextMemoryState` together.
Blobs are immutable and written before the session update, so an interrupted
write can leave only unreferenced blobs. Synchronization is idempotent and
repairs missing references on the next run.

Fork at HEAD copies the session state and reuses shared blobs. Fork at an
earlier turn starts from the current epoch baseline and replays only the
surviving context notices from that epoch.

## Deleted Runtime

The hard switch removes:

- the old `bbrs-memory` prompt renderer;
- immutable working-memory frames and `frames.jsonl`;
- artifact/evidence/outcome auto-recording;
- duplicate-read and completion policies;
- the `CompleteTask` control tool;
- Card and keyword-retrieval remnants.
