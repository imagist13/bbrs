import { render } from "ink-testing-library";
import { describe, expect, it } from "vitest";

import { HelpBar } from "./HelpBar";

describe("HelpBar", () => {
  it("shows how to leave native text-selection mode", () => {
    const { lastFrame } = render(<HelpBar nativeTextSelection />);

    expect(lastFrame()).toContain("selection mode: drag text");
    expect(lastFrame()).toContain("ctrl+t resume mouse");
  });

  it("keeps the normal shortcut hint when mouse capture is active", () => {
    const { lastFrame } = render(<HelpBar />);

    expect(lastFrame()).toContain("? for shortcuts");
    expect(lastFrame()).toContain("ctrl+t select");
    expect(lastFrame()).not.toContain("selection mode");
  });

  it("shows live estimated output tokens during a stream", () => {
    const { lastFrame } = render(
      <HelpBar
        tokenUsage={{
          inputTokens: 1_000,
          outputTokens: 200,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
          totalTokens: 1_200,
          turns: 1,
        }}
        liveOutputTokens={50}
      />,
    );

    expect(lastFrame()).toContain("tokens ~1.3K");
    expect(lastFrame()).toContain("in 1K");
    expect(lastFrame()).toContain("out ~250");
  });

  it("shows live token estimates before the first completed turn", () => {
    const { lastFrame } = render(
      <HelpBar
        tokenUsage={{
          inputTokens: 0,
          outputTokens: 0,
          cacheReadTokens: 0,
          cacheWriteTokens: 0,
          totalTokens: 0,
          turns: 0,
        }}
        liveOutputTokens={120}
      />,
    );

    expect(lastFrame()).toContain("tokens ~120");
    expect(lastFrame()).toContain("out ~120");
  });
});
