import { describe, expect, it } from "vitest";

import { isMouseSequence, parseSgrMouse } from "./mouse";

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
});
