import { describe, expect, it } from "vitest";

import { parseCompactionNotice } from "./compaction";

describe("parseCompactionNotice", () => {
  it("parses a successful autocompact summary", () => {
    const notice = parseCompactionNotice(
      "Autocompact: summarized 12 messages (48200 tokens → compact)",
      "c1",
    );
    expect(notice).toMatchObject({
      kind: "compaction",
      id: "c1",
      category: "autocompact",
      raw: "Autocompact: summarized 12 messages (48200 tokens → compact)",
    });
    expect(notice?.summary).toContain("Summarized 12 messages");
    expect(notice?.summary).toContain("48.2K tokens");
  });

  it("parses microcompact token savings", () => {
    const notice = parseCompactionNotice(
      "Microcompact: cleared 3 tool results (~4100 tokens freed)",
      "c2",
    );
    expect(notice?.category).toBe("microcompact");
    expect(notice?.summary).toBe("Cleared 3 tool results · ~4.1K tokens freed");
  });

  it("categorizes skipped, disabled, and failed compaction", () => {
    expect(
      parseCompactionNotice(
        "Autocompact: skipped (circuit breaker tripped after 3 consecutive failures, context_tokens=1)",
        "c3",
      )?.category,
    ).toBe("skipped");
    expect(
      parseCompactionNotice(
        "Autocompact: disabled (compact.enabled=false, context_tokens=1, threshold=2)",
        "c4",
      )?.category,
    ).toBe("disabled");
    expect(
      parseCompactionNotice("Autocompact failed: provider timeout", "c5"),
    ).toMatchObject({
      category: "error",
      summary: "Failed · provider timeout",
    });
  });

  it("ignores unrelated informational messages", () => {
    expect(parseCompactionNotice("Cache: 87% hit rate", "c6")).toBeUndefined();
    expect(parseCompactionNotice("Tool call: Read", "c7")).toBeUndefined();
  });
});
