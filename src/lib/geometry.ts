// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { Rect } from "./ipc";

/** Where a page sits: its visible box in PDF space and how far it is turned. */
export interface Frame {
  bounds: Rect;
  rotation: number;
}
export type Point = [number, number];

/** PDF space (points, y up, unrotated) to view space (points, y down, as seen). */
export function toView({ bounds: b, rotation }: Frame, [x, y]: Point): Point {
  switch (rotation) {
    case 90:
      return [y - b.y0, x - b.x0];
    case 180:
      return [b.x1 - x, y - b.y0];
    case 270:
      return [b.y1 - y, b.x1 - x];
    default:
      return [x - b.x0, b.y1 - y];
  }
}

export function toPdf({ bounds: b, rotation }: Frame, [x, y]: Point): Point {
  switch (rotation) {
    case 90:
      return [b.x0 + y, b.y0 + x];
    case 180:
      return [b.x1 - x, b.y0 + y];
    case 270:
      return [b.x1 - y, b.y1 - x];
    default:
      return [b.x0 + x, b.y1 - y];
  }
}

export const rect = (a: Point, b: Point): Rect => ({
  x0: Math.min(a[0], b[0]),
  y0: Math.min(a[1], b[1]),
  x1: Math.max(a[0], b[0]),
  y1: Math.max(a[1], b[1]),
});
export const rectToView = (f: Frame, r: Rect): Rect => rect(toView(f, [r.x0, r.y0]), toView(f, [r.x1, r.y1]));
export const rectToPdf = (f: Frame, r: Rect): Rect => rect(toPdf(f, [r.x0, r.y0]), toPdf(f, [r.x1, r.y1]));
export const width = (r: Rect) => r.x1 - r.x0;
export const height = (r: Rect) => r.y1 - r.y0;
export const contains = (r: Rect, [x, y]: Point) => x >= r.x0 && x <= r.x1 && y >= r.y0 && y <= r.y1;
export const union = (a: Rect, b: Rect): Rect => ({
  x0: Math.min(a.x0, b.x0),
  y0: Math.min(a.y0, b.y0),
  x1: Math.max(a.x1, b.x1),
  y1: Math.max(a.y1, b.y1),
});
export const shift = (r: Rect, dx: number, dy: number): Rect => ({ x0: r.x0 + dx, y0: r.y0 + dy, x1: r.x1 + dx, y1: r.y1 + dy });

/** The character nearest to a point: same line first, then the closest along it. */
export function nearestChar(boxes: number[], [x, y]: Point): number {
  let best = -1;
  let score = Number.POSITIVE_INFINITY;
  for (let i = 0; i * 4 < boxes.length; i++) {
    const [a, b, c, d] = [boxes[i * 4]!, boxes[i * 4 + 1]!, boxes[i * 4 + 2]!, boxes[i * 4 + 3]!];
    if (c - a <= 0 && d - b <= 0) continue;
    const dx = x < a ? a - x : x > c ? x - c : 0;
    const dy = y < b ? b - y : y > d ? y - d : 0;
    const s = dx + dy * 12;
    if (s < score) {
      score = s;
      best = i;
      if (s === 0) break;
    }
  }
  return best;
}

/** Boxes for a range of characters, one per line of text. */
export function lineRects(boxes: number[], from: number, to: number): Rect[] {
  const out: Rect[] = [];
  for (let i = Math.max(0, from); i <= to && i * 4 < boxes.length; i++) {
    const r: Rect = { x0: boxes[i * 4]!, y0: boxes[i * 4 + 1]!, x1: boxes[i * 4 + 2]!, y1: boxes[i * 4 + 3]! };
    if (width(r) <= 0 && height(r) <= 0) continue;
    const l = out.at(-1);
    if (l) {
      const over = Math.min(l.y1, r.y1) - Math.max(l.y0, r.y0);
      const overV = Math.min(l.x1, r.x1) - Math.max(l.x0, r.x0);
      const row = over > 0.4 * Math.min(height(l), height(r)) && r.x0 > l.x0 - 1;
      const column = overV > 0.4 * Math.min(width(l), width(r)) && height(l) > width(l);
      if (row || column) {
        out[out.length - 1] = union(l, r);
        continue;
      }
    }
    out.push(r);
  }
  return out;
}

