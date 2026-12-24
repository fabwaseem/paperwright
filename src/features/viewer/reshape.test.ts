// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { expect, it } from "vitest";
import { specFor } from "@/app/actions";
import { dragCorner, fitTo, moveBy } from "./reshape";

const spec = specFor("ink", {
  rect: { x0: 0, y0: 0, x1: 10, y1: 20 },
  points: [
    [
      [0, 0],
      [10, 20],
    ],
  ],
});
const bounds = { x0: 0, y0: 0, x1: 100, y1: 200 };

it("moves with the page's rotation in mind", () => {
  expect(moveBy(spec, { bounds, rotation: 0 }, 5, 3).rect).toEqual({ x0: 5, y0: -3, x1: 15, y1: 17 });
  expect(moveBy(spec, { bounds, rotation: 90 }, 5, 3).rect).toEqual({ x0: 3, y0: 5, x1: 13, y1: 25 });
});
it("stretches strokes with their box", () => {
  expect(fitTo(spec, { x0: 10, y0: 10, x1: 30, y1: 20 }).points).toEqual([
    [
      [10, 10],
      [30, 20],
    ],
  ]);
});
it("keeps the opposite corner still", () => {
  const b = { x0: 10, y0: 10, x1: 30, y1: 20 };
  expect(dragCorner(b, "nw", -10, -5, false)).toEqual({ x0: 0, y0: 5, x1: 30, y1: 20 });
  expect(dragCorner(b, "se", 20, 0, true)).toEqual({ x0: 10, y0: 10, x1: 50, y1: 30 });
  expect(dragCorner(b, "se", -100, -100, false)).toEqual({ x0: 10, y0: 10, x1: 16, y1: 16 });
});
