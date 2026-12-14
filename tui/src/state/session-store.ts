import type {
  ApprovalView,
  CapabilityView,
  RunPhase,
  TuiSnapshot,
  UsageView,
} from "../components/types";
import type { Capabilities, ProtocolEvent, Usage } from "../protocol/generated";
import {
  appendAssistant,
  appendTextDelta,
  appendThinkingDelta,
  appendUser,
  finishStreamingCells,
  updateTool,
  upsertTool,
} from "./transcript-store";

const EMPTY_USAGE: UsageView = {
  inputTokens: 0,
  outputTokens: 0,
  cacheReadTokens: 0,
  cacheWriteTokens: 0,
};

export class SessionStore {
  private sequence = 0;
  private state: TuiSnapshot;

  constructor(runtimeLabel: string) {
    this.state = {
      connection: "starting",
      phase: "idle",
      runtimeLabel,
      cells: [],
      approvals: [],
      usage: EMPTY_USAGE,
      diagnostics: [],
    };
  }

  snapshot(): TuiSnapshot {
    return this.state;
  }

  addUserPrompt(text: string): void {
    this.state = {
      ...this.state,
      cells: appendUser(this.state.cells, this.nextId("user"), text),
    };
  }

  apply(event: ProtocolEvent): void {
    switch (event.type) {
      case "ready":
        this.state = {
          ...this.state,
          connection: "ready",
          sessionId: event.session_id,
          version: event.version,
          capabilities: mapCapabilities(event.capabilities),
          lastError: undefined,
        };
        break;
      case "stream_start":
        this.state = {
          ...this.state,
          phase: "streaming",
          cells: appendAssistant(this.state.cells, this.nextId("assistant"), event.msg_id),
        };
        break;
      case "text_delta":
        this.state = {
          ...this.state,
          cells: appendTextDelta(this.state.cells, event.msg_id, event.text, this.nextId("assistant")),
        };
        break;
      case "thinking":
        this.state = {
          ...this.state,
          cells: appendThinkingDelta(this.state.cells, event.msg_id, event.text, this.nextId("thinking")),
        };
        break;
      case "tool_request": {
        const approval: ApprovalView = {
          callId: event.call_id,
          msgId: event.msg_id,
          toolName: event.tool.name,
          category: event.tool.category,
          description: event.tool.description,
          args: event.tool.args,
        };
        this.state = {
          ...this.state,
          phase: "awaiting-approval",
          approvals: [...this.state.approvals, approval],
          cells: upsertTool(this.state.cells, {
            id: this.nextId("tool"),
            kind: "tool",
            msgId: event.msg_id,
            callId: event.call_id,
            name: event.tool.name,
            category: event.tool.category,
            description: event.tool.description,
            args: event.tool.args,
            status: "pending",
            output: "",
            outputType: "text",
          }),
        };
        break;
      }
      case "tool_running":
        this.state = {
          ...this.state,
          phase: "running-tool",
          approvals: this.state.approvals.filter((approval) => approval.callId !== event.call_id),
          cells: updateTool(this.state.cells, event.call_id, { status: "running" }),
        };
        break;
      case "tool_result":
        this.state = {
          ...this.state,
          phase: this.state.approvals.length > 0 ? "awaiting-approval" : "streaming",
          approvals: this.state.approvals.filter((approval) => approval.callId !== event.call_id),
          cells: updateTool(this.state.cells, event.call_id, {
            status: event.status === "success" ? "success" : "error",
            output: event.output,
            outputType: event.output_type,
          }),
        };
        break;
      case "tool_cancelled":
        this.state = {
          ...this.state,
          phase: this.state.approvals.length > 1 ? "awaiting-approval" : "streaming",
          approvals: this.state.approvals.filter((approval) => approval.callId !== event.call_id),
          cells: updateTool(this.state.cells, event.call_id, {
            status: "cancelled",
            output: event.reason,
          }),
        };
        break;
      case "stream_end":
        this.state = {
          ...this.state,
          phase: "idle",
          cells: finishStreamingCells(this.state.cells, event.msg_id),
          usage: event.usage ? mapUsage(event.usage) : this.state.usage,
        };
        break;
      case "error":
        this.state = {
          ...this.state,
          phase: "failed",
          lastError: event.error.message,
          cells: [
            ...this.state.cells,
            {
              id: this.nextId("error"),
              kind: "error",
              text: `${event.error.code}: ${event.error.message}`,
            },
          ],
        };
        break;
      case "info":
        if (event.message.trim().length > 0) {
          this.state = {
            ...this.state,
            cells: [
              ...this.state.cells,
              {
                id: this.nextId("info"),
                kind: "info",
                text: event.message,
              },
            ],
          };
        }
        break;
      case "config_changed":
        this.state = {
          ...this.state,
          capabilities: mapCapabilities(event.capabilities),
        };
        break;
      case "mcp_ready":
        this.state = {
          ...this.state,
          cells: [
            ...this.state.cells,
            {
              id: this.nextId("info"),
              kind: "info",
              text: `MCP ${event.name} ready: ${event.tools.join(", ")}`,
            },
          ],
        };
        break;
      case "pong":
        break;
    }
  }

  resolveApproval(callId: string): void {
    this.state = {
      ...this.state,
      approvals: this.state.approvals.filter((approval) => approval.callId !== callId),
      phase: this.state.phase === "awaiting-approval" ? "streaming" : this.state.phase,
    };
  }

  setStopping(): void {
    this.state = {
      ...this.state,
      phase: "stopping",
    };
  }

  setRuntimeError(message: string): void {
    this.state = {
      ...this.state,
      connection: "failed",
      phase: "failed",
      lastError: message,
      cells: [
        ...this.state.cells,
        {
          id: this.nextId("error"),
          kind: "error",
          text: message,
        },
      ],
    };
  }

  setExited(code: number | null, signal: string | null): void {
    const exitDetail = signal ? `signal ${signal}` : code === null ? "unknown status" : `exit ${code}`;
    this.state = {
      ...this.state,
      connection: "closed",
      phase: "idle",
      cells: [
        ...this.state.cells,
        {
          id: this.nextId("info"),
          kind: "info",
              text: `Session ended · ${exitDetail}`,
        },
      ],
    };
  }

  addDiagnostic(message: string): void {
    this.state = {
      ...this.state,
      diagnostics: [...this.state.diagnostics.slice(-19), message],
    };
  }

  private nextId(prefix: string): string {
    this.sequence += 1;
    return `${prefix}-${this.sequence}`;
  }
}

export function phaseIsBusy(phase: RunPhase): boolean {
  return phase === "streaming" || phase === "awaiting-approval" || phase === "running-tool" || phase === "stopping";
}

function mapCapabilities(capabilities: Capabilities): CapabilityView {
  return {
    currentMode: capabilities.current_mode,
    modes: capabilities.modes,
    thinking: capabilities.thinking,
    effort: capabilities.effort,
    effortLevels: capabilities.effort_levels,
    imageInput: capabilities.image_input,
    mcp: capabilities.mcp,
  };
}

function mapUsage(usage: Usage): UsageView {
  return {
    inputTokens: usage.input_tokens,
    outputTokens: usage.output_tokens,
    cacheReadTokens: usage.cache_read_tokens ?? 0,
    cacheWriteTokens: usage.cache_write_tokens ?? 0,
  };
}
