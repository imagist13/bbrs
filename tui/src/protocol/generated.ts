export type ImageInputCapability = "supported" | "unsupported" | "unknown";

export interface Capabilities {
  tool_approval: boolean;
  image_input: ImageInputCapability;
  thinking: boolean;
  effort: boolean;
  effort_levels: string[];
  modes: string[];
  current_mode: string;
  mcp: boolean;
}

export interface Usage {
  input_tokens: number;
  output_tokens: number;
  cache_read_tokens?: number;
  cache_write_tokens?: number;
}

export interface ToolInfo {
  name: string;
  category: "info" | "edit" | "exec" | "mcp";
  args: unknown;
  description: string;
}

interface ProtocolEventBase<TType extends string> {
  type: TType;
}

export interface ReadyEvent extends ProtocolEventBase<"ready"> {
  version: string;
  session_id?: string;
  capabilities: Capabilities;
}

export interface StreamStartEvent extends ProtocolEventBase<"stream_start"> {
  msg_id: string;
}

export interface TextDeltaEvent extends ProtocolEventBase<"text_delta"> {
  text: string;
  msg_id: string;
}

export interface ThinkingEvent extends ProtocolEventBase<"thinking"> {
  text: string;
  msg_id: string;
}

export interface ToolRequestEvent extends ProtocolEventBase<"tool_request"> {
  msg_id: string;
  call_id: string;
  tool: ToolInfo;
}

export interface ToolRunningEvent extends ProtocolEventBase<"tool_running"> {
  msg_id: string;
  call_id: string;
  tool_name: string;
}

export interface ToolResultEvent extends ProtocolEventBase<"tool_result"> {
  msg_id: string;
  call_id: string;
  tool_name: string;
  status: "success" | "error";
  output: string;
  output_type: "text" | "diff" | "image";
  metadata?: Record<string, unknown>;
}

export interface ToolCancelledEvent extends ProtocolEventBase<"tool_cancelled"> {
  msg_id: string;
  call_id: string;
  reason: string;
}

export interface StreamEndEvent extends ProtocolEventBase<"stream_end"> {
  msg_id: string;
  usage?: Usage;
}

export interface ErrorEvent extends ProtocolEventBase<"error"> {
  msg_id?: string | null;
  error: {
    code: string;
    message: string;
    retryable: boolean;
  };
}

export interface InfoEvent extends ProtocolEventBase<"info"> {
  msg_id: string;
  message: string;
}

export interface ConfigChangedEvent extends ProtocolEventBase<"config_changed"> {
  capabilities: Capabilities;
}

export interface McpReadyEvent extends ProtocolEventBase<"mcp_ready"> {
  name: string;
  tools: string[];
}

export interface PongEvent extends ProtocolEventBase<"pong"> {}

export type ProtocolEvent =
  | ReadyEvent
  | StreamStartEvent
  | TextDeltaEvent
  | ThinkingEvent
  | ToolRequestEvent
  | ToolRunningEvent
  | ToolResultEvent
  | ToolCancelledEvent
  | StreamEndEvent
  | ErrorEvent
  | InfoEvent
  | ConfigChangedEvent
  | McpReadyEvent
  | PongEvent;

export interface MessageCommand {
  type: "message";
  msg_id: string;
  content: string;
  files?: string[];
}

export interface StopCommand {
  type: "stop";
}

export interface ToolApproveCommand {
  type: "tool_approve";
  call_id: string;
  scope: "once" | "always";
}

export interface ToolDenyCommand {
  type: "tool_deny";
  call_id: string;
  reason: string;
}

export interface SetModeCommand {
  type: "set_mode";
  mode: "default" | "auto_edit" | "yolo";
}

export interface SetConfigCommand {
  type: "set_config";
  model?: string;
  image_input?: ImageInputCapability;
  thinking?: "enabled" | "disabled";
  thinking_budget?: number;
  effort?: string;
  compaction?: "off" | "safe" | "full";
}

export interface PingCommand {
  type: "ping";
}

export type ProtocolCommand =
  | MessageCommand
  | StopCommand
  | ToolApproveCommand
  | ToolDenyCommand
  | SetModeCommand
  | SetConfigCommand
  | PingCommand;

const PROTOCOL_EVENT_TYPES = new Set([
  "ready",
  "stream_start",
  "text_delta",
  "thinking",
  "tool_request",
  "tool_running",
  "tool_result",
  "tool_cancelled",
  "stream_end",
  "error",
  "info",
  "config_changed",
  "mcp_ready",
  "pong",
]);

export function isProtocolEvent(value: unknown): value is ProtocolEvent {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as { type?: unknown }).type === "string" &&
    PROTOCOL_EVENT_TYPES.has((value as { type: string }).type)
  );
}
