import React from "react";
import { Box, Text } from "ink";
import { marked, type Token, type Tokens } from "marked";

import { theme } from "../../theme";

export interface InkMarkdownProps {
  children: string;
}

/**
 * Adapted from mini-kode's MIT-licensed InkMarkdown component.
 * It intentionally supports the common Markdown subset used in agent output.
 */
export function InkMarkdown({ children }: InkMarkdownProps) {
  const tokens = marked.lexer(children);

  return (
    <Box flexDirection="column">
      {tokens.map((token, index) => renderToken(token, index, index === tokens.length - 1))}
    </Box>
  );
}

function renderToken(token: Token, key: number, isLast = false): React.ReactNode {
  const marginBottom = isLast ? 0 : 1;

  switch (token.type) {
    case "heading":
      return (
        <Box key={key} marginBottom={token.depth <= 3 ? 1 : 0}>
          <Text bold>{token.text}</Text>
        </Box>
      );
    case "paragraph":
      return (
        <Box key={key} marginBottom={marginBottom}>
          <Text>{renderInlineTokens(token.tokens ?? [])}</Text>
        </Box>
      );
    case "code":
      return (
        <Box
          key={key}
          marginBottom={marginBottom}
          flexDirection="column"
          borderStyle="round"
          borderColor={theme.secondary}
          paddingX={1}
        >
          <Text color={theme.accent}>{token.text}</Text>
        </Box>
      );
    case "list":
      return (
        <Box key={key} marginBottom={marginBottom} flexDirection="column">
          {token.items.map((item: Tokens.ListItem, index: number) => {
            const content =
              item.tokens.length === 1 && item.tokens[0].type === "text" && item.tokens[0].tokens
                ? renderInlineTokens(item.tokens[0].tokens)
                : renderInlineTokens(item.tokens);
            return (
              <Box key={index}>
                <Text>{token.ordered ? `${index + 1}.` : "•"} </Text>
                <Text>{content}</Text>
              </Box>
            );
          })}
        </Box>
      );
    case "blockquote":
      return (
        <Box
          key={key}
          marginBottom={marginBottom}
          borderStyle="round"
          borderColor={theme.secondary}
          paddingX={1}
        >
          <Text color={theme.secondary}>{token.text}</Text>
        </Box>
      );
    case "space":
      return <Box key={key} />;
    case "hr":
      return (
        <Box key={key} marginBottom={marginBottom}>
          <Text color={theme.secondary}>{"─".repeat(Math.max(20, (process.stdout.columns ?? 80) - 12))}</Text>
        </Box>
      );
    default:
      return "raw" in token ? <Text key={key}>{token.raw}</Text> : null;
  }
}

function renderInlineTokens(tokens: Token[]): React.ReactNode {
  return tokens.map((token, index) => {
    switch (token.type) {
      case "text":
        return <React.Fragment key={index}>{token.text}</React.Fragment>;
      case "strong":
        return (
          <Text key={index} bold>
            {renderInlineTokens(token.tokens ?? [])}
          </Text>
        );
      case "em":
        return (
          <Text key={index} italic>
            {renderInlineTokens(token.tokens ?? [])}
          </Text>
        );
      case "codespan":
        return (
          <Text key={index} color={theme.accent}>
            {token.text}
          </Text>
        );
      case "link":
        return (
          <Text key={index} underline color={theme.accent}>
            {token.text}
          </Text>
        );
      case "br":
        return <React.Fragment key={index}>{"\n"}</React.Fragment>;
      default:
        return "raw" in token ? <React.Fragment key={index}>{token.raw}</React.Fragment> : null;
    }
  });
}
