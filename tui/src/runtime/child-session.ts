import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";

import { encodeCommand } from "../protocol/client";
import type { ProtocolCommand } from "../protocol/generated";
import { NdjsonDecoder } from "../protocol/ndjson";
import { terminateProcessTree, waitForExit } from "./process-tree";
import type { RuntimeHandlers, SessionRuntime } from "./types";

const CLOSE_TIMEOUT_MS = 2_000;

export interface ChildSessionOptions {
  binary: string;
  args: string[];
  cwd?: string;
}

export class ChildSessionRuntime implements SessionRuntime {
  readonly label: string;
  private readonly options: ChildSessionOptions;
  private child?: ChildProcessWithoutNullStreams;
  private handlers?: RuntimeHandlers;
  private closing = false;
  private exitReported = false;

  constructor(options: ChildSessionOptions) {
    this.options = options;
    this.label = "local";
  }

  async start(handlers: RuntimeHandlers): Promise<void> {
    this.handlers = handlers;
    const args = this.options.args.includes("--json-stream")
      ? this.options.args
      : ["--json-stream", ...this.options.args];

    try {
      this.child = spawn(this.options.binary, args, {
        cwd: this.options.cwd,
        env: process.env,
        stdio: ["pipe", "pipe", "pipe"],
        windowsHide: true,
        detached: process.platform !== "win32",
      });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      throw new Error(`failed to spawn ${this.options.binary}: ${message}`);
    }

    this.attachProtocol(this.child);
    this.attachStderr(this.child);
    this.attachExit(this.child);
  }

  send(command: ProtocolCommand): void {
    if (!this.child || !this.child.stdin.writable) {
      throw new Error("bbrs session is not accepting commands");
    }
    this.child.stdin.write(encodeCommand(command));
  }

  async close(): Promise<void> {
    const child = this.child;
    if (!child) {
      return;
    }

    this.closing = true;
    child.stdin.end();
    if (!(await waitForExit(child, CLOSE_TIMEOUT_MS))) {
      await terminateProcessTree(child);
    }
  }

  private attachProtocol(child: ChildProcessWithoutNullStreams): void {
    const decoder = new NdjsonDecoder();
    child.stdout.setEncoding("utf8");
    child.stdout.on("data", (chunk: string) => {
      for (const item of decoder.feed(chunk)) {
        if (item.ok) {
          this.handlers?.onEvent(item.event);
        } else {
          this.handlers?.onDiagnostic(`protocol line ${item.line}: ${item.error}`);
        }
      }
    });
    child.once("close", () => {
      for (const item of decoder.finish()) {
        if (item.ok) {
          this.handlers?.onEvent(item.event);
        } else {
          this.handlers?.onDiagnostic(`protocol line ${item.line}: ${item.error}`);
        }
      }
    });
  }

  private attachStderr(child: ChildProcessWithoutNullStreams): void {
    let pending = "";
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (chunk: string) => {
      pending += chunk;
      const lines = pending.split("\n");
      pending = lines.pop() ?? "";
      for (const line of lines) {
        if (line.trim().length > 0) {
          this.handlers?.onDiagnostic(`[stderr] ${line}`);
        }
      }
    });
  }

  private attachExit(child: ChildProcessWithoutNullStreams): void {
    child.once("error", (error) => {
      if (this.exitReported) {
        return;
      }
      this.exitReported = true;
      this.handlers?.onDiagnostic(`process error: ${error.message}`);
      this.handlers?.onExit({ code: null, signal: null });
    });
    child.once("close", (code, signal) => {
      if (this.exitReported) {
        return;
      }
      this.exitReported = true;
      this.handlers?.onExit({ code, signal });
    });
  }
}
