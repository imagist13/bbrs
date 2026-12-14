import { describe, expect, test } from "bun:test";

import { NdjsonDecoder } from "../../src/protocol/ndjson";

describe("NdjsonDecoder", () => {
  test("waits for a complete line across chunks", () => {
    const decoder = new NdjsonDecoder();

    expect(decoder.feed('{"type":"pong"}\n{"type":"text_')).toHaveLength(1);
    const items = decoder.feed('delta","msg_id":"m1","text":"hi"}\n');

    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({
      ok: true,
      event: { type: "text_delta", msg_id: "m1", text: "hi" },
    });
  });

  test("accepts CRLF and reports malformed JSON with its line", () => {
    const decoder = new NdjsonDecoder();
    const items = decoder.feed('{"type":"pong"}\r\n{"type":\r\n');

    expect(items[0]).toEqual({
      ok: true,
      event: { type: "pong" },
      line: 1,
    });
    expect(items[1]).toMatchObject({
      ok: false,
      line: 2,
    });
    if (!items[1].ok) {
      expect(items[1].error).toContain("JSON Parse error");
    }
  });

  test("flushes an unterminated final event", () => {
    const decoder = new NdjsonDecoder();
    expect(decoder.feed('{"type":"pong"}')).toEqual([]);
    expect(decoder.finish()).toEqual([
      {
        ok: true,
        event: { type: "pong" },
        line: 1,
      },
    ]);
  });
});
