import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import type { ProviderLaunchConfig } from "../ui/onboarding/ProviderSetup";

interface PreferencesFile {
  version: 1;
  lastProfile?: string;
  profiles: Record<string, ProviderLaunchConfig>;
}

const EMPTY_PREFERENCES: PreferencesFile = {
  version: 1,
  profiles: {},
};

export function preferencesPath(): string {
  if (process.platform === "win32") {
    return path.join(
      process.env.APPDATA ?? path.join(os.homedir(), "AppData", "Roaming"),
      "bbrs",
      "tui.json",
    );
  }
  if (process.platform === "darwin") {
    return path.join(
      os.homedir(),
      "Library",
      "Application Support",
      "bbrs",
      "tui.json",
    );
  }
  return path.join(
    process.env.XDG_CONFIG_HOME ?? path.join(os.homedir(), ".config"),
    "bbrs",
    "tui.json",
  );
}

export function loadPreferences(): PreferencesFile {
  try {
    const parsed = JSON.parse(
      fs.readFileSync(preferencesPath(), "utf8"),
    ) as Partial<PreferencesFile>;
    if (
      parsed.version !== 1 ||
      typeof parsed.profiles !== "object" ||
      parsed.profiles === null
    ) {
      return { ...EMPTY_PREFERENCES, profiles: {} };
    }
    return {
      version: 1,
      lastProfile:
        typeof parsed.lastProfile === "string" ? parsed.lastProfile : undefined,
      profiles: parsed.profiles,
    };
  } catch {
    return { ...EMPTY_PREFERENCES, profiles: {} };
  }
}

export function saveProviderPreference(config: ProviderLaunchConfig): void {
  const preferences = loadPreferences();
  preferences.lastProfile = config.profile;
  preferences.profiles[config.profile] = config;

  const target = preferencesPath();
  fs.mkdirSync(path.dirname(target), { recursive: true });
  const temporary = `${target}.tmp`;
  fs.writeFileSync(
    temporary,
    `${JSON.stringify(preferences, null, 2)}\n`,
    "utf8",
  );
  fs.renameSync(temporary, target);
}

export function lastProviderConfig(): ProviderLaunchConfig | undefined {
  const preferences = loadPreferences();
  if (!preferences.lastProfile) {
    return undefined;
  }
  return preferences.profiles[preferences.lastProfile];
}
