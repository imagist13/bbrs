import { useEffect, useState } from "react";

import { useOptionalFoldController } from "../folds";
import { useStableInput, isMouseOnlyInput } from "./useStableInput";
import {
  paginateItems,
  TOOL_PAGE_SIZE,
  type ToolPageSlice,
} from "../toolPaging";

export interface UseToolPagerOptions {
  requestId?: string;
  totalItems: number;
  expanded: boolean;
  pageSize?: number;
}

/**
 * Page state for an expanded tool detail. Only the currently active tool
 * responds to ctrl+n / ctrl+p so multiple expanded tools do not page together.
 */
export function useToolPager({
  requestId,
  totalItems,
  expanded,
  pageSize = TOOL_PAGE_SIZE,
}: UseToolPagerOptions): ToolPageSlice {
  const fold = useOptionalFoldController();
  const [page, setPage] = useState(0);
  const totalPages = Math.max(1, Math.ceil(Math.max(0, totalItems) / pageSize));
  const isActive =
    expanded &&
    requestId !== undefined &&
    fold?.activeToolId === requestId &&
    totalPages > 1;

  useEffect(() => {
    setPage(0);
  }, [requestId, expanded, totalPages]);

  useStableInput(
    (input, key) => {
      if (isMouseOnlyInput(input)) {
        return;
      }
      if (!key.ctrl) {
        return;
      }
      const lower = input.toLowerCase();
      const isNext = lower === "n" || input.charCodeAt(0) === 14;
      const isPrevious = lower === "p" || input.charCodeAt(0) === 16;
      if (isNext) {
        setPage((current) => Math.min(totalPages - 1, current + 1));
      } else if (isPrevious) {
        setPage((current) => Math.max(0, current - 1));
      }
    },
    { isActive },
  );

  return paginateItems(totalItems, page, pageSize);
}
