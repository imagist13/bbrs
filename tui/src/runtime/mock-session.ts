import type { ProtocolCommand, ProtocolEvent } from "../protocol/generated";
import type { RuntimeHandlers, SessionRuntime } from "./types";

const RESPONSE_CHUNKS = [
  "I’ll inspect the workspace first.\n\n",
  "The UI boundary is working: protocol events are flowing into the store and ",
  "the React tree is rendering them through Ink.\n\n",
  "Next I’ll verify the approval flow with a small file edit.",
];

export class MockSessionRuntime implements SessionRuntime {
  readonly label = "mock runtime";
  private handlers?: RuntimeHandlers;
  private generation = 0;
  private pendingTool?: (approved: boolean) => void;
  private activeMessageId?: string;

  async start(handlers: RuntimeHandlers): Promise<void> {
    this.handlers = handlers;
    this.emit({
      type: "ready",
      version: "0.2.0",
      session_id: "mock-session",
      capabilities: {
        tool_approval: true,
        image_input: "unsupported",
        thinking: true,
        effort: false,
        effort_levels: [],
        modes: ["default", "auto_edit", "yolo"],
        current_mode: "default",
        mcp: false,
      },
    });
    this.emit({
      type: "info",
      msg_id: "",
      message: "Mock runtime ready. Enter a prompt to exercise streaming and approvals.",
    });
  }

  send(command: ProtocolCommand): void {
    switch (command.type) {
      case "message":
        this.startResponse(command.msg_id, command.content);
        break;
      case "stop":
        this.stopResponse();
        break;
      case "tool_approve":
        this.pendingTool?.(true);
        this.pendingTool = undefined;
        break;
      case "tool_deny":
        this.pendingTool?.(false);
        this.pendingTool = undefined;
        break;
      case "set_mode":
        this.emit({
          type: "config_changed",
          capabilities: {
            tool_approval: true,
            image_input: "unsupported",
            thinking: true,
            effort: false,
            effort_levels: [],
            modes: ["default", "auto_edit", "yolo"],
            current_mode: command.mode,
            mcp: false,
          },
        });
        break;
      case "set_config":
        this.emit({ type: "info", msg_id: "", message: "Configuration queued by mock runtime." });
        break;
      case "ping":
        this.emit({ type: "pong" });
        break;
    }
  }

  async close(): Promise<void> {
    this.generation += 1;
    this.pendingTool?.(false);
    this.pendingTool = undefined;
  }

  private startResponse(msgId: string, prompt: string): void {
    if (this.activeMessageId) {
      this.emit({ type: "info", msg_id: msgId, message: "Mock runtime is already processing a response." });
      return;
    }

    const generation = ++this.generation;
    this.activeMessageId = msgId;
    void this.runResponse(generation, msgId, prompt);
  }

  private async runResponse(generation: number, msgId: string, prompt: string): Promise<void> {
    this.emit({ type: "stream_start", msg_id: msgId });
    this.emit({
      type: "thinking",
      msg_id: msgId,
      text: "The user prompt is connected to a mock runtime, so this reasoning is synthetic.",
    });

    for (const chunk of RESPONSE_CHUNKS) {
      if (generation !== this.generation) {
        return;
      }
      this.emit({ type: "text_delta", msg_id: msgId, text: chunk });
      await Bun.sleep(35);
    }

    this.emit({
      type: "tool_request",
      msg_id: msgId,
      call_id: "mock-tool-1",
      tool: {
        name: "Edit",
        category: "edit",
        args: {
          file_path: "example.ts",
          old_string: "before",
          new_string: "after",
        },
        description: `Apply a mock edit after: ${prompt.slice(0, 60)}`,
      },
    });

    const approved = await new Promise<boolean>((resolve) => {
      this.pendingTool = resolve;
    });
    if (generation !== this.generation) {
      return;
    }

    if (!approved) {
      this.emit({
        type: "tool_cancelled",
        msg_id: msgId,
        call_id: "mock-tool-1",
        reason: "User denied the mock edit.",
      });
      this.emit({
        type: "text_delta",
        msg_id: msgId,
        text: "\n\nThe edit was denied, so no file was changed.",
      });
      this.finish(msgId);
      return;
    }

    this.emit({ type: "tool_running", msg_id: msgId, call_id: "mock-tool-1", tool_name: "Edit" });
    await Bun.sleep(70);
    this.emit({
      type: "tool_result",
      msg_id: msgId,
      call_id: "mock-tool-1",
      tool_name: "Edit",
      status: "success",
      output: "--- a/example.ts\n+++ b/example.ts\n@@ -1 +1 @@\n-before\n+after",
      output_type: "diff",
    });
    this.emit({
      type: "text_delta",
      msg_id: msgId,
      text: "\n\n```ts\nexport const status = \"mock edit approved\";\n```",
    });
    this.finish(msgId);
  }

  private stopResponse(): void {
    if (!this.activeMessageId) {
      return;
    }
    const msgId = this.activeMessageId;
    this.generation += 1;
    this.pendingTool?.(false);
    this.pendingTool = undefined;
    this.emit({
      type: "info",
      msg_id: msgId,
      message: "Response cancelled by user.",
    });
    this.finish(msgId);
  }

  private finish(msgId: string): void {
    this.activeMessageId = undefined;
    this.emit({
      type: "stream_end",
      msg_id: msgId,
      usage: {
        input_tokens: 128,
        output_tokens: 64,
      },
    });
  }

  private emit(event: ProtocolEvent): void {
    this.handlers?.onEvent(event);
  }
}
