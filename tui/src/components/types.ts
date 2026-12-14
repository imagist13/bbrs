export type ConnectionState = "starting" | "ready" | "failed" | "closed";

export type RunPhase = "idle" | "streaming" | "awaiting-approval" | "running-tool" | "stopping" | "failed";

export type ToolCategory = "info" | "edit" | "exec" | "mcp";

export type ToolStatus = "pending" | "running" | "success" | "error" | "cancelled";

export interface UsageView {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
}

export interface CapabilityView {
  currentMode: string;
  modes: string[];
  thinking: boolean;
  effort: boolean;
  effortLevels: string[];
  imageInput: string;
  mcp: boolean;
}

export interface UserCell {
  id: string;
  kind: "user";
  text: string;
}

export interface AssistantCell {
  id: string;
  kind: "assistant";
  msgId: string;
  markdown: string;
  streaming: boolean;
}

export interface ThinkingCell {
  id: string;
  kind: "thinking";
  msgId: string;
  text: string;
  streaming: boolean;
}

export interface ToolCell {
  id: string;
  kind: "tool";
  msgId: string;
  callId: string;
  name: string;
  category: ToolCategory;
  description: string;
  args: unknown;
  status: ToolStatus;
  output: string;
  outputType: "text" | "diff" | "image";
}

export interface ErrorCell {
  id: string;
  kind: "error";
  text: string;
}

export interface InfoCell {
  id: string;
  kind: "info";
  text: string;
}

export type TranscriptCell = UserCell | AssistantCell | ThinkingCell | ToolCell | ErrorCell | InfoCell;

export interface ApprovalView {
  callId: string;
  msgId: string;
  toolName: string;
  category: ToolCategory;
  description: string;
  args: unknown;
}

export interface TuiSnapshot {
  connection: ConnectionState;
  phase: RunPhase;
  sessionId?: string;
  runtimeLabel: string;
  version?: string;
  cells: TranscriptCell[];
  approvals: ApprovalView[];
  capabilities?: CapabilityView;
  usage: UsageView;
  lastError?: string;
  diagnostics: string[];
}
