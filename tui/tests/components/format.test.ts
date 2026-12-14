import { describe, expect, test } from "bun:test";

import {
  approvalScopeLabel,
  compactJson,
  formatToolCategory,
  formatUsage,
} from "../../src/components/format";

describe("approval presentation", () => {
  test("describes category-wide approval instead of a single call", () => {
    expect(approvalScopeLabel("edit")).toBe("Allow all file edit tools this session");
  });

  test("formats tool categories for compact display", () => {
    expect(formatToolCategory("info")).toBe("read-only");
    expect(formatToolCategory("mcp")).toBe("MCP");
  });
});

describe("presentation helpers", () => {
  test("switches usage units at display boundaries", () => {
    expect(formatUsage(999)).toBe("999");
    expect(formatUsage(1_500)).toBe("1.5k");
    expect(formatUsage(25_000)).toBe("25k");
    expect(formatUsage(1_250_000)).toBe("1.3m");
  });

  test("truncates large tool arguments predictably", () => {
    expect(compactJson({ value: "x".repeat(50) }, 20)).toEndWith("\n…");
  });
});
