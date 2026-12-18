import { Text } from "ink";
import { render } from "ink-testing-library";
import { useEffect, useState } from "react";
import { describe, expect, it, vi } from "vitest";

import { useAppState } from "../../src/ui/hooks/useAppState";

function Harness() {
  const { state } = useAppState();
  const [renderCount, setRenderCount] = useState(0);

  useEffect(() => {
    if (renderCount < 2) {
      setRenderCount((count) => count + 1);
    }
  }, [renderCount]);

  return (
    <Text>{`render=${renderCount};generating=${String(state.isLLMGenerating)}`}</Text>
  );
}

describe("useAppState", () => {
  it("keeps hook order stable across rerenders", async () => {
    const app = render(<Harness />);

    await vi.waitFor(() => {
      expect(app.lastFrame()).toContain("render=2;generating=false");
    });

    app.unmount();
  });
});