export function wordAt(text: string[], i: number): [number, number] {
  const word = (c: string | undefined) => !!c && /[\p{L}\p{N}_'’-]/u.test(c);
  if (!word(text[i])) return [i, i];
  let a = i;
  let b = i;
  while (word(text[a - 1])) a--;
  while (word(text[b + 1])) b++;
  return [a, b];
}

/** Pixels per point at 100 %. */
export const UNIT = 96 / 72;

export interface Row {
  top: number;
  height: number;
  pages: { index: number; left: number; w: number; h: number }[];
}
export interface Plan {
  rows: Row[];
  width: number;
  height: number;
  /** Row that holds each page. */
  rowOf: number[];
}

/** Lay pages out in rows of one or two. All results are CSS pixels. */
/** Space between two facing pages. */
export const GAP = 4;

export function plan(sizes: [number, number][], scale: number, two: boolean, viewport: number, gap = 14, pad = 20): Plan {
  const rows: Row[] = [];
  const rowOf: number[] = [];
  let top = pad;
  let wide = 0;
  for (let i = 0; i < sizes.length; ) {
    // A book opens with its first page alone on the right.
    const n = two && i > 0 && i + 1 < sizes.length ? 2 : 1;
    const items = sizes.slice(i, i + n).map(([w, h], k) => ({ index: i + k, left: 0, w: w * scale, h: h * scale }));
    const total = items.reduce((s, p) => s + p.w, 0) + (n - 1) * GAP;
    const h = Math.max(...items.map((p) => p.h));
    wide = Math.max(wide, total);
    for (const p of items) rowOf.push(rows.length + 0 * p.index);
    rows.push({ top, height: h, pages: items });
    top += h + gap;
    i += n;
  }
  const w = Math.max(viewport, wide + pad * 2);
  for (const r of rows) {
    const total = r.pages.reduce((s, p) => s + p.w, 0) + (r.pages.length - 1) * GAP;
    let left = (w - total) / 2;
    for (const p of r.pages) {
      p.left = left;
      left += p.w + GAP;
    }
  }
  return { rows, width: w, height: top - gap + pad, rowOf };
}

/** Index of the row at a scroll offset. */
export function rowAt(rows: Row[], y: number): number {
  let lo = 0;
  let hi = rows.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (rows[mid]!.top <= y) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}

/** "1-3, 5" to zero-based page numbers. Returns null when it does not parse. */
export function parsePages(s: string, total: number): number[] | null {
  const groups = parseGroups(s, total);
  return groups && [...new Set(groups.flat())];
}

export function parseGroups(s: string, total: number): number[][] | null {
  const parts = s.split(/[,;]/).filter((p) => p.trim());
  if (!parts.length) return null;
  const out: number[][] = [];
  for (const p of parts) {
    const m = /^\s*(\d+)?\s*(?:([-–])\s*(\d+)?)?\s*$/.exec(p);
    if (!m || (!m[1] && !m[2])) return null;
    const a = m[1] ? Number(m[1]) : 1;
    const b = m[2] ? (m[3] ? Number(m[3]) : total) : a;
    if (a < 1 || b < 1 || a > total || b > total) return null;
    const lo = Math.min(a, b);
    const run = Array.from({ length: Math.abs(b - a) + 1 }, (_, i) => lo - 1 + i);
    out.push(a <= b ? run : run.reverse());
  }
  return out;
}

/** The new order after dragging `picked` items to stand before position `at`. */
export function moveItems<T>(items: T[], picked: Set<number>, at: number): T[] {
  const moving = items.filter((_, i) => picked.has(i));
  const before = items.filter((_, i) => i < at && !picked.has(i));
  const after = items.filter((_, i) => i >= at && !picked.has(i));
  return [...before, ...moving, ...after];
}
