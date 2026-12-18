import { marked, type Token } from "marked";

function collectFromTokens(tokens: Token[], out: string[]): void {
  for (const token of tokens) {
    if (token.type === "code") {
      out.push(token.text);
      continue;
    }
    if (token.type === "list") {
      for (const item of token.items) {
        collectFromTokens(item.tokens, out);
      }
      continue;
    }
    if ("tokens" in token && Array.isArray(token.tokens)) {
      collectFromTokens(token.tokens, out);
    }
  }
}

/** Extract fenced/indented code blocks from markdown source, in order. */
export function extractCodeBlocks(markdown: string): string[] {
  if (!markdown) {
    return [];
  }
  const out: string[] = [];
  collectFromTokens(marked.lexer(markdown), out);
  return out;
}

/**
 * Return the most recent code block from assistant markdown in the
 * conversation. Searches newest messages first.
 */
export function latestAssistantCodeBlock(
  assistantContents: string[],
): string | undefined {
  for (let index = assistantContents.length - 1; index >= 0; index -= 1) {
    const blocks = extractCodeBlocks(assistantContents[index] ?? "");
    if (blocks.length > 0) {
      return blocks[blocks.length - 1];
    }
  }
  return undefined;
}
