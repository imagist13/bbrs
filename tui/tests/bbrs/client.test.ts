import { describe, expect, it } from "vitest";

import { MockBbrsClient } from "../../src/bbrs/client";
import { isBbrsEvent, type BbrsEvent } from "../../src/bbrs/protocol";

describe("bbrs protocol adapter", () => {
  it("accepts known JSON Stream events and rejects unknown messages", () => {
    expect(isBbrsEvent({ type: "pong" })).toBe(true);
    expect(isBbrsEvent({ type: "not_a_real_event" })).toBe(false);
    expect(isBbrsEvent(null)).toBe(false);
  });

  it("drives streaming and approval through the same command boundary as bbrs", async () => {
    const client = new MockBbrsClient();
    const events: BbrsEvent[] = [];

    client.start({
      onEvent: (event) => events.push(event),
      onStderr: () => undefined,
      onExit: () => undefined,
    });

    await waitFor(() => events.some((event) => event.type === "ready"));
    client.send({ type: "message", msg_id: "m1", content: "hello" });
    await waitFor(() => events.some((event) => event.type === "tool_request"));

    client.send({ type: "tool_approve", call_id: "mock-edit", scope: "once" });
    await waitFor(() => events.some((event) => event.type === "stream_end"));

    expect(events.some((event) => event.type === "text_delta")).toBe(true);
    expect(events.some((event) => event.type === "tool_running")).toBe(true);
    expect(events.some((event) => event.type === "tool_result")).toBe(true);
    expect(events.some((event) => event.type === "stream_end")).toBe(true);
    await client.close();
  });
});

async function waitFor(predicate: () => boolean, timeoutMs = 2_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!predicate()) {
    if (Date.now() >= deadline) {
      throw new Error("timed out waiting for bbrs event");
    }
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
}
