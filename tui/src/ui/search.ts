import type { ToolCall } from "./types";
import type { StreamingAssistantMessage } from "./hooks/useAppState";
import { buildTranscriptParts, uncommittedToolCalls } from "./toolGroups";
import type { UIFeedMessage } from "./types";

export interface TranscriptSearchMatch {
  /** Block id in TranscriptViewport that should be scrolled into view. */
  blockId: string;
  /** Fold ids that must be expanded for the block to exist. */
  foldIds: string[];
  /** Short single-line excerpt around the first occurrence. */
  snippet: string;
}

function buildSnippet(
  text: string,
  lowerText: string,
  lowerQuery: string,
): string {
  const index = lowerText.indexOf(lowerQuery);
  if (index === -1) {
    return "";
  }
  const lineStart = text.lastIndexOf("\n", index) + 1;
  const nextNewline = text.indexOf("\n", index);
  const lineEnd = nextNewline === -1 ? text.length : nextNewline;
  const line = text.slice(lineStart, lineEnd);
  const matchInLine = index - lineStart;
  let excerpt = line;
  // Collapse whitespace and keep an excerpt around the match.
  if (line.length > 120) {
    const start = Math.max(0, matchInLine - 50);
    const end = Math.min(line.length, matchInLine + lowerQuery.length + 50);
    excerpt =
      (start > 0 ? "…" : "") +
      line.slice(start, end) +
      (end < line.length ? "…" : "");
  }
  return excerpt.replace(/\s+/g, " ").trim();
}

function matchText(text: string, lowerQuery: string): string | undefined {
  if (!text) {
    return undefined;
  }
  const lower = text.toLowerCase();
  if (!lower.includes(lowerQuery)) {
    return undefined;
  }
  return buildSnippet(text, lower, lowerQuery);
}

function messageText(message: UIFeedMessage): string {
  if (message.kind === "api") {
    if (message.message.role === "tool") {
      return "";
    }
    return typeof message.message.content === "string"
      ? message.message.content
      : "";
  }
  if (message.kind === "compaction") {
    return `${message.summary}\n${message.raw}`;
  }
  const result =
    typeof message.result === "string" ? `\n${message.result}` : "";
  return `${message.commandName}${result}${message.error ? `\n${message.error}` : ""}`;
}

function toolInputText(call: ToolCall): string {
  const inputText = (() => {
    try {
      return JSON.stringify(call.input);
    } catch {
      return "";
    }
  })();
  return `${call.toolName}\n${inputText}`;
}

function toolResultText(call: ToolCall): string {
  const result = call.result as Record<string, unknown> | undefined;
  if (!result) {
    return "";
  }
  const parts: string[] = [];
  if (typeof result.output === "string") {
    parts.push(result.output);
  }
  if (typeof result.message === "string") {
    parts.push(result.message);
  }
  const presentation = result.presentation as
    | {
        changes?: Array<{
          path?: string;
          hunks?: Array<{ lines?: Array<{ content?: string }> }>;
        }>;
      }
    | undefined;
  for (const change of presentation?.changes ?? []) {
    if (change.path) {
      parts.push(change.path);
    }
    for (const hunk of change.hunks ?? []) {
      for (const line of hunk.lines ?? []) {
        if (line.content) {
          parts.push(line.content);
        }
      }
    }
  }
  return parts.join("\n");
}

/**
 * Search committed and in-flight transcript content in visual order.
 * Returns one match per transcript block.
 */
export function searchTranscript(
  query: string,
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
  streamingMessages: StreamingAssistantMessage[] = [],
): TranscriptSearchMatch[] {
  const trimmed = query.trim();
  if (!trimmed) {
    return [];
  }
  const lowerQuery = trimmed.toLowerCase();
  const matches: TranscriptSearchMatch[] = [];

  for (const part of buildTranscriptParts(messages, toolCalls)) {
    if (part.kind === "message") {
      const { message, index } = part;
      const text = messageText(message);
      const snippet = matchText(text, lowerQuery);
      if (!snippet) {
        continue;
      }
      const blockId =
        message.kind === "compaction"
          ? `compaction:${index}`
          : message.kind === "cmd"
            ? `cmd:${index}`
            : `msg:${index}`;
      matches.push({ blockId, foldIds: [], snippet });
      continue;
    }

    const group = part.group;
    for (const entry of group.entries) {
      const call = entry.call;
      const toolId = `tool:${call.requestId}`;
      const resultSnippet = matchText(toolResultText(call), lowerQuery);
      if (resultSnippet) {
        matches.push({
          blockId: `detail:${call.requestId}`,
          foldIds: [group.id, toolId],
          snippet: resultSnippet,
        });
        continue;
      }
      const inputSnippet = matchText(toolInputText(call), lowerQuery);
      if (inputSnippet) {
        matches.push({
          blockId: `row:${call.requestId}`,
          foldIds: [group.id],
          snippet: inputSnippet,
        });
      }
    }
  }

  for (const streaming of streamingMessages) {
    const snippet = matchText(streaming.content, lowerQuery);
    if (snippet) {
      matches.push({
        blockId: `streaming:${streaming.msgId}`,
        foldIds: [],
        snippet,
      });
    }
  }

  for (const call of uncommittedToolCalls(messages, toolCalls)) {
    const text = `${toolInputText(call)}\n${toolResultText(call)}`;
    const snippet = matchText(text, lowerQuery);
    if (snippet) {
      matches.push({
        blockId: `live:${call.requestId}`,
        foldIds: [],
        snippet,
      });
    }
  }

  return matches;
}
