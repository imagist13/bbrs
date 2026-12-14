import { copyFileSync, mkdirSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";

const projectRoot = resolve(import.meta.dir, "..");
const outputExtension = process.platform === "win32" ? ".exe" : "";
const outputPath = join(projectRoot, "dist", `bbrs-tui${outputExtension}`);
const target = bunTarget();

mkdirSync(join(projectRoot, "dist"), { recursive: true });

const executablePath = process.execPath;
const asciiSafePath = /^[\x20-\x7e]+$/.test(executablePath)
  ? executablePath
  : join(asciiTempDirectory(), `bbrs-bun-build-${Bun.version}${outputExtension}`);

let temporaryBun: string | undefined;
if (asciiSafePath !== executablePath) {
  copyFileSync(executablePath, asciiSafePath);
  temporaryBun = asciiSafePath;
}

try {
  const result = spawnSync(
    asciiSafePath,
    [
      "build",
      "src/main.tsx",
      "--compile",
      `--target=${target}`,
      "--outfile",
      outputPath,
    ],
    {
      cwd: projectRoot,
      stdio: "inherit",
    },
  );
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
} finally {
  if (temporaryBun) {
    rmSync(temporaryBun, { force: true });
  }
}

function bunTarget(): string {
  const os = process.platform === "win32" ? "windows" : process.platform;
  return `bun-${os}-${process.arch}`;
}

function asciiTempDirectory(): string {
  return process.platform === "win32" ? "C:\\Windows\\Temp" : "/tmp";
}
