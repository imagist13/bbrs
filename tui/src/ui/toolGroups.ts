import type { ToolCall } from "./types";
import { isTerminalToolState } from "./types";
import type { UIFeedMessage } from "./types";

export interface ToolGroupEntry {
  messageIndex: number;
  call: ToolCall;
}

export interface ToolGroup {
  id: string;
  entries: ToolGroupEntry[];
}

export type TranscriptPart =
  | { kind: "message"; index: number; message: UIFeedMessage }
  | { kind: "tool-group"; group: ToolGroup };

/**
 * Collapse consecutive completed tool-result messages into one group.
 *
 * Assistant/user messages break a group, so process narration always stays
 * visible between groups. In-progress tool calls have no tool message yet and
 * are rendered separately as live blocks.
 */
export function buildTranscriptParts(
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
): TranscriptPart[] {
  const callsById = new Map(toolCalls.map((call) => [call.requestId, call]));
  const parts: TranscriptPart[] = [];
  let currentGroup: ToolGroup | undefined;

  const flushGroup = () => {
    if (currentGroup) {
      parts.push({ kind: "tool-group", group: currentGroup });
      currentGroup = undefined;
    }
  };

  messages.forEach((message, index) => {
    if (message.kind === "api" && message.message.role === "tool") {
      const toolCallId = message.message.tool_call_id;
      const call = toolCallId ? callsById.get(toolCallId) : undefined;
      if (call && isTerminalToolState(call.status)) {
        if (!currentGroup) {
          currentGroup = { id: `group:${call.requestId}`, entries: [] };
        }
        currentGroup.entries.push({ messageIndex: index, call });
        return;
      }
    }
    flushGroup();
    parts.push({ kind: "message", index, message });
  });
  flushGroup();

  return parts;
}

/** Tool calls that are not represented by a committed tool message. */
export function uncommittedToolCalls(
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
): ToolCall[] {
  const displayed = new Set<string>();
  for (const message of messages) {
    if (message.kind === "api" && message.message.role === "tool") {
      if (message.message.tool_call_id) {
        displayed.add(message.message.tool_call_id);
      }
    }
  }
  return toolCalls.filter((call) => !displayed.has(call.requestId));
}

export function summarizeToolGroup(group: ToolGroup): string {
  const counts = new Map<string, number>();
  for (const entry of group.entries) {
    const name = entry.call.toolName;
    counts.set(name, (counts.get(name) ?? 0) + 1);
  }
  const breakdown = [...counts.entries()]
    .sort((a, b) => b[1] - a[1])
    .map(([name, count]) => (count > 1 ? `${name} ×${count}` : name))
    .join(" · ");
  const total = group.entries.length;
  return `${total} tool ${total === 1 ? "call" : "calls"} · ${breakdown}`;
}
