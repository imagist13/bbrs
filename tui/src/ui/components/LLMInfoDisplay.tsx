import { Box, Text } from "ink";

import { getCurrentTheme } from "../theme";

export interface LLMInfoDisplayProps {
  runtimeLabel: string;
  cwd: string;
}

export function LLMInfoDisplay({ runtimeLabel, cwd }: LLMInfoDisplayProps) {
  return (
    <Box flexDirection="column" marginTop={1}>
      <Box flexDirection="row" gap={1}>
        <Text color={getCurrentTheme().secondary}>Runtime:</Text>
        <Text color={getCurrentTheme().accent}>{runtimeLabel}</Text>
      </Box>
      <Box flexDirection="row" gap={1}>
        <Text color={getCurrentTheme().secondary}>Workspace:</Text>
        <Text>{cwd}</Text>
      </Box>
    </Box>
  );
}
