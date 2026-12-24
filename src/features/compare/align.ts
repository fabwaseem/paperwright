// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { Plan } from "@/lib/geometry";
import type { Change, Comparison, Reviewed, Verdict } from "@/lib/ipc";

/** Heights that belong together, in pixels from the top: old side, new side. */
export type Pairs = [number, number][];

const at = (p: Plan, page: number, y: number) => {
  const r = p.rows[p.rowOf[page] ?? -1];
  return r ? r.top + y * r.height : 0;
};

/** Turn matching places on pages into matching scroll heights for the two layouts. */
export function pairs(old: Plan, next: Plan, anchors: Comparison["anchors"]): Pairs {
  const v: Pairs = [[0, 0]];
  for (const [p, y, q, z] of anchors) {
    const n: [number, number] = [at(old, p, y), at(next, q, z)];
    const l = v.at(-1);
    if (l && n[0] > l[0] && n[1] > l[1]) v.push(n);
  }
  const l = v.at(-1) ?? [0, 0];
  v.push([Math.max(l[0] + 1, old.height), Math.max(l[1] + 1, next.height)]);
  return v;
}

/** Where a height on one side sits on the other. `from` is 0 for the old side. */
export function across(v: Pairs, y: number, from: 0 | 1): number {
  const to = from ? 0 : 1;
  let [a, b] = [0, v.length - 1];
  while (b - a > 1) {
    const m = (a + b) >> 1;
    if ((v[m]?.[from] ?? 0) <= y) a = m;
    else b = m;
  }
  const [p, q] = [v[a], v[b]];
  if (!p || !q || q[from] === p[from]) return p?.[to] ?? 0;
  const t = Math.max(0, Math.min(1, (y - p[from]) / (q[from] - p[from])));
  return p[to] + t * (q[to] - p[to]);
}

/** Changes a reader should not miss: amounts, dates, limits, duties, and what words cannot show. */
export const isKey = (c: Change) => c.matters.length > 0 || c.kind === "picture" || c.kind === "field";

export interface Mark {
  verdict: Verdict;
  note: string;
}
export type Marks = Record<string, Mark>;
/** Names a change by what it says and where, so notes find it again next time. */
export const idOf = (c: Change) =>
  [c.kind, c.at[0][0], c.at[0][1].toFixed(3), c.at[1][0], c.at[1][1].toFixed(3), c.before, c.after].join("|");

export const reviewed = (list: Change[], marks: Marks): Reviewed[] =>
  list.map((change) => ({ change, verdict: marks[idOf(change)]?.verdict ?? "open", note: marks[idOf(change)]?.note ?? "" }));

/** Read notes back without trusting them. */
export function parseMarks(body: string | null): Marks {
  try {
    const v = JSON.parse(body ?? "{}") as Record<string, Partial<Mark>>;
    const out: Marks = {};
    for (const [k, m] of Object.entries(v))
      if (m && typeof m === "object")
        out[k] = {
          verdict: m.verdict === "fine" || m.verdict === "raise" ? m.verdict : "open",
          note: typeof m.note === "string" ? m.note : "",
        };
    return out;
  } catch {
    return {};
  }
}
