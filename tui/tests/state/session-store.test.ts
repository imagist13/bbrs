import { describe, expect, test } from "bun:test";

import { SessionStore } from "../../src/state/session-store";

describe("SessionStore", () => {
  test("merges streamed text and tool results by protocol identity", () => {
    const store = new SessionStore("mock");

    store.apply({
      type: "ready",
      version: "0.2.0",
      session_id: "session-1",
      capabilities: {
        tool_approval: true,
        image_input: "unknown",
        thinking: false,
        effort: false,
        effort_levels: [],
        modes: ["default"],
        current_mode: "default",
        mcp: false,
      },
    });
    store.apply({ type: "stream_start", msg_id: "m1" });
    store.apply({ type: "text_delta", msg_id: "m1", text: "hello " });
    store.apply({ type: "text_delta", msg_id: "m1", text: "world" });
    store.apply({
      type: "tool_request",
      msg_id: "m1",
      call_id: "c1",
      tool: {
        name: "Write",
        category: "edit",
        args: { file_path: "a.ts" },
        description: "Write a.ts",
      },
    });
    store.apply({ type: "tool_running", msg_id: "m1", call_id: "c1", tool_name: "Write" });
    store.apply({
      type: "tool_result",
      msg_id: "m1",
      call_id: "c1",
      tool_name: "Write",
      status: "success",
      output: "-old\n+new",
      output_type: "diff",
    });
    store.apply({ type: "stream_end", msg_id: "m1" });

    const snapshot = store.snapshot();
    expect(snapshot.sessionId).toBe("session-1");
    expect(snapshot.phase).toBe("idle");
    expect(snapshot.cells).toHaveLength(2);
    expect(snapshot.cells[0]).toMatchObject({
      kind: "assistant",
      markdown: "hello world",
      streaming: false,
    });
    expect(snapshot.cells[1]).toMatchObject({
      kind: "tool",
      callId: "c1",
      status: "success",
      outputType: "diff",
    });
  });

  test("keeps pending approvals until explicitly resolved", () => {
    const store = new SessionStore("mock");
    store.apply({
      type: "tool_request",
      msg_id: "m1",
      call_id: "c1",
      tool: {
        name: "ExecCommand",
        category: "exec",
        args: { command: "cargo test" },
        description: "Run tests",
      },
    });
    expect(store.snapshot().phase).toBe("awaiting-approval");
    expect(store.snapshot().approvals).toHaveLength(1);

    store.resolveApproval("c1");
    expect(store.snapshot().approvals).toHaveLength(0);
    expect(store.snapshot().phase).toBe("streaming");
  });
});
