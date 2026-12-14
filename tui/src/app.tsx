import { useApp, useInput } from "ink";
import { useRef, useState, useSyncExternalStore } from "react";

import { Layout } from "./components";
import type { ApprovalService } from "./services/approval-service";
import type { ClipboardService } from "./services/clipboard-service";
import type { SessionService } from "./services/session-service";
import type { AppStore } from "./state/app-store";
import { phaseIsBusy } from "./state/session-store";

export interface TuiAppProps {
  cwd: string;
  store: AppStore;
  session: SessionService;
  approval: ApprovalService;
  clipboard: ClipboardService;
}

export function TuiApp({ cwd, store, session, approval, clipboard }: TuiAppProps) {
  const { exit } = useApp();
  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot, store.getSnapshot);
  const [showHelp, setShowHelp] = useState(false);
  const [exitHint, setExitHint] = useState<string>();
  const lastExitPress = useRef(0);

  const requestExit = async () => {
    await session.close();
    exit();
  };

  useInput((input, key) => {
    const currentApproval = approval.current();
    if (currentApproval) {
      return;
    }

    if (key.ctrl && (input === "a" || input === "A")) {
      setShowHelp((open) => !open);
      return;
    }

    if (key.ctrl && key.shift && (input === "c" || input === "C")) {
      const assistant = [...snapshot.cells].reverse().find((cell) => cell.kind === "assistant");
      if (assistant?.kind === "assistant") {
        const copied = clipboard.copy(assistant.markdown);
        store.addDiagnostic(copied ? "Copied latest assistant response." : "Clipboard transfer was unavailable.");
      }
      return;
    }

    if (key.ctrl && (input === "q" || input === "Q")) {
      void requestExit();
      return;
    }

    if (key.ctrl && (input === "c" || input === "C")) {
      const now = Date.now();
      if (now - lastExitPress.current < 1_000) {
        void requestExit();
        return;
      }
      lastExitPress.current = now;
      setExitHint("press ctrl+c again to exit");
      setTimeout(() => setExitHint(undefined), 1_000);
      return;
    }

    if (key.escape) {
      if (showHelp) {
        setShowHelp(false);
        return;
      }
      if (phaseIsBusy(snapshot.phase)) {
        session.cancelCurrentTurn();
      }
    }
  });

  return (
    <Layout
      snapshot={snapshot}
      cwd={cwd}
      helpMode={showHelp}
      exitHint={exitHint}
      isAgentExecuting={phaseIsBusy(snapshot.phase) && snapshot.phase !== "awaiting-approval"}
      onSubmit={(text) => session.submit(text)}
      onApproveOnce={() => approval.approveOnce()}
      onApproveAlways={() => approval.approveAlways()}
      onDeny={() => approval.deny()}
    />
  );
}
