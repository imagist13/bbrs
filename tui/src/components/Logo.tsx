import { Box, Text } from "ink";

import { logo, theme } from "../theme";

export function Logo() {
  return (
    <Box flexDirection="column">
      {logo.map((line) => (
        <Text key={line} color={theme.brand} bold>
          {line}
        </Text>
      ))}
    </Box>
  );
}
