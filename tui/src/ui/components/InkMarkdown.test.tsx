import { render } from "ink-testing-library";
import React from "react";
import { describe, expect, it } from "vitest";

import { InkMarkdown } from "./InkMarkdown";

describe("InkMarkdown tables and nested lists", () => {
  it("renders aligned markdown tables with a separator rule", () => {
    const markdown = [
      "| Name | Count |",
      "| :--- | ---: |",
      "| apples | 12 |",
      "| pears | 3 |",
    ].join("\n");
    const { lastFrame } = render(
      <InkMarkdown width={60}>{markdown}</InkMarkdown>,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("Name");
    expect(frame).toContain("Count");
    expect(frame).toContain("┼");
    expect(frame).toContain("apples");
    expect(frame).toContain("pears");
    expect(
      frame.split("\n").filter((line) => line.includes("Name")).length,
    ).toBe(1);
  });

  it("truncates wide table cells to the available width", () => {
    const markdown = [
      "| A | B |",
      "| - | - |",
      "| a very long cell value that should be clipped | b |",
    ].join("\n");
    const { lastFrame } = render(
      <InkMarkdown width={24}>{markdown}</InkMarkdown>,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("│");
    expect(frame).toContain("…");
    expect(frame).not.toContain("should be clipped");
  });

  it("renders nested lists with alternate markers and task checkboxes", () => {
    const markdown = [
      "- parent",
      "  - child",
      "    - grandchild",
      "- [x] done",
    ].join("\n");
    const { lastFrame } = render(
      <InkMarkdown width={60}>{markdown}</InkMarkdown>,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("• parent");
    expect(frame).toContain("◦ child");
    expect(frame).toContain("• grandchild");
    expect(frame).toContain("[x] done");
  });

  it("renders ordered lists with the declared start number", () => {
    const markdown = ["3. third", "4. fourth"].join("\n");
    const { lastFrame } = render(
      <InkMarkdown width={40}>{markdown}</InkMarkdown>,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("3. third");
    expect(frame).toContain("4. fourth");
  });
});
