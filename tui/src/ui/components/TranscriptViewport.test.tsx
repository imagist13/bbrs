import { useMemo, useState } from "react";
import { describe, expect, it } from "vitest";
import { render } from "ink-testing-library";

import type { LLMMessage } from "../types";
import type { ToolCall } from "../types";
import { FoldProvider, type FoldContextValue } from "../folds";
import type { UIFeedMessage } from "../types";
import {
  TranscriptViewport,
  type TranscriptFocusTarget,
} from "./TranscriptViewport";

function userMessage(content: string): LLMMessage {
  return {
    kind: "api",
    status: "complete",
    message: { role: "user", content },
  };
}

function toolMessage(id: string): LLMMessage {
  return {
    kind: "api",
    status: "complete",
    message: { role: "tool", content: "ok", tool_call_id: id },
  };
}

const readCall: ToolCall = {
  status: "success",
  requestId: "read-1",
  toolName: "Read",
  startedAt: "2026-12-15T00:00:00.000Z",
  input: {},
  result: { output: "line 1\nline 2\nline 3" },
};

const editCall: ToolCall = {
  status: "success",
  requestId: "edit-1",
  toolName: "Edit",
  startedAt: "2026-12-15T00:00:00.000Z",
  input: { file_path: "src/example.ts" },
  result: {
    output: "",
    outputType: "diff",
    presentation: {
      changes: [
        {
          path: "src/example.ts",
          kind: "modified",
          additions: 1,
          deletions: 1,
          truncated: false,
          hunks: [
            {
              old_start: 1,
              old_lines: 2,
              new_start: 1,
              new_lines: 2,
              lines: [
                {
                  kind: "context",
                  old_line: 1,
                  new_line: 1,
                  content: "const header = true;",
                  content_truncated: false,
                },
                {
                  kind: "deletion",
                  old_line: 2,
                  new_line: null,
                  content: "const count = 1;",
                  content_truncated: false,
                },
                {
                  kind: "addition",
                  old_line: null,
                  new_line: 2,
                  content: "const count = 2;",
                  content_truncated: false,
                },
              ],
            },
          ],
        },
      ],
    },
  },
};

function Harness({
  messages,
  streamingMessages,
  toolCalls,
  height,
  focusTarget,
}: {
  messages: UIFeedMessage[];
  streamingMessages?: { msgId: string; content: string }[];
  toolCalls: ToolCall[];
  height: number;
  focusTarget?: TranscriptFocusTarget | null;
}) {
  const [overrides, setOverrides] = useState<Record<string, boolean>>({});
  const fold = useMemo<FoldContextValue>(
    () => ({
      isExpanded: (id) => overrides[id] ?? false,
      toggle: (id) =>
        setOverrides((current) => ({
          ...current,
          [id]: !(current[id] ?? false),
        })),
      focusedId: undefined,
      navigating: false,
    }),
    [overrides],
  );
  return (
    <FoldProvider value={fold}>
      <TranscriptViewport
        messages={messages}
        streamingMessages={streamingMessages}
        toolCalls={toolCalls}
        cwd="/project"
        width={80}
        height={height}
        screenTopRow={1}
        onApprove={() => undefined}
        onReject={() => undefined}
        focusTarget={focusTarget}
      />
    </FoldProvider>
  );
}

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 30));
}

function rowOf(frame: string, needle: string): number {
  return frame.split("\n").findIndex((line) => line.includes(needle)) + 1;
}

function click(row: number): string {
  return `\x1b[<0;6;${row}M`;
}

describe("TranscriptViewport", () => {
  it("folds tool groups, expands to tool rows by click, then expands details", async () => {
    const messages: UIFeedMessage[] = [
      userMessage("hello"),
      toolMessage("read-1"),
      toolMessage("edit-1"),
    ];
    const { stdin, lastFrame } = render(
      <Harness
        messages={messages}
        toolCalls={[readCall, editCall]}
        height={22}
      />,
    );

    let frame = lastFrame() ?? "";
    expect(frame).toContain("▸ 2 tool calls · Read · Edit");
    expect(frame).not.toContain("Edit(src/example.ts)");

    stdin.write(click(rowOf(frame, "2 tool calls")));
    await settle();
    frame = lastFrame() ?? "";
    expect(frame).toContain("▾ 2 tool calls · Read · Edit");
    expect(frame).toContain("Read · 3 lines");
    expect(frame).toContain("Edit(src/example.ts) · +1 -1");
    expect(frame).not.toContain("const count = 2;");

    stdin.write(click(rowOf(frame, "Edit(src/example.ts)")));
    await settle();
    frame = lastFrame() ?? "";
    expect(frame).toContain("const count = 2;");
    expect(frame).toContain("const header = true;");
  });

  it("never folds long assistant replies", () => {
    const content = Array.from(
      { length: 20 },
      (_, index) => `answer line ${index + 1}`,
    ).join("\n");
    const assistant: LLMMessage = {
      kind: "api",
      status: "complete",
      message: { role: "assistant", content },
    };
    const { lastFrame } = render(
      <Harness messages={[assistant]} toolCalls={[]} height={30} />,
    );
    const frame = lastFrame() ?? "";
    expect(frame).toContain("answer line 1");
    expect(frame).toContain("answer line 20");
    expect(frame).not.toContain("more lines");
  });

  it("scrolls with the mouse wheel and shows position above", async () => {
    const messages: UIFeedMessage[] = Array.from({ length: 16 }, (_, index) =>
      userMessage(`message ${index + 1}`),
    );
    const { stdin, lastFrame } = render(
      <Harness messages={messages} toolCalls={[]} height={10} />,
    );

    let frame = lastFrame() ?? "";
    expect(frame).toContain("mouse wheel to scroll");
    expect(frame).toContain("message 16");

    for (let index = 0; index < 6; index += 1) {
      stdin.write("\x1b[<64;5;5M");
    }
    await settle();
    frame = lastFrame() ?? "";
    expect(frame).toContain("lines above");
    expect(frame).not.toContain("message 16");
  });

  it("renders streaming assistant messages separately from committed messages", async () => {
    const { lastFrame } = render(
      <Harness
        messages={[userMessage("hello")]}
        streamingMessages={[{ msgId: "stream-1", content: "partial reply" }]}
        toolCalls={[]}
        height={20}
      />,
    );
    await settle();
    const frame = lastFrame() ?? "";
    expect(frame).toContain("hello");
    expect(frame).toContain("partial reply");
  });

  it("scrolls to a focus target block", async () => {
    const messages: UIFeedMessage[] = Array.from({ length: 20 }, (_, index) =>
      userMessage(`message ${index + 1}`),
    );
    const { lastFrame } = render(
      <Harness
        messages={messages}
        toolCalls={[]}
        height={10}
        focusTarget={{ blockId: "msg:0", nonce: 1 }}
      />,
    );
    await settle();
    const frame = lastFrame() ?? "";
    expect(frame).toContain("message 1");
    expect(frame).not.toContain("message 20");
  });
});
