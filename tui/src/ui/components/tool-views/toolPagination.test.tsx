import { render } from "ink-testing-library";
import React, { useMemo } from "react";
import { describe, expect, it } from "vitest";

import type { BashSuccess } from "../../../tools/types";
import { FoldProvider, type FoldContextValue } from "../../folds";
import { BashResultView } from "./BashResultView";
import { BbrsResultView } from "./BbrsResultView";

function PagerProvider({
  activeToolId,
  children,
}: {
  activeToolId: string;
  children: React.ReactNode;
}) {
  const fold = useMemo<FoldContextValue>(
    () => ({
      isExpanded: () => true,
      toggle: () => undefined,
      focusedId: undefined,
      navigating: false,
      activeToolId,
      setActiveTool: () => undefined,
    }),
    [activeToolId],
  );
  return <FoldProvider value={fold}>{children}</FoldProvider>;
}

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 20));
}

describe("tool result paging", () => {
  it("shows the exact hidden line count for collapsed bash output", () => {
    const stdout = Array.from(
      { length: 8 },
      (_, index) => `out ${index + 1}`,
    ).join("\n");
    const result: BashSuccess = {
      stdout,
      stderr: "",
      exitCode: 0,
      command: "run",
      truncated: false,
      durationMs: 1,
    };
    const { lastFrame } = render(<BashResultView result={result} />);
    const frame = lastFrame() ?? "";
    expect(frame).toContain("out 5");
    expect(frame).not.toContain("out 6");
    expect(frame).toContain("+3 lines");
  });

  it("pages expanded bash output with ctrl+n and ctrl+p for the active tool", async () => {
    const stdout = Array.from(
      { length: 100 },
      (_, index) => `out ${index + 1}`,
    ).join("\n");
    const result: BashSuccess = {
      stdout,
      stderr: "",
      exitCode: 0,
      command: "run",
      truncated: false,
      durationMs: 1,
    };
    const { stdin, lastFrame } = render(
      <PagerProvider activeToolId="bash-1">
        <BashResultView result={result} expanded requestId="bash-1" />
      </PagerProvider>,
    );
    let frame = lastFrame() ?? "";
    expect(frame).toContain("out 1");
    expect(frame).toContain("out 40");
    expect(frame).not.toContain("out 41");
    expect(frame).toContain("page 1/3");

    stdin.write("\x0e");
    await settle();
    frame = lastFrame() ?? "";
    expect(frame).toContain("out 41");
    expect(frame).not.toContain("out 40");
    expect(frame).toContain("page 2/3");

    stdin.write("\x10");
    await settle();
    frame = lastFrame() ?? "";
    expect(frame).toContain("out 40");
    expect(frame).toContain("page 1/3");
  });

  it("pages expanded plain BBRs output", () => {
    const output = Array.from(
      { length: 50 },
      (_, index) => `row ${index + 1}`,
    ).join("\n");
    const { lastFrame } = render(
      <BbrsResultView result={{ output }} expanded requestId="bbrs-1" />,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("row 1");
    expect(frame).toContain("row 40");
    expect(frame).not.toContain("row 41");
    expect(frame).toContain("page 1/2");
  });
});
