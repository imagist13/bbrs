import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { afterEach, describe, expect, it } from "vitest";

import { lastProviderConfig, preferencesPath, saveProviderPreference } from "../../src/providers/preferences";

const originalAppData = process.env.APPDATA;
const originalXdg = process.env.XDG_CONFIG_HOME;

afterEach(() => {
  if (originalAppData === undefined) delete process.env.APPDATA;
  else process.env.APPDATA = originalAppData;
  if (originalXdg === undefined) delete process.env.XDG_CONFIG_HOME;
  else process.env.XDG_CONFIG_HOME = originalXdg;
});

describe("TUI provider preferences", () => {
  it("persists only non-secret provider settings and restores the last profile", () => {
    const temp = fs.mkdtempSync(path.join(os.tmpdir(), "bbrs-tui-prefs-"));
    if (process.platform === "win32") {
      process.env.APPDATA = temp;
    } else {
      process.env.XDG_CONFIG_HOME = temp;
    }

    saveProviderPreference({
      profile: "deepseek",
      provider: "openai",
      model: "deepseek-chat",
      baseUrl: "https://api.deepseek.com/v1",
    });

    expect(lastProviderConfig()).toEqual({
      profile: "deepseek",
      provider: "openai",
      model: "deepseek-chat",
      baseUrl: "https://api.deepseek.com/v1",
    });
    expect(fs.readFileSync(preferencesPath(), "utf8")).not.toContain("api-key");
  });
});
