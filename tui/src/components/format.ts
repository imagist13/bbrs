import type { RunPhase, ToolCategory } from "./types";

export function formatToolCategory(category: ToolCategory): string {
  switch (category) {
    case "info":
      return "read-only";
    case "edit":
      return "file edit";
    case "exec":
      return "execution";
    case "mcp":
      return "MCP";
  }
}

export function approvalScopeLabel(category: ToolCategory): string {
  return `Allow all ${formatToolCategory(category)} tools this session`;
}

export function formatUsage(tokens: number): string {
  if (tokens < 1_000) {
    return String(tokens);
  }
  if (tokens < 1_000_000) {
    return `${(tokens / 1_000).toFixed(tokens < 10_000 ? 1 : 0)}k`;
  }
  return `${(tokens / 1_000_000).toFixed(1)}m`;
}

export function compactJson(value: unknown, maxLength = 240): string {
  let text: string;
  try {
    text = JSON.stringify(value, null, 2);
  } catch {
    text = String(value);
  }
  if (text.length <= maxLength) {
    return text;
  }
  return `${text.slice(0, maxLength)}\n…`;
}

export function phaseLabel(phase: RunPhase): string {
  switch (phase) {
    case "idle":
      return "ready";
    case "streaming":
      return "streaming";
    case "awaiting-approval":
      return "needs approval";
    case "running-tool":
      return "running tool";
    case "stopping":
      return "cancelling";
    case "failed":
      return "failed";
  }
}
