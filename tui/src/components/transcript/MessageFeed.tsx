import React, { useMemo } from "react";
import { Box, Static } from "ink";

import type { ToolCell, TranscriptCell, TuiSnapshot } from "../types";
import { AssistantMessage, ErrorMessage, InfoMessage, ThinkingMessage, UserMessage } from "./TextMessage";
import { ToolCallView } from "../tools/ToolCallView";

export interface MessageFeedProps {
  snapshot: TuiSnapshot;
  cwd: string;
  staticHeader: React.ReactNode;
}

export function MessageFeed({ snapshot, cwd, staticHeader }: MessageFeedProps) {
  const dynamicIndex = useMemo(() => {
    const index = snapshot.cells.findIndex(isTransient);
    return index === -1 ? snapshot.cells.length : index;
  }, [snapshot.cells]);

  const staticItems = useMemo(
    () => [
      React.cloneElement(staticHeader as React.ReactElement, { key: "static-header" }),
      ...snapshot.cells.slice(0, dynamicIndex).map((cell) => renderCell(cell, cwd)),
    ],
    [cwd, dynamicIndex, snapshot.cells, staticHeader],
  );

  return (
    <Box flexDirection="column">
      <Static items={staticItems}>{(item) => item}</Static>
      {snapshot.cells.slice(dynamicIndex).map((cell) => renderCell(cell, cwd))}
    </Box>
  );
}

function renderCell(cell: TranscriptCell, cwd: string): React.ReactNode {
  switch (cell.kind) {
    case "user":
      return <UserMessage key={cell.id} cell={cell} />;
    case "assistant":
      return <AssistantMessage key={cell.id} cell={cell} />;
    case "thinking":
      return <ThinkingMessage key={cell.id} cell={cell} />;
    case "tool":
      return <ToolCallView key={cell.id} cell={cell} cwd={cwd} />;
    case "error":
      return <ErrorMessage key={cell.id} cell={cell} />;
    case "info":
      return <InfoMessage key={cell.id} cell={cell} />;
  }
}

function isTransient(cell: TranscriptCell): boolean {
  return (
    (cell.kind === "assistant" && cell.streaming) ||
    (cell.kind === "thinking" && cell.streaming) ||
    (cell.kind === "tool" && (cell.status === "pending" || cell.status === "running"))
  );
}
