import { memo, useEffect, useState } from "react";
import { Box, Text } from "ink";

import type { PermissionOption } from "../../permissions/types";
import type { ToolCall as ToolCallType } from "../../tools/runner.types";
import { getToolResultView } from "./tool-views";
import { ToolCallView } from "./ToolCallView";
import { getCurrentTheme } from "../theme";

export interface ToolMessageProps {
  toolCall: ToolCallType;
  cwd: string;
  onApprove?: (requestId: string, option: PermissionOption) => void;
  onReject?: (requestId: string) => void;
  /** Explicit override; when omitted, FoldContext decides. */
  expanded?: boolean;
}

export const ToolMessage = memo(function ToolMessage({
  toolCall,
  cwd,
  onApprove,
  onReject,
  expanded = true,
}: ToolMessageProps) {
  const renderView =
    (toolCall.status === "success" || toolCall.status === "abort") &&
    toolCall.result
      ? getToolResultView(toolCall.toolName, cwd)
      : undefined;

  let color: string | undefined = undefined;

  if (toolCall.status === "error") {
    color = getCurrentTheme().error;
  } else if (toolCall.status === "success") {
    color = getCurrentTheme().success;
  } else if (toolCall.status === "executing") {
    color = getCurrentTheme().secondary;
  }

  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <ToolSpinner executing={toolCall.status === "executing"} color={color} />
      </Box>
      <Box flexDirection="column" flexGrow={1}>
        <ToolCallView
          call={toolCall}
          cwd={cwd}
          renderView={renderView}
          onApprove={onApprove}
          onReject={onReject}
          expanded={expanded}
        />
      </Box>
    </Box>
  );
});

function ToolSpinner({
  executing,
  color,
}: {
  executing: boolean;
  color?: string;
}) {
  const [frame, setFrame] = useState(0);

  useEffect(() => {
    if (!executing) {
      setFrame(0);
      return;
    }
    const interval = setInterval(() => {
      setFrame((current) => (current + 1) % 2);
    }, 450);
    return () => clearInterval(interval);
  }, [executing]);

  return (
    <Text color={color} dimColor={executing && frame === 1}>
      ●
    </Text>
  );
}
