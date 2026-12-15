import React from "react";
import { Box, Text } from "ink";

import type { ToolCall } from "../../tools/runner.types";
import { getCurrentTheme } from "../theme";
import { truncateToWidth } from "../textWidth";
import { summarizeToolCall } from "../toolSummary";
import { summarizeToolGroup, type ToolGroup } from "../toolGroups";
import { getToolCallTitle, getToolResultView } from "./tool-views";

export function ToolGroupRow({
  group,
  expanded,
  focused,
  width,
}: {
  group: ToolGroup;
  expanded: boolean;
  focused: boolean;
  width: number;
}) {
  const summary = summarizeToolGroup(group);
  const line = `${expanded ? "▾" : "▸"} ${summary}`;
  return (
    <Box height={1} width={width}>
      <Text color={focused ? getCurrentTheme().brand : undefined} dimColor>
        {truncateToWidth(line, width)}
      </Text>
    </Box>
  );
}

export function ToolSummaryRow({
  call,
  cwd,
  focused,
  width,
}: {
  call: ToolCall;
  cwd: string;
  focused: boolean;
  width: number;
}) {
  const title = getToolCallTitle(call, cwd);
  const name = title.toolInput
    ? `${title.toolName}(${title.toolInput})`
    : title.toolName;
  let summary = summarizeToolCall(call, cwd);
  if (title.toolInput) {
    const diffStats = summary.match(/\+(\d+) -(\d+)$/);
    if (diffStats && summary.includes(" ")) {
      summary = `+${diffStats[1]} -${diffStats[2]}`;
    }
  }
  const color =
    call.status === "error"
      ? getCurrentTheme().error
      : call.status === "success" || call.status === "abort"
        ? getCurrentTheme().success
        : getCurrentTheme().secondary;
  const line = truncateToWidth(`● ${name} · ${summary}`, width);

  return (
    <Box height={1} width={width} paddingLeft={1}>
      <Text color={focused ? getCurrentTheme().brand : color}>{line}</Text>
    </Box>
  );
}

/**
 * Expanded body of a single finished tool call. The tool's summary row stays
 * visible above this block and acts as the collapse control.
 */
export function ToolDetailBlock({
  call,
  cwd,
}: {
  call: ToolCall;
  cwd: string;
}) {
  if (call.status === "error") {
    return (
      <Box flexDirection="column" paddingLeft={4}>
        <Text color={getCurrentTheme().error}>{call.result.message}</Text>
      </Box>
    );
  }
  if (call.status === "abort") {
    return (
      <Box flexDirection="column" paddingLeft={4}>
        <Text color={getCurrentTheme().error}>
          {call.result.message || "Interrupted by user"}
        </Text>
      </Box>
    );
  }
  if (call.status !== "success") {
    return null;
  }

  const renderView = getToolResultView(call.toolName, cwd);
  return (
    <Box flexDirection="column" paddingLeft={4}>
      {renderView ? (
        renderView(call, cwd, true)
      ) : (
        <Text>
          {String(
            (call.result as Record<string, unknown>).output ?? "Completed",
          )}
        </Text>
      )}
    </Box>
  );
}
