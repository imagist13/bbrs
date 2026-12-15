import { describe, expect, it } from "vitest";

import type { ToolCallSuccess } from "../tools/runner.types";
import { summarizeToolCall } from "./toolSummary";

function success(
  toolName: string,
  result: Record<string, unknown>,
): ToolCallSuccess {
  return {
    status: "success",
    requestId: "call",
    toolName,
    startedAt: "2026-12-15T00:00:00.000Z",
    input: {},
    result,
  };
}

describe("summarizeToolCall", () => {
  it("reports meaningful counts without requiring tool arguments", () => {
    expect(
      summarizeToolCall(success("Read", { output: "line\nline\nline" }), "/p"),
    ).toBe("3 lines");
    expect(
      summarizeToolCall(success("Grep", { output: "No matches found" }), "/p"),
    ).toBe("no matches");
    expect(
      summarizeToolCall(
        success("Grep", {
          output: "src/a.ts:12: one\nsrc/b.ts:3: two\ntotal",
        }),
        "/p",
      ),
    ).toBe("2 matches");
    expect(
      summarizeToolCall(
        success("ExecCommand", {
          output: "Exit code: 0\nfirst\nsecond\nthird",
        }),
        "/p",
      ),
    ).toBe("exit 0 · 3 lines");
    expect(
      summarizeToolCall(success("Glob", { output: "No files matched" }), "/p"),
    ).toBe("no files matched");
  });

  it("prefers structured diff statistics and strips unified-diff prefixes", () => {
    expect(
      summarizeToolCall(
        success("Edit", {
          output: "",
          presentation: {
            changes: [
              {
                path: "/project/src/example.ts",
                additions: 4,
                deletions: 2,
              },
            ],
          },
        }),
        "/project",
      ),
    ).toBe("src/example.ts +4 -2");

    expect(
      summarizeToolCall(
        success("Edit", {
          output: "--- a/example.ts\n+++ b/example.ts\n-old\n+new",
        }),
        "/project",
      ),
    ).toBe("example.ts +1 -1");
  });
});
