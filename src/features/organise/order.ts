// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { moveItems } from "@/lib/geometry";

/** Sheet identities follow their pages through edits, so sheets move instead of reloading. */
const sheets = new Map<number, { rev: number; ids: number[]; next: number[] | null }>();
let fresh = 1;

export function idsFor(key: number, rev: number, count: number): number[] {
  const s = sheets.get(key);
  if (s) {
    if (s.rev !== rev && s.next?.length === count) s.ids = s.next;
    if (s.rev !== rev) s.next = null;
    s.rev = rev;
    if (s.ids.length === count) return s.ids;
  }
  const ids = Array.from({ length: count }, () => fresh++);
  sheets.set(key, { rev, ids, next: null });
  return ids;
}
/** Say which old page each new page comes from (-1 for a new one), just before an edit. */
export function plan(key: number, rev: number, count: number, from: number[]) {
  const ids = idsFor(key, rev, count);
  const used = new Set<number>();
  const next = from.map((f) => {
    const id = ids[f];
    if (id === undefined || used.has(id)) return fresh++;
    used.add(id);
    return id;
  });
  const s = sheets.get(key);
  if (s) s.next = next;
}
export const moved = (n: number, picked: Set<number>, at: number) =>
  moveItems(
    Array.from({ length: n }, (_, i) => i),
    picked,
    at,
  );

export interface Grid {
  cols: number;
  cell: number;
  row: number;
  left: number;
}
export function grid(width: number, size: number): Grid {
  const cell = size + Math.max(26, Math.round(size * 0.17));
  const cols = Math.max(1, Math.floor((width - 32) / cell));
  return { cols, cell, row: size * 1.42 + 46, left: (width - cols * cell) / 2 };
}
/** Where a stack let go at this point would land: a position from 0 to `count`. */
export function gapAt(g: Grid, x: number, y: number, count: number): number {
  const r = Math.max(0, Math.floor((y - 16) / g.row));
  const c = Math.max(0, Math.min(g.cols, Math.round((x - g.left) / g.cell)));
  return Math.max(0, Math.min(count, r * g.cols + c));
}
export const spot = (g: Grid, i: number) => ({ x: g.left + (i % g.cols) * g.cell, y: 16 + Math.floor(i / g.cols) * g.row });
/** Loose sheets never lie quite straight. The same sheet always lies the same way. */
export const tilt = (id: number) => (((id * 7919) % 13) - 6) / 10;
