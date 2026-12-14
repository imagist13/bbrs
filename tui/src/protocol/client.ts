import type { ProtocolCommand } from "./generated";

export interface CommandWriter {
  write(command: ProtocolCommand): void;
}

export function encodeCommand(command: ProtocolCommand): string {
  return `${JSON.stringify(command)}\n`;
}
