import type { CompactionNotice } from "./compaction";
import type { CommandCall } from "./commands/command.types";

/**
 * UI feed message union: combines LLM messages with command messages.
 * This is ONLY used by the UI layer.
 */
export type UIFeedMessage = LLMMessage | CommandCall | CompactionNotice;

/**
 * UI-owned view-model types for bbrs-tui.
 *
 * The TUI talks to the Rust `bbrs --json-stream` core over JSON Lines, so the
 * UI must not depend on the legacy mini-kode runtime modules (agent/llm/mcp/
 * permissions/sessions/tools). This file is the single place where the UI
 * declares the state shapes it renders: tool call lifecycle, permission
 * prompts, MCP server summaries, approval modes and feed messages.
 */

/* -------------------------------------------------------------------------- */
/* Tool call lifecycle                                                        */
/* -------------------------------------------------------------------------- */

/**
 * Transient states - tool execution is in progress and can be cancelled.
 */
export type ToolCallTransientStatus =
  | "pending"
  | "executing"
  | "permission_required";

/**
 * Terminal states - tool execution has completed and status is final.
 */
export type ToolCallTerminalStatus =
  | "success"
  | "error"
  | "abort"
  | "permission_denied";

/**
 * All possible tool call statuses.
 */
export type ToolCallStatus = ToolCallTransientStatus | ToolCallTerminalStatus;

/**
 * UI hint for permission prompts.
 * Provides contextual information to display to users when requesting permission.
 */
export type PermissionUiHint =
  | { kind: "fs"; path: string; message?: string }
  | { kind: "bash"; command: string; message?: string }
  | {
      kind: "mcp";
      serverName: string;
      toolName: string;
      displayName: string;
      message?: string;
    };

/**
 * Permission grant scope options with discriminated unions for different grant types.
 */
export type PermissionOption =
  | { kind: "once" }
  | { kind: "fs"; scope: "directory" | "global" }
  | { kind: "bash"; scope: "command" | "prefix" | "global" }
  | { kind: "mcp"; scope: "tool" | "server" }
  | { kind: "reject" };

/**
 * User's approval decision for a permission request.
 */
export type ApprovalDecision =
  | { approved: true; option: PermissionOption }
  | { approved: false; reason: "user_rejected" | "timeout" };

/**
 * A pending approval request held by the UI while waiting for the user.
 */
export interface ApprovalPromise {
  resolve: (decision: ApprovalDecision) => void;
}

/**
 * Approval mode mirrored from bbrs `set_mode` / `config_changed` events.
 */
export type ApprovalMode = "default" | "autoEdit" | "yolo";

type ToolCallBase = {
  toolName: string;
  requestId: string;
  startedAt: string;
  endedAt?: string;
  input: Record<string, unknown>;
  /** Flag indicating if this is an unknown tool (not found in tool registry) */
  unknownTool?: boolean;
};

export type ToolCallResultSuccess = {
  status: "success";
  result: Record<string, unknown>;
};

export type ToolCallResultError = {
  status: "error";
  result: { isError: true; message: string };
};

export type ToolCallResultAbort = {
  status: "abort";
  result: { isError: true; isAborted: true; message: string };
};

export type ToolCallResultPermissionRequired = {
  status: "permission_required";
  result?: undefined;
  uiHint: PermissionUiHint;
};

export type ToolCallResultPermissionDenied = {
  status: "permission_denied";
  result?: undefined;
  rejectionReason?: "user_rejected" | "timeout";
};

export type ToolCallResultPending = {
  status: "pending";
  result?: undefined;
};

export type ToolCallResultRunning = {
  status: "executing";
  result?: undefined;
  /** Host-only output streamed while the tool is still running. */
  partialOutput?: string;
};

export type ToolCallPending = ToolCallBase & ToolCallResultPending;
export type ToolCallRunning = ToolCallBase & ToolCallResultRunning;
export type ToolCallPermissionRequired = ToolCallBase &
  ToolCallResultPermissionRequired;
export type ToolCallPermissionDenied = ToolCallBase &
  ToolCallResultPermissionDenied;
export type ToolCallSuccess = ToolCallBase & ToolCallResultSuccess;
export type ToolCallError = ToolCallBase & ToolCallResultError;
export type ToolCallAbort = ToolCallBase & ToolCallResultAbort;

export type ToolCall =
  | ToolCallPending
  | ToolCallRunning
  | ToolCallPermissionRequired
  | ToolCallPermissionDenied
  | ToolCallSuccess
  | ToolCallError
  | ToolCallAbort;

/**
 * Tool call with non-terminal status.
 */
