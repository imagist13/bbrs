import { Box, Text } from "ink";

import type { BashSuccess } from "../../../tools/types";
import { useToolPager } from "../../hooks/useToolPager";

export interface BashResultViewProps {
  result: BashSuccess;
  expanded?: boolean;
  requestId?: string;
}

const COLLAPSED_PREVIEW_LINES = 5;

export function BashResultView({
  result,
  expanded = false,
  requestId,
}: BashResultViewProps) {
  const output = `${result.stdout ?? ""}\n${result.stderr ?? ""}`;
  const lines = output.trim() ? output.trim().split("\n") : [];
  const pager = useToolPager({
    requestId,
    totalItems: expanded ? lines.length : 0,
    expanded,
  });

  if (lines.length > 0) {
    const displayLines = expanded
      ? lines.slice(pager.start, pager.end)
      : lines.length > 6
        ? lines.slice(0, COLLAPSED_PREVIEW_LINES)
        : lines.slice(0, 6);
    const hiddenLines = lines.length - displayLines.length;

    return (
      <Box flexDirection="column">
        {displayLines.map((line, idx) => (
          <Text key={expanded ? pager.start + idx : idx}>{line}</Text>
        ))}
        {expanded && pager.totalPages > 1 ? (
          <Text dimColor>
            … lines {pager.start + 1}-{pager.end} of {lines.length} · page{" "}
            {pager.page + 1}/{pager.totalPages} · ctrl+n/ctrl+p to page · ctrl+o
            to collapse
          </Text>
        ) : !expanded && hiddenLines > 0 ? (
          <Text dimColor>… +{hiddenLines} lines · ctrl+o to expand</Text>
        ) : null}
      </Box>
    );
  }
  return <Text dimColor>(No content)</Text>;
}

export default BashResultView;
