import { useEffect, useMemo, useRef, useState } from "react";
import { Box, Text, measureElement, type DOMElement } from "ink";

import type { PermissionOption } from "../../permissions/types";
import type { AppState, AppActions } from "../hooks/useAppState";
import type { BbrsViewInfo } from "../../bbrs/types";
import { Logo } from "./Logo";
import { LLMInfoDisplay } from "./LLMInfoDisplay";
import { PromptInput } from "./PromptInput";
import ErrorView from "./ErrorView";
import { CommandName } from "../commands";
import { getCurrentTheme } from "../theme";
import { useTerminalSize } from "../hooks/useTerminalWidth";
import { truncateToWidth } from "../textWidth";
import { TranscriptViewport } from "./TranscriptViewport";

const HEADER_ROWS = 1;

export interface LayoutProps {
  cwd: string;
  runtimeInfo: BbrsViewInfo;
  state: AppState;
  actions: AppActions;
  onSubmit: (value: string) => void;
  onExit: () => void;
  onApprove: (requestId: string, option: PermissionOption) => void;
  onReject: (requestId: string) => void;
  onCycleApprovalMode: () => void;
  isAgentExecuting?: boolean;
  foldNavigation?: {
    position: number;
    total: number;
    label: string;
  };
  onExecuteCommand: (command: CommandName) => Promise<void>;
}

export function Layout({
  cwd,
  runtimeInfo,
  state,
  actions,
  onSubmit,
  onExit,
  onApprove,
  onReject,
  onCycleApprovalMode,
  isAgentExecuting = false,
  foldNavigation,
  onExecuteCommand,
}: LayoutProps) {
  const [loadingIconIndex, setLoadingIconIndex] = useState(0);
  const loadingIcons = useMemo(() => ["◐", "◓", "◑", "◒"], []);
  const terminalSize = useTerminalSize();
  // Keep the Ink frame one row shorter than the terminal so Ink stays in its
  // incremental-update path instead of clearing/replaying a full-screen frame.
  const frameRows = Math.max(2, terminalSize.rows - 1);
  const bottomRef = useRef<DOMElement | null>(null);
  const [bottomHeight, setBottomHeight] = useState(6);
  const hasPermissionRequest = state.toolCalls.some(
    (call) => call.status === "permission_required",
  );

  useEffect(() => {
    if (!isAgentExecuting || hasPermissionRequest) {
      return;
    }
    const interval = setInterval(() => {
      setLoadingIconIndex((prev) => (prev + 1) % loadingIcons.length);
    }, 250);
    return () => clearInterval(interval);
  }, [isAgentExecuting, hasPermissionRequest, loadingIcons.length]);

  // The bottom chrome changes height (permission prompt hidden, errors, fold
  // hints). Measure it so the transcript viewport always gets exact rows.
  useEffect(() => {
    if (bottomRef.current) {
      const { height } = measureElement(bottomRef.current);
      if (height !== bottomHeight) {
        setBottomHeight(height);
      }
    }
  });

  const headerText = truncateToWidth(
    `buckyball · ${runtimeInfo.runtimeLabel} · ${cwd}`,
    terminalSize.columns - 2,
  );
  const viewportHeight = Math.max(
    3,
    frameRows - HEADER_ROWS - bottomHeight,
  );

  const welcome = useMemo(
    () => (
      <Box flexDirection="column">
        <Logo />
        <LLMInfoDisplay runtimeLabel={runtimeInfo.runtimeLabel} cwd={cwd} />
      </Box>
    ),
    [cwd, runtimeInfo.runtimeLabel],
  );

  return (
    <Box
      width={terminalSize.columns}
      height={frameRows}
      flexDirection="column"
    >
      <Box height={HEADER_ROWS} width={terminalSize.columns} paddingX={1}>
        <Text dimColor>{headerText}</Text>
      </Box>

      <TranscriptViewport
        messages={state.messages}
        toolCalls={state.toolCalls}
        cwd={cwd}
        width={terminalSize.columns}
        height={viewportHeight}
        screenTopRow={HEADER_ROWS + 1}
        onApprove={onApprove}
        onReject={onReject}
        welcome={welcome}
      />

      <Box ref={bottomRef} flexDirection="column" flexShrink={0}>
        {state.error && (
          <Box marginTop={1}>
            <ErrorView message={state.error} />
          </Box>
        )}

        {!hasPermissionRequest && isAgentExecuting && (
          <Box marginTop={1}>
            <Text color={getCurrentTheme().brand}>
              {loadingIcons[loadingIconIndex]} (Working... esc to cancel)
            </Text>
          </Box>
        )}

        {foldNavigation && (
          <Box marginTop={1}>
            <Text color={getCurrentTheme().brand} bold>
              FOLD {foldNavigation.position}/{foldNavigation.total}
            </Text>
            <Text dimColor>
              {" "}· {foldNavigation.label} · ↑/↓ select · enter toggle · esc exit
            </Text>
          </Box>
        )}

        {!hasPermissionRequest && runtimeInfo.connection === "ready" && (
          <Box marginTop={1} flexDirection="column">
            <PromptInput
              onSubmit={onSubmit}
              onExit={onExit}
              cwd={cwd}
              onCycleApprovalMode={onCycleApprovalMode}
              isAgentExecuting={isAgentExecuting}
              state={state}
              actions={actions}
              onExecuteCommand={onExecuteCommand}
              inputActive={!foldNavigation}
            />
          </Box>
        )}
      </Box>
    </Box>
  );
}
