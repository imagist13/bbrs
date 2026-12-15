import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Text, useApp, useInput } from "ink";
import { useEffectEvent } from "use-effect-event";

import type { ApprovalMode } from "../config";
import { AuthClient } from "../bbrs/auth-client";
import { BbrsClient, MockBbrsClient, type BbrsSession } from "../bbrs/client";
import type { BbrsEvent } from "../bbrs/protocol";
import type { BbrsViewInfo } from "../bbrs/types";
import type { PermissionOption, PermissionUiHint } from "../permissions/types";
import {
  isTransientToolState,
  type ToolCall,
  type ToolCallPermissionRequired,
  type ToolCallRunning,
  type ToolCallTerminal,
} from "../tools/runner.types";
import type { LLMMessage } from "../sessions/types";
import { lastProviderConfig, saveProviderPreference } from "../providers/preferences";
import { Layout } from "./components/Layout";
import { parseCompactionNotice } from "./compaction";
import {
  collectFoldables,
  FoldProvider,
  latestToolGroupId,
  type FoldContextValue,
} from "./folds";
import { useAppState } from "./hooks/useAppState";
import { ProviderSetup, type ProviderLaunchConfig } from "./onboarding/ProviderSetup";
import { getCurrentTheme } from "./theme";
import { isMouseSequence } from "./mouse";

export interface AppProps {
  cwd: string;
  approvalMode?: ApprovalMode;
  bbrsBinary?: string;
  bbrsArgs?: string[];
  initialProfile?: string;
  mock?: boolean;
}

