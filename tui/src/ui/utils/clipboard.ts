import { spawn } from "child_process";

export interface ClipboardDeps {
  platform?: NodeJS.Platform;
  /** Whether stdout can carry an OSC 52 sequence. */
  isTTY?: boolean;
  writeStdout?: (data: string) => void;
  runCommand?: (
    command: string,
    args: string[],
    input: string,
  ) => Promise<boolean>;
}

/** OSC 52 clipboard sequence supported by most modern terminals. */
export function osc52Sequence(text: string): string {
  const encoded = Buffer.from(text, "utf8").toString("base64");
  return `\x1b]52;c;${encoded}\x07`;
}

function runClipboardCommand(
  command: string,
  args: string[],
  input: string,
): Promise<boolean> {
  return new Promise((resolve) => {
    try {
      const child = spawn(command, args, {
        stdio: ["pipe", "ignore", "ignore"],
      });
      let settled = false;
      const finish = (ok: boolean) => {
        if (settled) {
          return;
        }
        settled = true;
        resolve(ok);
      };
      child.on("error", () => finish(false));
      child.on("close", (code) => finish(code === 0));
      child.stdin.on("error", () => finish(false));
      child.stdin.end(input, "utf8");
    } catch {
      resolve(false);
    }
  });
}

async function copyWithPlatformCommand(
  text: string,
  platform: NodeJS.Platform,
  runCommand: ClipboardDeps["runCommand"],
): Promise<boolean> {
  const run = runCommand ?? runClipboardCommand;
  if (platform === "win32") {
    return run("clip", [], text);
  }
  if (platform === "darwin") {
    return run("pbcopy", [], text);
  }
  const candidates: Array<[string, string[]]> = [
    ["wl-copy", []],
    ["xclip", ["-selection", "clipboard"]],
    ["xsel", ["--clipboard", "--input"]],
  ];
  for (const [command, args] of candidates) {
    if (await run(command, args, text)) {
      return true;
    }
  }
  return false;
}

/**
 * Copy text to the terminal clipboard. Writes an OSC 52 escape sequence when
 * attached to a TTY and also tries the platform clipboard tool so local
 * terminals without OSC 52 support still work.
 */
export async function copyToClipboard(
  text: string,
  deps: ClipboardDeps = {},
): Promise<boolean> {
  const isTTY = deps.isTTY ?? process.stdout.isTTY === true;
  const writeStdout =
    deps.writeStdout ?? ((data: string) => process.stdout.write(data));
  let osc52Written = false;
  if (isTTY) {
    try {
      writeStdout(osc52Sequence(text));
      osc52Written = true;
    } catch {
      osc52Written = false;
    }
  }
  const commandCopied = await copyWithPlatformCommand(
    text,
    deps.platform ?? process.platform,
    deps.runCommand,
  );
  return osc52Written || commandCopied;
}
