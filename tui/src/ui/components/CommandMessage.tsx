import { memo, useEffect, useMemo, useState } from "react";
import { Box, Text } from "ink";

import { getCurrentTheme } from "../theme";
import { CommandCall } from "../commands";
import { InkMarkdown } from "./InkMarkdown";
import { useTerminalWidth } from "../hooks/useTerminalWidth";
import { MCPDetailView } from "./MCPDetailView";
import { CompactResult, MCPResult } from "../commands/command.types";

export interface CommandMessageProps {
  commandMessage: CommandCall;
}

export const CommandMessage = memo(function CommandMessage({
  commandMessage,
}: CommandMessageProps) {
  const { commandName, status, result, error } = commandMessage;
  const terminalWidth = useTerminalWidth();
  const [loadingIconIndex, setLoadingIconIndex] = useState(0);
  const loadingIcons = useMemo(() => ["●", " "], []);

  useEffect(() => {
    if (status !== "executing") {
      return;
    }
    const interval = setInterval(() => {
      setLoadingIconIndex((prev) => (prev + 1) % loadingIcons.length);
    }, 500);
    return () => clearInterval(interval);
  }, [status, loadingIcons.length]);

  if (commandName === "/init") {
    return null;
  }

  if (commandName === "/clear") {
    return (
      <Box flexDirection="row" marginTop={1}>
        <Box marginRight={1}>
          <Text>{">"}</Text>
        </Box>
        <Box flexDirection="column" flexGrow={1}>
          <Text bold>{commandName}</Text>
          <Text color={getCurrentTheme().secondary}>⎿{"  "}(no content)</Text>
        </Box>
      </Box>
    );
  }

  const renderIcon = (color: string | undefined) => (
    <Text color={color}>
      {status === "executing" ? loadingIcons[loadingIconIndex] : "●"}
    </Text>
  );

  if (commandName === "/compact") {
    const compactResult = result as CompactResult;
    let iconColor: string | undefined;
    let displayContent: React.ReactNode;

    switch (status) {
      case "executing":
        iconColor = getCurrentTheme().secondary;
        displayContent = <Text>compacting conversation…</Text>;
        break;
      case "success":
        iconColor = getCurrentTheme().success;
        displayContent = compactResult ? (
          <InkMarkdown>{compactResult}</InkMarkdown>
        ) : (
          <Text dimColor>(no summary)</Text>
        );
        break;
      case "error":
        iconColor = getCurrentTheme().error;
        displayContent = (
          <Text color={getCurrentTheme().error}>{error || "Failed"}</Text>
        );
        break;
    }

    const commandDisplay = commandMessage.autoTriggered ? (
      <Box flexDirection="row" alignItems="center" gap={1}>
        <Text bold>{commandName}</Text>
        <Text color={getCurrentTheme().secondary}>(auto)</Text>
      </Box>
    ) : (
      <Text bold>{commandName}</Text>
    );

    return (
      <Box marginTop={1} width={terminalWidth - 4}>
        <Box marginRight={1}>{renderIcon(iconColor)}</Box>
        <Box flexDirection="column">
          {commandDisplay}
          <Box flexDirection="row">
            <Text>⎿{"  "}</Text>
            <Box flexDirection="column">{displayContent}</Box>
          </Box>
        </Box>
      </Box>
    );
  }

  if (commandName === "/mcp") {
    if (status !== "success") {
      return null;
    }
    const mcpResult = result as MCPResult;
    return (
      <Box marginTop={1} width={terminalWidth - 4}>
        <Box marginRight={1}>
          {renderIcon(getCurrentTheme().success)}
        </Box>
        <Box flexDirection="column">
          <Text bold>{commandName}</Text>
          <Box flexDirection="row">
            <Text>⎿{"  "}</Text>
            <Box flexDirection="column">
              <MCPDetailView serverStates={mcpResult} />
            </Box>
          </Box>
        </Box>
      </Box>
    );
  }

  return null;
});

export default CommandMessage;
