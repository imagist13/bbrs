import { describe, expect, it } from "vitest";

import type { ToolCallSuccess } from "../tools/runner.types";
import type { UIFeedMessage } from "./types";
import { collectFoldables, latestToolGroupId } from "./folds";

function call(id: string, name: string): ToolCallSuccess {
  return {
    status: "success",
    requestId: id,
    toolName: name,
    startedAt: "2026-12-15T00:00:00.000Z",
    input: {},
    result: { output: "ok" },
  };
}

const toolMessage = (id: string): UIFeedMessage => ({
  kind: "api",
  status: "complete",
  message: { role: "tool", content: "ok", tool_call_id: id },
});

describe("fold model", () => {
  const messages: UIFeedMessage[] = [toolMessage("a"), toolMessage("b")];
  const calls = [call("a", "Read"), call("b", "Grep")];

  it("lists groups first and individual tools only when the group is open", () => {
    expect(collectFoldables(messages, calls, () => false)).toEqual([
      { id: "group:a", label: "2 tool calls" },
    ]);
    expect(collectFoldables(messages, calls, () => true)).toEqual([
      { id: "group:a", label: "2 tool calls" },
      { id: "tool:a", label: "Read" },
      { id: "tool:b", label: "Grep" },
    ]);
  });

  it("identifies the latest tool group while a turn is active", () => {
    expect(latestToolGroupId(messages, calls)).toBe("group:a");
    const withAssistant: UIFeedMessage[] = [
      ...messages,
      {
        kind: "api",
        status: "streaming",
        message: { role: "assistant", content: "answering" },
      },
    ];
    expect(latestToolGroupId(withAssistant, calls)).toBeUndefined();
  });
});
