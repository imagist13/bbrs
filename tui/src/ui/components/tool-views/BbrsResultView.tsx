import { memo, type ReactNode } from "react";
import path from "path";

import { Box, Text } from "ink";
import { diffWordsWithSpace } from "diff";

import type {
  DiffHunk,
  DiffLine,
  FileChange,
  ToolPresentation,
} from "../../../bbrs/protocol";
import { getCurrentTheme } from "../../theme";
import { useToolPager } from "../../hooks/useToolPager";

export interface BbrsResultViewProps {
  result: Record<string, unknown>;
  cwd?: string;
  expanded?: boolean;
  requestId?: string;
}

const COLLAPSED_LINES = 8;
const COLLAPSED_OUTPUT_LINES = 18;

export const BbrsResultView = memo(function BbrsResultView({
  result,
  cwd = "",
  expanded = false,
  requestId,
}: BbrsResultViewProps) {
  const output = typeof result.output === "string" ? result.output : "";
  const outputType =
    typeof result.outputType === "string" ? result.outputType : "text";
  const presentation = readPresentation(result.presentation);
  const hasStructured =
    presentation !== undefined && presentation.changes.length > 0;
  const lines = output.trim() ? output.trimEnd().split("\n") : [];
  const structuredEntries =
    hasStructured && expanded
      ? flattenStructuredEntries(presentation, cwd)
      : [];
  const pagedTotal = expanded
    ? hasStructured
      ? structuredEntries.length
      : lines.length
    : 0;
  const pager = useToolPager({
    requestId,
    totalItems: pagedTotal,
    expanded,
  });

  if (hasStructured && presentation) {
    return (
      <StructuredDiffView
        presentation={presentation}
        cwd={cwd}
        expanded={expanded}
        entries={structuredEntries}
        pager={pager}
      />
    );
  }

  if (lines.length === 0) {
    return <Text dimColor>Completed</Text>;
  }

  const visible = expanded
    ? lines.slice(pager.start, pager.end)
    : lines.slice(0, COLLAPSED_OUTPUT_LINES);
  return (
    <Box flexDirection="column">
      {visible.map((line, index) => {
        const added =
          outputType === "diff" &&
          line.startsWith("+") &&
          !line.startsWith("+++");
        const removed =
          outputType === "diff" &&
          line.startsWith("-") &&
          !line.startsWith("---");
        return (
          <Text
            key={expanded ? pager.start + index : index}
            color={
              added
                ? getCurrentTheme().diff.added
                : removed
                  ? getCurrentTheme().diff.removed
                  : undefined
            }
          >
            {line}
          </Text>
        );
      })}
      {expanded && pager.totalPages > 1 ? (
        <Text dimColor>
          … lines {pager.start + 1}-{pager.end} of {lines.length} · page{" "}
          {pager.page + 1}/{pager.totalPages} · ctrl+n/ctrl+p to page · ctrl+o
          to collapse
        </Text>
      ) : !expanded && lines.length > visible.length ? (
        <Text dimColor>
          … +{lines.length - visible.length} lines · ctrl+o to expand
        </Text>
      ) : null}
    </Box>
  );
});

function readPresentation(value: unknown): ToolPresentation | undefined {
  if (!value || typeof value !== "object") {
    return undefined;
  }
  const changes = (value as { changes?: unknown }).changes;
  return Array.isArray(changes) ? (value as ToolPresentation) : undefined;
}

type StructuredEntry =
  | { kind: "change"; change: FileChange; cwd: string }
  | { kind: "hunk"; hunk: DiffHunk }
  | { kind: "line"; line: DiffLine; parts: WordPart[] };

function flattenStructuredEntries(
  presentation: ToolPresentation,
  cwd: string,
): StructuredEntry[] {
  const entries: StructuredEntry[] = [];
  for (const change of presentation.changes) {
    entries.push({ kind: "change", change, cwd });
    for (const row of buildDiffRows(change.hunks)) {
      if (row.kind === "hunk") {
        entries.push({ kind: "hunk", hunk: row.hunk });
      } else {
        entries.push({ kind: "line", line: row.line, parts: row.parts });
      }
    }
  }
  return entries;
}

function getChangeHeaderInfo(change: FileChange, cwd: string) {
  const relativePath =
    cwd && path.isAbsolute(change.path)
      ? path.relative(cwd, change.path) || path.basename(change.path)
      : change.path;
  const action =
    change.kind === "added"
      ? "Created"
      : change.kind === "deleted"
        ? "Deleted"
        : "Updated";
  return { relativePath, action };
}

