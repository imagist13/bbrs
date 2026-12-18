/**
 * Window a multi-line input around the cursor line so the prompt box keeps a
 * bounded height while still indicating lines hidden above or below.
 */

export interface VisibleLineWindow {
  /** First visible logical line index. */
  start: number;
  /** Exclusive end line index. */
  end: number;
  hiddenAbove: number;
  hiddenBelow: number;
}

function windowForBudget(
  totalLines: number,
  cursorLine: number,
  budget: number,
): { start: number; end: number } {
  const clampedCursor = Math.min(totalLines - 1, Math.max(0, cursorLine));
  let start = clampedCursor - Math.floor((budget - 1) / 2);
  start = Math.max(0, Math.min(start, totalLines - budget));
  return { start, end: start + budget };
}

export function computeVisibleLines(
  totalLines: number,
  cursorLine: number,
  maxRows: number,
): VisibleLineWindow {
  if (totalLines <= 0) {
    return { start: 0, end: 0, hiddenAbove: 0, hiddenBelow: 0 };
  }
  const rows = Math.max(1, maxRows);
  if (totalLines <= rows) {
    return { start: 0, end: totalLines, hiddenAbove: 0, hiddenBelow: 0 };
  }

  let start = 0;
  let end = totalLines;
  for (let iteration = 0; iteration < 3; iteration += 1) {
    const indicators = (start > 0 ? 1 : 0) + (end < totalLines ? 1 : 0);
    const budget = Math.max(1, rows - indicators);
    const next = windowForBudget(totalLines, cursorLine, budget);
    start = next.start;
    end = next.end;
  }

  return {
    start,
    end,
    hiddenAbove: start,
    hiddenBelow: totalLines - end,
  };
}
