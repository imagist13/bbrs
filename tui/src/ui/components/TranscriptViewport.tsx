import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Box, Text, measureElement, useInput, type DOMElement } from "ink";

import type { PermissionOption } from "../../permissions/types";
import type { ToolCall } from "../../tools/runner.types";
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
import { isMouseSequence, parseSgrMouse } from "../mouse";

export interface TranscriptViewportProps {
  messages: UIFeedMessage[];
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
}

interface RenderBlock {
  id: string;
  foldId?: string;
  estimate: number;
  element: ReactNode;
}

function estimateTextHeight(content: string, width: number): number {
  const usable = Math.max(12, width - 6);
  const lines = content.replace(/\n$/, "").split("\n");
  let rows = 0;
  for (const line of lines) {
    rows += Math.max(1, Math.ceil(displayWidth(line) / usable));
  }
  return rows + 1;
}

function estimateDetailHeight(call: ToolCall, width: number): number {
  if (call.status !== "success") {
    return 2;
  }
  const result = call.result as Record<string, unknown>;
  const presentation = result.presentation as
    | { changes?: Array<{ hunks?: Array<{ lines?: unknown[] }> }> }
    | undefined;
  const presentedLines =
    presentation?.changes?.reduce(
      (sum, change) =>
        sum +
        (change.hunks?.reduce(
          (hunkSum, hunk) => hunkSum + (hunk.lines?.length ?? 0),
          0,
        ) ?? 0),
      0,
    ) ?? 0;
  if (presentedLines > 0) {
    return Math.min(242, presentedLines + 4);
  }
  const output = typeof result.output === "string" ? result.output : "";
  return Math.min(242, estimateTextHeight(output, width));
}

function buildRenderBlocks(
  messages: UIFeedMessage[],
  toolCalls: ToolCall[],
  cwd: string,
  width: number,
  onApprove: TranscriptViewportProps["onApprove"],
  onReject: TranscriptViewportProps["onReject"],
  fold: ReturnType<typeof useFoldController>,
  welcome?: ReactNode,
): RenderBlock[] {
  const blocks: RenderBlock[] = [];
  if (messages.length === 0 && welcome) {
    blocks.push({
      id: "welcome",
      estimate: 9,
      element: welcome,
    });
  }

  for (const part of buildTranscriptParts(messages, toolCalls)) {
    if (part.kind === "message") {
      const { message, index } = part;
      if (message.kind === "compaction") {
        blocks.push({
          id: `compaction:${index}`,
          estimate: 2,
          element: <CompactionMessage notice={message} />,
        });
      } else if (message.kind === "cmd") {
        blocks.push({
          id: `cmd:${index}`,
          estimate: 3,
          element: <CommandMessage commandMessage={message} />,
        });
      } else if (message.message.role !== "tool") {
        blocks.push({
          id: `msg:${index}`,
          estimate: estimateTextHeight(
            typeof message.message.content === "string"
              ? message.message.content
              : "",
            width,
          ),
          element: <TextMessage wrappedMessage={message} index={index} />,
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
      element: (
        <ToolGroupRow
          group={group}
          expanded={groupExpanded}
          focused={fold.focusedId === group.id}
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
        element: (
          <ToolSummaryRow
            call={call}
            cwd={cwd}
            focused={fold.focusedId === toolId}
            width={width}
          />
        ),
      });
      if (toolExpanded) {
        blocks.push({
          id: `detail:${call.requestId}`,
          estimate: estimateDetailHeight(call, width),
          element: <ToolDetailBlock call={call} cwd={cwd} />,
        });
      }
    }
  }

  for (const call of uncommittedToolCalls(messages, toolCalls)) {
    blocks.push({
      id: `live:${call.requestId}`,
      estimate: call.status === "permission_required" ? 22 : 4,
      element: (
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
export function TranscriptViewport({
  messages,
  toolCalls,
  cwd,
  width,
  height,
  screenTopRow,
  onApprove,
  onReject,
  welcome,
}: TranscriptViewportProps) {
  const fold = useFoldController();
  const heightsRef = useRef(new Map<string, number>());
  const [, setMeasureVersion] = useState(0);
  const [scrollTop, setScrollTop] = useState(0);
  const [following, setFollowing] = useState(true);

  const blocks = useMemo(
    () =>
      buildRenderBlocks(
        messages,
        toolCalls,
        cwd,
        width,
        onApprove,
        onReject,
        fold,
        welcome,
      ),
    [messages, toolCalls, cwd, width, onApprove, onReject, fold, welcome],
  );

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

  const blockAtLine = useCallback(
    (contentLine: number): RenderBlock | undefined => {
      for (let index = 0; index < blocks.length; index += 1) {
        const start = offsets[index] ?? 0;
        const end = start + (heights[index] ?? 1);
        if (contentLine >= start && contentLine < end) {
          return blocks[index];
        }
      }
      return undefined;
    },
    // offsets/heights are derived from blocks and measurements every render.
    [blocks, heights, offsets],
  );

  useInput(
    (input, key) => {
      if (isMouseSequence(input)) {
        const click = parseSgrMouse(input);
        if (!click) {
          return;
        }
        if (click.button === "wheel-up") {
          scrollBy(-3);
          return;
        }
        if (click.button === "wheel-down") {
          scrollBy(3);
          return;
        }
        if (click.button !== "left" || click.release || click.motion) {
          return;
        }
        const rowInViewport = click.y - screenTopRow;
        if (rowInViewport < 0 || rowInViewport >= contentHeight) {
          return;
        }
        const target = blockAtLine(effectiveScroll + rowInViewport);
        if (target?.foldId) {
          fold.toggle(target.foldId);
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
            <MeasuredBlock key={block.id} id={block.id} onMeasure={onMeasure}>
              {block.element}
            </MeasuredBlock>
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
}

export default TranscriptViewport;
