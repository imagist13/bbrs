import { describe, expect, it } from "vitest";

import { PROVIDER_PRESETS } from "../../src/providers/presets";

describe("provider presets", () => {
  it("provides the three supported first-run choices", () => {
    expect(PROVIDER_PRESETS.map((preset) => preset.id)).toEqual([
      "deepseek",
      "openai",
      "anthropic",
    ]);
  });

  it("keeps DeepSeek OpenAI-compatible while Anthropic uses its native protocol", () => {
    const deepseek = PROVIDER_PRESETS.find((preset) => preset.id === "deepseek");
    const anthropic = PROVIDER_PRESETS.find((preset) => preset.id === "anthropic");
    expect(deepseek?.protocol).toBe("openai");
    expect(deepseek?.baseUrl).toBe("https://api.deepseek.com/v1");
    expect(anthropic?.protocol).toBe("anthropic");
  });
});
