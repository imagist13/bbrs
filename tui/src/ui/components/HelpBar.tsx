import { Box, Text } from "ink";

import type { ApprovalMode } from "../../config";
import type { MCPServerState } from "../../mcp/client";
import { getCurrentTheme } from "../theme";
import {
  formatTokenCount,
  hasTokenUsage,
  type SessionTokenUsage,
} from "../tokenUsage";

// MCP status indicator component
interface MCPStatusProps {
  mcp: MCPServerState[];
}

function MCPStatus({ mcp }: MCPStatusProps) {
  if (mcp.length === 0) {
    return null;
  }

  const connected = mcp.filter((s) => s.status === "connected").length;
  const connecting = mcp.filter((s) => s.status === "connecting").length;
  const error = mcp.filter((s) => s.status === "error").length;

  return (
    <Box flexDirection="row" alignItems="center" gap={1}>
      <Text dimColor>MCP:</Text>
      {connected > 0 && (
        <Box flexDirection="row" alignItems="center" gap={1}>
          <Text dimColor color={getCurrentTheme().success}>
            ●
          </Text>
          <Text dimColor>{connected}</Text>
        </Box>
      )}
      {connecting > 0 && (
        <Box flexDirection="row" alignItems="center" gap={1}>
          <Text dimColor color={getCurrentTheme().warning}>
            ●
          </Text>
          <Text dimColor>{connecting}</Text>
        </Box>
      )}
      {error > 0 && (
        <Box flexDirection="row" alignItems="center" gap={1}>
          <Text dimColor color={getCurrentTheme().error}>
            ●
          </Text>
          <Text dimColor>{error}</Text>
        </Box>
      )}
    </Box>
  );
}

export interface HelpBarProps {
  message?: string; // current message to show
  approvalMode?: ApprovalMode; // current approval mode
  helpMode?: boolean;
  mcp?: MCPServerState[]; // MCP servers state
  tokenUsage?: SessionTokenUsage;
}

const getStatusMessage = (approvalMode?: ApprovalMode) => {
  if (approvalMode === "autoEdit") {
    return "⏵⏵ accept edits on ";
  } else if (approvalMode === "yolo") {
    return "⏵⏵ bypass permissions on ";
  }
  return ""; // default mode shows nothing
};

export function HelpBar({
  message,
  approvalMode,
  helpMode = false,
  mcp = [],
  tokenUsage,
}: HelpBarProps) {
  const statusMessage = getStatusMessage(approvalMode);

  // Determine what to show on the right side
  const rightContent = message ? (
    <Text dimColor>{message}</Text>
  ) : (
    <MCPStatus mcp={mcp} />
  );

  // Context occupancy is model-dependent; without a protocol-supplied context
  // window we show absolute token counts instead of a hardcoded percentage.
  const tokenDisplay =
    tokenUsage && hasTokenUsage(tokenUsage)
      ? `tokens ${formatTokenCount(tokenUsage.totalTokens)} (in ${formatTokenCount(tokenUsage.inputTokens)} · out ${formatTokenCount(tokenUsage.outputTokens)})`
      : null;

  // Detailed help items in two columns
  const detailedHelpItems = [
    ["@ for file paths", "/ for commands"],
    ["shift + tab to cycle approve mode", "ctrl + c twice to exit"],
    ["option + enter for line break", "double tap esc to clear input"],
    ["ctrl + e to open external editor", "ctrl + o to expand/collapse tools"],
    ["click a tool group or row to toggle", "ctrl + f to browse folds"],
    ["pgup/pgdn or wheel to scroll", "scrolling to the bottom follows output"],
  ];

  return (
    <Box width="100%" flexDirection="column" paddingX={1}>
      {/* Help mode - full screen help */}
      {helpMode ? (
        <Box width="100%" flexDirection="column">
          {detailedHelpItems.map((row, rowIndex) => (
            <Box
              key={rowIndex}
              width="100%"
              flexDirection="row"
              justifyContent="space-between"
            >
              <Box width="50%">
                <Text color={getCurrentTheme().secondary}>{row[0]}</Text>
              </Box>
              <Box width="50%" justifyContent="flex-end">
                <Text color={getCurrentTheme().secondary}>{row[1]}</Text>
              </Box>
            </Box>
          ))}
          {tokenUsage && hasTokenUsage(tokenUsage) ? (
            <Text dimColor>
              session tokens  total {formatTokenCount(tokenUsage.totalTokens)} · in{" "}
              {formatTokenCount(tokenUsage.inputTokens)} · out{" "}
              {formatTokenCount(tokenUsage.outputTokens)} · cache read{" "}
              {formatTokenCount(tokenUsage.cacheReadTokens)} / w{" "}
              {formatTokenCount(tokenUsage.cacheWriteTokens)} · {tokenUsage.turns}{" "}
              {tokenUsage.turns === 1 ? "turn" : "turns"}
            </Text>
          ) : null}
        </Box>
      ) : (
        <>
          {/* Main help bar */}
          <Box width="100%" flexDirection="row" justifyContent="space-between">
            <Box flexShrink={0} marginRight={2}>
              {statusMessage && (
                <Text
                  color={
                    approvalMode === "autoEdit"
                      ? getCurrentTheme().warning
                      : approvalMode === "yolo"
                        ? getCurrentTheme().error
                        : undefined
                  }
                >
                  {statusMessage}
                </Text>
              )}
              <Text dimColor>? for shortcuts</Text>
            </Box>
            <Box flexGrow={1} justifyContent="flex-end" marginLeft={2}>
              <Box flexDirection="row" alignItems="center" gap={2}>
                {rightContent}
                {tokenDisplay && (
                  <Text dimColor>
                    {tokenDisplay}
                  </Text>
                )}
              </Box>
            </Box>
          </Box>
        </>
      )}
    </Box>
  );
}
