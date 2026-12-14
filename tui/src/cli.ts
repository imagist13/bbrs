import path from "node:path";
import { fileURLToPath } from "node:url";
import fs from "node:fs";

import { Command } from "commander";
import React from "react";
import { render } from "ink";

import { App } from "./ui/App";

type GlobalOptions = {
  approvalMode?: "autoEdit" | "yolo" | "default";
  workDir?: string;
  bbrsBin?: string;
  mock?: boolean;
};

export async function runCli(argv: string[] = process.argv): Promise<void> {
  const program = new Command();
  const version = readPackageVersion();

  program
    .name("bbrs-tui")
    .description("Ink terminal UI for the bbrs coding agent")
    .version(version, "-V, --version", "output the version number")
    .helpOption("-h, --help", "display help for command")
    .option("-w, --work-dir <path>", "working directory for the agent")
    .option(
      "-a, --approval-mode <mode>",
      "approval mode: default, autoEdit, or yolo",
      (value: string) => {
        if (!["default", "autoEdit", "yolo"].includes(value)) {
          throw new Error(`Invalid approval mode: ${value}`);
        }
        return value as GlobalOptions["approvalMode"];
      },
    )
    .option("--bbrs-bin <path>", "path to the bbrs executable", process.env.BBRS_BIN ?? "bbrs")
    .option("--mock", "use the built-in mock protocol runtime")
    .allowUnknownOption(true)
    .allowExcessArguments(true)
    .action(async () => {
      const options = program.opts<GlobalOptions>();
      const cwd = path.resolve(options.workDir ?? process.cwd());
      const element = React.createElement(App, {
        cwd,
        approvalMode: options.approvalMode,
        bbrsBinary: options.bbrsBin,
        bbrsArgs: program.args,
        mock: options.mock,
      });
      const instance = render(element, {
        exitOnCtrlC: false,
      });
      await instance.waitUntilExit();
    });

  program.showHelpAfterError("(add -h for help)");
  await program.parseAsync(argv);
}

function readPackageVersion(): string {
  try {
    const here = path.dirname(fileURLToPath(import.meta.url));
    let current: string | null = here;
    while (current) {
      const candidate = path.join(current, "package.json");
      if (fs.existsSync(candidate)) {
        const pkg = JSON.parse(fs.readFileSync(candidate, "utf8")) as { version?: string };
        return pkg.version ?? "0.0.0";
      }
      const parent = path.dirname(current);
      if (parent === current) break;
      current = parent;
    }
  } catch {
    // Fall back to a deterministic version for bundled execution.
  }
  return "0.0.0";
}
