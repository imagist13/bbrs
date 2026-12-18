import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Text, useApp } from "ink";
import { useEffectEvent } from "use-effect-event";

import type { ApprovalMode } from "./types";
import { AuthClient } from "../bbrs/auth-client";
import { BbrsClient, MockBbrsClient, type BbrsSession } from "../bbrs/client";
import type { BbrsEvent } from "../bbrs/protocol";
import type { BbrsViewInfo } from "../bbrs/types";
import type { PermissionOption, PermissionUiHint } from "./types";
import {
  isTransientToolState,
  type ToolCall,
  type ToolCallPermissionRequired,
  type ToolCallRunning,
  type ToolCallTerminal,
} from "./types";
import type { LLMMessage } from "./types";
import {
  lastProviderConfig,
  saveProviderPreference,
} from "../providers/preferences";
import { Layout } from "./components/Layout";
import { parseCompactionNotice } from "./compaction";
import {
  collectFoldables,
  FoldProvider,
  latestToolGroupId,
  type FoldContextValue,
} from "./folds";
import { useAppState } from "./hooks/useAppState";
import { isMouseOnlyInput, useStableInput } from "./hooks/useStableInput";
import {
  ProviderSetup,
  type ProviderLaunchConfig,
} from "./onboarding/ProviderSetup";
import { getCurrentTheme } from "./theme";
import { estimateTokensFromText } from "./tokenUsage";
import {
  MOUSE_DISABLE_SEQUENCE,
  MOUSE_ENABLE_SEQUENCE,
  stripMouseSequences,
} from "./mouse";
import { latestAssistantCodeBlock } from "./codeBlocks";
import { searchTranscript, type TranscriptSearchMatch } from "./search";
import { nextCodePointEnd, previousCodePointStart } from "./textCursor";
import { copyToClipboard } from "./utils/clipboard";
import type { TranscriptFocusTarget } from "./components/TranscriptViewport";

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
  const pendingToolOutput = useRef(new Map<string, string>());
  const pendingFinalizeRef = useRef(new Set<string>());
  const flushTimerRef = useRef<NodeJS.Timeout | null>(null);
  const nativeTextSelectionRef = useRef(false);
  const [nativeTextSelection, setNativeTextSelection] = useState(false);
  const mouseCaptureAvailable = process.stdout.isTTY === true;
  const terminalTools = useRef(new Set<string>());
  const stderrLines = useRef<string[]>([]);
  const messageSequence = useRef(0);
  const compactionSequence = useRef(0);
  const [launchArgs, setLaunchArgs] = useState<string[] | undefined>(
    mock || initialProfile ? bbrsArgs : undefined,
  );
  const [resolvingPreferences, setResolvingPreferences] = useState(
    !mock && !initialProfile,
  );
  const [foldGlobalExpanded, setFoldGlobalExpanded] = useState(false);
  const [foldOverrides, setFoldOverrides] = useState<Record<string, boolean>>(
    {},
  );
  const [foldNavigating, setFoldNavigating] = useState(false);
  const [foldIndex, setFoldIndex] = useState(0);
  const [activeToolId, setActiveToolId] = useState<string | undefined>(
    undefined,
  );
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchIndex, setSearchIndex] = useState(0);
  const [focusTarget, setFocusTarget] = useState<TranscriptFocusTarget | null>(
    null,
  );
  const [notice, setNotice] = useState<string | undefined>(undefined);
  const noticeTimerRef = useRef<NodeJS.Timeout | null>(null);
  const [turnActive, setTurnActive] = useState(false);
  const [runtimeInfo, setRuntimeInfo] = useState<BbrsViewInfo>({
    connection: "starting",
    runtimeLabel: mock ? "mock" : "local",
    mode: approvalMode === "autoEdit" ? "auto_edit" : approvalMode,
    cwd,
  });
  const runtimeInfoRef = useRef(runtimeInfo);
  runtimeInfoRef.current = runtimeInfo;

  const isAgentExecuting =
    state.isLLMGenerating ||
    state.toolCalls.some((call) => isTransientToolState(call.status));
  const hasPermissionRequest = state.toolCalls.some(
    (call) => call.status === "permission_required",
  );

  // Live output estimate for the currently streaming assistant message.
  // Exact provider usage arrives per turn, but mid-stream the UI can only
  // approximate from the text received so far.
  const liveOutputTokens = useMemo(() => {
    if (!state.isLLMGenerating || state.streamingMessages.length === 0) {
      return 0;
    }
    const latest = state.streamingMessages[state.streamingMessages.length - 1];
    return estimateTokensFromText(latest?.content ?? "");
  }, [state.isLLMGenerating, state.streamingMessages]);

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
        const expanded =
          current[id] ?? (foldGlobalExpanded || id === latestGroupId);
        return { ...current, [id]: !expanded };
      });
      if (id.startsWith("tool:")) {
        setActiveToolId(id.slice("tool:".length));
      }
    },
    [foldGlobalExpanded, latestGroupId],
  );

  const setActiveTool = useCallback((toolId: string | undefined): void => {
    setActiveToolId(toolId);
  }, []);

  const foldables = useMemo(
    () => collectFoldables(state.messages, state.toolCalls, isFoldExpanded),
    [state.messages, state.toolCalls, isFoldExpanded],
  );
  const effectiveFoldIndex =
    foldables.length === 0 ? 0 : Math.min(foldIndex, foldables.length - 1);
  const focusedFoldId = foldNavigating
    ? foldables[effectiveFoldIndex]?.id
    : undefined;

  const foldContextValue = useMemo<FoldContextValue>(
    () => ({
      focusedId: focusedFoldId,
      navigating: foldNavigating,
      isExpanded: isFoldExpanded,
      toggle: toggleFold,
      activeToolId: searchOpen ? undefined : activeToolId,
      setActiveTool,
    }),
    [
      focusedFoldId,
      foldNavigating,
      isFoldExpanded,
      toggleFold,
      activeToolId,
      searchOpen,
      setActiveTool,
    ],
  );

  const showNotice = useCallback((message: string): void => {
    setNotice(message);
    if (noticeTimerRef.current) {
      clearTimeout(noticeTimerRef.current);
    }
    noticeTimerRef.current = setTimeout(() => {
      setNotice(undefined);
      noticeTimerRef.current = null;
    }, 2500);
  }, []);

  useEffect(() => {
    return () => {
      if (noticeTimerRef.current) {
        clearTimeout(noticeTimerRef.current);
        noticeTimerRef.current = null;
      }
    };
  }, []);

  const searchMatches = useMemo<TranscriptSearchMatch[]>(() => {
    if (!searchOpen || searchQuery.trim().length === 0) {
      return [];
    }
    return searchTranscript(
      searchQuery,
      state.messages,
      state.toolCalls,
      state.streamingMessages,
    );
  }, [
    searchOpen,
    searchQuery,
    state.messages,
    state.toolCalls,
    state.streamingMessages,
  ]);
  const searchMatchesRef = useRef<TranscriptSearchMatch[]>(searchMatches);
  searchMatchesRef.current = searchMatches;
  const clampedSearchIndex =
    searchMatches.length === 0
      ? 0
      : ((searchIndex % searchMatches.length) + searchMatches.length) %
        searchMatches.length;

  useEffect(() => {
    if (!searchOpen) {
      return;
    }
    const matches = searchMatchesRef.current;
    if (matches.length === 0) {
      return;
    }
    const match =
      matches[
        ((searchIndex % matches.length) + matches.length) % matches.length
      ];
    if (!match) {
      return;
    }
    if (match.foldIds.length > 0) {
      setFoldOverrides((current) => {
        let changed = false;
        const next = { ...current };
        for (const id of match.foldIds) {
          if (next[id] !== true) {
            next[id] = true;
            changed = true;
          }
        }
        return changed ? next : current;
      });
      const toolFold = match.foldIds.find((id) => id.startsWith("tool:"));
      if (toolFold) {
        setActiveToolId(toolFold.slice("tool:".length));
      }
    }
    setFocusTarget((previous) => ({
      blockId: match.blockId,
      nonce: (previous?.nonce ?? 0) + 1,
    }));
  }, [searchOpen, searchQuery, searchIndex]);

  useEffect(() => {
    if (searchOpen && hasPermissionRequest) {
      setSearchOpen(false);
      setSearchQuery("");
      setSearchIndex(0);
    }
  }, [searchOpen, hasPermissionRequest]);

  const moveSearch = useCallback((delta: number): void => {
    const total = searchMatchesRef.current.length;
    if (total === 0) {
      return;
    }
    setSearchIndex((previous) => {
      const current = ((previous % total) + total) % total;
      return (current + delta + total) % total;
    });
  }, []);

  /**
   * Stream deltas arrive far faster than a terminal can usefully redraw.
   * Accumulate text and tool output in refs and flush at most once per
   * animation-ish frame (~30 fps) so React/Ink do not re-render for every
   * token or output chunk.
   */
  const flushPendingUpdates = useEffectEvent(() => {
    if (flushTimerRef.current) {
      clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    // Keep the rendered frame frozen while native text selection is active so
    // terminal repaints do not clear or shift the user's drag selection.
    if (nativeTextSelectionRef.current) {
      return;
    }
    if (pendingStreamIds.current.size > 0) {
      const ids = [...pendingStreamIds.current];
      pendingStreamIds.current.clear();
      for (const msgId of ids) {
        const text = streamingText.current.get(msgId);
        if (text === undefined) {
          continue;
        }
        actionsRef.current.updateLLMMessage(
          {
            kind: "api",
            status: "streaming",
            message: { role: "assistant", content: text },
          },
          msgId,
        );
      }
    }
    if (pendingToolOutput.current.size > 0) {
      const entries = [...pendingToolOutput.current.entries()];
      pendingToolOutput.current.clear();
      for (const [callId, chunk] of entries) {
        const current = stateRef.current.toolCalls.find(
          (call) => call.requestId === callId,
        );
        if (current?.status !== "executing") {
          continue;
        }
        actionsRef.current.updateToolCall({
          ...current,
          partialOutput: `${current.partialOutput ?? ""}${chunk}`.slice(-4000),
        });
      }
    }
  });

  function scheduleStreamingFlush(): void {
    if (flushTimerRef.current || nativeTextSelectionRef.current) {
      return;
    }
    flushTimerRef.current = setTimeout(() => {
      flushTimerRef.current = null;
      flushPendingUpdates();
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
        if (!stateRef.current.isLLMGenerating) {
          actions.setLLMGenerating(true);
        }
        break;
      case "text_delta": {
        if (!stateRef.current.isLLMGenerating) {
          actions.setLLMGenerating(true);
        }
        const next =
          (streamingText.current.get(event.msg_id) ?? "") + event.text;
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
        const call = runningCall(
          event.call_id,
          event.tool.name,
          event.tool.args,
        );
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
          pendingToolOutput.current.set(
            event.call_id,
            `${pendingToolOutput.current.get(event.call_id) ?? ""}${event.text}`,
          );
          scheduleStreamingFlush();
        }
        break;
      }
      case "tool_result": {
        pendingToolOutput.current.delete(event.call_id);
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
                result: {
                  isError: true,
                  message: event.output || "Tool execution failed",
                },
              };
        terminalTools.current.add(event.call_id);
        actions.completeToolCall(terminal);
        break;
      }
      case "tool_cancelled":
        pendingToolOutput.current.delete(event.call_id);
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
      case "usage": {
        if (event.usage) {
          actions.syncTokenUsage({
            inputTokens: event.usage.input_tokens,
            outputTokens: event.usage.output_tokens,
            cacheReadTokens: event.usage.cache_read_tokens ?? 0,
            cacheWriteTokens: event.usage.cache_write_tokens ?? 0,
          });
        }
        break;
      }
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

  const handleExitEvent = useEffectEvent(
    (code: number | null, signal: NodeJS.Signals | null) => {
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
    },
  );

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
      pendingToolOutput.current.clear();
      pendingFinalizeRef.current.clear();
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

  useStableInput(
    (input, key) => {
      if (!mouseCaptureAvailable || !key.ctrl || input.toLowerCase() !== "t") {
        return;
      }

      const nextNativeSelection = !nativeTextSelectionRef.current;
      nativeTextSelectionRef.current = nextNativeSelection;
      setNativeTextSelection(nextNativeSelection);
      process.stdout.write(
        nextNativeSelection ? MOUSE_DISABLE_SEQUENCE : MOUSE_ENABLE_SEQUENCE,
      );
      if (!nextNativeSelection) {
        const pendingFinalizes = [...pendingFinalizeRef.current];
        pendingFinalizeRef.current.clear();
        for (const msgId of pendingFinalizes) {
          finalizeAssistant(msgId);
        }
        flushPendingUpdates();
      }
    },
    { isActive: true },
  );

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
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
        !foldNavigating &&
        !searchOpen,
    },
  );

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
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
        return;
      }
      if (
        key.ctrl &&
        (input.toLowerCase() === "r" || input.charCodeAt(0) === 18)
      ) {
        setFoldNavigating(false);
        setSearchOpen(true);
        setSearchQuery("");
        setSearchIndex(0);
      }
    },
    {
      isActive:
        launchArgs !== undefined &&
        !hasPermissionRequest &&
        !foldNavigating &&
        !searchOpen,
    },
  );

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
        return;
      }
      const isCopy =
        key.ctrl && (input.toLowerCase() === "b" || input.charCodeAt(0) === 2);
      if (!isCopy) {
        return;
      }
      const assistantContents: string[] = [];
      for (const message of stateRef.current.messages) {
        if (
          message.kind === "api" &&
          message.message.role === "assistant" &&
          typeof message.message.content === "string"
        ) {
          assistantContents.push(message.message.content);
        }
      }
      for (const streaming of stateRef.current.streamingMessages) {
        assistantContents.push(streaming.content);
      }
      const code = latestAssistantCodeBlock(assistantContents);
      if (code === undefined) {
        showNotice("No code block found in assistant replies");
        return;
      }
      const lineCount = code.replace(/\n$/, "").split("\n").length;
      void copyToClipboard(code).then((copied) => {
        showNotice(
          copied
            ? `Copied code block (${lineCount} ${lineCount === 1 ? "line" : "lines"})`
            : "Clipboard copy failed",
        );
      });
    },
    {
      isActive: launchArgs !== undefined && !hasPermissionRequest,
    },
  );

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
        return;
      }
      if (key.escape) {
        setSearchOpen(false);
        setSearchQuery("");
        setSearchIndex(0);
        return;
      }
      if (key.return && key.shift) {
        moveSearch(-1);
        return;
      }
      if (key.return || key.downArrow) {
        moveSearch(1);
        return;
      }
      if (key.upArrow) {
        moveSearch(-1);
        return;
      }
      if (key.backspace || key.delete) {
        setSearchQuery((previous) => {
          if (previous.length === 0) {
            return previous;
          }
          return previous.slice(
            0,
            previousCodePointStart(previous, previous.length),
          );
        });
        setSearchIndex(0);
        return;
      }
      if (
        key.ctrl ||
        key.meta ||
        key.tab ||
        key.pageUp ||
        key.pageDown ||
        key.leftArrow ||
        key.rightArrow
      ) {
        return;
      }
      const sanitized = stripMouseSequences(input)
        .replace(/\r\n/g, "\n")
        .replace(/\r/g, "");
      if (sanitized.length === 0) {
        return;
      }
      setSearchQuery((previous) => previous + sanitized);
      setSearchIndex(0);
    },
    { isActive: searchOpen },
  );

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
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

  const handleSubmit = useCallback((value: string): void => {
    if (runtimeInfoRef.current.connection !== "ready") {
      actionsRef.current.setError("bbrs session is not ready");
      return;
    }
    messageSequence.current += 1;
    actionsRef.current.startRequest(value);
    actionsRef.current.setLLMGenerating(true);
    setTurnActive(true);
    try {
      clientRef.current?.send({
        type: "message",
        msg_id: `msg-${Date.now()}-${messageSequence.current}`,
        content: value,
      });
    } catch (error) {
      actionsRef.current.setLLMGenerating(false);
      setTurnActive(false);
      actionsRef.current.setError(
        error instanceof Error ? error.message : String(error),
      );
    }
  }, []);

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

  const handleCycleApprovalMode = useCallback((): void => {
    const current = stateRef.current.currentApprovalMode;
    const next =
      current === "default"
        ? "autoEdit"
        : current === "autoEdit"
          ? "yolo"
          : "default";
    actionsRef.current.cycleApprovalMode();
    clientRef.current?.send({
      type: "set_mode",
      mode: next === "autoEdit" ? "auto_edit" : next,
    });
  }, []);

  const handleExit = useCallback(async (): Promise<void> => {
    await clientRef.current?.close();
    exit();
  }, [exit]);

  const handleExecuteCommand = useCallback(
    async (command: string): Promise<void> => {
      if (command === "/clear") {
        actionsRef.current.clearSession();
        return;
      }
      actionsRef.current.setError(
        `${command} is not available in bbrs-tui yet`,
      );
    },
    [],
  );

  function runningCall(
    callId: string,
    toolName: string,
    args: unknown,
  ): ToolCallRunning {
    return {
      status: "executing",
      requestId: callId,
      toolName,
      input: isRecord(args) ? args : { value: args },
      startedAt: new Date().toISOString(),
    };
  }

  function ensureRunningTool(callId: string, toolName: string): void {
    if (!stateRef.current.toolCalls.some((call) => call.requestId === callId)) {
      actions.addToolCall(runningCall(callId, toolName, {}));
    }
  }

  function updateToolToExecuting(callId: string): void {
    const current = stateRef.current.toolCalls.find(
      (call) => call.requestId === callId,
    );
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
    return stateRef.current.toolCalls.find((call) => call.requestId === callId);
  }

  function terminalBase(
    current: ToolCall | undefined,
    callId: string,
    toolName: string,
  ) {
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
    if (nativeTextSelectionRef.current) {
      if (streamingText.current.has(msgId)) {
        pendingFinalizeRef.current.add(msgId);
      }
      return;
    }
    const text = streamingText.current.get(msgId);
    if (text === undefined) {
      return;
    }
    pendingStreamIds.current.delete(msgId);
    if (
      pendingStreamIds.current.size === 0 &&
      pendingToolOutput.current.size === 0 &&
      flushTimerRef.current
    ) {
      clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    if (text.length > 0) {
      const completed: LLMMessage = {
        kind: "api",
        status: "complete",
        message: { role: "assistant", content: text },
      };
      actions.updateLLMMessage(completed, msgId);
    } else {
      actions.discardStreamingMessage(msgId);
    }
    streamingText.current.delete(msgId);
  }

  if (resolvingPreferences) {
    return (
      <Text color={getCurrentTheme().secondary}>Loading saved provider…</Text>
    );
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
        nativeTextSelection={nativeTextSelection}
        liveOutputTokens={liveOutputTokens}
        search={
          searchOpen
            ? {
                open: true,
                query: searchQuery,
                current: searchMatches.length > 0 ? clampedSearchIndex + 1 : 0,
                total: searchMatches.length,
                snippet: searchMatches[clampedSearchIndex]?.snippet,
              }
            : undefined
        }
        focusTarget={focusTarget}
        notice={notice}
      />
    </FoldProvider>
  );
}

function buildLaunchArgs(
  baseArgs: string[],
  config: ProviderLaunchConfig,
): string[] {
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
