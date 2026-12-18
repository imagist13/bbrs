import { describe, expect, it } from "vitest";

import { extractCodeBlocks, latestAssistantCodeBlock } from "./codeBlocks";

describe("extractCodeBlocks", () => {
  it("extracts fenced code blocks in order", () => {
    const markdown = [
      "before",
      "```ts",
      "const a = 1;",
      "```",
      "middle",
      "```sh",
      "echo hi",
      "```",
    ].join("\n");
    expect(extractCodeBlocks(markdown)).toEqual(["const a = 1;", "echo hi"]);
  });

  it("extracts code blocks nested inside lists", () => {
    const markdown = [
      "1. first",
      "",
      "   ```python",
      "   print('nested')",
      "   ```",
    ].join("\n");
    expect(extractCodeBlocks(markdown)).toEqual(["print('nested')"]);
  });

  it("returns an empty array for prose and empty input", () => {
    expect(extractCodeBlocks("")).toEqual([]);
    expect(extractCodeBlocks("just text")).toEqual([]);
  });
});

describe("latestAssistantCodeBlock", () => {
  it("returns the last block of the newest message that has code", () => {
    const contents = [
      "```js\nold();\n```",
      "newer reply without code",
      "```ts\na();\n```\n\n```ts\nb();\n```",
    ];
    expect(latestAssistantCodeBlock(contents)).toBe("b();");
  });

  it("falls back to an older assistant message when the newest has none", () => {
    expect(latestAssistantCodeBlock(["```sh\nls\n```", "plain answer"])).toBe(
      "ls",
    );
  });

  it("returns undefined when no assistant message has code", () => {
    expect(latestAssistantCodeBlock(["hello", "world"])).toBeUndefined();
  });
});
