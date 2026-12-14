import { render } from "ink";

import { TuiApp } from "./app";
import { ChildSessionRuntime } from "./runtime/child-session";
import { MockSessionRuntime } from "./runtime/mock-session";
import { SessionSupervisor } from "./runtime/supervisor";
import type { RuntimeFactory } from "./runtime/types";
import { ApprovalService } from "./services/approval-service";
import { ClipboardService } from "./services/clipboard-service";
import { SessionService } from "./services/session-service";
import { AppStore } from "./state/app-store";

async function main(): Promise<void> {
  const args = Bun.argv.slice(2);
  const useMock = args.includes("--mock");
  const bbrsArgs = args.filter((arg) => arg !== "--mock");
  const bbrsBinary = process.env.BBRS_BIN ?? "bbrs";
  const runtimeLabel = useMock ? "mock" : "local";

  const store = new AppStore(runtimeLabel);
  const runtimeFactory: RuntimeFactory = () =>
    useMock
      ? new MockSessionRuntime()
      : new ChildSessionRuntime({
          binary: bbrsBinary,
          args: bbrsArgs,
          cwd: process.cwd(),
        });
  const supervisor = new SessionSupervisor(runtimeFactory, {
    onEvent: (event) => store.apply(event),
    onDiagnostic: (message) => store.addDiagnostic(message),
    onExit: ({ code, signal }) => {
      const snapshot = store.getSnapshot();
      if (snapshot.connection !== "ready") {
        const detail =
          snapshot.diagnostics
            .slice(-4)
            .map((line) => line.replace(/^\[stderr\]\s*/, ""))
            .join("\n")
            .trim() || `bbrs exited before ready (code=${String(code)}, signal=${String(signal)})`;
        store.setRuntimeError(detail);
        return;
      }
      store.setExited(code, signal);
    },
  });
  const session = new SessionService(store, supervisor);
  const approval = new ApprovalService(store, session);

  const clipboard = new ClipboardService();
  const instance = render(
    <TuiApp
      cwd={process.cwd()}
      store={store}
      session={session}
      approval={approval}
      clipboard={clipboard}
    />,
    {
      exitOnCtrlC: false,
      patchConsole: true,
      maxFps: 30,
      incrementalRendering: true,
    },
  );

  await session.start();

  try {
    await instance.waitUntilExit();
  } finally {
    await session.close();
    instance.unmount();
    store.dispose();
  }
}

main().catch((error: unknown) => {
  const message = error instanceof Error ? error.stack ?? error.message : String(error);
  console.error(message);
  process.exitCode = 1;
});
