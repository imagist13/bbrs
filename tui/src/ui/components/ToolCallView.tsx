import React from "react";
import { Box, Text } from "ink";

import type { PermissionOption } from "../types";
import type { ToolCall } from "../types";
import { getCurrentTheme } from "../theme";
import PermissionSelector from "./PermissionSelector";
import { getToolCallTitle } from "./tool-views";
import { useTerminalWidth } from "../hooks/useTerminalWidth";
import { useToolPager } from "../hooks/useToolPager";

export interface ToolCallViewProps {
  call: ToolCall;
  cwd: string;
  renderView?: (
    toolCall: ToolCall,
    cwd: string,
    expanded: boolean,
  ) => React.ReactNode;
  onApprove?: (requestId: string, option: PermissionOption) => void;
  onReject?: (requestId: string) => void;
  expanded?: boolean;
}

/**
 * Live tool lifecycle view used while a call is pending, executing, waiting
 * for permission, or failed while still in the live area. Completed calls in
 * the transcript are rendered by TranscriptToolRows instead.
 */
export function ToolCallView({
  call,
  cwd,
  renderView,
  onApprove,
  onReject,
  expanded = true,
}: ToolCallViewProps) {
  const { status, requestId } = call;
  const { toolName, toolInput } = getToolCallTitle(call, cwd);
  const agentCode = getAgentCodePreview(call);
  const terminalWidth = useTerminalWidth();
  const maxWidth = Math.max(10, terminalWidth - 20);
  const displayToolInput =
    toolInput && toolInput.length > maxWidth
      ? `${toolInput.slice(0, maxWidth - 2)}..`
      : toolInput;

  return (
    <Box flexDirection="column" width={terminalWidth - 4}>
      <Text>
        <Text bold>{toolName}</Text>
        <Text>{displayToolInput ? `(${displayToolInput})` : ""}</Text>
      </Text>

      {(status === "executing" || status === "permission_required") &&
      agentCode ? (
        <AgentCodePreview
          label={agentCode.label}
          code={agentCode.code}
          expanded={expanded}
          requestId={requestId}
        />
      ) : null}

      {status === "pending" && <Text dimColor>⎿{"  "}Pending...</Text>}
      {status === "executing" && <Text>⎿{"  "}Running...</Text>}
      {status === "executing" && call.partialOutput ? (
        <Box marginLeft={4}>
          <Text dimColor>{call.partialOutput}</Text>
        </Box>
      ) : null}

      {status === "permission_required" && (
        <Box flexDirection="column">
          <Text color={getCurrentTheme().warning}>
            ⎿{"  "}Waiting for permission...
          </Text>
          <Box marginLeft={1}>
            <PermissionSelector
              uiHint={call.uiHint!}
              cwd={cwd}
              onDecide={(option) => {
                if (option.kind === "reject") {
                  onReject?.(requestId);
                } else {
                  onApprove?.(requestId, option);
                }
              }}
            />
          </Box>
        </Box>
      )}

      {status === "abort" && (
        <Text color={getCurrentTheme().error}>⎿{"  "}Interrupted by user</Text>
      )}
      {status === "permission_denied" && (
        <Text color={getCurrentTheme().error}>
          ⎿{"  "}
          {call.rejectionReason === "timeout"
            ? "Permission request timed out"
            : "Rejected by user"}
        </Text>
      )}
      {status === "error" && (
        <Text color={getCurrentTheme().error}>
          ⎿{"  "}
          {call.result.message}
        </Text>
      )}
      {status === "success" && renderView ? (
        <Box>
          <Text>⎿{"  "}</Text>
          <Box>{renderView(call, cwd, expanded)}</Box>
        </Box>
      ) : null}
      {status === "success" && !renderView ? (
        <Text dimColor>⎿{"  "}Completed</Text>
      ) : null}
    </Box>
  );
}

function getAgentCodePreview(
  call: ToolCall,
): { label: string; code: string } | undefined {
  if (call.toolName === "Write" && typeof call.input.content === "string") {
    return { label: "Write code", code: call.input.content };
  }
  if (call.toolName === "Edit" && typeof call.input.new_string === "string") {
    const oldCode =
      typeof call.input.old_string === "string" ? call.input.old_string : "";
    return {
      label: oldCode ? "Edit code" : "Add code",
      code: oldCode
        ? `- ${oldCode.replaceAll("\n", "\n- ")}\n+ ${call.input.new_string.replaceAll("\n", "\n+ ")}`
        : call.input.new_string,
    };
  }
  return undefined;
}

function AgentCodePreview({
  label,
  code,
  expanded,
  requestId,
}: {
  label: string;
  code: string;
  expanded: boolean;
  requestId: string;
}) {
  const lines = code.replace(/\n$/, "").split("\n");
  const pager = useToolPager({
    requestId,
    totalItems: expanded ? lines.length : 0,
    expanded,
  });
  const start = expanded ? pager.start : 0;
  const visible = expanded
    ? lines.slice(pager.start, pager.end)
    : lines.slice(0, 8);
  return (
    <Box marginLeft={4} flexDirection="column" marginTop={1}>
      <Text dimColor>{label}</Text>
      {visible.map((line, index) => (
        <Text key={start + index} dimColor>
          {String(start + index + 1).padStart(3, " ")} │ {line}
        </Text>
      ))}
      {expanded && pager.totalPages > 1 ? (
        <Text dimColor>
          … lines {pager.start + 1}-{pager.end} of {lines.length} · page{" "}
          {pager.page + 1}/{pager.totalPages} · ctrl+n/ctrl+p to page
        </Text>
      ) : !expanded && lines.length > visible.length ? (
        <Text dimColor>… {lines.length - visible.length} more lines</Text>
      ) : null}
    </Box>
  );
}

export default ToolCallView;
