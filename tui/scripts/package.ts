import { spawnSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDirectory = path.dirname(fileURLToPath(import.meta.url));
const tuiDirectory = path.resolve(scriptDirectory, "..");
const repositoryRoot = path.resolve(tuiDirectory, "..");
const isWindows = process.platform === "win32";
const options = parseOptions(process.argv.slice(2));
const target = options.target;
const targetUsesWindowsExecutables = target?.includes("windows") ?? isWindows;
const executableSuffix = targetUsesWindowsExecutables ? ".exe" : "";

if (!options.reuseCore) {
  run("cargo", ["build", "--release", "-p", "bbrs-cli"], repositoryRoot);
}

const workspaceVersion = readWorkspaceVersion();
const version = options.version ?? workspaceVersion;
const platform = target ?? `${process.platform}-${process.arch}`;
const archiveExtension = isWindows ? "zip" : "tar.gz";
const archiveName = `buckyball-v${version}-${platform}.${archiveExtension}`;
const outputDirectory = path.join(repositoryRoot, "dist");
const archivePath = path.join(outputDirectory, archiveName);
mkdirSync(outputDirectory, { recursive: true });
const stagingDirectory = mkdtempSync(path.join(outputDirectory, ".package-"));

try {
  const launcherName = `buckyball${executableSuffix}`;
  const coreName = `buckyball-core${executableSuffix}`;
  const launcherPath = path.join(stagingDirectory, launcherName);
  const bunRuntime = path.join(
    stagingDirectory,
    `bun-runtime${executableSuffix}`,
  );

  // Bun 1.4 cannot self-copy from installations under non-ASCII Windows paths.
  // Running the same compiler from an ASCII workspace path avoids that failure.
  copyFileSync(process.execPath, bunRuntime);
  const bunTarget = target ? resolveBunTarget(target) : undefined;
  const bunArguments = [
    "build",
    "src/index.ts",
    "--compile",
    "--outfile",
    launcherPath,
    "--no-compile-autoload-dotenv",
    "--no-compile-autoload-bunfig",
    "--no-compile-autoload-tsconfig",
    "--no-compile-autoload-package-json",
  ];
  if (bunTarget) {
    bunArguments.push("--target", bunTarget);
  }
  run(bunRuntime, bunArguments, tuiDirectory);
  rmSync(bunRuntime, { force: true });

  const targetDirectory = process.env.CARGO_TARGET_DIR
    ? path.resolve(repositoryRoot, process.env.CARGO_TARGET_DIR)
    : path.join(repositoryRoot, "target");
  const builtCore = path.join(
    targetDirectory,
    target ?? "",
    "release",
    `bbrs${executableSuffix}`,
  );
  const stagedCore = path.join(stagingDirectory, coreName);
  copyFileSync(builtCore, stagedCore);
  if (!isWindows) {
    chmodSync(stagedCore, 0o755);
  }

  copyFileSync(
    path.join(repositoryRoot, "LICENSE"),
    path.join(stagingDirectory, "LICENSE"),
  );
  for (const installer of ["install.ps1", "install.sh"]) {
    copyFileSync(
      path.join(tuiDirectory, "packaging", installer),
      path.join(stagingDirectory, installer),
    );
  }
  if (!isWindows) {
    chmodSync(path.join(stagingDirectory, "install.sh"), 0o755);
  }
  writeFileSync(
    path.join(stagingDirectory, "README.txt"),
    [
      `Buckyball ${version}`,
      "",
      "Windows installation:",
      "  powershell -ExecutionPolicy Bypass -File .\\install.ps1",
      "",
      "Linux and macOS installation:",
      "  ./install.sh",
      "",
      "After installation, open a new terminal and run:",
      "  buckyball",
      "",
      "buckyball-core is the internal engine and is started automatically.",
      "",
    ].join("\n"),
  );

  rmSync(archivePath, { force: true });
  createArchive(stagingDirectory, archivePath, [
    launcherName,
    coreName,
    "install.ps1",
    "install.sh",
    "LICENSE",
    "README.txt",
  ]);
  removeSupersededArchives(
    outputDirectory,
    platform,
    archiveExtension,
    archiveName,
  );
  process.stdout.write(`${archivePath}\n`);
} finally {
  rmSync(stagingDirectory, { recursive: true, force: true });
}

function readWorkspaceVersion(): string {
  const manifest = readFileSync(
    path.join(repositoryRoot, "Cargo.toml"),
    "utf8",
  );
  const workspaceSection = manifest.match(
    /\[workspace\.package\]([\s\S]*?)(?:\n\[|$)/,
  )?.[1];
  const coreVersion = workspaceSection?.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  if (!coreVersion) {
    throw new Error("Could not read the workspace version from Cargo.toml");
  }

  const tuiManifest = JSON.parse(
    readFileSync(path.join(tuiDirectory, "package.json"), "utf8"),
  ) as { version?: string };
  if (tuiManifest.version !== coreVersion) {
    throw new Error(
      `UI version ${String(tuiManifest.version)} does not match core version ${coreVersion}`,
    );
  }

  return coreVersion;
}

function removeSupersededArchives(
  outputDirectory: string,
  platform: string,
  extension: string,
  currentArchive: string,
): void {
  const suffix = `-${platform}.${extension}`;
  const prefix = "buckyball-v";

  for (const entry of readdirSync(outputDirectory, { withFileTypes: true })) {
    if (
      entry.isFile() &&
      entry.name !== currentArchive &&
      entry.name.startsWith(prefix) &&
      entry.name.endsWith(suffix)
    ) {
      rmSync(path.join(outputDirectory, entry.name), { force: true });
    }
  }
}

function parseOptions(args: string[]): {
  reuseCore: boolean;
  target?: string;
  version?: string;
} {
  const parsed: { reuseCore: boolean; target?: string; version?: string } = {
    reuseCore: false,
  };

  for (let index = 0; index < args.length; index += 1) {
    const argument = args[index];
    if (argument === "--reuse-core") {
      parsed.reuseCore = true;
      continue;
    }
    if (argument === "--target" || argument === "--version") {
      const value = args[index + 1];
      if (!value) {
        throw new Error(`${argument} requires a value`);
      }
      if (argument === "--target") {
        parsed.target = value;
      } else {
        parsed.version = value;
      }
      index += 1;
      continue;
    }
    throw new Error(`Unknown package option: ${argument}`);
  }

  return parsed;
}

function resolveBunTarget(rustTarget: string): string {
  const targets: Record<string, string> = {
    "x86_64-unknown-linux-gnu": "bun-linux-x64",
    "aarch64-unknown-linux-gnu": "bun-linux-arm64",
    "x86_64-apple-darwin": "bun-darwin-x64",
    "aarch64-apple-darwin": "bun-darwin-arm64",
    "x86_64-pc-windows-msvc": "bun-windows-x64",
    "aarch64-pc-windows-msvc": "bun-windows-arm64",
  };
  const bunTarget = targets[rustTarget];
  if (!bunTarget) {
    throw new Error(`Unsupported release target: ${rustTarget}`);
  }
  return bunTarget;
}

function createArchive(
  directory: string,
  destination: string,
  files: string[],
): void {
  if (isWindows) {
    const escapedDirectory = directory.replaceAll("'", "''");
    const escapedDestination = destination.replaceAll("'", "''");
    run(
      "powershell.exe",
      [
        "-NoLogo",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        `$ErrorActionPreference = 'Stop'; Compress-Archive -Path '${escapedDirectory}\\*' -DestinationPath '${escapedDestination}' -Force`,
      ],
      repositoryRoot,
    );
    return;
  }

  run("tar", ["-czf", destination, "-C", directory, ...files], repositoryRoot);
}

function run(command: string, args: string[], cwd: string): void {
  const result = spawnSync(command, args, { cwd, stdio: "inherit" });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`${command} exited with status ${String(result.status)}`);
  }
}
