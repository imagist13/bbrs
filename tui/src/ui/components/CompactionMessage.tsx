import { memo } from "react";
import { Box, Text } from "ink";

import type { CompactionNotice } from "../compaction";
import { getCurrentTheme } from "../theme";

export interface CompactionMessageProps {
  notice: CompactionNotice;
}

const TITLES: Record<CompactionNotice["category"], string> = {
  autocompact: "Context compacted",
  microcompact: "Tool results compacted",
  skipped: "Compaction skipped",
  disabled: "Compaction disabled",
  error: "Compaction failed",
};

function compactionColor(
  category: CompactionNotice["category"],
): string | undefined {
  const theme = getCurrentTheme();
  switch (category) {
    case "error":
      return theme.error;
    case "skipped":
    case "disabled":
      return theme.warning;
    default:
      return theme.secondary;
  }
}

/**
 * Renders a compaction lifecycle summary reported by the engine over the
 * existing `Info` / `Error` events. Kept deliberately compact: the raw engine
 * message is available as a dim detail line.
 */
export const CompactionMessage = memo(function CompactionMessage({
  notice,
}: CompactionMessageProps) {
  const color = compactionColor(notice.category);

  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={color} dimColor>
          ◆
        </Text>
      </Box>
      <Box flexDirection="column" flexGrow={1}>
        <Text dimColor>
          <Text bold color={color}>
            {TITLES[notice.category]}
          </Text>
          <Text dimColor> · {notice.summary}</Text>
        </Text>
      </Box>
    </Box>
  );
});

export default CompactionMessage;
