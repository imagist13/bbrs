import { describe, expect, it } from "vitest";

import type { ToolCallRunning } from "../types";
import { type AppState, reducer } from "./useAppState";
import { EMPTY_TOKEN_USAGE } from "../tokenUsage";

function stateWithCall(call: AppState["toolCalls"][number]): AppState {
  return {
    isLLMGenerating: false,
    sessionId: "session",
    messages: [],
    streamingMessages: [],
    toolCalls: [call],
    currentApprovalMode: "default",
    tokenUsage: EMPTY_TOKEN_USAGE,
    clearNum: 0,
    mcp: [],
  };
}

const duplicateRunning: ToolCallRunning = {
  status: "executing",
  requestId: "call_fast",
  toolName: "ExecCommand",
  input: { command: "Get-ChildItem" },
  startedAt: "2026-12-15T00:25:00.000Z",
};

describe("ADD_TOOL_CALL", () => {
  it("ignores a duplicate emitted by a second handler in the same render batch", () => {
    const state = stateWithCall(duplicateRunning);

    expect(
      reducer(state, { type: "ADD_TOOL_CALL", toolCall: duplicateRunning }),
    ).toBe(state);
  });

  it("does not regress a call that is already waiting for permission", () => {
    const pending: AppState["toolCalls"][number] = {
      ...duplicateRunning,
      status: "permission_required",
      uiHint: {
        kind: "bash",
        command: "Get-ChildItem",
        message: "Execute: Get-ChildItem",
      },
    };
    const state = stateWithCall(pending);

    expect(
      reducer(state, { type: "ADD_TOOL_CALL", toolCall: duplicateRunning }),
    ).toBe(state);
  });
});

describe("token usage and compaction state", () => {
  it("replaces token usage with the latest cumulative snapshot and resets it on clear", () => {
    const first = reducer(stateWithCall(duplicateRunning), {
      type: "UPDATE_TOKEN_USAGE",
      snapshot: { inputTokens: 1_000, outputTokens: 200 },
    });
    const second = reducer(first, {
      type: "UPDATE_TOKEN_USAGE",
      snapshot: { inputTokens: 2_000, outputTokens: 300, cacheReadTokens: 500 },
    });

    expect(second.tokenUsage).toMatchObject({
      inputTokens: 2_000,
      outputTokens: 300,
      cacheReadTokens: 500,
      totalTokens: 2_300,
      turns: 2,
    });

    const cleared = reducer(
      {
        ...second,
        messages: [
          {
            kind: "compaction",
            id: "c",
            category: "microcompact",
            summary: "x",
            raw: "x",
            timestamp: "t",
          },
        ],
      },
      { type: "CLEAR_SESSION" },
    );
    expect(cleared.tokenUsage).toEqual(EMPTY_TOKEN_USAGE);
  });

  it("syncs mid-run token snapshots without incrementing the turn count", () => {
    const first = reducer(stateWithCall(duplicateRunning), {
      type: "UPDATE_TOKEN_USAGE",
      snapshot: { inputTokens: 1_000, outputTokens: 200 },
    });
    const synced = reducer(first, {
      type: "SYNC_TOKEN_USAGE",
      snapshot: { inputTokens: 1_400, outputTokens: 260 },
    });

    expect(synced.tokenUsage).toMatchObject({
      inputTokens: 1_400,
      outputTokens: 260,
      totalTokens: 1_660,
      turns: 1,
    });
  });

  it("appends compaction notices to the feed in arrival order", () => {
    const state = stateWithCall(duplicateRunning);
    const notice = {
      kind: "compaction" as const,
      id: "c1",
      category: "microcompact" as const,
      summary: "Cleared 2 tool results",
      raw: "Microcompact: cleared 2 tool results (~400 tokens freed)",
      timestamp: "2026-12-15T00:00:00.000Z",
    };
    const next = reducer(state, { type: "ADD_COMPACTION_NOTICE", notice });
    expect(next.messages).toEqual([notice]);
  });
});

describe("streaming assistant messages", () => {
  it("updates streaming content by msgId without copying messages", () => {
    const state = stateWithCall(duplicateRunning);
    const first = reducer(state, {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "Hello",
    });
    expect(first.streamingMessages).toEqual([
      { msgId: "msg_1", content: "Hello" },
    ]);
    expect(first.messages).toBe(state.messages);

    const second = reducer(first, {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "Hello world",
    });
    expect(second.messages).toBe(state.messages);
    expect(second.streamingMessages).toEqual([
      { msgId: "msg_1", content: "Hello world" },
    ]);
  });

  it("keeps separate streaming entries per msgId and preserves content when a delta is empty", () => {
    const state = stateWithCall(duplicateRunning);
    const first = reducer(state, {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "abc",
      thinking: "plan",
    });
    const withSecond = reducer(first, {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_2",
      content: "xyz",
    });
    expect(withSecond.streamingMessages.map((entry) => entry.msgId)).toEqual([
      "msg_1",
      "msg_2",
    ]);

    const unchanged = reducer(withSecond, {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "",
      thinking: "updated plan",
    });
    expect(unchanged.streamingMessages[0]).toEqual({
      msgId: "msg_1",
      content: "abc",
      thinking: "updated plan",
    });
    expect(unchanged.messages).toBe(state.messages);
  });

  it("commits the completed message and clears its streaming entry", () => {
    const state = reducer(stateWithCall(duplicateRunning), {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "draft",
    });
    const completed = {
      kind: "api" as const,
      status: "complete" as const,
      message: { role: "assistant" as const, content: "final" },
    };
    const next = reducer(state, {
      type: "COMPLETE_LLM_MESSAGE",
      msgId: "msg_1",
      message: completed,
    });

    expect(next.streamingMessages).toEqual([]);
    expect(next.messages).toEqual([completed]);
  });

  it("discards a streaming entry without touching committed messages", () => {
    const state = reducer(stateWithCall(duplicateRunning), {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "draft",
    });
    const next = reducer(state, {
      type: "DISCARD_STREAMING_MESSAGE",
      msgId: "msg_1",
    });

    expect(next.streamingMessages).toEqual([]);
    expect(next.messages).toBe(state.messages);
  });

  it("clears streaming entries on clear session", () => {
    const state = reducer(stateWithCall(duplicateRunning), {
      type: "UPDATE_STREAMING_MESSAGE",
      msgId: "msg_1",
      content: "draft",
    });
    const next = reducer(state, { type: "CLEAR_SESSION" });
    expect(next.streamingMessages).toEqual([]);
  });
});
