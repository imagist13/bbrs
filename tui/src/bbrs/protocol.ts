export type ToolCategory = "info" | "edit" | "exec" | "mcp";

export interface Capabilities {
  tool_approval: boolean;
  image_input: "supported" | "unsupported" | "unknown";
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

export interface DiffLine {
  kind: "context" | "addition" | "deletion";
  old_line?: number | null;
  new_line?: number | null;
  content: string;
  content_truncated: boolean;
}

export interface DiffHunk {
  old_start: number;
  old_lines: number;
  new_start: number;
  new_lines: number;
  lines: DiffLine[];
}

export interface FileChange {
  path: string;
  kind: "added" | "modified" | "deleted";
  additions: number;
  deletions: number;
  hunks: DiffHunk[];
  truncated: boolean;
}

export interface ToolPresentation {
  changes: FileChange[];
}

interface EventBase<T extends string> {
  type: T;
}

export type BbrsEvent =
  | (EventBase<"ready"> & {
      version: string;
      session_id?: string;
      capabilities: Capabilities;
    })
  | (EventBase<"stream_start"> & { msg_id: string })
  | (EventBase<"text_delta"> & { msg_id: string; text: string })
  | (EventBase<"thinking"> & { msg_id: string; text: string })
  | (EventBase<"tool_request"> & {
      msg_id: string;
      call_id: string;
      tool: {
        name: string;
        category: ToolCategory;
        args: unknown;
        description: string;
      };
    })
  | (EventBase<"tool_running"> & {
      msg_id: string;
      call_id: string;
      tool_name: string;
    })
  | (EventBase<"tool_output_delta"> & {
      msg_id: string;
      call_id: string;
      tool_name: string;
      text: string;
    })
  | (EventBase<"tool_result"> & {
      msg_id: string;
      call_id: string;
      tool_name: string;
      status: "success" | "error";
      output: string;
      output_type: "text" | "diff" | "image";
      metadata?: Record<string, unknown>;
      presentation?: ToolPresentation;
    })
  | (EventBase<"tool_cancelled"> & {
      msg_id: string;
      call_id: string;
      reason: string;
    })
  | (EventBase<"usage"> & { msg_id: string; usage: Usage })
  | (EventBase<"stream_end"> & { msg_id: string; usage?: Usage })
  | (EventBase<"error"> & {
      msg_id?: string | null;
      error: { code: string; message: string; retryable: boolean };
    })
  | (EventBase<"info"> & { msg_id: string; message: string })
  | (EventBase<"config_changed"> & { capabilities: Capabilities })
  | (EventBase<"mcp_ready"> & { name: string; tools: string[] })
  | EventBase<"pong">;

export type BbrsCommand =
  | { type: "message"; msg_id: string; content: string; files?: string[] }
  | { type: "stop" }
  | { type: "tool_approve"; call_id: string; scope: "once" | "always" }
  | { type: "tool_deny"; call_id: string; reason: string }
  | { type: "set_mode"; mode: "default" | "auto_edit" | "yolo" }
  | { type: "ping" };

const EVENT_TYPES = new Set([
  "ready",
  "stream_start",
  "text_delta",
  "thinking",
  "tool_request",
  "tool_running",
  "tool_output_delta",
  "tool_result",
  "tool_cancelled",
  "usage",
  "stream_end",
  "error",
  "info",
  "config_changed",
  "mcp_ready",
  "pong",
]);

export function isBbrsEvent(value: unknown): value is BbrsEvent {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as { type?: unknown }).type === "string" &&
    EVENT_TYPES.has((value as { type: string }).type)
  );
}
