import { Box, Text } from "ink";

import { getCurrentTheme } from "../../theme";

export interface BbrsResultViewProps {
  result: Record<string, unknown>;
}

export function BbrsResultView({ result }: BbrsResultViewProps) {
  const output = typeof result.output === "string" ? result.output : "";
  const outputType = typeof result.outputType === "string" ? result.outputType : "text";

  if (!output.trim()) {
    return <Text dimColor>Completed</Text>;
  }

  const lines = output.trimEnd().split("\n");
  const visible = lines.slice(0, 18);
  return (
    <Box flexDirection="column">
      {visible.map((line, index) => {
        const added = outputType === "diff" && line.startsWith("+") && !line.startsWith("+++");
        const removed = outputType === "diff" && line.startsWith("-") && !line.startsWith("---");
        return (
          <Text
            key={index}
            color={
              added
                ? getCurrentTheme().diff.added
                : removed
                  ? getCurrentTheme().diff.removed
                  : undefined
            }
          >
            {line}
          </Text>
        );
      })}
      {lines.length > visible.length ? (
        <Text dimColor>… +{lines.length - visible.length} lines</Text>
      ) : null}
    </Box>
  );
}
