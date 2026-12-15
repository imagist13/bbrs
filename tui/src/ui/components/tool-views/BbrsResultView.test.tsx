import { render } from "ink-testing-library";
import React from "react";
import { describe, expect, it } from "vitest";

import type { ToolPresentation } from "../../../bbrs/protocol";
import { BbrsResultView } from "./BbrsResultView";

const presentation: ToolPresentation = {
  changes: [
    {
      path: "src/example.ts",
      kind: "modified",
      additions: 10,
      deletions: 0,
      truncated: false,
      hunks: [
        {
          old_start: 1,
          old_lines: 1,
          new_start: 1,
          new_lines: 10,
          lines: Array.from({ length: 10 }, (_, index) => ({
            kind: "addition" as const,
            old_line: null,
            new_line: index + 1,
            content: `const value${index + 1} = ${index + 1};`,
            content_truncated: false,
          })),
        },
      ],
    },
  ],
};

describe("BbrsResultView", () => {
  it("folds long structured diffs by default", () => {
    const { lastFrame } = render(
      <BbrsResultView result={{ presentation }} cwd="/project" />,
    );
    const frame = lastFrame() ?? "";

    expect(frame).toContain("Updated(src/example.ts)");
    expect(frame).toContain("+10");
    expect(frame).toContain("const value1 = 1;");
    expect(frame).toContain("more lines");
    expect(frame).toContain("ctrl+o to expand");
    expect(frame).not.toContain("const value10 = 10;");
  });

  it("shows the full structured diff when expanded", () => {
    const { lastFrame } = render(
      <BbrsResultView result={{ presentation }} cwd="/project" expanded />,
    );
    const frame = lastFrame() ?? "";

    expect(frame).toContain("const value10 = 10;");
    expect(frame).toContain("ctrl+o to collapse diff");
  });

  it("preserves hunk boundaries and renders both sides of changed lines", () => {
    const multiHunk: ToolPresentation = {
      changes: [
        {
          path: "src/multi.ts",
          kind: "modified",
          additions: 2,
          deletions: 2,
          truncated: false,
          hunks: [
            {
              old_start: 4,
              old_lines: 2,
              new_start: 4,
              new_lines: 2,
              lines: [
                {
                  kind: "context",
                  old_line: 4,
                  new_line: 4,
                  content: "keep();",
                  content_truncated: false,
                },
                {
                  kind: "deletion",
                  old_line: 5,
                  new_line: null,
                  content: "const total = price * quantity;",
                  content_truncated: false,
                },
                {
                  kind: "addition",
                  old_line: null,
                  new_line: 5,
                  content: "const total = price * quantity + tax;",
                  content_truncated: false,
                },
              ],
            },
            {
              old_start: 40,
              old_lines: 1,
              new_start: 40,
              new_lines: 1,
              lines: [
                {
                  kind: "deletion",
                  old_line: 40,
                  new_line: null,
                  content: "return oldValue;",
                  content_truncated: false,
                },
                {
                  kind: "addition",
                  old_line: null,
                  new_line: 40,
                  content: "return newValue;",
                  content_truncated: false,
                },
              ],
            },
          ],
        },
      ],
    };

    const { lastFrame } = render(
      <BbrsResultView result={{ presentation: multiHunk }} expanded />,
    );
    const frame = lastFrame() ?? "";

    expect(frame).toContain("@@ -4,2 +4,2 @@");
    expect(frame).toContain("@@ -40,1 +40,1 @@");
    expect(frame).toContain("- const total = price * quantity;");
    expect(frame).toContain("+ const total = price * quantity + tax;");
    expect(frame).toContain("- return oldValue;");
  });
});
