import type { TuiSnapshot } from "../components/types";

export function sessionLabel(snapshot: TuiSnapshot): string {
  if (snapshot.sessionId) {
    return snapshot.sessionId;
  }
  return snapshot.connection === "starting" ? "starting…" : snapshot.runtimeLabel;
}
