import { Box, Text } from "ink";

import type { TuiSnapshot } from "../types";
import { formatUsage, phaseLabel } from "../format";
import { theme } from "../../theme";

export interface HelpBarProps {
  snapshot: TuiSnapshot;
  helpMode: boolean;
  exitHint?: string;
}

const HELP_ROWS = [
  ["ctrl+c twice", "exit"],
  ["esc", "cancel the active response"],
  ["option + enter", "insert a line break"],
  ["ctrl+a", "toggle shortcut help"],
  ["ctrl+shift+c", "copy the latest response"],
  ["y / a / n", "approve once, approve category, or deny"],
] as const;

export function HelpBar({ snapshot, helpMode, exitHint }: HelpBarProps) {
  const mode = snapshot.capabilities?.currentMode ?? "default";
  const tokens = formatUsage(snapshot.usage.inputTokens + snapshot.usage.outputTokens);

  if (helpMode) {
    return (
      <Box width="100%" flexDirection="column" marginTop={1} paddingX={1}>
        {HELP_ROWS.map(([shortcut, description]) => (
          <Box key={shortcut} width="100%" justifyContent="space-between">
            <Text color={theme.secondary}>{shortcut}</Text>
            <Text color={theme.secondary}>{description}</Text>
          </Box>
        ))}
      </Box>
    );
  }

  return (
    <Box width="100%" marginTop={1} paddingX={1} justifyContent="space-between">
      <Text color={exitHint ? theme.warning : theme.secondary} dimColor={!exitHint}>
        {exitHint ?? "ctrl+a for shortcuts"}
      </Text>
      <Text dimColor>
        {phaseLabel(snapshot.phase)} · mode {mode} · tokens {tokens}
      </Text>
    </Box>
  );
}
