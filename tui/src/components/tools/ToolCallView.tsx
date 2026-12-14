import path from "node:path";

import { Box, Text } from "ink";

import type { ToolCell } from "../types";
import { theme } from "../../theme";

export interface ToolCallViewProps {
  cell: ToolCell;
  cwd: string;
}

export function ToolCallView({ cell, cwd }: ToolCallViewProps) {
  const title = toolTitle(cell, cwd);
  const color =
    cell.status === "error" || cell.status === "cancelled"
      ? theme.error
      : cell.status === "pending"
        ? theme.warning
        : cell.status === "running"
          ? theme.secondary
          : theme.success;

  return (
    <Box flexDirection="row" marginTop={1}>
      <Box marginRight={1}>
        <Text color={color}>{cell.status === "running" ? "◐" : "●"}</Text>
      </Box>
      <Box flexDirection="column" flexGrow={1}>
        <Text>
          <Text bold>{cell.name}</Text>
          {title ? <Text>({title})</Text> : null}
        </Text>
        <ToolStatus cell={cell} />
      </Box>
    </Box>
  );
}

function ToolStatus({ cell }: { cell: ToolCell }) {
  switch (cell.status) {
    case "pending":
      return <Text dimColor>⎿  Pending...</Text>;
    case "running":
      return <Text>⎿  Running...</Text>;
    case "cancelled":
      return <Text color={theme.error}>⎿  Interrupted by user</Text>;
    case "error":
      return <ToolOutput output={cell.output || cell.description} error outputType={cell.outputType} />;
    case "success":
      return <ToolOutput output={cell.output} outputType={cell.outputType} />;
  }
}

function ToolOutput({
  output,
  outputType,
  error = false,
}: {
  output: string;
  outputType: ToolCell["outputType"];
  error?: boolean;
}) {
  if (!output.trim()) {
    return <Text dimColor>⎿  Completed</Text>;
  }
  if (outputType === "diff") {
    return <DiffOutput diff={output} />;
  }

  const lines = output.trimEnd().split("\n");
  const visible = lines.slice(0, 6);
  return (
    <Box flexDirection="column">
      {visible.map((line, index) => (
        <Text key={index} color={error ? theme.error : undefined} dimColor={!error}>
          {index === 0 ? "⎿  " : "   "}
          {line}
        </Text>
      ))}
      {lines.length > visible.length ? <Text dimColor>   … +{lines.length - visible.length} lines</Text> : null}
    </Box>
  );
}

function DiffOutput({ diff }: { diff: string }) {
  const lines = diff.split("\n").slice(0, 24);
  return (
    <Box flexDirection="column">
      {lines.map((line, index) => {
        const added = line.startsWith("+") && !line.startsWith("+++");
        const removed = line.startsWith("-") && !line.startsWith("---");
        return (
          <Text
            key={index}
            color={added ? theme.diff.added : removed ? theme.diff.removed : undefined}
          >
            {index === 0 ? "⎿  " : "   "}
            {line}
          </Text>
        );
      })}
    </Box>
  );
}

function toolTitle(cell: ToolCell, cwd: string): string {
  if (!isRecord(cell.args)) {
    return "";
  }
  const filePath = stringValue(cell.args.file_path) ?? stringValue(cell.args.path);
  if (filePath) {
    return path.isAbsolute(filePath) ? path.relative(cwd, filePath) : filePath;
  }
  return (
    stringValue(cell.args.command) ??
    stringValue(cell.args.pattern) ??
    stringValue(cell.args.query) ??
    cell.description
  );
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function stringValue(value: unknown): string | undefined {
  return typeof value === "string" && value.length > 0 ? value : undefined;
}
