import type { ProtocolCommand, ProtocolEvent } from "../protocol/generated";

export interface RuntimeExit {
  code: number | null;
  signal: NodeJS.Signals | null;
}

export interface RuntimeHandlers {
  onEvent(event: ProtocolEvent): void;
  onDiagnostic(message: string): void;
  onExit(exit: RuntimeExit): void;
}

export interface SessionRuntime {
  readonly label: string;
  start(handlers: RuntimeHandlers): Promise<void>;
  send(command: ProtocolCommand): void;
  close(): Promise<void>;
}

export type RuntimeFactory = () => SessionRuntime;
