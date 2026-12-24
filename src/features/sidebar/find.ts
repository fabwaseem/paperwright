// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { goTo } from "@/app/actions";
import { app, noFind, setFind } from "@/app/store";
import { type Hit, ipc, toError } from "@/lib/ipc";

let job = "";

export async function runFind(key: number, text: string, exact: boolean, whole: boolean) {
  if (job) void ipc.stop(job);
  if (!text.trim()) return clearFind(key);
  const mine = crypto.randomUUID();
  job = mine;
  const start = app().views[key]?.page ?? 0;
  const hits: Hit[] = [];
  setFind(key, { ...noFind, text, case: exact, whole, busy: true, searched: true });
  let shown = false;
  try {
    await ipc.find(key, mine, { for: "text", text, case: exact, whole }, (m) => {
      if (job !== mine) return;
      hits.push(...m.hits);
      setFind(key, { hits: [...hits] });
      // Jump to the first match at or after the page in view.
      const i = hits.findIndex((h) => h.page >= start);
      if (!shown && i >= 0) {
        shown = true;
        showHit(key, i);
      }
    });
    if (job === mine && !shown && hits.length) showHit(key, 0);
  } catch (e) {
    const x = toError(e);
    if (job === mine && x.code !== "cancelled") setFind(key, { error: x });
  } finally {
    if (job === mine) {
      job = "";
      setFind(key, { busy: false });
    }
  }
}
export function clearFind(key: number) {
  if (job) void ipc.stop(job);
  job = "";
  setFind(key, noFind);
}
export function showHit(key: number, i: number) {
  const h = app().finds[key]?.hits[i];
  if (!h) return;
  setFind(key, { at: i });
  goTo(h.page, h.rects[0]);
}
export function stepHit(key: number, by: number) {
  const f = app().finds[key];
  if (f?.hits.length) showHit(key, (f.at + by + f.hits.length) % f.hits.length);
}
