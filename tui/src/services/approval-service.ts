import type { ApprovalView } from "../components/types";
import type { AppStore } from "../state/app-store";
import type { SessionService } from "./session-service";

export class ApprovalService {
  constructor(
    private readonly store: AppStore,
    private readonly session: SessionService,
  ) {}

  current(): ApprovalView | undefined {
    return this.store.getSnapshot().approvals[0];
  }

  approveOnce(): void {
    this.resolve("once");
  }

  approveAlways(): void {
    this.resolve("always");
  }

  deny(): void {
    const approval = this.current();
    if (!approval) {
      return;
    }
    this.store.resolveApproval(approval.callId);
    this.session.send({
      type: "tool_deny",
      call_id: approval.callId,
      reason: "User denied from bbrs TUI.",
    });
  }

  private resolve(scope: "once" | "always"): void {
    const approval = this.current();
    if (!approval) {
      return;
    }
    this.store.resolveApproval(approval.callId);
    this.session.send({
      type: "tool_approve",
      call_id: approval.callId,
      scope,
    });
  }
}
