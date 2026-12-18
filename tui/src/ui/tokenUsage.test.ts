import { describe, expect, it } from "vitest";

import {
  applyTokenSnapshot,
  EMPTY_TOKEN_USAGE,
  estimateTokensFromText,
  formatTokenCount,
  recordTokenUsage,
} from "./tokenUsage";

describe("token usage accounting", () => {
  it("treats each report as a cumulative session snapshot instead of adding it", () => {
    const first = recordTokenUsage(EMPTY_TOKEN_USAGE, {
      inputTokens: 1_200,
      outputTokens: 300,
      cacheReadTokens: 400,
      cacheWriteTokens: 100,
    });
    const second = recordTokenUsage(first, {
      inputTokens: 2_100,
      outputTokens: 500,
      cacheReadTokens: 1_500,
    });

    // The second report already includes the first report's usage.
    expect(second).toMatchObject({
      inputTokens: 2_100,
      outputTokens: 500,
      cacheReadTokens: 1_500,
      cacheWriteTokens: 0,
      totalTokens: 2_600,
    });
    expect(second.turns).toBe(2);
  });

  it("ignores negative and non-finite usage values", () => {
    const usage = recordTokenUsage(EMPTY_TOKEN_USAGE, {
      inputTokens: -10,
      outputTokens: Number.NaN,
    });
    expect(usage).toBe(EMPTY_TOKEN_USAGE);
  });

  it("syncs mid-run snapshots without counting another completed turn", () => {
    const first = recordTokenUsage(EMPTY_TOKEN_USAGE, {
      inputTokens: 1_000,
      outputTokens: 200,
    });
    const synced = applyTokenSnapshot(first, {
      inputTokens: 1_500,
      outputTokens: 350,
      cacheReadTokens: 300,
    });

    expect(synced).toMatchObject({
      inputTokens: 1_500,
      outputTokens: 350,
      cacheReadTokens: 300,
      totalTokens: 1_850,
      turns: 1,
    });
    // An all-zero interrupted report leaves the snapshot untouched.
    expect(
      applyTokenSnapshot(synced, { inputTokens: 0, outputTokens: 0 }),
    ).toBe(synced);
  });

  it("estimates live tokens from mixed-width text", () => {
    expect(estimateTokensFromText("")).toBe(0);
    expect(estimateTokensFromText("abcd")).toBe(1);
    expect(estimateTokensFromText("abcde")).toBe(2);
    expect(estimateTokensFromText("你好世界")).toBe(4);
    expect(estimateTokensFromText("hi你好")).toBe(3);
  });

  it("formats token counts compactly across unit boundaries", () => {
    expect(formatTokenCount(0)).toBe("0");
    expect(formatTokenCount(999)).toBe("999");
    expect(formatTokenCount(1_200)).toBe("1.2K");
    expect(formatTokenCount(12_300)).toBe("12.3K");
    expect(formatTokenCount(123_000)).toBe("123K");
    expect(formatTokenCount(1_250_000)).toBe("1.25M");
  });
});
