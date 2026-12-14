import { Box, Text, useInput } from "ink";
import { useState } from "react";

import type { ApprovalView } from "../types";
import { approvalScopeLabel, compactJson, formatToolCategory } from "../format";
import { theme } from "../../theme";

export interface PermissionSelectorProps {
  approval: ApprovalView;
  pendingCount: number;
  onApproveOnce(): void;
  onApproveAlways(): void;
  onDeny(): void;
}

type Decision = "once" | "always" | "deny";

const OPTIONS: Array<{ decision: Decision; label: string }> = [
  { decision: "once", label: "Yes (only this time)" },
  { decision: "always", label: "Yes, remember for this tool category" },
  { decision: "deny", label: "No (esc)" },
];

export function PermissionSelector({
  approval,
  pendingCount,
  onApproveOnce,
  onApproveAlways,
  onDeny,
}: PermissionSelectorProps) {
  const [selectedIndex, setSelectedIndex] = useState(0);

  const decide = (decision: Decision) => {
    if (decision === "once") {
      onApproveOnce();
    } else if (decision === "always") {
      onApproveAlways();
    } else {
      onDeny();
    }
  };

  useInput((input, key) => {
    if (key.upArrow) {
      setSelectedIndex((current) => Math.max(0, current - 1));
      return;
    }
    if (key.downArrow) {
      setSelectedIndex((current) => Math.min(OPTIONS.length - 1, current + 1));
      return;
    }
    if (key.return) {
      decide(OPTIONS[selectedIndex].decision);
      return;
    }
    if (key.escape || input === "n" || input === "N") {
      onDeny();
      return;
    }
    if (input === "y" || input === "Y") {
      onApproveOnce();
      return;
    }
    if (input === "a" || input === "A") {
      onApproveAlways();
    }
  });

  return (
    <Box flexDirection="column" marginTop={1}>
      <Box
        flexDirection="column"
        borderStyle="round"
        borderColor={theme.warning}
        paddingX={1}
      >
        <Text color={theme.warning} bold>
          Permission required
          {pendingCount > 1 ? ` (${pendingCount} pending)` : ""}
        </Text>
        <Text>
          <Text bold>{approval.toolName}</Text>
          <Text color={theme.secondary}> · {formatToolCategory(approval.category)}</Text>
        </Text>
        <Text dimColor>{approval.description}</Text>
        <Box marginTop={1} marginLeft={2}>
          <Text color={theme.secondary}>{compactJson(approval.args, 480)}</Text>
        </Box>
        <Box marginTop={1}>
          <Text>Do you want to proceed?</Text>
        </Box>
        {OPTIONS.map((option, index) => (
          <Box key={option.decision}>
            <Text color={index === selectedIndex ? theme.accent : undefined}>
              {index === selectedIndex ? "> " : "  "}
              {index + 1}.{" "}
              {option.decision === "always"
                ? approvalScopeLabel(approval.category)
                : option.label}
            </Text>
          </Box>
        ))}
        <Box marginTop={1}>
          <Text dimColor>Use arrow keys to select, Enter to confirm, Esc to reject</Text>
        </Box>
      </Box>
    </Box>
  );
}
