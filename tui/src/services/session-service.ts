import type { AppStore } from "../state/app-store";
import { phaseIsBusy } from "../state/session-store";
import type { ProtocolCommand } from "../protocol/generated";
import type { SessionSupervisor } from "../runtime/supervisor";

export class SessionService {
  private messageSequence = 0;

  constructor(
    private readonly store: AppStore,
    private readonly supervisor: SessionSupervisor,
  ) {}

  async start(): Promise<void> {
    try {
      await this.supervisor.start();
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.store.setRuntimeError(`Failed to start ${this.supervisor.label}: ${message}`);
    }
  }

  submit(text: string): void {
    const trimmed = text.trim();
    if (!trimmed) {
      return;
    }
    const snapshot = this.store.getSnapshot();
    if (snapshot.connection !== "ready") {
      this.store.addDiagnostic("Session is not ready; prompt was not sent.");
      return;
    }
    if (phaseIsBusy(snapshot.phase)) {
      this.store.addDiagnostic("A response is already active; wait or cancel it before sending another prompt.");
      return;
    }

    const msgId = this.newMessageId();
    this.store.addUserPrompt(trimmed);
    this.send({
      type: "message",
      msg_id: msgId,
      content: trimmed,
    });
  }

  cancelCurrentTurn(): void {
    if (!phaseIsBusy(this.store.getSnapshot().phase)) {
      return;
    }
    this.store.setStopping();
    this.send({ type: "stop" });
  }

  send(command: ProtocolCommand): void {
    try {
      this.supervisor.send(command);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      this.store.setRuntimeError(message);
    }
  }

  async close(): Promise<void> {
    await this.supervisor.close();
  }

  private newMessageId(): string {
    this.messageSequence += 1;
    return `msg-${Date.now()}-${this.messageSequence}`;
  }
}
