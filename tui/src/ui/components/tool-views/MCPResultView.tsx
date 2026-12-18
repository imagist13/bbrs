import { Box, Text } from "ink";

import type { ToolCall } from "../../types";
import { InkMarkdown } from "../../components/InkMarkdown";
import { useToolPager } from "../../hooks/useToolPager";

export interface MCPResultViewProps {
  toolCall: ToolCall;
  expanded?: boolean;
}

export function MCPResultView({
  toolCall,
  expanded = false,
}: MCPResultViewProps) {
  const result = toolCall.result as Record<string, unknown>;

  // Check if we have textContent (preferred for display)
  if (typeof result.textContent === "string" && result.textContent.trim()) {
    const lines = result.textContent.trim().split("\n");
    return (
      <PagedTextContent
        content={result.textContent}
        lines={lines}
        expanded={expanded}
        requestId={toolCall.requestId}
      />
    );
  }

  // Fallback to JSON display of structured content
  const jsonString = JSON.stringify(result, null, 2);
  return (
    <PagedJsonContent
      jsonString={jsonString}
      expanded={expanded}
      requestId={toolCall.requestId}
    />
  );
}

function PagedTextContent({
  content,
  lines,
  expanded,
  requestId,
}: {
  content: string;
  lines: string[];
  expanded: boolean;
  requestId: string;
}) {
  const pager = useToolPager({
    requestId,
    totalItems: expanded ? lines.length : 0,
    expanded,
  });
  if (expanded) {
    const visible = lines.slice(pager.start, pager.end).join("\n");
    return (
      <Box flexDirection="column">
        <InkMarkdown>{visible}</InkMarkdown>
        {pager.totalPages > 1 ? (
          <Text dimColor>
            … lines {pager.start + 1}-{pager.end} of {lines.length} · page{" "}
            {pager.page + 1}/{pager.totalPages} · ctrl+n/ctrl+p to page · ctrl+o
            to collapse
          </Text>
        ) : null}
      </Box>
    );
  }
  if (lines.length > 6) {
    const truncatedContent = lines.slice(0, 5).join("\n");
    return (
      <Box flexDirection="column">
        <InkMarkdown>{truncatedContent}</InkMarkdown>
        <Text dimColor>… +{lines.length - 5} lines · ctrl+o to expand</Text>
      </Box>
    );
  }
  return <InkMarkdown>{content}</InkMarkdown>;
}

function PagedJsonContent({
  jsonString,
  expanded,
  requestId,
}: {
  jsonString: string;
  expanded: boolean;
  requestId: string;
}) {
  const lines = jsonString.split("\n");
  const pager = useToolPager({
    requestId,
    totalItems: expanded ? lines.length : 0,
    expanded,
  });
  const displayLines = expanded
    ? lines.slice(pager.start, pager.end)
    : lines.length > 6
      ? lines.slice(0, 5)
      : lines.slice(0, 6);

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
      ) : !expanded && lines.length > displayLines.length ? (
        <Text dimColor>
          … +{lines.length - displayLines.length} lines · ctrl+o to expand
        </Text>
      ) : null}
    </Box>
  );
}

export default MCPResultView;
