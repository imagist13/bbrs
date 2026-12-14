import path from "node:path";

import { Command } from "commander";
import React from "react";
import { render } from "ink";

import packageMetadata from "../package.json";
import { resolveBbrsBinary } from "./bbrs/binary";
import { App } from "./ui/App";

type GlobalOptions = {
  approvalMode?: "autoEdit" | "yolo" | "default";
  workDir?: string;
  bbrsBin?: string;
  mock?: boolean;
  profile?: string;
};

export async function runCli(argv: string[] = process.argv): Promise<void> {
  const program = new Command();
  const version = packageMetadata.version;

  program
    .name("buckyball")
    .description("Terminal interface for the bbrs coding agent")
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
    .option("--bbrs-bin <path>", "path to the bbrs executable")
    .option(
      "--profile <name>",
      "bbrs profile to use (skips interactive provider setup)",
    )
    .option("--mock", "use the built-in mock protocol runtime")
    .allowUnknownOption(true)
    .allowExcessArguments(true)
    .action(async () => {
      const options = program.opts<GlobalOptions>();
      const cwd = path.resolve(options.workDir ?? process.cwd());
      const bbrsBinary = resolveBbrsBinary({ explicit: options.bbrsBin });
      const bbrsArgs = options.profile
        ? [...program.args, "--profile", options.profile]
        : program.args;
      const element = React.createElement(App, {
        cwd,
        approvalMode: options.approvalMode,
        bbrsBinary,
        bbrsArgs,
        initialProfile: options.profile,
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
