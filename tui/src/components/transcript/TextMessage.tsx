import { Box, Text } from "ink";

import type { AssistantCell, ErrorCell, InfoCell, ThinkingCell, UserCell } from "../types";
import { InkMarkdown } from "./InkMarkdown";
import { theme } from "../../theme";

export function UserMessage({ cell }: { cell: UserCell }) {
  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={theme.secondary}>{">"}</Text>
      </Box>
      <Box flexGrow={1}>
        <Text>{cell.text}</Text>
      </Box>
    </Box>
  );
}

export function AssistantMessage({ cell }: { cell: AssistantCell }) {
  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={theme.success}>●</Text>
      </Box>
      <Box flexDirection="column" flexGrow={1}>
        <InkMarkdown>{cell.markdown}</InkMarkdown>
      </Box>
    </Box>
  );
}

export function ThinkingMessage({ cell }: { cell: ThinkingCell }) {
  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={theme.secondary}>○</Text>
      </Box>
      <Box flexDirection="column">
        <Text color={theme.secondary} dimColor>
          thinking
        </Text>
        <Text color={theme.secondary} dimColor>
          {cell.text}
        </Text>
      </Box>
    </Box>
  );
}

export function ErrorMessage({ cell }: { cell: ErrorCell }) {
  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={theme.error}>●</Text>
      </Box>
      <Text color={theme.error}>{cell.text}</Text>
    </Box>
  );
}

export function InfoMessage({ cell }: { cell: InfoCell }) {
  return (
    <Box marginTop={1}>
      <Text color={theme.secondary} dimColor>
        {cell.text}
      </Text>
    </Box>
  );
}
