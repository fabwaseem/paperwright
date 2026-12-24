// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { create } from "zustand";
import { moved } from "@/features/organise/order";
import { ipc } from "@/lib/ipc";
import { arrange, edit, pagesMoved } from "./actions";
import { activeDoc, app, set, setView } from "./store";

/** Sheets in the hand. They can be carried to another document's tab. */
interface Drag {
  on: boolean;
  /** The document they came from, or null for files from outside. */
  from: number | null;
  pages: number[];
  x: number;
  y: number;
  /** Gap they would land in, counted among the sheets left lying. */
  at: number | null;
  /** New order on show while the edit is running. */
  pending: { key: number; rev: number; order: number[] } | null;
}
const idle = { on: false, from: null, pages: [], x: 0, y: 0, at: null };
export const useDrag = create<Drag>(() => ({ ...idle, pending: null }));

let timer = 0;
/** Holding sheets over a tab for a moment opens that document. */
export function hover(key: number | null) {
  clearTimeout(timer);
  if (key === null || key === app().active) return;
  timer = window.setTimeout(() => {
    if (!useDrag.getState().on) return;
    setView(key, { mode: "organise", tool: "select", sheets: new Set(), picked: null });
    set({ active: key });
  }, 450);
}

export function pickUp(from: number, pages: number[], x: number, y: number) {
  useDrag.setState({ on: true, from, pages, x, y, at: null });
  const move = (e: PointerEvent) => useDrag.setState({ x: e.clientX, y: e.clientY });
  const end = (e?: Event) => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", end);
    window.removeEventListener("pointercancel", cancel);
    window.removeEventListener("keydown", esc, true);
    clearTimeout(timer);
    if (e) void drop();
    else useDrag.setState(idle);
  };
  const cancel = () => end();
  const esc = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    end();
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", end);
  window.addEventListener("pointercancel", cancel);
  window.addEventListener("keydown", esc, true);
}

async function drop() {
  const { from, pages, at } = useDrag.getState();
  const d = activeDoc();
  if (!d || at === null || from === null) return useDrag.setState(idle);
  if (from !== d.key) {
    useDrag.setState(idle);
    if (await edit(ipc.insertFrom(d.key, from, pages, at))) {
      pagesMoved(d.key);
      setView(d.key, { sheets: new Set(pages.map((_, i) => at + i)) });
    }
    return;
  }
  await place(d.key, new Set(pages), at);
}

/** Put the picked sheets down in the gap `at`, counted among the others. */
export async function place(key: number, picked: Set<number>, at: number) {
  const d = app().docs.find((x) => x.key === key);
  if (!d) return;
  const rest = d.pages.map((_, i) => i).filter((i) => !picked.has(i));
  const before = rest[at] ?? d.pages.length;
  const order = moved(d.pages.length, picked, before);
  useDrag.setState(idle);
  if (order.every((v, i) => v === i)) return;
  useDrag.setState({ pending: { key, rev: d.rev, order } });
  const n = picked.size;
  const r = await arrange(
    key,
    order.map((from) => ({ from, turn: 0 })),
    n === 1 ? "Move page" : `Move ${n} pages`,
  );
  useDrag.setState({ pending: null });
  if (r) setView(key, { sheets: new Set(order.flatMap((o, i) => (picked.has(o) ? [i] : []))) });
}
