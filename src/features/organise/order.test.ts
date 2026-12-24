// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { expect, it } from "vitest";
import { gapAt, grid, idsFor, moved, plan, spot, tilt } from "./order";

it("finds the gap under the pointer", () => {
  const g = grid(700, 140);
  expect(g.cols).toBe(4);
  expect(gapAt(g, g.left + 5, 30, 10)).toBe(0);
  expect(gapAt(g, g.left + g.cell * 1.6, 30, 10)).toBe(2);
  expect(gapAt(g, 9999, 30, 10)).toBe(4);
  expect(gapAt(g, 9999, 9999, 10)).toBe(10);
  expect(spot(g, 5)).toEqual({ x: g.left + g.cell, y: 16 + g.row });
});
it("lets sheets keep their identity", () => {
  const a = idsFor(1, 0, 3);
  plan(1, 0, 3, [2, 0, 0]);
  expect(idsFor(1, 0, 3)).toEqual(a);
  const b = idsFor(1, 1, 3);
  expect(b.slice(0, 2)).toEqual([a[2], a[0]]);
  expect(a).not.toContain(b[2]);
  expect(idsFor(1, 2, 3)).toEqual(b);
  expect(idsFor(1, 3, 4)).not.toContain(b[0]);
});
it("moves several sheets together", () => {
  expect(moved(5, new Set([0, 4]), 2)).toEqual([1, 0, 4, 2, 3]);
});
it("tilts gently", () => {
  for (let i = 0; i < 500; i++) expect(Math.abs(tilt(i))).toBeLessThan(0.7);
});
