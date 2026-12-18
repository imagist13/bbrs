/** Logical output rows rendered per tool detail page when expanded. */
export const TOOL_PAGE_SIZE = 40;

export interface ToolPageSlice {
  page: number;
  totalPages: number;
  start: number;
  end: number;
}

export function paginateItems(
  totalItems: number,
  page: number,
  pageSize: number = TOOL_PAGE_SIZE,
): ToolPageSlice {
  const size = Math.max(1, pageSize);
  const total = Math.max(0, totalItems);
  const totalPages = Math.max(1, Math.ceil(total / size));
  const clampedPage = Math.min(Math.max(0, page), totalPages - 1);
  const start = clampedPage * size;
  const end = Math.min(total, start + size);
  return { page: clampedPage, totalPages, start, end };
}
