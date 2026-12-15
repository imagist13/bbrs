import { describe, expect, it } from "vitest";

import type { ToolCallRunning } from "../../tools/runner.types";
import { type AppState, reducer } from "./useAppState";
import { EMPTY_TOKEN_USAGE } from "../tokenUsage";

function stateWithCall(call: AppState["toolCalls"][number]): AppState {
  return {
    isLLMGenerating: false,
    sessionId: "session",
    messages: [],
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
      { ...second, messages: [{ kind: "compaction", id: "c", category: "microcompact", summary: "x", raw: "x", timestamp: "t" }] },
      { type: "CLEAR_SESSION" },
    );
    expect(cleared.tokenUsage).toEqual(EMPTY_TOKEN_USAGE);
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