export function App({
  cwd,
  approvalMode = "default",
  bbrsBinary = "bbrs",
  bbrsArgs = [],
  initialProfile,
  mock = false,
}: AppProps) {
  const { exit } = useApp();
  const { state, actions } = useAppState(approvalMode);
  // Latest-state refs keep the approve/reject callbacks stable so memoized
  // feed items are not invalidated on every streaming frame.
  const stateRef = useRef(state);
  stateRef.current = state;
  const actionsRef = useRef(actions);
  actionsRef.current = actions;
  const clientRef = useRef<BbrsSession | null>(null);
  const streamingText = useRef(new Map<string, string>());
  const pendingStreamIds = useRef(new Set<string>());
  const flushTimerRef = useRef<NodeJS.Timeout | null>(null);
  const terminalTools = useRef(new Set<string>());
  const stderrLines = useRef<string[]>([]);
  const messageSequence = useRef(0);
  const compactionSequence = useRef(0);
  const [launchArgs, setLaunchArgs] = useState<string[] | undefined>(
    mock || initialProfile ? bbrsArgs : undefined,
  );
  const [resolvingPreferences, setResolvingPreferences] = useState(!mock && !initialProfile);
  const [foldGlobalExpanded, setFoldGlobalExpanded] = useState(false);
  const [foldOverrides, setFoldOverrides] = useState<Record<string, boolean>>({});
  const [foldNavigating, setFoldNavigating] = useState(false);
  const [foldIndex, setFoldIndex] = useState(0);
  const [turnActive, setTurnActive] = useState(false);
  const [runtimeInfo, setRuntimeInfo] = useState<BbrsViewInfo>({
    connection: "starting",
    runtimeLabel: mock ? "mock" : "local",
    mode: approvalMode === "autoEdit" ? "auto_edit" : approvalMode,
    cwd,
  });

  const isAgentExecuting =
    state.isLLMGenerating || state.toolCalls.some((call) => isTransientToolState(call.status));
  const hasPermissionRequest = state.toolCalls.some(
    (call) => call.status === "permission_required",
  );

  // While a turn is running, keep its newest tool group expanded so each
  // completed tool is visible. Once the turn ends the group folds to a summary.
  const latestGroupId = useMemo(
    () =>
      turnActive
        ? latestToolGroupId(state.messages, state.toolCalls)
        : undefined,
    [turnActive, state.messages, state.toolCalls],
  );

  const isFoldExpanded = useCallback(
    (id: string): boolean => {
      const override = foldOverrides[id];
      if (override !== undefined) {
        return override;
      }
      if (foldGlobalExpanded) {
        return true;
      }
      return id === latestGroupId;
    },
    [foldOverrides, foldGlobalExpanded, latestGroupId],
  );

  const toggleFold = useCallback(
    (id: string): void => {
      setFoldOverrides((current) => {
        const expanded = current[id] ?? (foldGlobalExpanded || id === latestGroupId);
        return { ...current, [id]: !expanded };
      });
    },
    [foldGlobalExpanded, latestGroupId],
  );

  const foldables = useMemo(
    () =>
      collectFoldables(state.messages, state.toolCalls, isFoldExpanded),
    [state.messages, state.toolCalls, isFoldExpanded],
  );
  const effectiveFoldIndex =
    foldables.length === 0 ? 0 : Math.min(foldIndex, foldables.length - 1);
  const focusedFoldId = foldNavigating ? foldables[effectiveFoldIndex]?.id : undefined;

  const foldContextValue = useMemo<FoldContextValue>(
    () => ({
      focusedId: focusedFoldId,
      navigating: foldNavigating,
      isExpanded: isFoldExpanded,
      toggle: toggleFold,
    }),
    [focusedFoldId, foldNavigating, isFoldExpanded, toggleFold],
  );

  /**
   * Stream deltas arrive far faster than a terminal can usefully redraw.
   * Accumulate them in a ref and flush at most once per animation-ish frame
   * (~30 fps) so React/Ink do not re-render for every token.
   */
  const flushStreamingText = useEffectEvent(() => {
    if (flushTimerRef.current) {
      clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    if (pendingStreamIds.current.size === 0) {
      return;
    }
    const ids = [...pendingStreamIds.current];
    pendingStreamIds.current.clear();
    for (const msgId of ids) {
      const text = streamingText.current.get(msgId);
      if (text === undefined) {
        continue;
      }
      actions.updateLLMMessage({
        kind: "api",
        status: "streaming",
        message: { role: "assistant", content: text },
      });
    }
  });

  function scheduleStreamingFlush(): void {
    if (flushTimerRef.current) {
      return;
    }
    flushTimerRef.current = setTimeout(() => {
      flushTimerRef.current = null;
      flushStreamingText();
    }, 33);
  }

  const handleEvent = useEffectEvent((event: BbrsEvent) => {
    switch (event.type) {
      case "ready":
        setTurnActive(false);
        setFoldOverrides({});
        setFoldGlobalExpanded(false);
        setFoldNavigating(false);
        setRuntimeInfo((info) => ({
          ...info,
          connection: "ready",
          sessionId: event.session_id,
          version: event.version,
          mode: event.capabilities.current_mode,
        }));
        actions.setError(undefined);
        if (approvalMode !== "default") {
          clientRef.current?.send({
            type: "set_mode",
            mode: approvalMode === "autoEdit" ? "auto_edit" : approvalMode,
          });
        }
        break;
      case "stream_start":
        streamingText.current.set(event.msg_id, "");
        if (!state.isLLMGenerating) {
          actions.setLLMGenerating(true);
        }
        break;
      case "text_delta": {
        if (!state.isLLMGenerating) {
          actions.setLLMGenerating(true);
        }
        const next = (streamingText.current.get(event.msg_id) ?? "") + event.text;
        streamingText.current.set(event.msg_id, next);
        pendingStreamIds.current.add(event.msg_id);
        scheduleStreamingFlush();
        break;
      }
      case "thinking":
        break;
      case "tool_request": {
        finalizeAssistant(event.msg_id);
        actions.setLLMGenerating(false);
        const call = runningCall(event.call_id, event.tool.name, event.tool.args);
        actions.addToolCall(call);
        const pending: ToolCallPermissionRequired = {
          ...call,
          status: "permission_required",
          uiHint: permissionHint(
            event.tool.category,
            event.tool.args,
            event.tool.name,
            event.tool.description,
          ),
        };
        actions.updateToolCall(pending);
        break;
      }
      case "tool_running":
        finalizeAssistant(event.msg_id);
        actions.setLLMGenerating(false);
        ensureRunningTool(event.call_id, event.tool_name);
        updateToolToExecuting(event.call_id);
        break;
      case "tool_output_delta": {
        ensureRunningTool(event.call_id, event.tool_name);
        const current = currentTool(event.call_id);
        if (current?.status === "executing") {
          const partialOutput = `${current.partialOutput ?? ""}${event.text}`;
          actions.updateToolCall({
            ...current,
            partialOutput: partialOutput.slice(-4000),
          });
        }
        break;
      }
      case "tool_result": {
        if (terminalTools.current.has(event.call_id)) break;
        ensureRunningTool(event.call_id, event.tool_name);
        const current = currentTool(event.call_id);
        const terminal: ToolCallTerminal =
          event.status === "success"
            ? {
                ...terminalBase(current, event.call_id, event.tool_name),
                status: "success",
                result: {
                  output: event.output,
                  outputType: event.output_type,
                  presentation: event.presentation,
                },
              }
            : {
                ...terminalBase(current, event.call_id, event.tool_name),
                status: "error",
                result: { isError: true, message: event.output || "Tool execution failed" },
              };
        terminalTools.current.add(event.call_id);
        actions.completeToolCall(terminal);
        break;
      }
      case "tool_cancelled":
        if (!terminalTools.current.has(event.call_id)) {
          ensureRunningTool(event.call_id, "Tool");
          const current = currentTool(event.call_id);
          terminalTools.current.add(event.call_id);
          if (event.reason === "user_interrupted") {
            actions.completeToolCall({
              ...terminalBase(current, event.call_id, "Tool"),
              status: "abort",
              endedAt: new Date().toISOString(),
              result: {
                isError: true,
                isAborted: true,
                message: "Interrupted by user",
              },
            });
          } else {
            actions.completeToolCall({
              ...terminalBase(current, event.call_id, "Tool"),
              status: "permission_denied",
              rejectionReason: "user_rejected",
            });
          }
        }
        break;
      case "stream_end": {
        finalizeAssistant(event.msg_id);
        actions.setLLMGenerating(false);
        setTurnActive(false);
        if (event.usage) {
          actions.updateTokenUsage({
            inputTokens: event.usage.input_tokens,
            outputTokens: event.usage.output_tokens,
            cacheReadTokens: event.usage.cache_read_tokens ?? 0,
            cacheWriteTokens: event.usage.cache_write_tokens ?? 0,
          });
        }
        break;
      }
      case "error": {
        const notice = parseCompactionNotice(
          event.error.message,
          `compaction-${++compactionSequence.current}`,
        );
        if (notice) {
          actions.addCompactionNotice(notice);
          break;
        }
        actions.setLLMGenerating(false);
        actions.setError(event.error.message);
        setTurnActive(false);
        break;
      }
      case "config_changed":
        setRuntimeInfo((info) => ({
          ...info,
          mode: event.capabilities.current_mode,
        }));
        break;
      case "info": {
        const notice = parseCompactionNotice(
          event.message,
          `compaction-${++compactionSequence.current}`,
        );
        if (notice) {
          actions.addCompactionNotice(notice);
        }
        break;
      }
      case "mcp_ready":
      case "pong":
        break;
    }
  });

  const handleExitEvent = useEffectEvent((code: number | null, signal: NodeJS.Signals | null) => {
    actions.setLLMGenerating(false);
    if (runtimeInfo.connection !== "ready") {
      const detail =
        stderrLines.current.slice(-4).join("\n").trim() ||
        `bbrs exited before ready (code=${String(code)}, signal=${String(signal)})`;
      setRuntimeInfo((info) => ({ ...info, connection: "failed" }));
      actions.setError(detail);
    } else {
      setRuntimeInfo((info) => ({ ...info, connection: "closed" }));
      actions.setError("bbrs session ended");
    }
  });

  useEffect(() => {
    if (!launchArgs) {
      return;
    }
    const client: BbrsSession = mock
      ? new MockBbrsClient()
      : new BbrsClient({ binary: bbrsBinary, args: launchArgs, cwd });
    clientRef.current = client;
    stderrLines.current = [];
    client.start({
      onEvent: (event) => handleEvent(event),
      onStderr: (line) => {
        stderrLines.current = [...stderrLines.current.slice(-19), line];
      },
      onExit: (code, signal) => handleExitEvent(code, signal),
    });
    return () => {
      clientRef.current = null;
      if (flushTimerRef.current) {
        clearTimeout(flushTimerRef.current);
        flushTimerRef.current = null;
      }
      pendingStreamIds.current.clear();
      streamingText.current.clear();
      void client.close();
    };
  }, [launchArgs, bbrsBinary, cwd, mock]);

  useEffect(() => {
    if (mock || initialProfile) {
      setResolvingPreferences(false);
      return;
    }

    let cancelled = false;
    const saved = lastProviderConfig();
    if (!saved) {
      setResolvingPreferences(false);
      return;
    }

    void new AuthClient(bbrsBinary, cwd)
      .status(saved.profile)
      .then((status) => {
        if (cancelled) return;
        if (status.api_key_configured) {
          setLaunchArgs(buildLaunchArgs(bbrsArgs, saved));
        }
      })
      .catch(() => undefined)
      .finally(() => {
        if (!cancelled) {
          setResolvingPreferences(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [bbrsArgs, bbrsBinary, cwd, initialProfile, mock]);

  // Leave fold navigation if the feed has nothing left to fold or a permission
  // prompt needs the keyboard.
  useEffect(() => {
    if (foldNavigating && (foldables.length === 0 || hasPermissionRequest)) {
      setFoldNavigating(false);
    }
  }, [foldNavigating, foldables.length, hasPermissionRequest]);

  useInput(
    (input, key) => {
      if (isMouseSequence(input)) {
        return;
      }
      if (key.escape && isAgentExecuting) {
        actions.setLLMGenerating(false);
        setTurnActive(false);
        clientRef.current?.send({ type: "stop" });
      }
    },
    {
      isActive:
        launchArgs !== undefined &&
        !hasPermissionRequest &&
        !foldNavigating,
    },
  );

  useInput(
    (input, key) => {
      if (isMouseSequence(input)) {
        return;
      }
      if (key.ctrl && input.toLowerCase() === "o") {
        setFoldOverrides({});
        setFoldGlobalExpanded((expanded) => !expanded);
        return;
      }
      if (key.ctrl && input.toLowerCase() === "f") {
        if (foldables.length === 0) {
          return;
        }
        setFoldIndex(foldables.length - 1);
        setFoldNavigating(true);
      }
    },
    { isActive: launchArgs !== undefined && !hasPermissionRequest && !foldNavigating },
  );

  useInput(
    (input, key) => {
      if (isMouseSequence(input)) {
        return;
      }
      if (foldables.length === 0) {
        setFoldNavigating(false);
        return;
      }
      if (key.escape || (key.ctrl && input.toLowerCase() === "f")) {
        setFoldNavigating(false);
        return;
      }
      if (key.upArrow) {
        setFoldIndex((index) => {
          const current = Math.min(index, foldables.length - 1);
          return (current - 1 + foldables.length) % foldables.length;
        });
        return;
      }
      if (key.downArrow) {
        setFoldIndex((index) => {
          const current = Math.min(index, foldables.length - 1);
          return (current + 1) % foldables.length;
        });
        return;
      }
      if (key.return || input === " ") {
        const focused = foldables[Math.min(foldIndex, foldables.length - 1)];
        if (focused) {
          toggleFold(focused.id);
        }
      }
    },
    { isActive: foldNavigating && launchArgs !== undefined },
  );

  const handleProviderReady = (config: ProviderLaunchConfig): void => {
    saveProviderPreference(config);
    setLaunchArgs(buildLaunchArgs(bbrsArgs, config));
  };

  const handleSubmit = (value: string): void => {
    if (runtimeInfo.connection !== "ready") {
      actions.setError("bbrs session is not ready");
      return;
    }
    messageSequence.current += 1;
    actions.startRequest(value);
    actions.setLLMGenerating(true);
    setTurnActive(true);
    try {
      clientRef.current?.send({
        type: "message",
        msg_id: `msg-${Date.now()}-${messageSequence.current}`,
        content: value,
      });
    } catch (error) {
      actions.setLLMGenerating(false);
      setTurnActive(false);
      actions.setError(error instanceof Error ? error.message : String(error));
    }
  };

  const handleApprove = useCallback(
    (requestId: string, option: PermissionOption): void => {
      const call = stateRef.current.toolCalls.find(
        (item) => item.requestId === requestId,
      );
      try {
        clientRef.current?.send({
          type: "tool_approve",
          call_id: requestId,
          scope: option.kind === "once" ? "once" : "always",
        });
      } catch (error) {
        actionsRef.current.setError(
          error instanceof Error ? error.message : String(error),
        );
        return;
      }
      if (call?.status === "permission_required") {
        const { uiHint: _, ...base } = call;
        actionsRef.current.updateToolCall({ ...base, status: "executing" });
      }
    },
    [],
  );

  const handleReject = useCallback((requestId: string): void => {
    try {
      clientRef.current?.send({
        type: "tool_deny",
        call_id: requestId,
        reason: "user_rejected",
      });
    } catch (error) {
      actionsRef.current.setError(
        error instanceof Error ? error.message : String(error),
      );
      return;
    }
    terminalTools.current.add(requestId);
    const call = stateRef.current.toolCalls.find(
      (item) => item.requestId === requestId,
    );
    if (call?.status === "permission_required") {
      const { uiHint: _, ...base } = call;
      actionsRef.current.completeToolCall({
        ...base,
        status: "permission_denied",
        rejectionReason: "user_rejected",
      });
    }
  }, []);

  const handleCycleApprovalMode = (): void => {
    const next =
      state.currentApprovalMode === "default"
        ? "autoEdit"
        : state.currentApprovalMode === "autoEdit"
          ? "yolo"
          : "default";
    actions.cycleApprovalMode();
    clientRef.current?.send({
      type: "set_mode",
      mode: next === "autoEdit" ? "auto_edit" : next,
    });
  };

  const handleExit = async (): Promise<void> => {
    await clientRef.current?.close();
    exit();
  };

  const handleExecuteCommand = async (command: string): Promise<void> => {
    if (command === "/clear") {
      actions.clearSession();
      return;
    }
    actions.setError(`${command} is not available in bbrs-tui yet`);
  };

  function runningCall(callId: string, toolName: string, args: unknown): ToolCallRunning {
    return {
      status: "executing",
      requestId: callId,
      toolName,
      input: isRecord(args) ? args : { value: args },
      startedAt: new Date().toISOString(),
    };
  }

  function ensureRunningTool(callId: string, toolName: string): void {
    if (!state.toolCalls.some((call) => call.requestId === callId)) {
      actions.addToolCall(runningCall(callId, toolName, {}));
    }
  }

  function updateToolToExecuting(callId: string): void {
    const current = state.toolCalls.find((call) => call.requestId === callId);
    if (!current || current.status !== "permission_required") {
      return;
    }
    const { uiHint: _, ...base } = current;
    actions.updateToolCall({
      status: "executing",
      requestId: base.requestId,
      toolName: base.toolName,
      input: base.input,
      startedAt: base.startedAt,
    });
  }

  function currentTool(callId: string): ToolCall | undefined {
    return state.toolCalls.find((call) => call.requestId === callId);
  }

  function terminalBase(current: ToolCall | undefined, callId: string, toolName: string) {
    if (current?.status === "permission_required") {
      const { uiHint: _, ...base } = current;
      return base;
    }
    if (current?.status === "pending" || current?.status === "executing") {
      return current;
    }
    const running = runningCall(callId, toolName, {});
    return {
      requestId: running.requestId,
      toolName: running.toolName,
      input: running.input,
      startedAt: running.startedAt,
    };
  }

  function finalizeAssistant(msgId: string): void {
    const text = streamingText.current.get(msgId);
    if (text === undefined) {
      return;
    }
    pendingStreamIds.current.delete(msgId);
    if (pendingStreamIds.current.size === 0 && flushTimerRef.current) {
      clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    if (text.length > 0) {
      const completed: LLMMessage = {
        kind: "api",
        status: "complete",
        message: { role: "assistant", content: text },
      };
      actions.updateLLMMessage(completed);
    }
    streamingText.current.delete(msgId);
  }

  if (resolvingPreferences) {
    return <Text color={getCurrentTheme().secondary}>Loading saved provider…</Text>;
  }

  if (!launchArgs) {
    return (
      <ProviderSetup
        binary={bbrsBinary}
        cwd={cwd}
        onComplete={handleProviderReady}
        onExit={() => void handleExit()}
      />
    );
  }

  return (
    <FoldProvider value={foldContextValue}>
      <Layout
        cwd={cwd}
        runtimeInfo={runtimeInfo}
        state={state}
        actions={actions}
        onSubmit={handleSubmit}
        onExit={handleExit}
        onApprove={handleApprove}
        onReject={handleReject}
        onCycleApprovalMode={handleCycleApprovalMode}
        isAgentExecuting={isAgentExecuting}
        foldNavigation={
          foldNavigating
            ? {
                position: effectiveFoldIndex + 1,
                total: foldables.length,
                label: foldables[effectiveFoldIndex]?.label ?? "",
              }
            : undefined
        }
        onExecuteCommand={handleExecuteCommand}
      />
    </FoldProvider>
  );
}

function buildLaunchArgs(baseArgs: string[], config: ProviderLaunchConfig): string[] {
  return [
    ...baseArgs,
    "--profile",
    config.profile,
    "--provider",
    config.provider,
    "--model",
    config.model,
    "--base-url",
    config.baseUrl,
  ];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function permissionHint(
  category: "info" | "edit" | "exec" | "mcp",
  args: unknown,
  toolName: string,
  description: string,
): PermissionUiHint {
  const input = isRecord(args) ? args : {};
  if (category === "exec") {
    return {
      kind: "bash",
      command: typeof input.command === "string" ? input.command : description,
      message: description,
    };
  }
  if (category === "mcp") {
    return {
      kind: "mcp",
      serverName: "bbrs",
      toolName,
      displayName: toolName,
      message: description,
    };
  }
  return {
    kind: "fs",
    path:
      typeof input.file_path === "string"
        ? input.file_path
        : typeof input.path === "string"
          ? input.path
          : description,
    message: description,
  };
}
