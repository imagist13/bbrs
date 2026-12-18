import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Box, Text, measureElement, type DOMElement } from "ink";

import type { PermissionOption } from "../types";
import type { ToolCall } from "../types";
import type { LLMMessage } from "../types";
import type { StreamingAssistantMessage } from "../hooks/useAppState";
import { useFoldController } from "../folds";
import { getCurrentTheme } from "../theme";
import { displayWidth, truncateToWidth } from "../textWidth";
import {
  buildTranscriptParts,
  uncommittedToolCalls,
  type ToolGroup,
} from "../toolGroups";
import type { UIFeedMessage } from "../types";
import { CompactionMessage } from "./CompactionMessage";
import { CommandMessage } from "./CommandMessage";
import { TextMessage } from "./TextMessage";
import { ToolMessage } from "./ToolMessage";
import {
  ToolDetailBlock,
  ToolGroupRow,
  ToolSummaryRow,
} from "./TranscriptToolRows";
import { parseMouseEvents } from "../mouse";
import { useStableInput } from "../hooks/useStableInput";
import { TOOL_PAGE_SIZE } from "../toolPaging";

export interface TranscriptFocusTarget {
  blockId: string;
  nonce: number;
}

export interface TranscriptViewportProps {
  messages: UIFeedMessage[];
  /** In-flight assistant replies rendered after committed messages. */
  streamingMessages?: StreamingAssistantMessage[];
  toolCalls: ToolCall[];
  cwd: string;
  width: number;
  height: number;
  /** 1-based terminal row where the first viewport row is drawn. */
  screenTopRow: number;
  onApprove: (requestId: string, option: PermissionOption) => void;
  onReject: (requestId: string) => void;
  /** Rendered as a scrollable block while the transcript is empty. */
  welcome?: ReactNode;
  /** Scrolls the matching block into view when nonce changes. */
  focusTarget?: TranscriptFocusTarget | null;
}

interface BlockSpec {
  id: string;
  foldId?: string;
  estimate: number;
  /** Compared shallowly across renders to reuse the previous element. */
  signature: unknown[];
  build: () => ReactNode;
}

interface RenderBlock {
  id: string;
  foldId?: string;
  estimate: number;
  element: ReactNode;
}

function sameSignature(a: unknown[], b: unknown[]): boolean {
  if (a.length !== b.length) {
    return false;
  }
  for (let index = 0; index < a.length; index += 1) {
    if (!Object.is(a[index], b[index])) {
      return false;
    }
  }
  return true;
}

function countWrappedRows(
  content: string,
  width: number,
  maxLines?: number,
): number {
  const usable = Math.max(12, width - 6);
  let lines = content.replace(/\n$/, "").split("\n");
  if (maxLines !== undefined) {
    lines = lines.slice(0, maxLines);
  }
  let rows = 0;
  for (const line of lines) {
    rows += Math.max(1, Math.ceil(displayWidth(line) / usable));
  }
  return rows;
}

function estimateTextHeight(content: string, width: number): number {
  return countWrappedRows(content, width) + 1;
}

function estimateDetailHeight(call: ToolCall, width: number): number {
  if (call.status !== "success") {
    return 2;
  }
  const result = call.result as Record<string, unknown>;
  const presentation = result.presentation as
    | {
        changes?: Array<{
          hunks?: Array<{
            lines?: Array<{ content?: string }>;
          }>;
        }>;
      }
    | undefined;
  const usable = Math.max(12, width - 6);
  let presentedLines = 0;
  let headerRows = 0;
  for (const change of presentation?.changes ?? []) {
    if (presentedLines >= TOOL_PAGE_SIZE) {
      break;
    }
    headerRows += 1;
    for (const hunk of change.hunks ?? []) {
      if (presentedLines >= TOOL_PAGE_SIZE) {
        break;
      }
      headerRows += 1;
      for (const line of hunk.lines ?? []) {
        if (presentedLines >= TOOL_PAGE_SIZE) {
          break;
        }
        presentedLines += 1;
        const content = typeof line.content === "string" ? line.content : "";
        headerRows += Math.max(1, Math.ceil(displayWidth(content) / usable));
      }
    }
  }
  if (presentedLines > 0) {
    // Expanded structured diffs render one page of rows plus a footer.
    return Math.min(
      TOOL_PAGE_SIZE * 2 + 4,
      presentedLines > 0 ? Math.max(presentedLines, headerRows) + 2 : 2,
    );
  }
  const output =
    typeof result.output === "string"
      ? result.output
      : typeof result.stdout === "string" || typeof result.stderr === "string"
        ? `${typeof result.stdout === "string" ? result.stdout : ""}\n${typeof result.stderr === "string" ? result.stderr : ""}`
        : typeof result.textContent === "string"
          ? result.textContent
          : "";
  if (output.trim()) {
    // Expanded plain output renders one page of logical lines plus footer.
    return countWrappedRows(output.trim(), width, TOOL_PAGE_SIZE) + 3;
  }
  if (call.toolName === "fileEdit" || call.toolName === "Edit") {
    const newContent =
      typeof call.input.new_string === "string"
        ? call.input.new_string
        : typeof call.input.content === "string"
          ? call.input.content
          : "";
    if (newContent.trim()) {
      return countWrappedRows(newContent, width, TOOL_PAGE_SIZE) + 3;
    }
  }
  if (result && typeof result === "object") {
    let json = "";
    try {
      json = JSON.stringify(result, null, 2) ?? "";
    } catch {
      json = "";
    }
    if (json) {
      return countWrappedRows(json, width, TOOL_PAGE_SIZE) + 3;
    }
  }
  return 2;
}

