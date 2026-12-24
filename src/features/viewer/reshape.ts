// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { type Frame, height, type Point, rect, toPdf, width } from "@/lib/geometry";
import type { Annot, Rect, Spec } from "@/lib/ipc";

/** Everything in a comment that has a position, passed through `f`. */
function mapSpec(a: Spec, f: (p: Point) => Point): Spec {
  const r = (x: Rect) => rect(f([x.x0, x.y0]), f([x.x1, x.y1]));
  return { ...a, rect: r(a.rect), quads: a.quads.map(r), points: a.points.map((s) => s.map(f)) };
}
export function moveBy(a: Spec, frame: Frame, dx: number, dy: number): Spec {
  const [x0, y0] = toPdf(frame, [0, 0]);
  const [x1, y1] = toPdf(frame, [dx, dy]);
  return mapSpec(a, ([x, y]) => [x + x1 - x0, y + y1 - y0]);
}
export function fitTo(a: Spec, to: Rect): Spec {
  const from = a.rect;
  const kx = width(to) / (width(from) || 1);
  const ky = height(to) / (height(from) || 1);
  return mapSpec(a, ([x, y]) => [to.x0 + (x - from.x0) * kx, to.y0 + (y - from.y0) * ky]);
}
export function specOf({ id: _i, subtype: _s, locked: _l, ...spec }: Annot): Spec {
  return spec;
}
export type Corner = "nw" | "ne" | "sw" | "se";
/** Drag a corner of a box in view space, keeping a smallest size and, if asked, its shape. */
export function dragCorner(b: Rect, c: Corner, dx: number, dy: number, keep: boolean): Rect {
  const w = Math.max(6, width(b) + (c.endsWith("e") ? dx : -dx));
  let h = Math.max(6, height(b) + (c.startsWith("s") ? dy : -dy));
  if (keep) h = (w * height(b)) / width(b);
  const x0 = c.endsWith("e") ? b.x0 : b.x1 - w;
  const y0 = c.startsWith("s") ? b.y0 : b.y1 - h;
  return { x0, y0, x1: x0 + w, y1: y0 + h };
}
