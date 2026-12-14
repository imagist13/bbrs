import { Box, Text } from "ink";

import type { TuiSnapshot } from "./types";
import { theme } from "../theme";

export interface InfoDisplayProps {
  snapshot: TuiSnapshot;
  cwd: string;
}

export function InfoDisplay({ snapshot, cwd }: InfoDisplayProps) {
  return (
    <Box flexDirection="column">
      <Text>
        <Text bold>bbrs</Text>
        <Text color={theme.secondary}> · terminal coding agent</Text>
      </Text>
      <Text color={theme.secondary}>Runtime: {snapshot.runtimeLabel}</Text>
      <Text color={theme.secondary}>Session: {snapshot.sessionId ?? "starting…"}</Text>
      <Text color={theme.secondary}>Workspace: {cwd}</Text>
      <Text color={theme.secondary}>Mode: {snapshot.capabilities?.currentMode ?? "default"}</Text>
    </Box>
  );
}
