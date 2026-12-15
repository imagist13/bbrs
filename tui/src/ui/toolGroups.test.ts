import { describe, expect, it } from "vitest";

import type { LLMMessage } from "../sessions/types";
import type { ToolCallSuccess } from "../tools/runner.types";
import type { UIFeedMessage } from "./types";
import {
  buildTranscriptParts,
  summarizeToolGroup,
  uncommittedToolCalls,
} from "./toolGroups";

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

const user: LLMMessage = {
  kind: "api",
  status: "complete",
  message: { role: "user", content: "go" },
};

const assistant: LLMMessage = {
  kind: "api",
  status: "complete",
  message: { role: "assistant", content: "thinking" },
};

const toolMessage = (id: string): UIFeedMessage => ({
  kind: "api",
  status: "complete",
  message: { role: "tool", content: "ok", tool_call_id: id },
});

describe("tool grouping", () => {
  it("groups consecutive tool results and keeps conversation messages as separators", () => {
    const messages: UIFeedMessage[] = [
      user,
      assistant,
      toolMessage("a"),
      toolMessage("b"),
      assistant,
      toolMessage("c"),
    ];
    const calls = [call("a", "Read"), call("b", "Read"), call("c", "Edit")];

    const parts = buildTranscriptParts(messages, calls);
    expect(parts.map((part) => part.kind)).toEqual([
      "message",
      "message",
      "tool-group",
      "message",
      "tool-group",
    ]);
    const firstGroup = parts[2];
    const secondGroup = parts[4];
    expect(firstGroup?.kind === "tool-group" && firstGroup.group.id).toBe(
      "group:a",
    );
    expect(
      firstGroup?.kind === "tool-group" && firstGroup.group.entries,
    ).toHaveLength(2);
    expect(
      secondGroup?.kind === "tool-group" && secondGroup.group.entries,
    ).toHaveLength(1);
  });

  it("summarizes groups by tool-name counts", () => {
    const parts = buildTranscriptParts(
      [toolMessage("a"), toolMessage("b"), toolMessage("c")],
      [call("a", "Read"), call("b", "Grep"), call("c", "Grep")],
    );
    const group = parts[0];
    expect(group?.kind).toBe("tool-group");
    if (group?.kind === "tool-group") {
      expect(summarizeToolGroup(group.group)).toBe(
        "3 tool calls · Grep ×2 · Read",
      );
    }
  });

  it("reports tool calls without a committed tool message", () => {
    const remaining = uncommittedToolCalls(
      [toolMessage("a")],
      [call("a", "Read"), call("b", "ExecCommand")],
    );
    expect(remaining.map((item) => item.requestId)).toEqual(["b"]);
  });
});
