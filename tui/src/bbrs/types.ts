export interface BbrsViewInfo {
  connection: "starting" | "ready" | "failed" | "closed";
  runtimeLabel: string;
  sessionId?: string;
  version?: string;
  mode: string;
  cwd: string;
}
