import React, { memo, useMemo } from "react";
import { Box, Text } from "ink";
import { marked, Token, Tokens } from "marked";
import { getCurrentTheme } from "../theme";
import { displayWidth, truncateToWidth } from "../textWidth";

export interface InkMarkdownProps {
  children: string;
  /** Content width in columns, used for full-width rules and tables. */
  width?: number;
}

/**
 * Markdown renderer for Ink using marked.
 * Supports headings, paragraphs, code blocks, nested lists (including task
 * items), tables, blockquotes, links, and basic inline formatting.
 */
export const InkMarkdown = memo(function InkMarkdown({
  children,
  width,
}: InkMarkdownProps) {
  const tokens = useMemo(() => marked.lexer(children), [children]);

  return (
    <Box flexDirection="column">
      {tokens.map((token, idx) =>
        renderToken(token, idx, idx === tokens.length - 1, width),
      )}
    </Box>
  );
});

function renderToken(
  token: Token,
  key: number,
  isLast: boolean = false,
  width?: number,
  depth: number = 0,
): React.ReactNode {
  const marginBottom = isLast ? 0 : 1;

  switch (token.type) {
    case "heading":
      return (
        <Box key={key} marginBottom={token.depth <= 3 ? 1 : 0}>
          <Text bold>
            {token.tokens?.length
              ? renderInlineTokens(token.tokens)
              : token.text}
          </Text>
        </Box>
      );

    case "paragraph":
      return (
        <Box key={key} marginBottom={marginBottom}>
          <Text>{renderInlineTokens(token.tokens || [])}</Text>
        </Box>
      );

    case "code":
      return (
        <Box
          key={key}
          marginBottom={marginBottom}
          flexDirection="column"
          borderStyle="round"
          borderColor={getCurrentTheme().secondary}
          paddingX={1}
        >
          <Text color={getCurrentTheme().accent}>{token.text}</Text>
        </Box>
      );

    case "list":
      return renderList(
        token as unknown as Tokens.List,
        key,
        marginBottom,
        width,
        depth,
      );

    case "table":
      return renderTable(
        token as unknown as Tokens.Table,
        key,
        marginBottom,
        width,
      );

    case "blockquote":
      return (
        <Box
          key={key}
          marginBottom={marginBottom}
          borderStyle="round"
          borderColor={getCurrentTheme().secondary}
          paddingX={1}
        >
          <Text color={getCurrentTheme().secondary}>{token.text}</Text>
        </Box>
      );

    case "space":
      return <Box key={key} />;

    case "hr": {
      const ruleWidth = Math.max(
        1,
        width ?? Math.max(1, (process.stdout.columns || 80) - 12),
      );
      return (
        <Box key={key} marginBottom={marginBottom} width="100%">
          <Text>{"─".repeat(ruleWidth)}</Text>
        </Box>
      );
    }

    default:
      // Fallback for unsupported token types
      if ("raw" in token) {
        return <Text key={key}>{token.raw}</Text>;
      }
      return null;
  }
}

function renderList(
  token: Tokens.List,
  key: number,
  marginBottom: number,
  width: number | undefined,
  depth: number,
): React.ReactNode {
  const start = Number(token.start) || 1;
  return (
    <Box key={key} marginBottom={marginBottom} flexDirection="column">
      {token.items.map((item: Tokens.ListItem, index: number) => {
        const marker = token.ordered
          ? `${start + index}.`
          : depth % 2 === 0
            ? "•"
            : "◦";
        const checkbox = item.task ? (item.checked ? "[x] " : "[ ] ") : "";
        const markerWidth = displayWidth(marker);
        const [firstToken, ...restTokens] = item.tokens;
        let firstContent: React.ReactNode = null;
        let childTokens = restTokens;
        if (firstToken?.type === "text" || firstToken?.type === "paragraph") {
          firstContent = firstToken.tokens
            ? renderInlineTokens(firstToken.tokens)
            : firstToken.text;
        } else if (firstToken) {
          childTokens = item.tokens;
        }

        return (
          <Box
            key={index}
            flexDirection="column"
            marginBottom={token.loose && index < token.items.length - 1 ? 1 : 0}
          >
            <Box flexDirection="row">
              <Text>{marker} </Text>
              <Text>
                {checkbox}
                {firstContent}
              </Text>
            </Box>
            {childTokens.length > 0 && (
              <Box
                flexDirection="column"
                marginLeft={markerWidth + 1}
                paddingLeft={1}
              >
                {childTokens.map((child, childIndex) =>
                  renderToken(
                    child,
                    childIndex,
                    childIndex === childTokens.length - 1,
                    width,
                    depth + 1,
                  ),
                )}
              </Box>
            )}
          </Box>
        );
      })}
    </Box>
  );
}

function tableCellText(text: string): string {
  return text.replace(/\s*\n\s*/g, " ").trim();
}

