import path from "node:path";

import type { ToolCall } from "../tools/runner.types";

function firstLine(text: string): string {
  const line =
    text.split("\n").find((candidate) => candidate.trim().length > 0) ?? "";
  const trimmed = line.trim();
  return trimmed.length > 96 ? `${trimmed.slice(0, 95)}…` : trimmed;
}

function outputLines(output: string): string[] {
  return output
    .trimEnd()
    .split("\n")
    .filter((line) => line.trim().length > 0);
}

function diffSummary(call: ToolCall, cwd: string): string | undefined {
  const result = call.result as Record<string, unknown>;
  const presentation = result.presentation as
    | {
        changes?: Array<{ path: string; additions: number; deletions: number }>;
      }
    | undefined;
  const changes = presentation?.changes;
  if (Array.isArray(changes) && changes.length > 0) {
    const added = changes.reduce(
      (sum, change) => sum + (change.additions ?? 0),
      0,
    );
    const removed = changes.reduce(
      (sum, change) => sum + (change.deletions ?? 0),
      0,
    );
    const first = changes[0];
    const relative = cwd
      ? path.relative(cwd, first.path).replaceAll("\\", "/")
      : first.path;
    const name =
      cwd &&
      relative &&
      !relative.startsWith("..") &&
      !path.isAbsolute(relative)
        ? relative
        : first.path;
    const more = changes.length > 1 ? ` +${changes.length - 1} files` : "";
    return `${name}${more} +${added} -${removed}`;
  }

  const output = typeof result.output === "string" ? result.output : "";
  const lines = outputLines(output);
  const added = lines.filter(
    (line) => line.startsWith("+") && !line.startsWith("+++"),
  ).length;
  const removed = lines.filter(
    (line) => line.startsWith("-") && !line.startsWith("---"),
  ).length;
  if (added > 0 || removed > 0) {
    const target =
      lines
        .find((line) => line.startsWith("+++ "))
        ?.slice(4)
        .replace(/^[ab]\//, "") ?? "diff";
    return `${target} +${added} -${removed}`;
  }
  return undefined;
}

/**
 * One-line summary derived from the tool name and result shape. It must stay
 * meaningful even when the protocol omitted tool arguments (auto-approved
 * calls only carry a name and result), so it never prints raw file content.
 */
export function summarizeToolCall(call: ToolCall, cwd: string): string {
  if (call.status === "error") {
    return `Failed · ${firstLine(call.result.message)}`;
  }
  if (call.status === "abort") {
    return call.result.message || "Interrupted";
  }
  if (call.status !== "success") {
    return call.status === "executing" ? "Running…" : call.status;
  }

  const result = call.result as Record<string, unknown>;
  const output = typeof result.output === "string" ? result.output : "";
  const lines = outputLines(output);
  const name = call.toolName;

  if (name === "Edit" || name === "Write") {
    return (
      diffSummary(call, cwd) ??
      (lines.length > 0 ? `${lines.length} lines` : "Completed")
    );
  }
  if (name === "Read") {
    if (lines.length === 0) {
      return "empty file";
    }
    const first = lines[0] ?? "";
    if (first.startsWith("File unchanged")) {
      return "unchanged (cached)";
    }
    return `${lines.length} lines`;
  }
  if (name === "Grep") {
    if (lines.some((line) => /no matches found|no files matched/i.test(line))) {
      return "no matches";
    }
    const matches = lines.filter((line) => /^.+?:\d+[:|-]/.test(line)).length;
    return matches > 0 ? `${matches} matches` : `${lines.length} lines`;
  }
  if (name === "Glob") {
    if (lines.some((line) => /no files matched/i.test(line))) {
      return "no files matched";
    }
    return `${lines.length} ${lines.length === 1 ? "file" : "files"}`;
  }
  if (name === "ExecCommand") {
    const exitLine = lines.find((line) => /^Exit code:/i.test(line));
    const exit = exitLine ? exitLine.replace(/^Exit code:\s*/i, "") : undefined;
    const bodyLines = Math.max(0, lines.length - (exitLine ? 1 : 0));
    return exit !== undefined
      ? `exit ${exit} · ${bodyLines} lines`
      : `${bodyLines} lines`;
  }
  if (name === "ToolSearch") {
    if (lines.some((line) => /no .*found|no matches/i.test(line))) {
      return "no tools matched";
    }
    return `${lines.length} results`;
  }

  const diff = diffSummary(call, cwd);
  if (diff) {
    return diff;
  }
  if (lines.length === 0) {
    return "Completed";
  }
  const preview = firstLine(lines[0] ?? "");
  return lines.length > 1 ? `${preview} · ${lines.length} lines` : preview;
}
