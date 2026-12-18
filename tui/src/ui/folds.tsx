import { createContext, useContext, useMemo, type ReactNode } from "react";

import type { UIFeedMessage } from "./types";
import type { ToolCall } from "./types";
import { buildTranscriptParts, type ToolGroup } from "./toolGroups";

export interface FoldContextValue {
  /** Resolves explicit overrides, expand-all, and active-group defaults. */
  isExpanded: (id: string) => boolean;
  toggle: (id: string) => void;
  /** Item currently selected in keyboard fold navigation. */
  focusedId?: string;
  navigating: boolean;
  /** Tool request whose detail view accepts paging shortcuts. */
  activeToolId?: string;
  setActiveTool?: (toolId: string | undefined) => void;
}

const FoldContext = createContext<FoldContextValue | null>(null);

export function FoldProvider({
  value,
  children,
}: {
  value: FoldContextValue;
  children: ReactNode;
}) {
  return <FoldContext.Provider value={value}>{children}</FoldContext.Provider>;
}

export function useFoldController(): FoldContextValue {
  const context = useContext(FoldContext);
  if (!context) {
    throw new Error("FoldProvider is missing");
  }
  return context;
}

/** Optional variant for views that also render outside a FoldProvider. */
export function useOptionalFoldController(): FoldContextValue | undefined {
  return useContext(FoldContext) ?? undefined;
}

export interface FoldableItem {
  id: string;
  label: string;
}

/**
 * Foldable items in visual order: every tool group header, plus individual
 * tool rows inside groups that are currently expanded.
 */
export function collectFoldables(
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
  isGroupExpanded: (id: string) => boolean,
): FoldableItem[] {
  const items: FoldableItem[] = [];
  for (const part of buildTranscriptParts(messages, toolCalls)) {
    if (part.kind !== "tool-group") {
      continue;
    }
    const group: ToolGroup = part.group;
    items.push({
      id: group.id,
      label: `${group.entries.length} tool ${group.entries.length === 1 ? "call" : "calls"}`,
    });
    if (isGroupExpanded(group.id)) {
      for (const entry of group.entries) {
        items.push({
          id: `tool:${entry.call.requestId}`,
          label: entry.call.toolName,
        });
      }
    }
  }
  return items;
}

/** The most recent tool group; kept expanded while its turn is running. */
export function latestToolGroupId(
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
): string | undefined {
  const parts = buildTranscriptParts(messages, toolCalls);
  for (let index = parts.length - 1; index >= 0; index -= 1) {
    const part = parts[index];
    if (part?.kind === "tool-group") {
      return part.group.id;
    }
    if (part?.kind === "message" && part.message.kind === "api") {
      if (part.message.message.role === "assistant") {
        return undefined;
      }
    }
  }
  return undefined;
}