function buildRenderBlockSpecs(
  messages: UIFeedMessage[],
  streamingMessages: StreamingAssistantMessage[],
  toolCalls: ToolCall[],
  cwd: string,
  width: number,
  onApprove: TranscriptViewportProps["onApprove"],
  onReject: TranscriptViewportProps["onReject"],
  fold: ReturnType<typeof useFoldController>,
  welcome?: ReactNode,
): BlockSpec[] {
  const blocks: BlockSpec[] = [];
  const focusedId = fold.focusedId;
  if (messages.length === 0 && welcome) {
    blocks.push({
      id: "welcome",
      estimate: 9,
      signature: [welcome],
      build: () => welcome,
    });
  }

  for (const part of buildTranscriptParts(messages, toolCalls)) {
    if (part.kind === "message") {
      const { message, index } = part;
      if (message.kind === "compaction") {
        blocks.push({
          id: `compaction:${index}`,
          estimate: 2,
          signature: [message],
          build: () => <CompactionMessage notice={message} />,
        });
      } else if (message.kind === "cmd") {
        blocks.push({
          id: `cmd:${index}`,
          estimate: 3,
          signature: [message],
          build: () => <CommandMessage commandMessage={message} />,
        });
      } else if (message.message.role !== "tool") {
        const content =
          typeof message.message.content === "string"
            ? message.message.content
            : "";
        blocks.push({
          id: `msg:${index}`,
          estimate: estimateTextHeight(content, width),
          signature: [message, index, width],
          build: () => <TextMessage wrappedMessage={message} index={index} />,
        });
      }
      continue;
    }

    const group: ToolGroup = part.group;
    const groupExpanded = fold.isExpanded(group.id);
    blocks.push({
      id: group.id,
      foldId: group.id,
      estimate: 1,
      signature: [
        group.id,
        groupExpanded,
        focusedId === group.id,
        width,
        ...group.entries.map((entry) => entry.call),
      ],
      build: () => (
        <ToolGroupRow
          group={group}
          expanded={groupExpanded}
          focused={focusedId === group.id}
          width={width}
        />
      ),
    });

    if (!groupExpanded) {
      continue;
    }

    for (const entry of group.entries) {
      const call = entry.call;
      const toolId = `tool:${call.requestId}`;
      const toolExpanded = fold.isExpanded(toolId);
      blocks.push({
        id: `row:${call.requestId}`,
        foldId: toolId,
        estimate: 1,
        signature: [call, cwd, focusedId === toolId, width],
        build: () => (
          <ToolSummaryRow
            call={call}
            cwd={cwd}
            focused={focusedId === toolId}
            width={width}
          />
        ),
      });
      if (toolExpanded) {
        blocks.push({
          id: `detail:${call.requestId}`,
          estimate: estimateDetailHeight(call, width),
          signature: [call, cwd],
          build: () => <ToolDetailBlock call={call} cwd={cwd} />,
        });
      }
    }
  }

  for (let index = 0; index < streamingMessages.length; index += 1) {
    const streaming = streamingMessages[index];
    if (!streaming) {
      continue;
    }
    const wrappedMessage: LLMMessage = {
      kind: "api",
      status: "streaming",
      message: { role: "assistant", content: streaming.content },
      ...(streaming.thinking !== undefined
        ? { thinking: streaming.thinking }
        : {}),
    };
    const messageIndex = messages.length + index;
    blocks.push({
      id: `streaming:${streaming.msgId}`,
      estimate: estimateTextHeight(streaming.content, width),
      signature: [
        streaming.msgId,
        streaming.content,
        streaming.thinking,
        width,
      ],
      build: () => (
        <TextMessage wrappedMessage={wrappedMessage} index={messageIndex} />
      ),
    });
  }

  for (const call of uncommittedToolCalls(messages, toolCalls)) {
    blocks.push({
      id: `live:${call.requestId}`,
      estimate: call.status === "permission_required" ? 22 : 4,
      signature: [call, cwd, onApprove, onReject],
      build: () => (
        <ToolMessage
          toolCall={call}
          cwd={cwd}
          onApprove={onApprove}
          onReject={onReject}
          expanded
        />
      ),
    });
  }

  return blocks;
}

