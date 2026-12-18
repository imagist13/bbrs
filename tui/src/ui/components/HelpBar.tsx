import { Box, Text } from "ink";

import type { ApprovalMode } from "../types";
import type { MCPServerState } from "../types";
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
  /** Rough output-token estimate for the in-flight stream, if any. */
  liveOutputTokens?: number;
  nativeTextSelection?: boolean;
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
  liveOutputTokens = 0,
  nativeTextSelection = false,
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
  // While a stream is running, providers have not reported exact usage yet, so
  // the displayed output count adds a live estimate marked with `~`.
  const live = liveOutputTokens > 0 ? liveOutputTokens : 0;
  const liveMark = live > 0 ? "~" : "";
  const displayInput = tokenUsage?.inputTokens ?? 0;
  const displayOutput = (tokenUsage?.outputTokens ?? 0) + live;
  const displayTotal = displayInput + displayOutput;
  const showTokens =
    tokenUsage !== undefined && (hasTokenUsage(tokenUsage) || live > 0);
  const tokenDisplay = showTokens
    ? `tokens ${liveMark}${formatTokenCount(displayTotal)} (in ${formatTokenCount(displayInput)} · out ${liveMark}${formatTokenCount(displayOutput)})`
    : null;

  // Detailed help items in two columns
  const detailedHelpItems = [
    ["@ for file paths", "/ for commands"],
    ["shift + tab to cycle approve mode", "ctrl + c twice to exit"],
    ["option + enter for line break", "double tap esc to clear input"],
    ["ctrl + e to open external editor", "ctrl + o to expand/collapse tools"],
    ["click a tool group or row to toggle", "ctrl + f to browse folds"],
    ["ctrl + r to search the session", "ctrl + b to copy latest code block"],
    [
      "ctrl + n / ctrl + p to page tool output",
      "click a tool detail to focus paging",
    ],
    ["pgup/pgdn or wheel to scroll", "scrolling to the bottom follows output"],
    [
      "ctrl + t releases the mouse for text selection",
      "drag, then use the terminal's copy shortcut",
    ],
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
          {showTokens && tokenUsage ? (
            <Text dimColor>
              session tokens {liveMark}
              {formatTokenCount(displayTotal)} · in{" "}
              {formatTokenCount(displayInput)} · out {liveMark}
              {formatTokenCount(displayOutput)} · cache read{" "}
              {formatTokenCount(tokenUsage.cacheReadTokens)} / w{" "}
              {formatTokenCount(tokenUsage.cacheWriteTokens)} ·{" "}
              {tokenUsage.turns > 0
                ? `${tokenUsage.turns} ${tokenUsage.turns === 1 ? "turn" : "turns"}`
                : "streaming"}
            </Text>
          ) : null}
        </Box>
      ) : (
        <>
          {/* Main help bar */}
          <Box width="100%" flexDirection="row" justifyContent="space-between">
            <Box flexShrink={0} marginRight={2}>
              {nativeTextSelection ? (
                <Text color={getCurrentTheme().warning}>
                  selection mode: drag text · ctrl+t resume mouse
                </Text>
              ) : (
                statusMessage && (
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
                )
              )}
              {!nativeTextSelection && (
                <Text dimColor>? for shortcuts · ctrl+t select</Text>
              )}
            </Box>
            <Box flexGrow={1} justifyContent="flex-end" marginLeft={2}>
              <Box flexDirection="row" alignItems="center" gap={2}>
                {rightContent}
                {tokenDisplay && <Text dimColor>{tokenDisplay}</Text>}
              </Box>
            </Box>
          </Box>
        </>
      )}
    </Box>
  );
}
