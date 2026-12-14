import { existsSync } from "node:fs";
import path from "node:path";

export interface ResolveBbrsBinaryOptions {
  explicit?: string;
  environment?: NodeJS.ProcessEnv;
  execPath?: string;
  platform?: NodeJS.Platform;
  exists?: (candidate: string) => boolean;
}

/**
 * Resolve the engine used by the terminal UI.
 *
 * A compiled UI is distributed as `buckyball` beside an internal
 * `buckyball-core` executable. Development runners fall back to `bbrs` on
 * PATH.
 */
export function resolveBbrsBinary(
  options: ResolveBbrsBinaryOptions = {},
): string {
  const configured = options.explicit ?? options.environment?.BBRS_BIN;
  if (configured) {
    return configured;
  }

  const executable = options.execPath ?? process.execPath;
  const executableName = path.basename(executable).toLowerCase();
  const isDevelopmentRuntime =
    /^node(?:js)?(?:\.exe)?$/.test(executableName) ||
    /^bun(?:\.exe)?$/.test(executableName);

  if (isDevelopmentRuntime) {
    return "bbrs";
  }

  const platform = options.platform ?? process.platform;
  const coreName =
    platform === "win32" ? "buckyball-core.exe" : "buckyball-core";
  const candidate = path.join(path.dirname(executable), coreName);
  const exists = options.exists ?? existsSync;

  if (!exists(candidate)) {
    throw new Error(
      `Cannot find the bundled bbrs engine at ${candidate}. Reinstall Buckyball.`,
    );
  }

  return candidate;
}
