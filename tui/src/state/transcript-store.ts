import type {
  AssistantCell,
  ThinkingCell,
  ToolCell,
  TranscriptCell,
  UserCell,
} from "../components/types";

export function appendUser(cells: readonly TranscriptCell[], id: string, text: string): TranscriptCell[] {
  const cell: UserCell = { id, kind: "user", text };
  return [...cells, cell];
}

export function appendAssistant(cells: readonly TranscriptCell[], id: string, msgId: string): TranscriptCell[] {
  const cell: AssistantCell = {
    id,
    kind: "assistant",
    msgId,
    markdown: "",
    streaming: true,
  };
  return [...cells, cell];
}

export function appendTextDelta(cells: readonly TranscriptCell[], msgId: string, delta: string, cellId: string): TranscriptCell[] {
  const index = cells.findIndex((cell) => cell.kind === "assistant" && cell.msgId === msgId);
  if (index < 0) {
    const cell: AssistantCell = {
      id: cellId,
      kind: "assistant",
      msgId,
      markdown: delta,
      streaming: true,
    };
    return [...cells, cell];
  }

  const current = cells[index];
  if (current.kind !== "assistant") {
    return [...cells];
  }
  const updated: AssistantCell = {
    ...current,
    markdown: current.markdown + delta,
  };
  return replaceAt(cells, index, updated);
}

export function appendThinkingDelta(
  cells: readonly TranscriptCell[],
  msgId: string,
  delta: string,
  cellId: string,
): TranscriptCell[] {
  const index = cells.findIndex((cell) => cell.kind === "thinking" && cell.msgId === msgId);
  if (index < 0) {
    const cell: ThinkingCell = {
      id: cellId,
      kind: "thinking",
      msgId,
      text: delta,
      streaming: true,
    };
    return [...cells, cell];
  }

  const current = cells[index];
  if (current.kind !== "thinking") {
    return [...cells];
  }
  const updated: ThinkingCell = {
    ...current,
    text: current.text + delta,
  };
  return replaceAt(cells, index, updated);
}

export function upsertTool(cells: readonly TranscriptCell[], next: ToolCell): TranscriptCell[] {
  const index = cells.findIndex((cell) => cell.kind === "tool" && cell.callId === next.callId);
  if (index < 0) {
    return [...cells, next];
  }
  const current = cells[index];
  if (current.kind !== "tool") {
    return [...cells];
  }
  return replaceAt(cells, index, { ...current, ...next });
}

export function updateTool(
  cells: readonly TranscriptCell[],
  callId: string,
  update: Partial<Omit<ToolCell, "id" | "kind" | "callId">>,
): TranscriptCell[] {
  const index = cells.findIndex((cell) => cell.kind === "tool" && cell.callId === callId);
  if (index < 0) {
    return [...cells];
  }
  const current = cells[index];
  if (current.kind !== "tool") {
    return [...cells];
  }
  return replaceAt(cells, index, { ...current, ...update });
}

export function finishStreamingCells(cells: readonly TranscriptCell[], msgId: string): TranscriptCell[] {
  return cells.map((cell) => {
    if (cell.kind === "assistant" && cell.msgId === msgId && cell.streaming) {
      return { ...cell, streaming: false };
    }
    if (cell.kind === "thinking" && cell.msgId === msgId && cell.streaming) {
      return { ...cell, streaming: false };
    }
    return cell;
  });
}

function replaceAt(cells: readonly TranscriptCell[], index: number, next: TranscriptCell): TranscriptCell[] {
  const result = [...cells];
  result[index] = next;
  return result;
}
