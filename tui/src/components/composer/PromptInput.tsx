import { Box, Text, useInput } from "ink";
import chalk from "chalk";
import { useCallback, useRef, useState } from "react";

import { theme } from "../../theme";

export interface PromptInputProps {
  isActive: boolean;
  disabled: boolean;
  disabledMessage?: string;
  placeholder?: string;
  onSubmit(value: string): void;
}

/**
 * Simplified Ink prompt adapted from mini-kode's ref-first PromptInput.
 * The synchronous refs prevent dropped characters during terminal paste.
 */
export function PromptInput({
  isActive,
  disabled,
  disabledMessage = "Session ended. Press Ctrl+C twice or Ctrl+Q to exit.",
  placeholder = "Type your prompt",
  onSubmit,
}: PromptInputProps) {
  const valueRef = useRef("");
  const cursorRef = useRef(0);
  const [, rerender] = useState(0);

  const update = useCallback((value: string, cursor: number) => {
    valueRef.current = value;
    cursorRef.current = Math.max(0, Math.min(cursor, value.length));
    rerender((current) => current + 1);
  }, []);

  const submit = useCallback(() => {
    const value = valueRef.current.trim();
    if (!value) {
      return;
    }
    onSubmit(value);
    update("", 0);
  }, [onSubmit, update]);

  useInput(
    (input, key) => {
      const value = valueRef.current;
      const cursor = cursorRef.current;

      if (key.meta && key.return) {
        update(`${value.slice(0, cursor)}\n${value.slice(cursor)}`, cursor + 1);
        return;
      }
      if (key.return) {
        submit();
        return;
      }
      if (key.ctrl) {
        return;
      }
      if (key.escape) {
        update("", 0);
        return;
      }
      if (key.leftArrow) {
        update(value, cursor - 1);
        return;
      }
      if (key.rightArrow) {
        update(value, cursor + 1);
        return;
      }
      if (key.backspace || key.delete) {
        if (cursor > 0) {
          update(value.slice(0, cursor - 1) + value.slice(cursor), cursor - 1);
        }
        return;
      }
      if (input.length > 0) {
        const normalized = input.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
        update(value.slice(0, cursor) + normalized + value.slice(cursor), cursor + normalized.length);
      }
    },
    { isActive: isActive && !disabled },
  );

  if (disabled) {
    return (
      <Box marginTop={1}>
        <Text color={theme.secondary}>{">"} </Text>
        <Text dimColor>{disabledMessage}</Text>
      </Box>
    );
  }

  const value = valueRef.current;
  let display: string;
  if (value.length === 0) {
    display = chalk.inverse(placeholder[0] ?? " ") + chalk.gray(placeholder.slice(1));
  } else {
    const char = value[cursorRef.current] ?? " ";
    display = value.slice(0, cursorRef.current) + chalk.inverse(char) + value.slice(cursorRef.current + (cursorRef.current < value.length ? 1 : 0));
  }

  return (
    <Box marginTop={1} flexDirection="row">
      <Box marginRight={1}>
        <Text color={theme.secondary}>{">"}</Text>
      </Box>
      <Text>{display}</Text>
    </Box>
  );
}
