import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";

import { isBbrsEvent, type BbrsCommand, type BbrsEvent } from "./protocol";

export interface BbrsClientHandlers {
  onEvent(event: BbrsEvent): void;
  onStderr(line: string): void;
  onExit(code: number | null, signal: NodeJS.Signals | null): void;
}

export interface BbrsClientOptions {
  binary: string;
  args: string[];
  cwd: string;
}

export interface BbrsSession {
  start(handlers: BbrsClientHandlers): void;
  send(command: BbrsCommand): void;
  close(): Promise<void>;
}

export class BbrsClient implements BbrsSession {
  private child?: ChildProcessWithoutNullStreams;
  private buffer = "";
  private handlers?: BbrsClientHandlers;

  constructor(private readonly options: BbrsClientOptions) {}

  start(handlers: BbrsClientHandlers): void {
    this.handlers = handlers;
    const args = this.options.args.includes("--json-stream")
      ? this.options.args
      : ["--json-stream", ...this.options.args];
    this.child = spawn(this.options.binary, args, {
      cwd: this.options.cwd,
      env: process.env,
      windowsHide: true,
      stdio: ["pipe", "pipe", "pipe"],
    });

    this.child.stdout.setEncoding("utf8");
    this.child.stdout.on("data", (chunk: string) => this.onChunk(chunk));

    let stderrBuffer = "";
    this.child.stderr.setEncoding("utf8");
    this.child.stderr.on("data", (chunk: string) => {
      stderrBuffer += chunk;
      const lines = stderrBuffer.split("\n");
      stderrBuffer = lines.pop() ?? "";
      for (const line of lines) {
        if (line.trim()) {
          handlers.onStderr(line.trim());
        }
      }
    });

    this.child.once("error", (error) => {
      handlers.onStderr(error.message);
      handlers.onExit(null, null);
    });
    this.child.once("close", (code, signal) => {
      if (stderrBuffer.trim()) {
        handlers.onStderr(stderrBuffer.trim());
      }
      this.flushBuffer();
      handlers.onExit(code, signal);
    });
  }

  send(command: BbrsCommand): void {
    if (!this.child?.stdin.writable) {
      throw new Error("bbrs session is not accepting commands");
    }
    this.child.stdin.write(`${JSON.stringify(command)}\n`);
  }

  async close(): Promise<void> {
    const child = this.child;
    if (!child || child.exitCode !== null) {
      return;
    }
    child.stdin.end();
    await new Promise<void>((resolve) => {
      const timer = setTimeout(() => {
        child.kill();
        resolve();
      }, 1_500);
      child.once("close", () => {
        clearTimeout(timer);
        resolve();
      });
    });
  }

  private onChunk(chunk: string): void {
    this.buffer += chunk;
    const lines = this.buffer.split("\n");
    this.buffer = lines.pop() ?? "";
    for (const line of lines) {
      this.decodeLine(line);
    }
  }

  private flushBuffer(): void {
    if (this.buffer.trim()) {
      this.decodeLine(this.buffer);
    }
    this.buffer = "";
  }

  private decodeLine(raw: string): void {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    if (!line.trim()) {
      return;
    }
    try {
      const value: unknown = JSON.parse(line);
      if (isBbrsEvent(value)) {
        this.handlers?.onEvent(value);
      } else {
        this.handlers?.onStderr(
          `Unknown protocol event: ${line.slice(0, 160)}`,
        );
      }
    } catch (error) {
      this.handlers?.onStderr(
        `Invalid protocol JSON: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
}

export class MockBbrsClient implements BbrsSession {
  private handlers?: BbrsClientHandlers;
  private generation = 0;
  private pendingTool?: (approved: boolean) => void;
  private activeMessageId?: string;

  start(handlers: BbrsClientHandlers): void {
    this.handlers = handlers;
    queueMicrotask(() => {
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
    });
  }

  send(command: BbrsCommand): void {
    switch (command.type) {
      case "message":
        void this.respond(command.msg_id, command.content);
        break;
      case "stop":
        this.stop();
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

  private async respond(msgId: string, prompt: string): Promise<void> {
    if (this.activeMessageId) {
      return;
    }
    const generation = ++this.generation;
    this.activeMessageId = msgId;
    this.emit({ type: "stream_start", msg_id: msgId });
    const chunks = [
      "I’ll inspect the workspace and bbrs session first.\n\n",
      "The Ink UI is rendering events from the bbrs JSON Stream adapter.\n\n",
      "Next I’ll request permission for a mock edit.",
    ];
    for (const text of chunks) {
      if (generation !== this.generation) return;
      this.emit({ type: "text_delta", msg_id: msgId, text });
      await sleep(40);
    }
    this.emit({
      type: "tool_request",
      msg_id: msgId,
      call_id: "mock-edit",
      tool: {
        name: "Edit",
        category: "edit",
        args: {
          file_path: "example.ts",
          old_string: "before",
          new_string: "after",
        },
        description: `Apply mock edit after: ${prompt.slice(0, 60)}`,
      },
    });
    const approved = await new Promise<boolean>((resolve) => {
      this.pendingTool = resolve;
    });
    if (generation !== this.generation) return;

    if (!approved) {
      this.emit({
        type: "tool_cancelled",
        msg_id: msgId,
        call_id: "mock-edit",
        reason: "user_rejected",
      });
      this.emit({
        type: "text_delta",
        msg_id: msgId,
        text: "\n\nThe edit was rejected.",
      });
    } else {
      this.emit({
        type: "tool_running",
        msg_id: msgId,
        call_id: "mock-edit",
        tool_name: "Edit",
      });
      await sleep(80);
      this.emit({
        type: "tool_result",
        msg_id: msgId,
        call_id: "mock-edit",
        tool_name: "Edit",
        status: "success",
        output:
          "--- a/example.ts\n+++ b/example.ts\n@@ -1 +1 @@\n-before\n+after",
        output_type: "diff",
      });
      this.emit({
        type: "text_delta",
        msg_id: msgId,
        text: '\n\n```ts\nexport const status = "mock approved";\n```',
      });
    }
    this.activeMessageId = undefined;
    this.emit({
      type: "stream_end",
      msg_id: msgId,
      usage: { input_tokens: 128, output_tokens: 64 },
    });
  }

  private stop(): void {
    if (!this.activeMessageId) return;
    const msgId = this.activeMessageId;
    this.activeMessageId = undefined;
    this.generation += 1;
    this.pendingTool?.(false);
    this.pendingTool = undefined;
    this.emit({ type: "stream_end", msg_id: msgId });
  }

  private emit(event: BbrsEvent): void {
    this.handlers?.onEvent(event);
  }
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
