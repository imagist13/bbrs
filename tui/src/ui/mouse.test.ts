import { describe, expect, it } from "vitest";

import {
  isMouseSequence,
  MOUSE_DISABLE_SEQUENCE,
  MOUSE_ENABLE_SEQUENCE,
  parseMouseEvents,
  parseSgrMouse,
  stripMouseSequences,
} from "./mouse";

describe("SGR mouse parsing", () => {
  it("parses left press/release in both Ink-normalized and raw forms", () => {
    expect(parseSgrMouse("[<0;12;5M")).toEqual({
      button: "left",
      release: false,
      motion: false,
      x: 12,
      y: 5,
    });
    expect(parseSgrMouse("\x1b[<0;12;5m")).toMatchObject({
      button: "left",
      release: true,
    });
    expect(isMouseSequence("[<0;12;5M")).toBe(true);
    expect(isMouseSequence("hello")).toBe(false);
  });

  it("recognizes wheel events and motion", () => {
    expect(parseSgrMouse("[<64;1;1M")?.button).toBe("wheel-up");
    expect(parseSgrMouse("[<65;1;1M")?.button).toBe("wheel-down");
    expect(parseSgrMouse("[<32;1;1M")).toMatchObject({
      button: "left",
      motion: true,
    });
  });

  it("parses coalesced reports including the decimal-only terminal form", () => {
    const input = "[555555;20;20M[444444;46;8M[<65;10;12M";

    expect(parseMouseEvents(input)).toHaveLength(3);
    expect(parseMouseEvents(input)[2]).toMatchObject({
      button: "wheel-down",
      x: 10,
      y: 12,
    });
    expect(isMouseSequence(input)).toBe(true);
    expect(stripMouseSequences(input)).toBe("");
  });

  it("removes mouse reports without discarding surrounding pasted text", () => {
    expect(stripMouseSequences("before[35;12;5Mmiddle\x1b[<64;7;9Mafter")).toBe(
      "beforemiddleafter",
    );
  });

  it("removes malformed control-report fragments from terminal-only chunks", () => {
    expect(stripMouseSequences("[;40;28M[21;27m")).toBe("");
    expect(
      stripMouseSequences("[;40;28M[21;27m[9;22m[555555;20;20M[;40;28m"),
    ).toBe("");
    expect(stripMouseSequences("keep[21;27m")).toBe("keep[21;27m");
  });

  it("resets stale motion and legacy mouse modes before capturing input", () => {
    for (const mode of ["1002", "1003", "1005", "1015", "1016"]) {
      expect(MOUSE_ENABLE_SEQUENCE).toContain(`?${mode}l`);
      expect(MOUSE_DISABLE_SEQUENCE).toContain(`?${mode}l`);
    }
    expect(MOUSE_ENABLE_SEQUENCE).toMatch(/\?1000h.*\?1006h$/);
    expect(MOUSE_DISABLE_SEQUENCE).not.toContain("h");
  });
});
