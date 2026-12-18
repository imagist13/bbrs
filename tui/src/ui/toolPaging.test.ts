import { describe, expect, it } from "vitest";

import { paginateItems, TOOL_PAGE_SIZE } from "./toolPaging";

describe("paginateItems", () => {
  it("computes page slices for the default page size", () => {
    const total = TOOL_PAGE_SIZE * 2 + 5;
    expect(paginateItems(total, 0)).toEqual({
      page: 0,
      totalPages: 3,
      start: 0,
      end: TOOL_PAGE_SIZE,
    });
    expect(paginateItems(total, 1)).toEqual({
      page: 1,
      totalPages: 3,
      start: TOOL_PAGE_SIZE,
      end: TOOL_PAGE_SIZE * 2,
    });
    expect(paginateItems(total, 2)).toEqual({
      page: 2,
      totalPages: 3,
      start: TOOL_PAGE_SIZE * 2,
      end: total,
    });
  });

  it("clamps out-of-range pages and non-positive totals", () => {
    expect(paginateItems(0, 5)).toEqual({
      page: 0,
      totalPages: 1,
      start: 0,
      end: 0,
    });
    expect(paginateItems(10, 9, 3)).toEqual({
      page: 3,
      totalPages: 4,
      start: 9,
      end: 10,
    });
    expect(paginateItems(10, -2, 3).page).toBe(0);
  });

  it("uses a custom page size and handles exact boundaries", () => {
    expect(paginateItems(80, 1, 40)).toEqual({
      page: 1,
      totalPages: 2,
      start: 40,
      end: 80,
    });
    expect(paginateItems(80, 2, 40).page).toBe(1);
  });
});
