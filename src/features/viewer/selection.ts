// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { attempt } from "@/app/actions";
import { queries } from "@/app/query";
import { activeDoc, setView, type TextSel, toast, viewOf } from "@/app/store";
import { lineRects } from "@/lib/geometry";
import { type DocState, ipc, type Layer, type Rect } from "@/lib/ipc";

export const layerKey = (d: DocState, page: number) => ["doc", d.key, "layer", page, d.rev];
export const cachedLayer = (d: DocState, page: number) => queries.getQueryData<Layer>(layerKey(d, page));
export const fetchLayer = (d: DocState, page: number) =>
  queries.fetchQuery({ queryKey: layerKey(d, page), queryFn: () => ipc.layer(d.key, page) });

/** First and last character, in reading order. */
export function ordered(s: TextSel): TextSel {
  const { from: a, to: b } = s;
  return a.page < b.page || (a.page === b.page && a.i <= b.i) ? s : { from: b, to: a };
}
export function rangeOn(s: TextSel, page: number, count: number): [number, number] | null {
  const { from, to } = ordered(s);
  if (page < from.page || page > to.page) return null;
  return [page === from.page ? from.i : 0, page === to.page ? to.i : count - 1];
}
export function rectsOn(s: TextSel, page: number, layer: Layer): Rect[] {
  const r = rangeOn(s, page, layer.text.text.length);
  return r ? lineRects(layer.text.boxes, r[0], r[1]) : [];
}

export async function selectedText(d: DocState, s: TextSel): Promise<string> {
  const { from, to } = ordered(s);
  const out: string[] = [];
  for (let p = from.page; p <= to.page; p++) {
    const l = await fetchLayer(d, p);
    const r = rangeOn(s, p, l.text.text.length);
    if (r) out.push(l.text.text.slice(r[0], r[1] + 1).join(""));
  }
  return out.join("\n").replace(/\r\n?/g, "\n").trim();
}
export async function copySelection() {
  const d = activeDoc();
  const s = d && viewOf(d.key).sel;
  if (!d || !s) return;
  if (!d.canCopy) {
    toast({
      tone: "info",
      title: "The author of this PDF does not allow copying text.",
      body: "Open it with the owner password to lift this limit.",
    });
    return;
  }
  const t = await attempt(selectedText(d, s));
  if (!t) return;
  await navigator.clipboard.writeText(t);
  toast({ tone: "ok", title: "Copied" });
}
export async function selectAll() {
  const d = activeDoc();
  if (!d) return;
  const last = d.pages.length - 1;
  const l = await attempt(fetchLayer(d, last));
  if (l) setView(d.key, { sel: { from: { page: 0, i: 0 }, to: { page: last, i: Math.max(0, l.text.text.length - 1) } } });
}