function formatTableCell(
  text: string,
  columnWidth: number,
  align: "left" | "center" | "right" | null | undefined,
): string {
  const clipped = truncateToWidth(text, columnWidth);
  const padding = Math.max(0, columnWidth - displayWidth(clipped));
  if (align === "right") {
    return " ".repeat(padding) + clipped;
  }
  if (align === "center") {
    const left = Math.floor(padding / 2);
    return " ".repeat(left) + clipped + " ".repeat(padding - left);
  }
  return clipped + " ".repeat(padding);
}

function renderTable(
  token: Tokens.Table,
  key: number,
  marginBottom: number,
  width: number | undefined,
): React.ReactNode {
  const header = token.header.map((cell) => tableCellText(cell.text));
  const rows = token.rows.map((row) =>
    row.map((cell) => tableCellText(cell.text)),
  );
  const columnCount = Math.max(header.length, ...rows.map((row) => row.length));
  if (columnCount === 0) {
    return null;
  }

  const maxWidth = Math.max(
    12,
    width ?? Math.max(20, (process.stdout.columns || 80) - 12),
  );
  const separatorWidth = 3 * (columnCount - 1);
  const available = Math.max(columnCount, maxWidth - separatorWidth);
  const widths: number[] = Array.from({ length: columnCount }, () => 1);
  const consider = (cellText: string, column: number) => {
    widths[column] = Math.max(
      widths[column] ?? 1,
      Math.min(displayWidth(cellText), available),
    );
  };
  header.forEach((cellText, column) => consider(cellText, column));
  rows.forEach((row) =>
    row.forEach((cellText, column) => consider(cellText, column)),
  );
  let total = widths.reduce((sum, columnWidth) => sum + columnWidth, 0);
  while (total > available) {
    let widest = -1;
    for (let column = 0; column < widths.length; column += 1) {
      const columnWidth = widths[column] ?? 1;
      if (
        columnWidth > 1 &&
        (widest === -1 || columnWidth > (widths[widest] ?? 1))
      ) {
        widest = column;
      }
    }
    if (widest === -1) {
      break;
    }
    widths[widest] = (widths[widest] ?? 1) - 1;
    total -= 1;
  }

  const alignFor = (
    column: number,
    cellAlign?: "left" | "center" | "right" | null,
  ): "left" | "center" | "right" | null | undefined =>
    cellAlign ?? token.align?.[column];
  const formatRow = (cells: string[], headerRow: boolean): React.ReactNode => (
    <Text bold={headerRow}>
      {Array.from({ length: columnCount }, (_, column) => {
        const cellText = cells[column] ?? "";
        const cellAlign = headerRow
          ? token.header[column]?.align
          : token.rows[0]?.[column]?.align;
        return formatTableCell(
          cellText,
          widths[column] ?? 1,
          alignFor(column, cellAlign),
        );
      }).join(" │ ")}
    </Text>
  );
  const rule = widths.map((columnWidth) => "─".repeat(columnWidth)).join("─┼─");

  return (
    <Box key={key} flexDirection="column" marginBottom={marginBottom}>
      {formatRow(header, true)}
      <Text dimColor>{rule}</Text>
      {rows.map((row, index) => (
        <React.Fragment key={index}>{formatRow(row, false)}</React.Fragment>
      ))}
    </Box>
  );
}

function renderInlineTokens(tokens: Token[]): React.ReactNode {
  return tokens.map((token: Token, idx: number) => {
    switch (token.type) {
      case "text":
        // Check for interruption marker and highlight it
        // Note: This handles the "[Interrupted by User]" marker that is added
        // to the message content in toOpenAIMessages() for API context preservation
        if (token.text.includes("[Interrupted by User]")) {
          const parts = token.text.split("[Interrupted by User]");
          return (
            <React.Fragment key={idx}>
              {parts[0]}
              <Text color={getCurrentTheme().error} bold>
                [Interrupted by User]
              </Text>
              {parts[1]}
            </React.Fragment>
          );
        }
        return <React.Fragment key={idx}>{token.text}</React.Fragment>;

      case "strong":
        return (
          <Text key={idx} bold>
            {renderInlineTokens(token.tokens || [])}
          </Text>
        );

      case "em":
        return (
          <Text key={idx} italic>
            {renderInlineTokens(token.tokens || [])}
          </Text>
        );

      case "codespan":
        return (
          <Text key={idx} color={getCurrentTheme().accent}>
            {token.text}
          </Text>
        );

      case "link":
        return (
          <Text key={idx} underline color={getCurrentTheme().accent}>
            {token.text}
          </Text>
        );

      case "br":
        return <React.Fragment key={idx}>{"\n"}</React.Fragment>;

      default:
        if ("raw" in token) {
          return <React.Fragment key={idx}>{token.raw}</React.Fragment>;
        }
        return null;
    }
  });
}

export default InkMarkdown;
