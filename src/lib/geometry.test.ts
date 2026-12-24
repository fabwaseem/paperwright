// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import { type Frame, lineRects, moveItems, nearestChar, parseGroups, parsePages, plan, rowAt, toPdf, toView, wordAt } from "./geometry";

const bounds = { x0: 10, y0: 20, x1: 210, y1: 320 };

describe("page space", () => {
  it.each([0, 90, 180, 270])("round-trips at %i degrees", (rotation) => {
    const f: Frame = { bounds, rotation };
    const p: [number, number] = [50, 70];
    expect(toPdf(f, toView(f, p))).toEqual(p);
  });
  it("puts the right corner at the top left", () => {
    expect(toView({ bounds, rotation: 0 }, [10, 320])).toEqual([0, 0]);
    expect(toView({ bounds, rotation: 90 }, [10, 20])).toEqual([0, 0]);
    expect(toView({ bounds, rotation: 180 }, [210, 20])).toEqual([0, 0]);
    expect(toView({ bounds, rotation: 270 }, [210, 320])).toEqual([0, 0]);
  });
});

describe("text", () => {
  const boxes = [0, 10, 5, 20, 5, 10, 10, 20, 0, -4, 5, 6, 5, -4, 10, 6];
  it("picks the line before the column", () => {
    expect(nearestChar(boxes, [40, 15])).toBe(1);
    expect(nearestChar(boxes, [6, 0])).toBe(3);
    expect(nearestChar([], [0, 0])).toBe(-1);
  });
  it("merges characters into lines", () => {
    expect(lineRects(boxes, 0, 3)).toEqual([
      { x0: 0, y0: 10, x1: 10, y1: 20 },
      { x0: 0, y0: -4, x1: 10, y1: 6 },
    ]);
  });
  it("finds words", () => {
    expect(wordAt([..."the café's end"], 6)).toEqual([4, 9]);
    expect(wordAt([..."a b"], 1)).toEqual([1, 1]);
  });
});

describe("layout", () => {
  const sizes = Array.from({ length: 1000 }, () => [595, 842] as [number, number]);
  it("keeps the first page alone in two-page view", () => {
    const p = plan(sizes, 1, true, 1400);
    expect(p.rows[0]!.pages).toHaveLength(1);
    expect(p.rows[1]!.pages.map((x) => x.index)).toEqual([1, 2]);
    expect(p.rowOf[2]).toBe(1);
    expect(p.rowOf[999]).toBe(p.rows.length - 1);
  });
  it("finds rows by offset", () => {
    const { rows } = plan(sizes, 1, false, 800);
    expect(rowAt(rows, 0)).toBe(0);
    expect(rowAt(rows, rows[500]!.top + 5)).toBe(500);
    expect(rowAt(rows, 1e9)).toBe(999);
  });
});

describe("page ranges", () => {
  it("parses", () => {
    expect(parsePages("1-3, 5, 9-", 10)).toEqual([0, 1, 2, 4, 8, 9]);
    expect(parseGroups("3-1", 5)).toEqual([[2, 1, 0]]);
  });
  it.each(["", "0", "x", "1-99", "-"])("handles %j", (s) => {
    expect(parsePages(s, 10)).toEqual(s === "-" ? [0, 1, 2, 3, 4, 5, 6, 7, 8, 9] : null);
  });
});

it("moves a stack of sheets", () => {
  expect(moveItems([..."abcdef"], new Set([1, 3]), 5).join("")).toBe("acebdf");
  expect(moveItems([..."abcdef"], new Set([4, 5]), 0).join("")).toBe("efabcd");
  expect(moveItems([..."abc"], new Set([1]), 1).join("")).toBe("abc");
});