function StructuredDiffView({
  presentation,
  cwd,
  expanded,
  entries,
  pager,
}: {
  presentation: ToolPresentation;
  cwd: string;
  expanded: boolean;
  entries: StructuredEntry[];
  pager: ReturnType<typeof useToolPager>;
}) {
  if (!expanded) {
    return (
      <Box flexDirection="column">
        {presentation.changes.map((change) => (
          <FileChangeView
            key={change.path}
            change={change}
            cwd={cwd}
            expanded={false}
          />
        ))}
      </Box>
    );
  }
  const visible = entries.slice(pager.start, pager.end);
  const truncated = presentation.changes.some((change) => change.truncated);
  return (
    <Box flexDirection="column">
      {visible.map((entry, index) => {
        const key = `structured-${pager.start + index}`;
        if (entry.kind === "change") {
          const { relativePath, action } = getChangeHeaderInfo(
            entry.change,
            entry.cwd,
          );
          return (
            <Box key={key} flexDirection="column" marginTop={1}>
              <Text>
                <Text bold>{action}</Text>(
                <Text color={getCurrentTheme().brand}>{relativePath}</Text>){" "}
                <Text color={getCurrentTheme().diff.added}>
                  +{entry.change.additions}
                </Text>{" "}
                <Text color={getCurrentTheme().diff.removed}>
                  -{entry.change.deletions}
                </Text>
              </Text>
            </Box>
          );
        }
        if (entry.kind === "hunk") {
          return (
            <Text key={key} color={getCurrentTheme().secondary} dimColor>
              {`@@ -${entry.hunk.old_start},${entry.hunk.old_lines} +${entry.hunk.new_start},${entry.hunk.new_lines} @@`}
            </Text>
          );
        }
        return <DiffCodeLine key={key} row={entry} />;
      })}
      {pager.totalPages > 1 ? (
        <Text dimColor>
          … lines {pager.start + 1}-{pager.end} of {entries.length} · page{" "}
          {pager.page + 1}/{pager.totalPages} · ctrl+n/ctrl+p to page · ctrl+o
          to collapse diff
        </Text>
      ) : (
        <Text dimColor>
          {truncated ? "diff preview truncated · " : ""}ctrl+o to collapse diff
        </Text>
      )}
    </Box>
  );
}

type DiffRow =
  | { kind: "hunk"; hunk: DiffHunk }
  | { kind: "line"; line: DiffLine; parts: WordPart[] };

interface WordPart {
  value: string;
  changed: boolean;
}

/**
 * Convert hunks into render rows, preserving hunk boundaries and computing
 * word-level highlights for adjacent deletion/addition pairs.
 */
function buildDiffRows(hunks: DiffHunk[]): DiffRow[] {
  const rows: DiffRow[] = [];

  for (const hunk of hunks) {
    rows.push({ kind: "hunk", hunk });
    const lines = hunk.lines;
    let cursor = 0;
    while (cursor < lines.length) {
      const line = lines[cursor];
      if (!line) {
        cursor += 1;
        continue;
      }
      if (line.kind !== "deletion") {
        rows.push({
          kind: "line",
          line,
          parts: [{ value: line.content, changed: false }],
        });
        cursor += 1;
        continue;
      }

      // Collect a run of deletions immediately followed by additions and
      // pair them line-by-line for intra-line highlighting.
      const deletions: DiffLine[] = [];
      while (cursor < lines.length && lines[cursor]?.kind === "deletion") {
        const current = lines[cursor];
        if (current) {
          deletions.push(current);
        }
        cursor += 1;
      }
      const additions: DiffLine[] = [];
      while (cursor < lines.length && lines[cursor]?.kind === "addition") {
        const current = lines[cursor];
        if (current) {
          additions.push(current);
        }
        cursor += 1;
      }

      const paired = Math.min(deletions.length, additions.length);
      for (let index = 0; index < paired; index += 1) {
        const deletion = deletions[index];
        const addition = additions[index];
        if (!deletion || !addition) {
          continue;
        }
        const { removed, added } = computeWordDiff(
          deletion.content,
          addition.content,
        );
        rows.push({ kind: "line", line: deletion, parts: removed });
        rows.push({ kind: "line", line: addition, parts: added });
      }
      for (let index = paired; index < deletions.length; index += 1) {
        const deletion = deletions[index];
        if (deletion) {
          rows.push({
            kind: "line",
            line: deletion,
            parts: [{ value: deletion.content, changed: false }],
          });
        }
      }
      for (let index = paired; index < additions.length; index += 1) {
        const addition = additions[index];
        if (addition) {
          rows.push({
            kind: "line",
            line: addition,
            parts: [{ value: addition.content, changed: false }],
          });
        }
      }
    }
  }

  return rows;
}

