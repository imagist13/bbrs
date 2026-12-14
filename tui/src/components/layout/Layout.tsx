import { Box, Text } from "ink";
import { useEffect, useMemo, useState } from "react";

import type { TuiSnapshot } from "../types";
import { InfoDisplay } from "../InfoDisplay";
import { Logo } from "../Logo";
import { MessageFeed } from "../transcript/MessageFeed";
import { PermissionSelector } from "../approvals/PermissionSelector";
import { PromptInput } from "../composer/PromptInput";
import { HelpBar } from "../status/HelpBar";
import { theme } from "../../theme";

export interface LayoutProps {
  snapshot: TuiSnapshot;
  cwd: string;
  helpMode: boolean;
  exitHint?: string;
  isAgentExecuting: boolean;
  onSubmit(value: string): void;
  onApproveOnce(): void;
  onApproveAlways(): void;
  onDeny(): void;
}

export function Layout({
  snapshot,
  cwd,
  helpMode,
  exitHint,
  isAgentExecuting,
  onSubmit,
  onApproveOnce,
  onApproveAlways,
  onDeny,
}: LayoutProps) {
  const [loadingIndex, setLoadingIndex] = useState(0);
  const loadingIcons = useMemo(() => ["◐", "◓", "◑", "◒"], []);
  const approval = snapshot.approvals[0];

  useEffect(() => {
    if (!isAgentExecuting) {
      return;
    }
    const timer = setInterval(() => {
      setLoadingIndex((index) => (index + 1) % loadingIcons.length);
    }, 250);
    return () => clearInterval(timer);
  }, [isAgentExecuting, loadingIcons.length]);

  const staticHeader = useMemo(
    () => (
      <Box flexDirection="column">
        <Logo />
        <InfoDisplay snapshot={snapshot} cwd={cwd} />
      </Box>
    ),
    [cwd, snapshot.runtimeLabel, snapshot.sessionId, snapshot.capabilities?.currentMode],
  );
  const disabledMessage =
    snapshot.connection === "starting"
      ? "Starting bbrs session..."
      : snapshot.connection === "failed"
        ? "Session failed. Press Ctrl+C twice or Ctrl+Q to exit."
        : "Session ended. Press Ctrl+C twice or Ctrl+Q to exit.";

  return (
    <Box flexDirection="column">
      <MessageFeed snapshot={snapshot} cwd={cwd} staticHeader={staticHeader} />

      {isAgentExecuting && !approval ? (
        <Box marginTop={1}>
          <Text color={theme.brand}>
            {loadingIcons[loadingIndex]} Working... esc to cancel
          </Text>
        </Box>
      ) : null}

      {approval ? (
        <PermissionSelector
          approval={approval}
          pendingCount={snapshot.approvals.length}
          onApproveOnce={onApproveOnce}
          onApproveAlways={onApproveAlways}
          onDeny={onDeny}
        />
      ) : isAgentExecuting ? null : (
        <PromptInput
          isActive={snapshot.connection === "ready"}
          disabled={snapshot.connection !== "ready" || snapshot.phase === "failed"}
          disabledMessage={disabledMessage}
          placeholder="Type your prompt"
          onSubmit={onSubmit}
        />
      )}

      <HelpBar snapshot={snapshot} helpMode={helpMode} exitHint={exitHint} />
    </Box>
  );
}
