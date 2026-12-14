import type { TuiSnapshot } from "../components/types";
import type { ProtocolEvent } from "../protocol/generated";
import { SessionStore } from "./session-store";

type Listener = () => void;

export class AppStore {
  private readonly session: SessionStore;
  private readonly listeners = new Set<Listener>();
  private notifyTimer?: ReturnType<typeof setTimeout>;
  private disposed = false;

  constructor(runtimeLabel: string) {
    this.session = new SessionStore(runtimeLabel);
  }

  subscribe = (listener: Listener): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): TuiSnapshot => this.session.snapshot();

  addUserPrompt(text: string): void {
    this.session.addUserPrompt(text);
    this.scheduleNotify();
  }

  apply(event: ProtocolEvent): void {
    this.session.apply(event);
    this.scheduleNotify();
  }

  resolveApproval(callId: string): void {
    this.session.resolveApproval(callId);
    this.scheduleNotify();
  }

  setStopping(): void {
    this.session.setStopping();
    this.scheduleNotify();
  }

  setRuntimeError(message: string): void {
    this.session.setRuntimeError(message);
    this.scheduleNotify();
  }

  setExited(code: number | null, signal: string | null): void {
    this.session.setExited(code, signal);
    this.scheduleNotify();
  }

  addDiagnostic(message: string): void {
    this.session.addDiagnostic(message);
    this.scheduleNotify();
  }

  dispose(): void {
    this.disposed = true;
    if (this.notifyTimer) {
      clearTimeout(this.notifyTimer);
      this.notifyTimer = undefined;
    }
    this.listeners.clear();
  }

  private scheduleNotify(): void {
    if (this.disposed || this.notifyTimer) {
      return;
    }
    this.notifyTimer = setTimeout(() => {
      this.notifyTimer = undefined;
      for (const listener of this.listeners) {
        listener();
      }
    }, 16);
  }
}
