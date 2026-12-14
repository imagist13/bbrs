import { describe, expect, test } from "bun:test";

import type { ProtocolEvent } from "../../src/protocol/generated";
import { MockSessionRuntime } from "../../src/runtime/mock-session";
import { restartOnceBeforeReady } from "../../src/runtime/restart-policy";

describe("mock session runtime", () => {
  test("streams, waits for approval, and completes a tool round", async () => {
    const runtime = new MockSessionRuntime();
    const events: ProtocolEvent[] = [];
    await runtime.start({
      onEvent: (event) => events.push(event),
      onDiagnostic: () => undefined,
      onExit: () => undefined,
    });

    runtime.send({ type: "message", msg_id: "m1", content: "demo" });
    await waitFor(() => events.some((event) => event.type === "tool_request"));
    runtime.send({ type: "tool_approve", call_id: "mock-tool-1", scope: "once" });
    await waitFor(() => events.some((event) => event.type === "stream_end"));

    expect(events.some((event) => event.type === "text_delta")).toBe(true);
    expect(events.some((event) => event.type === "tool_running")).toBe(true);
    expect(events.some((event) => event.type === "tool_result")).toBe(true);
    await runtime.close();
  });
});

describe("restart policy", () => {
  test("only permits one restart before the ready boundary", () => {
    const exit = { code: 1, signal: null };
    expect(restartOnceBeforeReady({ exit, attempt: 0, hadReadyEvent: false, closing: false })).toBe(true);
    expect(restartOnceBeforeReady({ exit, attempt: 1, hadReadyEvent: false, closing: false })).toBe(false);
    expect(restartOnceBeforeReady({ exit, attempt: 0, hadReadyEvent: true, closing: false })).toBe(false);
    expect(restartOnceBeforeReady({ exit, attempt: 0, hadReadyEvent: false, closing: true })).toBe(false);
  });
});

async function waitFor(predicate: () => boolean, timeoutMs = 2_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() >= deadline) {
      throw new Error("timed out waiting for runtime event");
    }
    await Bun.sleep(10);
  }
}