function computeWordDiff(
  before: string,
  after: string,
): { removed: WordPart[]; added: WordPart[] } {
  const changes = diffWordsWithSpace(before, after);
  const removed: WordPart[] = [];
  const added: WordPart[] = [];
  for (const change of changes) {
    if (change.added) {
      added.push({ value: change.value, changed: true });
    } else if (change.removed) {
      removed.push({ value: change.value, changed: true });
    } else {
      removed.push({ value: change.value, changed: false });
      added.push({ value: change.value, changed: false });
    }
  }
  return { removed, added };
}

function countCodeLines(rows: DiffRow[]): number {
  let count = 0;
  for (const row of rows) {
    if (row.kind === "line") {
      count += 1;
    }
  }
  return count;
}

function limitRows(rows: DiffRow[], maxLines: number): DiffRow[] {
  const limited: DiffRow[] = [];
  let lines = 0;
  for (const row of rows) {
    if (row.kind === "hunk") {
      // Only keep a hunk header when at least one of its lines still fits.
      if (lines < maxLines) {
        limited.push(row);
      }
      continue;
    }
    if (lines >= maxLines) {
      break;
    }
    limited.push(row);
    lines += 1;
  }
  // Drop a trailing hunk header that has no lines after it.
  while (limited.length > 0 && limited[limited.length - 1]?.kind === "hunk") {
    limited.pop();
  }
  return limited;
}

function FileChangeView({
  change,
  cwd,
  expanded,
}: {
  change: FileChange;
  cwd: string;
  expanded: boolean;
}) {
  const relativePath =
    cwd && path.isAbsolute(change.path)
      ? path.relative(cwd, change.path) || path.basename(change.path)
      : change.path;
  const allRows = buildDiffRows(change.hunks);
  const totalLines = countCodeLines(allRows);
  const limit = COLLAPSED_LINES;
  const visible = limitRows(allRows, limit);
  const visibleLines = countCodeLines(visible);
  const remaining = totalLines - visibleLines;
  const action =
    change.kind === "added"
      ? "Created"
      : change.kind === "deleted"
        ? "Deleted"
        : "Updated";

  return (
    <Box flexDirection="column" marginBottom={1}>
      <Text>
        <Text bold>{action}</Text>(
        <Text color={getCurrentTheme().brand}>{relativePath}</Text>){" "}
        <Text color={getCurrentTheme().diff.added}>+{change.additions}</Text>{" "}
        <Text color={getCurrentTheme().diff.removed}>-{change.deletions}</Text>
      </Text>
      {visible.map((row, index) =>
        row.kind === "hunk" ? (
          <Text
            key={`hunk-${index}`}
            color={getCurrentTheme().secondary}
            dimColor
          >
            {`@@ -${row.hunk.old_start},${row.hunk.old_lines} +${row.hunk.new_start},${row.hunk.new_lines} @@`}
          </Text>
        ) : (
          <DiffCodeLine key={`line-${index}`} row={row} />
        ),
      )}
      {remaining > 0 || change.truncated ? (
        <Text dimColor>
          …{" "}
          {remaining > 0 ? `${remaining} more lines` : "diff preview truncated"}{" "}
          · ctrl+o to {expanded ? "collapse" : "expand"} · click header or
          ctrl+f to inspect
        </Text>
      ) : null}
    </Box>
  );
}

function DiffCodeLine({ row }: { row: Extract<DiffRow, { kind: "line" }> }) {
  const { line, parts } = row;
  const lineNumber = line.new_line ?? line.old_line;
  const color =
    line.kind === "addition"
      ? getCurrentTheme().diff.added
      : line.kind === "deletion"
        ? getCurrentTheme().diff.removed
        : undefined;
  const prefix =
    line.kind === "addition" ? "+" : line.kind === "deletion" ? "-" : " ";
  const theme = getCurrentTheme();

  return (
    <Box gap={1}>
      <Text dimColor>{String(lineNumber ?? "").padStart(4, " ")}</Text>
      <Text color={color}>
        {prefix}{" "}
        {parts.map((part, index) => (
          <Text
            key={index}
            color={color}
            backgroundColor={
              part.changed ? theme.diff.wordHighlight : undefined
            }
            bold={part.changed}
          >
            {part.value}
          </Text>
        ))}
        {line.content_truncated ? "…" : ""}
      </Text>
    </Box>
  );
}

export default BbrsResultView;
