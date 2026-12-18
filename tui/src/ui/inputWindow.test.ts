import { describe, expect, it } from "vitest";

import { computeVisibleLines } from "./inputWindow";

describe("computeVisibleLines", () => {
  it("shows all lines when they fit within the row budget", () => {
    expect(computeVisibleLines(4, 2, 6)).toEqual({
      start: 0,
      end: 4,
      hiddenAbove: 0,
      hiddenBelow: 0,
    });
  });

  it("keeps the cursor line visible and accounts for indicator rows", () => {
    const window = computeVisibleLines(20, 10, 6);

    expect(window.start).toBeGreaterThan(0);
    expect(window.hiddenAbove).toBe(window.start);
    expect(window.hiddenBelow).toBe(20 - window.end);
    expect(window.end - window.start).toBe(4);
    expect(window.start <= 10 && 10 < window.end).toBe(true);
    const renderedRows =
      window.end -
      window.start +
      (window.hiddenAbove > 0 ? 1 : 0) +
      (window.hiddenBelow > 0 ? 1 : 0);
    expect(renderedRows).toBeLessThanOrEqual(6);
  });

  it("drops the top indicator when the cursor is near the start", () => {
    const window = computeVisibleLines(12, 0, 6);

    expect(window.hiddenAbove).toBe(0);
    expect(window.start).toBe(0);
    expect(window.hiddenBelow).toBe(12 - window.end);
    expect(window.end - window.start).toBe(5);
  });

  it("drops the bottom indicator when the cursor is at the end", () => {
    const window = computeVisibleLines(12, 11, 6);

    expect(window.hiddenBelow).toBe(0);
    expect(window.end).toBe(12);
    expect(window.hiddenAbove).toBe(window.start);
    expect(window.end - window.start).toBe(5);
  });

  it("handles empty input", () => {
    expect(computeVisibleLines(0, 0, 6)).toEqual({
      start: 0,
      end: 0,
      hiddenAbove: 0,
      hiddenBelow: 0,
    });
  });
});