function MeasuredBlock({
  id,
  onMeasure,
  children,
}: {
  id: string;
  onMeasure: (id: string, height: number) => void;
  children: ReactNode;
}) {
  const ref = useRef<DOMElement | null>(null);

  // Measure after every committed render of this block. The block only
  // re-renders when its own props change because it is memoized, so this no
  // longer re-measures every visible block on unrelated state changes (scroll,
  // loading spinner, streaming flush).
  useEffect(() => {
    if (ref.current) {
      const { height } = measureElement(ref.current);
      if (height > 0) {
        onMeasure(id, height);
      }
    }
  });

  return (
    <Box ref={ref} flexShrink={0}>
      {children}
    </Box>
  );
}

const MemoizedMeasuredBlock = memo(MeasuredBlock);

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max);
}

/**
 * Full-screen transcript viewport.
 *
 * The app owns the viewport height and scroll offset, so every visible row has
 * a known block target. That makes mouse clicks reliable on any visible line
 * (including scrolled-up history) and avoids Ink's immutable <Static> output.
 */
export const TranscriptViewport = memo(function TranscriptViewport({
  messages,
  streamingMessages = [],
  toolCalls,
  cwd,
  width,
  height,
  screenTopRow,
  onApprove,
  onReject,
  welcome,
  focusTarget,
}: TranscriptViewportProps) {
  const fold = useFoldController();
  const appliedFocusNonceRef = useRef(0);
  const heightsRef = useRef(new Map<string, number>());
  const blockCacheRef = useRef(
    new Map<string, { signature: unknown[]; block: RenderBlock }>(),
  );
  const [, setMeasureVersion] = useState(0);
  const [scrollTop, setScrollTop] = useState(0);
  const [following, setFollowing] = useState(true);

  const specs = useMemo(
    () =>
      buildRenderBlockSpecs(
        messages,
        streamingMessages,
        toolCalls,
        cwd,
        width,
        onApprove,
        onReject,
        fold,
        welcome,
      ),
    [
      messages,
      streamingMessages,
      toolCalls,
      cwd,
      width,
      onApprove,
      onReject,
      fold,
      welcome,
    ],
  );

  // Reuse React elements for blocks whose inputs did not change. Streaming
  // updates replace the messages array every flush, but only the last block is
  // actually different; reusing the rest keeps memoized block components from
  // re-rendering and re-measuring.
  const blocks = useMemo(() => {
    const cache = blockCacheRef.current;
    const nextIds = new Set<string>();
    const resolved: RenderBlock[] = [];
    for (const spec of specs) {
      nextIds.add(spec.id);
      const cached = cache.get(spec.id);
      if (cached && sameSignature(cached.signature, spec.signature)) {
        resolved.push(cached.block);
        continue;
      }
      const block: RenderBlock = {
        id: spec.id,
        foldId: spec.foldId,
        estimate: spec.estimate,
        element: spec.build(),
      };
      cache.set(spec.id, { signature: spec.signature, block });
      resolved.push(block);
    }
    for (const id of [...cache.keys()]) {
      if (!nextIds.has(id)) {
        cache.delete(id);
      }
    }
    return resolved;
  }, [specs]);

  // Drop measurements for blocks that are no longer rendered (e.g. /clear).
  useEffect(() => {
    const validIds = new Set(blocks.map((block) => block.id));
    for (const id of [...heightsRef.current.keys()]) {
      if (!validIds.has(id)) {
        heightsRef.current.delete(id);
      }
    }
  }, [blocks]);

  const onMeasure = useCallback((id: string, measured: number) => {
    if (heightsRef.current.get(id) === measured) {
      return;
    }
    heightsRef.current.set(id, measured);
    setMeasureVersion((version) => version + 1);
  }, []);

  const heights = blocks.map(
    (block) => heightsRef.current.get(block.id) ?? block.estimate,
  );
  const offsets: number[] = [];
  let totalHeight = 0;
  for (let index = 0; index < blocks.length; index += 1) {
    offsets.push(totalHeight);
    totalHeight += heights[index] ?? 1;
  }

  const scrollable = totalHeight > height;
  const contentHeight = Math.max(1, height - (scrollable ? 1 : 0));
  const maxScroll = Math.max(0, totalHeight - contentHeight);
  const effectiveScroll = following
    ? maxScroll
    : clamp(scrollTop, 0, maxScroll);
  const viewEnd = effectiveScroll + contentHeight;

  let firstVisible = blocks.findIndex(
    (_, index) =>
      (offsets[index] ?? 0) + (heights[index] ?? 1) > effectiveScroll,
  );
  if (firstVisible === -1) {
    firstVisible = Math.max(0, blocks.length - 1);
  }
  let lastExclusive = firstVisible;
  while (
    lastExclusive < blocks.length &&
    (offsets[lastExclusive] ?? 0) < viewEnd
  ) {
    lastExclusive += 1;
  }
  const visibleBlocks = blocks.slice(firstVisible, lastExclusive);
  const windowTop = (offsets[firstVisible] ?? 0) - effectiveScroll;

  const scrollBy = useCallback(
    (delta: number) => {
      const next = clamp(effectiveScroll + delta, 0, maxScroll);
      if (next >= maxScroll) {
        setFollowing(true);
        setScrollTop(maxScroll);
      } else {
        setFollowing(false);
        setScrollTop(next);
      }
    },
    [effectiveScroll, maxScroll],
  );

  useEffect(() => {
    if (!following && maxScroll > 0 && effectiveScroll >= maxScroll) {
      setFollowing(true);
    }
  }, [following, maxScroll, effectiveScroll]);

  useEffect(() => {
    if (!focusTarget || appliedFocusNonceRef.current === focusTarget.nonce) {
      return;
    }
    const targetIndex = blocks.findIndex(
      (block) => block.id === focusTarget.blockId,
    );
    if (targetIndex === -1) {
      // The target block may appear after fold expansion renders.
      return;
    }
    appliedFocusNonceRef.current = focusTarget.nonce;
    const targetOffset = offsets[targetIndex] ?? 0;
    const next = clamp(
      targetOffset - Math.floor(contentHeight / 3),
      0,
      maxScroll,
    );
    if (next >= maxScroll) {
      setFollowing(true);
    } else {
      setFollowing(false);
    }
    setScrollTop(next);
  }, [focusTarget, blocks, offsets, contentHeight, maxScroll]);

  const blockAtLine = useCallback(
    (contentLine: number): RenderBlock | undefined => {
      let low = 0;
      let high = blocks.length - 1;
      while (low <= high) {
        const mid = (low + high) >> 1;
        const start = offsets[mid] ?? 0;
        const end = start + (heights[mid] ?? 1);
        if (contentLine < start) {
          high = mid - 1;
        } else if (contentLine >= end) {
          low = mid + 1;
        } else {
          return blocks[mid];
        }
      }
      return undefined;
    },
    // offsets/heights are derived from blocks and measurements every render.
    [blocks, heights, offsets],
  );

  useStableInput(
    (input, key) => {
      const mouseEvents = parseMouseEvents(input);
      if (mouseEvents.length > 0) {
        for (const click of mouseEvents) {
          if (click.button === "wheel-up") {
            scrollBy(-3);
          } else if (click.button === "wheel-down") {
            scrollBy(3);
          } else if (
            click.button === "left" &&
            !click.release &&
            !click.motion
          ) {
            const rowInViewport = click.y - screenTopRow;
            if (rowInViewport >= 0 && rowInViewport < contentHeight) {
              const target = blockAtLine(effectiveScroll + rowInViewport);
              if (target?.foldId) {
                fold.toggle(target.foldId);
              } else if (target?.id.startsWith("detail:")) {
                fold.setActiveTool?.(target.id.slice("detail:".length));
              } else if (target?.id.startsWith("live:")) {
                fold.setActiveTool?.(target.id.slice("live:".length));
              }
            }
          }
        }
        return;
      }
      if (key.pageUp) {
        scrollBy(-(contentHeight - 1));
      } else if (key.pageDown) {
        scrollBy(contentHeight - 1);
      }
    },
    { isActive: true },
  );

  const linesAbove = Math.max(0, effectiveScroll);
  const linesBelow = Math.max(0, maxScroll - effectiveScroll);
  const indicator = following
    ? "─ PgUp/PgDn or mouse wheel to scroll ─"
    : `─ ↑ ${linesAbove} lines above · ↓ ${linesBelow} below · wheel ↓ to follow ─`;

  return (
    <Box height={height} width={width} flexShrink={0} flexDirection="column">
      <Box
        height={contentHeight}
        width={width}
        flexDirection="column"
        overflowY="hidden"
      >
        <Box marginTop={windowTop} flexDirection="column" flexShrink={0}>
          {visibleBlocks.map((block) => (
            <MemoizedMeasuredBlock
              key={block.id}
              id={block.id}
              onMeasure={onMeasure}
            >
              {block.element}
            </MemoizedMeasuredBlock>
          ))}
        </Box>
      </Box>
      {scrollable ? (
        <Box width={width} height={1}>
          <Text
            color={following ? undefined : getCurrentTheme().warning}
            dimColor
          >
            {truncateToWidth(indicator, width - 2)}
          </Text>
        </Box>
      ) : null}
    </Box>
  );
});

export default TranscriptViewport;
