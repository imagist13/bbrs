import { describe, expect, it } from "vitest";

import type { LLMMessage } from "./types";
import type { ToolCall } from "./types";
import { searchTranscript } from "./search";
import type { UIFeedMessage } from "./types";

function userMessage(content: string): LLMMessage {
  return {
    kind: "api",
    status: "complete",
    message: { role: "user", content },
  };
}

function toolMessage(id: string): LLMMessage {
  return {
    kind: "api",
    status: "complete",
    message: { role: "tool", content: "ok", tool_call_id: id },
  };
}

const readCall: ToolCall = {
  status: "success",
  requestId: "read-1",
  toolName: "Read",
  startedAt: "2026-12-15T00:00:00.000Z",
  input: { file_path: "src/needle.ts" },
  result: { output: "line 1\nline 2\nneedle line" },
};

describe("searchTranscript", () => {
  it("matches message text case-insensitively with a snippet", () => {
    const matches = searchTranscript(
      "HELLO",
      [userMessage("say hello world")],
      [],
    );
    expect(matches).toHaveLength(1);
    expect(matches[0]?.blockId).toBe("msg:0");
    expect(matches[0]?.foldIds).toEqual([]);
    expect(matches[0]?.snippet).toContain("hello world");
  });

  it("maps tool result matches to detail blocks and expands group + tool", () => {
    const messages: UIFeedMessage[] = [
      userMessage("start"),
      toolMessage("read-1"),
    ];
    const matches = searchTranscript("needle line", messages, [readCall]);
    expect(matches).toHaveLength(1);
    expect(matches[0]?.blockId).toBe("detail:read-1");
    expect(matches[0]?.foldIds).toContain("tool:read-1");
    expect(matches[0]?.foldIds.some((id) => id.startsWith("group:"))).toBe(
      true,
    );
    expect(matches[0]?.snippet).toContain("needle line");
  });

  it("maps input-only tool matches to tool summary rows", () => {
    const messages: UIFeedMessage[] = [
      userMessage("start"),
      toolMessage("read-1"),
    ];
    const matches = searchTranscript("needle.ts", messages, [readCall]);
    expect(matches).toHaveLength(1);
    expect(matches[0]?.blockId).toBe("row:read-1");
    expect(matches[0]?.foldIds.some((id) => id.startsWith("group:"))).toBe(
      true,
    );
    expect(matches[0]?.foldIds).not.toContain("tool:read-1");
  });

  it("searches streaming and uncommitted live tool content", () => {
    const streaming = searchTranscript(
      "draft",
      [userMessage("start")],
      [],
      [{ msgId: "stream-1", content: "a draft answer" }],
    );
    expect(streaming).toHaveLength(1);
    expect(streaming[0]?.blockId).toBe("streaming:stream-1");

    const liveCall: ToolCall = {
      status: "executing",
      requestId: "live-1",
      toolName: "bash",
      startedAt: "2026-12-15T00:00:00.000Z",
      input: { command: "echo live-token" },
      partialOutput: "",
    };
    const live = searchTranscript("live-token", [], [liveCall]);
    expect(live).toHaveLength(1);
    expect(live[0]?.blockId).toBe("live:live-1");
  });

  it("returns no matches for blank queries", () => {
    expect(searchTranscript("   ", [userMessage("hello")], [])).toEqual([]);
  });
});
