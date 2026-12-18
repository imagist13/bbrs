import { memo } from "react";
import { Box, Text } from "ink";
import { APIUserAbortError } from "openai";

import type { LLMMessage as LLMMessageType } from "../types";
import { getCurrentTheme } from "../theme";
import { useTerminalWidth } from "../hooks/useTerminalWidth";
import LLMMessage from "./LLMMessage";

export interface TextMessageProps {
  wrappedMessage: LLMMessageType;
  index: number;
}

/**
 * Conversation text (user prompts and assistant replies) is always rendered
 * in full. Only tool activity is folded; hiding parts of an answer by default
 * makes the transcript much harder to read.
 */
export const TextMessage = memo(function TextMessage({
  wrappedMessage,
  index,
}: TextMessageProps) {
  const message = wrappedMessage.message;
  const isInterruptedByUser =
    wrappedMessage.status === "error" &&
    wrappedMessage.error instanceof APIUserAbortError;
  const isUserMessage = message.role === "user";
  const terminalWidth = useTerminalWidth();

  if (message.role === "tool" || !message.content) {
    return null;
  }

  const content = typeof message.content === "string" ? message.content : "";
  const icon = isUserMessage ? ">" : "●";
  let color: string | undefined;
  if (isUserMessage) {
    color = getCurrentTheme().accent;
  } else if (wrappedMessage.status === "error") {
    color = getCurrentTheme().error;
  } else {
    color = getCurrentTheme().brand;
  }

  return (
    <Box
      key={`message-${index}`}
      flexDirection="column"
      marginTop={1}
      width={terminalWidth - 4}
    >
      <Box flexDirection="row">
        <Box marginRight={1}>
          <Text color={color}>{icon}</Text>
        </Box>
        <Box flexDirection="column" flexGrow={1}>
          {isUserMessage ? (
            <Text>{content}</Text>
          ) : (
            <LLMMessage
              markdown={content}
              width={Math.max(1, terminalWidth - 6)}
            />
          )}
          {isInterruptedByUser ? (
            <Text color={getCurrentTheme().error}>
              ⎿{"  "}Interrupted by user
            </Text>
          ) : null}
        </Box>
      </Box>
    </Box>
  );
});
