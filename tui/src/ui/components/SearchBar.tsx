import { Box, Text } from "ink";

import { getCurrentTheme } from "../theme";
import { truncateToWidth } from "../textWidth";

export interface SearchBarProps {
  query: string;
  current: number;
  total: number;
  snippet?: string;
  width: number;
}

export function SearchBar({
  query,
  current,
  total,
  snippet,
  width,
}: SearchBarProps) {
  const counter = total > 0 ? ` ${current}/${total}` : " 0/0";
  const hint = "enter/↓ next · shift+enter/↑ prev · esc close";
  const prefix = "search: ";
  const body = query.length > 0 ? query : "";
  const reserved = prefix.length + counter.length + hint.length + 6;
  const snippetBudget = Math.max(0, width - reserved - body.length);
  const snippetText =
    snippet && snippetBudget > 8
      ? `  ${truncateToWidth(snippet, snippetBudget)}`
      : "";
  const line = truncateToWidth(
    `${prefix}${body}${counter}${snippetText}  · ${hint}`,
    width,
  );

  return (
    <Box width="100%" height={1} paddingX={1}>
      <Text color={getCurrentTheme().brand}>{line}</Text>
    </Box>
  );
}

export default SearchBar;
