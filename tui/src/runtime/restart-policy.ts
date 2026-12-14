import type { RuntimeExit } from "./types";

export interface RestartContext {
  exit: RuntimeExit;
  attempt: number;
  hadReadyEvent: boolean;
  closing: boolean;
}

export type RestartPolicy = (context: RestartContext) => boolean;

export const noAutomaticRestart: RestartPolicy = () => false;

export function restartOnceBeforeReady(context: RestartContext): boolean {
  return !context.closing && !context.hadReadyEvent && context.attempt < 1;
}
