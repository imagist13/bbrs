import { describe, expect, it, vi } from "vitest";

import { copyToClipboard, osc52Sequence } from "./clipboard";

describe("osc52Sequence", () => {
  it("encodes UTF-8 text as base64 in the OSC 52 format", () => {
    const sequence = osc52Sequence("hello");
    expect(sequence).toBe("\x1b]52;c;aGVsbG8=\x07");
  });
});

describe("copyToClipboard", () => {
  it("writes OSC 52 on a TTY and falls back to platform command", async () => {
    const writeStdout = vi.fn();
    const runCommand = vi.fn().mockResolvedValue(true);
    const ok = await copyToClipboard("copied", {
      isTTY: true,
      writeStdout,
      platform: "linux",
      runCommand,
    });
    expect(ok).toBe(true);
    expect(writeStdout).toHaveBeenCalledWith(osc52Sequence("copied"));
    expect(runCommand).toHaveBeenCalledWith("wl-copy", [], "copied");
  });

  it("uses clip on win32 when stdout is not a TTY", async () => {
    const runCommand = vi.fn().mockResolvedValue(true);
    const ok = await copyToClipboard("win-text", {
      isTTY: false,
      platform: "win32",
      runCommand,
    });
    expect(ok).toBe(true);
    expect(runCommand).toHaveBeenCalledTimes(1);
    expect(runCommand).toHaveBeenCalledWith("clip", [], "win-text");
  });

  it("reports failure when neither TTY nor any clipboard command works", async () => {
    const runCommand = vi.fn().mockResolvedValue(false);
    const ok = await copyToClipboard("text", {
      isTTY: false,
      platform: "linux",
      runCommand,
    });
    expect(ok).toBe(false);
    expect(runCommand.mock.calls.map((call) => call[0])).toEqual([
      "wl-copy",
      "xclip",
      "xsel",
    ]);
  });

  it("succeeds on a TTY even when platform commands fail", async () => {
    const writeStdout = vi.fn();
    const runCommand = vi.fn().mockResolvedValue(false);
    const ok = await copyToClipboard("text", {
      isTTY: true,
      writeStdout,
      platform: "darwin",
      runCommand,
    });
    expect(ok).toBe(true);
  });
});
