import {
  noAutomaticRestart,
  type RestartPolicy,
} from "./restart-policy";
import type {
  RuntimeFactory,
  RuntimeHandlers,
  SessionRuntime,
} from "./types";

export class SessionSupervisor {
  private readonly factory: RuntimeFactory;
  private readonly handlers: RuntimeHandlers;
  private readonly restartPolicy: RestartPolicy;
  private runtime?: SessionRuntime;
  private closing = false;
  private restartAttempt = 0;
  private hadReadyEvent = false;

  constructor(
    factory: RuntimeFactory,
    handlers: RuntimeHandlers,
    restartPolicy: RestartPolicy = noAutomaticRestart,
  ) {
    this.factory = factory;
    this.handlers = handlers;
    this.restartPolicy = restartPolicy;
  }

  get label(): string {
    return this.runtime?.label ?? "bbrs";
  }

  async start(): Promise<void> {
    this.closing = false;
    this.runtime = this.factory();
    await this.runtime.start({
      onEvent: (event) => {
        if (event.type === "ready") {
          this.hadReadyEvent = true;
        }
        this.handlers.onEvent(event);
      },
      onDiagnostic: this.handlers.onDiagnostic,
      onExit: (exit) => {
        this.handlers.onExit(exit);
        const shouldRestart = this.restartPolicy({
          exit,
          attempt: this.restartAttempt,
          hadReadyEvent: this.hadReadyEvent,
          closing: this.closing,
        });
        if (shouldRestart) {
          this.restartAttempt += 1;
          void this.start();
        }
      },
    });
  }

  send(command: Parameters<SessionRuntime["send"]>[0]): void {
    if (!this.runtime) {
      throw new Error("session runtime has not started");
    }
    this.runtime.send(command);
  }

  async close(): Promise<void> {
    this.closing = true;
    await this.runtime?.close();
  }
}
