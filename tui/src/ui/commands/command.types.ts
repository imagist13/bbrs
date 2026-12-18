/**
 * Command palette metadata for bbrs-tui.
 *
 * The TUI forwards commands to the Rust core over the JSON stream protocol
 * (or handles them locally, e.g. /clear). It does not need command handler
 * implementations, so this module only exposes names and descriptions.
 */

/**
 * All available command names.
 */
export type CommandName = "/clear" | "/compact" | "/init" | "/mcp";

/**
 * Static description of a command, shown in the command palette.
 */
export interface CommandMeta {
  name: CommandName;
  description: string;
}

/**
 * All available commands shown in the palette.
 */
export const ALL_COMMANDS: readonly CommandMeta[] = [
  {
    name: "/clear",
    description: "Clear the current conversation and start fresh",
  },
  {
    name: "/init",
    description: "Analyze the project and create an AGENTS.md guide",
  },
  {
    name: "/compact",
    description: "Compress conversation history via bbrs",
  },
  {
    name: "/mcp",
    description: "Show MCP server connection status",
  },
] as const;

/**
 * Whether a string is one of the known command names.
 */
export function isCommandName(value: string): value is CommandName {
  return ALL_COMMANDS.some((command) => command.name === value);
}

/**
 * Command call status.
 */
export type CommandCallStatus = "executing" | "success" | "error";

/**
 * Command result types for each command.
 */
export type ClearResult = void;

export type CompactResult = string | undefined;

export type InitResult = void;

export type MCPResult = MCPServerState[];

/**
 * Generic type for command results based on command name.
 */
export type CommandConcreteResult<T extends CommandName> = T extends "/clear"
  ? ClearResult
  : T extends "/compact"
    ? CompactResult
    : T extends "/init"
      ? InitResult
      : T extends "/mcp"
        ? MCPResult
        : never;

/**
 * Command call interface - represents a command execution in the UI feed.
 */
export interface CommandCall<CName extends CommandName = CommandName> {
  kind: "cmd";
  commandName: CName;
  callId: string;
  status: CommandCallStatus;
  startedAt: string;
  endedAt?: string;
  result?: CommandConcreteResult<CName>;
  error?: string;
  /**
   * Whether this command was auto-triggered by the system (e.g., auto-compaction)
   * instead of being manually executed by the user
   */
  autoTriggered?: boolean;
}

export function isTerminalCommandState(status: CommandCallStatus): boolean {
  return status === "success" || status === "error";
}

export function isTransientCommandState(status: CommandCallStatus): boolean {
  return status === "executing";
}
import type { MCPServerState } from "../types";