export type ToolCallNonTerminal =
  | ToolCallPending
  | ToolCallRunning
  | ToolCallPermissionRequired;

/**
 * Tool call with terminal status.
 */
export type ToolCallTerminal =
  | ToolCallSuccess
  | ToolCallError
  | ToolCallAbort
  | ToolCallPermissionDenied;

/**
 * Check if a tool call status is a terminal state (final, immutable).
 */
export function isTerminalToolState(status: ToolCallStatus): boolean {
  const terminalStates: ToolCallTerminalStatus[] = [
    "success",
    "error",
    "abort",
    "permission_denied",
  ];
  return terminalStates.includes(status as ToolCallTerminalStatus);
}

/**
 * Check if a tool call status is a transient state (can still change).
 */
export function isTransientToolState(status: ToolCallStatus): boolean {
  const transientStates: ToolCallTransientStatus[] = [
    "pending",
    "executing",
    "permission_required",
  ];
  return transientStates.includes(status as ToolCallTransientStatus);
}

/**
 * Check if a tool call (object) is in a terminal state.
 */
export function isToolCallTerminal(toolCall: ToolCall): boolean {
  return isTerminalToolState(toolCall.status);
}

/**
 * Check if a tool call (object) is in a transient state.
 */
export function isToolCallTransient(toolCall: ToolCall): boolean {
  return isTransientToolState(toolCall.status);
}

/* -------------------------------------------------------------------------- */
/* MCP                                                                        */
/* -------------------------------------------------------------------------- */

/**
 * MCP tool summary shown in the UI. Only the fields the TUI renders are kept.
 */
export interface MCPTool {
  name: string;
  description?: string;
  [key: string]: unknown;
}

/**
 * MCP server state mirrored from bbrs `mcp_servers_changed` events.
 */
export interface MCPServerState {
  name: string;
  status: "disconnected" | "connecting" | "connected" | "error";
  error?: string;
  tools: MCPTool[];
}

/* -------------------------------------------------------------------------- */
/* Feed messages                                                              */
/* -------------------------------------------------------------------------- */

export type LLMMessageStatus = "streaming" | "complete" | "error";

/**
 * Minimal message shapes the UI renders. The legacy mini-kode types used the
 * OpenAI SDK's `ChatCompletionMessageParam`; the TUI only ever reads `role`,
 * `content` and `tool_call_id`, so we declare exactly that.
 */
export type UiMessageContent =
  | string
  | Array<
      | { type: "text"; text: string }
      | { type: "image_url"; image_url: { url: string } }
    >;

export interface UiMessage {
  role: "system" | "user" | "assistant" | "tool";
  content?: UiMessageContent | null;
  tool_call_id?: string;
  tool_calls?: Array<{
    id: string;
    type: "function";
    function: { name: string; arguments: string };
  }>;
}

/**
 * Wrapper around a feed message. Mirrors the previous `LLMMessage` shape but
 * without any dependency on the OpenAI SDK.
 */
export interface LLMMessage {
  kind: "api";
  status: LLMMessageStatus;
  message: UiMessage;
  /**
   * Error attached when the message failed (including user abort).
   * The UI only checks for its presence (see TextMessage.tsx).
   */
  error?: unknown;
  /**
   * Reasoning text streamed alongside the assistant answer (`thinking`
   * protocol events). Display-only: never persisted or sent back to a model.
   */
  thinking?: string;
}

/**
 * Wrap a message into LLMMessage with complete status.
 */
export function wrapAsLLMMessage(message: UiMessage): LLMMessage {
  return {
    kind: "api",
    status: "complete",
    message,
  };
}

/**
 * Session shape held by the UI feed. The TUI keeps a single in-memory
 * session; the Rust core is the source of truth for conversation state.
 */
export interface Session {
  sessionId: string;
  messages: LLMMessage[];
  toolCalls: ToolCall[];
}

/**
 * Format a single tool result as a UI tool message.
 */
export function formatToolResultMessage(result: ToolCall): UiMessage {
  let content: string;

  if (result.status === "success") {
    // Serialize successful result
    content = JSON.stringify(result.result, null, 2);
  } else if (result.status === "error") {
    // Format error message from result
    content = `Error: ${result.result.message}`;
  } else if (result.status === "abort") {
    // Format abort message
    content = result.result.message;
  } else if (result.status === "permission_denied") {
    // Format permission denied message
    content = `${result.toolName} was rejected by user`;
  } else {
    // Only success, error, abort, and permission_denied tool results are sent
    throw new Error(`Unexpected tool result status: ${result.status}`);
  }

  return {
    role: "tool",
    tool_call_id: result.requestId,
    content,
  };
}
