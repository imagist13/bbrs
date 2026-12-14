import { Box, Text } from "ink";

import { getCurrentTheme } from "../theme";

export function Logo() {
  const lines = [
    "██████ █    █ ██████ █    █ █    █ ██████  ████  █      █     ",
    "█    █ █    █ █      █   █  █    █ █    █ █    █ █      █     ",
    "█████  █    █ █      ████    █  █  █████  ██████ █      █     ",
    "█    █ █    █ █      █   █    ██   █    █ █    █ █      █     ",
    "██████ ██████ ██████ █    █   ██   ██████ █    █ ██████ ██████",
  ];

  return (
    <Box flexDirection="column">
      {lines.map((line) => (
        <Text key={line} color={getCurrentTheme().logo} bold>
          {line}
        </Text>
      ))}
    </Box>
  );
}
