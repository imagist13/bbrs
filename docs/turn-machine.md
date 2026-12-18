# Durable Agent Runs

An agent run has three separate representations:

1. `RunState` is the durable control checkpoint. It records the model-request
   budget, current phase, pending tool round, completed result references,
   Retry/failure counters, semantic no-progress state, and terminal reason.
2. `ExecutionLog` is append-only. Conversation messages, model tool calls,
   committed tool results, and runtime controls are immutable records.
3. `ArtifactStore` retains tool outputs by content digest. A result record
   points at an artifact; removing output from a prompt never deletes it.

`AgentEngine` performs I/O around pure `RunState` transitions. Provider calls,
approval, tool execution, and output events stay in the engine/runtime layer.
The session stores all three representations as optional, defaulted fields so
sessions written by older versions still deserialize. A legacy session seeds
the execution log from its existing `messages`.

## Request projection

Every provider request is built by projecting a bounded view from the
execution log and artifacts. Projection may replace an old tool result with an
artifact reference or remove older whole turns, but it does not rewrite the
source records.

Tool-local deduplication is part of this boundary. When a projected request
omits a result, the engine calls the producing tool's context invalidation
hook. A later `Read` therefore returns file content rather than claiming the
file is unchanged relative to a result the model can no longer see. A
successful LLM summary invalidates every old result cache because the summary
contains new text, not the original result blocks.

## Tool results and progress

Completed calls carry a `ToolResultSemantics` value:

- `new_evidence`
- `state_changed`
- `verification`
- `no_change`
- `failure`

For `Read`, progress is based on structured line evidence rather than result
text or artifact digests. Each completed read records path, file version,
inclusive line range, total line count, and artifact id. The run keeps the
union of covered ranges for each file/version:

- a range with at least one uncovered line is `new_evidence`;
- a contained or overlapping range is `no_change`, even if line numbers make
  the result bytes different;
- a changed file version starts a new coverage set;
- retrieving a range after its content left the prompt does not count as a new
  discovery.

Repeated low-yield reads escalate per file/version. After two rounds the model
receives targeted coverage and overlap metrics; after three, further reads of
the saturated version are rejected; a blocked continuation or the fourth
low-yield round moves the next model request into tool-free convergence,
requiring confirmed findings, gaps, and a next action. New evidence or a file
modification resets that file's low-yield sequence.

Runtime controls are stored in the execution log with
`origin = runtime_control`. They are projected to the model but are never
added to the session's user conversation or UI-visible message list.

## Explicit work and completion obligations

The model may publish a plan with `TodoWrite`. An empty or absent todo list
means the runtime has no declared task items and does not invent any.

When a non-empty plan exists:

- `pending` and `in_progress` items are unfinished obligations;
- `completed` and `blocked` items do not block a final response;
- a premature final response is rejected once in the same run and the model
  receives a completion-guard control listing the unfinished items.

The todo list is persisted on the session and projected as current runtime
context, so a continuation after restart or compaction still sees the same
work state. It is an explicit model-authored plan, not a hidden phase inferred
from tool calls.

Successful `Edit` and `Write` calls set a pending-verification obligation.
Only a successful foreground `ExecCommand` marked with `verify=true` clears
it. Read, Grep, `git status`, failed commands, and background jobs do not
count as verification. A final answer with verification still pending receives
one completion-guard correction in the same run.

## Write-ahead tool execution

Before executing a tool round, the engine changes `RunState` to
`ExecutingTools` with a serialized pending call list and saves the session.
Pending state is therefore durable before an approval wait or side effect.
After execution, results and artifact references are committed together in
the state transition.

On resume, an uncommitted pending round is never replayed automatically. Its
calls become explicit `uncertain` failure results telling the model that the
operation may have started, which is safe for tools without exactly-once
support. Read-only retries may be added later as an explicit tool capability;
the default recovery policy remains conservative.

## Run safety and rollback

Each run records the original bytes of every workspace file targeted by the
structured `Edit` or `Write` tools. Provider failures, cancellation, exhausted
run budgets, unfinished Todo items, and missing verification roll those files
back before control returns to the host. Before committing a successful run,
the journal validates that edited files remain valid UTF-8 and did not gain
replacement characters.

Direct shell file rewrites (`Set-Content`, `Out-File`, `sed -i`,
`writeFileSync`, shell redirection into a file, and similar operations) are
rejected by the safety guard because they bypass both UTF-8 validation and the
edit journal. Workspace edits must use `Edit` or `Write`.

## Execution control boundaries

`RunPhase` describes mechanical execution around one provider call. The
runtime does not infer whether the user asked for analysis or implementation
from tool names, read counts, or conversational keywords, and it does not
remove read tools after an arbitrary exploration budget. Those decisions
belong to the model and any explicit plan/todo the user and model have agreed
on.

The runtime only enforces facts it can prove:

- a malformed or failed tool loop is stopped or finalized from its concrete
  failure history;
- repeated low-yield reads of an unchanged file range escalate and eventually
  block that saturated range;
- semantic no-progress rounds produce bounded steering;
- write-ahead checkpoints prevent interrupted side effects from being replayed.

These controls remain independent across user runs and do not introduce a
hidden task list or inferred workflow stage.

## Budget and termination

The model-request budget is checked and consumed before a provider call. A run
may reserve capacity for an explicitly requested finalization, but exhausting
normal turns never schedules another full model request implicitly. The
terminal checkpoint records the concrete reason (`max_turns`, `max_tokens`,
repeated failure, provider failure, and so on). Omitting `max_turns` uses a
hard safety default of 32; setting it to 0 is an explicit unlimited override.

## Tool profiles

Tool profiles control model exposure and remain separate from run state:

| Profile | Model-visible tools |
|---|---|
| `coding` | Read, Write, Edit, ExecCommand, Grep, Glob, TodoWrite |
| `readonly` | Read, Grep, Glob, TodoWrite |
| `full` | All non-deferred tools and `ToolSearch` |

`ViewImage` is exposed only for image-capable models. Plan-mode tools, background
process controls, and deferred tools follow their existing exposure rules.
