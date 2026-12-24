// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { type PointerEvent as PE, type RefObject, useEffect, useRef, useState } from "react";
import { addAnnot, attempt, changed, edit, goTo, setMarks, setTool, specFor } from "@/app/actions";
import { cachedAnnots } from "@/app/query";
import { activeDoc, app, set, setView, type TextSel, type Tool, toast, viewOf } from "@/app/store";
import {
  contains,
  height,
  nearestChar,
  type Plan,
  type Point,
  rect,
  rectToPdf,
  rectToView,
  rowAt,
  toPdf,
  width,
  wordAt,
} from "@/lib/geometry";
import { type Annot, type DocState, ipc, type Rect } from "@/lib/ipc";
import { type Corner, dragCorner, fitTo, moveBy, specOf } from "./reshape";
import { cachedLayer, fetchLayer, ordered, rectsOn } from "./selection";

export interface Draft {
  page: number;
  tool: Tool;
  a: Point;
  b: Point;
  strokes: Point[][];
}
export interface Ghost {
  page: number;
  rect: Rect;
}
export interface Writing {
  page: number;
  /** In view space. */
  rect: Rect;
  annot: Annot | null;
}
type Act =
  | {
      t: "text";
      tool: Tool;
      from: { page: number; i: number } | null;
      hit: Annot | null;
      page: number;
      at: Point;
      x: number;
      y: number;
      moved: boolean;
    }
  | { t: "shape"; draft: Draft }
  | { t: "ink"; page: number }
  | { t: "move"; page: number; annot: Annot; start: Point; base: Rect; corner: Corner | null; rect: Rect; moved: boolean }
  | null;

const markup = (t: Tool | string) => t === "highlight" || t === "underline" || t === "strike";
const shaped = (t: Tool) => t === "rect" || t === "ellipse" || t === "line" || t === "arrow" || t === "area" || t === "text";
/** New pictures need a moment to arrive; keep the drawing until then. */
const settle = (f: () => void) => setTimeout(f, 160);

export function usePen(doc: DocState, box: RefObject<HTMLDivElement | null>, layout: RefObject<Plan>, px: number) {
  const [draft, setDraft] = useState<Draft | null>(null);
  const [ghost, setGhost] = useState<Ghost | null>(null);
  const [writing, setWriting] = useState<Writing | null>(null);
  const [over, setOver] = useState("");
  const act = useRef<Act>(null);
  const ink = useRef<{ page: number; strokes: Point[][]; timer: number } | null>(null);
  const tool = viewOf(doc.key).tool;

  /** The page under the pointer, or the nearest one, and the spot on it in points. */
  const locate = (e: { clientX: number; clientY: number }) => {
    const el = box.current;
    if (!el) return null;
    const b = el.getBoundingClientRect();
    const [x, y] = [e.clientX - b.left + el.scrollLeft, e.clientY - b.top + el.scrollTop];
    const row = layout.current.rows[rowAt(layout.current.rows, y)];
    const p = row?.pages.findLast((q) => q.left <= x) ?? row?.pages[0];
    if (!row || !p) return null;
    const at: Point = [(x - p.left) / px, (y - row.top - (row.height - p.h) / 2) / px];
    return { page: p.index, at, inside: at[0] >= 0 && at[1] >= 0 && at[0] <= p.w / px && at[1] <= p.h / px };
  };
  const charAt = (page: number, at: Point) => {
    const l = cachedLayer(doc, page);
    if (!l) return null;
    const i = nearestChar(l.text.boxes, toPdf(l, at));
    return i < 0 ? null : { page, i };
  };
  const annotAt = (page: number, at: Point): Annot | null => {
    const l = cachedLayer(doc, page);
    const list = cachedAnnots(doc.key, doc.rev, page);
    if (!l || !list) return null;
    const near = 3 / px;
    const on = (r: Rect) => contains({ x0: r.x0 - near, y0: r.y0 - near, x1: r.x1 + near, y1: r.y1 + near }, at);
    return list.findLast((a) => (a.quads.length ? a.quads.some((q) => on(rectToView(l, q))) : on(rectToView(l, a.rect)))) ?? null;
  };

  const finishInk = () => {
    const i = ink.current;
    if (!i) return;
    clearTimeout(i.timer);
    ink.current = null;
    const l = cachedLayer(doc, i.page);
    if (!l || activeDoc()?.key !== doc.key) return setDraft(null);
    const points = i.strokes.map((s) => s.map((p) => toPdf(l, p)));
    void addAnnot(i.page, specFor("ink", { points }), false).then(() => settle(() => setDraft((d) => (ink.current ? d : null))));
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: a change of tool ends the drawing
  useEffect(() => {
    if (tool !== "ink") finishInk();
    setGhost(null);
  }, [tool]);

  const finishShape = (d: Draft) => {
    const l = cachedLayer(doc, d.page);
    if (!l) return setDraft(null);
    const r = rect(d.a, d.b);
    const small = width(r) < 3 && height(r) < 3;
    if (d.tool === "area") {
      setDraft(null);
      if (width(r) >= 3 && height(r) >= 3) setMarks(doc.key, [...viewOf(doc.key).marks, { page: d.page, rect: rectToPdf(l, r) }]);
      return;
    }
    if (d.tool === "text") {
      setDraft(null);
      const size = app().styles.text?.fontSize ?? 12;
      const [pw = 595] = doc.pages[d.page] ?? [];
      const x1 = small ? Math.min(pw - 12, d.a[0] + 200) : r.x1;
      setWriting({ page: d.page, rect: { ...r, x1: Math.max(x1, r.x0 + 40), y1: Math.max(r.y1, r.y0 + size * 1.7) }, annot: null });
      return;
    }
    if (small) return setDraft(null);
    const line = d.tool === "line" || d.tool === "arrow";
    const spec = specFor(d.tool as "rect", line ? { points: [[toPdf(l, d.a), toPdf(l, d.b)]] } : { rect: rectToPdf(l, r) });
    void addAnnot(d.page, spec).then(() => settle(() => setDraft(null)));
    setTool("select");
  };

  const finishText = async (sel: TextSel, t: Tool) => {
    const { from, to } = ordered(sel);
    if (t === "words") {
      const marks = [...viewOf(doc.key).marks];
      for (let p = from.page; p <= to.page; p++)
        marks.push(...rectsOn(sel, p, await fetchLayer(doc, p)).map((r) => ({ page: p, rect: r })));
      setMarks(doc.key, marks);
    } else await markText(t as "highlight", sel);
    setView(doc.key, { sel: null });
  };

  const down = (e: PE<HTMLDivElement>) => {
    const t = e.target as HTMLElement;
    if (e.button !== 0 || t.closest("[data-own]")) return;
    const el = box.current;
    // Leave the scroll bars alone.
    if (!el || e.clientX > el.getBoundingClientRect().left + el.clientWidth || e.clientY > el.getBoundingClientRect().top + el.clientHeight)
      return;
    const w = locate(e);
    const v = viewOf(doc.key);
    if (!w) return;
    if (writing) (document.activeElement as HTMLElement | null)?.blur();
    const l = cachedLayer(doc, w.page);
    const corner = t.closest<HTMLElement>("[data-corner]")?.dataset.corner as Corner | undefined;
    el.setPointerCapture(e.pointerId);
    if (v.tool === "select") {
      const list = cachedAnnots(doc.key, doc.rev, w.page);
      const hit = corner ? (list?.find((a) => a.id === v.picked?.id) ?? null) : w.inside ? annotAt(w.page, w.at) : null;
      const movable = hit && l && !hit.locked && !hit.quads.length && doc.canAnnotate && (v.mode === "comment" || v.mode === "fill");
      if (hit && movable) {
        const base = rectToView(l, hit.rect);
        act.current = { t: "move", page: w.page, annot: hit, start: w.at, base, corner: corner ?? null, rect: base, moved: false };
        return;
      }
      if (v.mode === "edit") return;
      act.current = {
        t: "text",
        tool: "select",
        from: charAt(w.page, w.at),
        hit,
        page: w.page,
        at: w.at,
        x: e.clientX,
        y: e.clientY,
        moved: false,
      };
      if (e.shiftKey && v.sel && act.current.from) setView(doc.key, { sel: { from: v.sel.from, to: act.current.from } });
      return;
    }
    if (markup(v.tool) || v.tool === "words") {
      act.current = {
        t: "text",
        tool: v.tool,
        from: charAt(w.page, w.at),
        hit: null,
        page: w.page,
        at: w.at,
        x: e.clientX,
        y: e.clientY,
        moved: false,
      };
      return;
    }
    if (!w.inside || !l) return;
    if (shaped(v.tool)) {
      const d: Draft = { page: w.page, tool: v.tool, a: w.at, b: w.at, strokes: [] };
      act.current = { t: "shape", draft: d };
      setDraft(d);
    } else if (v.tool === "ink") {
      if (ink.current && ink.current.page !== w.page) finishInk();
      ink.current ??= { page: w.page, strokes: [], timer: 0 };
      clearTimeout(ink.current.timer);
      ink.current.strokes.push([w.at]);
      act.current = { t: "ink", page: w.page };
      setDraft({ page: w.page, tool: "ink", a: w.at, b: w.at, strokes: ink.current.strokes.map((s) => [...s]) });
    } else if (v.tool === "note") {
      const r = rectToPdf(l, { x0: w.at[0] - 10, y0: w.at[1] - 10, x1: w.at[0] + 10, y1: w.at[1] + 10 });
      setTool("select");
      void addAnnot(w.page, specFor("note", { rect: r }));
    } else if (v.tool === "stamp") {
      void addAnnot(w.page, specFor("stamp", { rect: rectToPdf(l, stampBox(w.at)), text: app().stamp }));
      setTool("select");
    } else if (v.tool === "sign") {
      const s = app().signing;
      if (!s) return;
      const r = signBox(w.at, s.aspect);
      setTool("select");
      void attempt(ipc.sign(doc.key, w.page, rectToPdf(l, r), s.art, s.color)).then((m) => {
        if (!m) return;
        changed(m.state, true);
        setView(doc.key, { mode: "fill", picked: { page: w.page, id: m.id } });
      });
    }
  };

  const move = (e: PE<HTMLDivElement>) => {
    const a = act.current;
    const v = viewOf(doc.key);
    if (!a) {
      const w = locate(e);
      if (!w) return;
      if ((v.tool === "sign" || v.tool === "stamp") && w.inside) {
        setGhost({ page: w.page, rect: v.tool === "stamp" ? stampBox(w.at) : signBox(w.at, app().signing?.aspect ?? 3) });
        return;
      }
      if (v.tool !== "select") return;
      const l = cachedLayer(doc, w.page);
      let c = "";
      if (l && w.inside) {
        const p = toPdf(l, w.at);
        const hit = annotAt(w.page, w.at);
        if (hit && !hit.quads.length && !hit.locked && (v.mode === "comment" || v.mode === "fill")) c = "move";
        else if (hit || l.links.some((k) => contains(k.rect, p))) c = "pointer";
        else if (v.mode !== "edit" && l.text.boxes.length) {
          const i = nearestChar(l.text.boxes, p);
          const b = l.text.boxes.slice(i * 4, i * 4 + 4) as [number, number, number, number];
          if (contains({ x0: b[0] - 3, y0: b[1] - 1, x1: b[2] + 3, y1: b[3] + 1 }, p)) c = "text";
        }
      }
      setOver(c);
      return;
    }
    const w = locate(e);
    if (!w) return;
    if (a.t === "text") {
      if (!a.moved && Math.hypot(e.clientX - a.x, e.clientY - a.y) < 4) return;
      a.moved = true;
      const to = charAt(w.page, w.at);
      a.from ??= to;
      if (a.from && to) setView(doc.key, { sel: { from: a.from, to }, picked: null });
      const el = box.current;
      if (el) {
        const b = el.getBoundingClientRect();
        if (e.clientY > b.bottom - 24) el.scrollTop += 18;
        else if (e.clientY < b.top + 24) el.scrollTop -= 18;
      }
    } else if (a.t === "shape") {
      const d = a.draft;
      let [x, y] = w.page === d.page ? w.at : d.b;
      if (e.shiftKey && (d.tool === "rect" || d.tool === "ellipse")) {
        const s = Math.max(Math.abs(x - d.a[0]), Math.abs(y - d.a[1]));
        [x, y] = [d.a[0] + Math.sign(x - d.a[0]) * s, d.a[1] + Math.sign(y - d.a[1]) * s];
      } else if (e.shiftKey && (d.tool === "line" || d.tool === "arrow")) {
        const len = Math.hypot(x - d.a[0], y - d.a[1]);
        const turn = (Math.round(Math.atan2(y - d.a[1], x - d.a[0]) / (Math.PI / 4)) * Math.PI) / 4;
        [x, y] = [d.a[0] + Math.cos(turn) * len, d.a[1] + Math.sin(turn) * len];
      }
      a.draft = { ...d, b: [x, y] };
      setDraft(a.draft);
    } else if (a.t === "ink") {
      const s = ink.current?.strokes.at(-1);
      const last = s?.at(-1);
      if (!s || !last || w.page !== a.page || Math.hypot(w.at[0] - last[0], w.at[1] - last[1]) < 0.8) return;
      s.push(w.at);
      setDraft((d) => d && { ...d, strokes: (ink.current?.strokes ?? []).map((x) => [...x]) });
    } else {
      const [dx, dy] = [w.at[0] - a.start[0], w.at[1] - a.start[1]];
      if (w.page !== a.page || (!a.moved && Math.hypot(dx, dy) * px < 3)) return;
      a.moved = true;
      const keep = a.annot.kind === "signature" || a.annot.kind === "stamp" || a.annot.kind === "other";
      a.rect = a.corner
        ? dragCorner(a.base, a.corner, dx, dy, keep !== e.shiftKey)
        : { x0: a.base.x0 + dx, y0: a.base.y0 + dy, x1: a.base.x1 + dx, y1: a.base.y1 + dy };
      setGhost({ page: a.page, rect: a.rect });
    }
  };

  const up = () => {
    const a = act.current;
    act.current = null;
    if (!a) return;
    if (a.t === "shape") finishShape(a.draft);
    else if (a.t === "ink" && ink.current) ink.current.timer = window.setTimeout(finishInk, 900);
    else if (a.t === "move") {
      setView(doc.key, { picked: { page: a.page, id: a.annot.id }, sel: null });
      const l = cachedLayer(doc, a.page);
      if (!a.moved || !l) return;
      const spec = a.corner
        ? fitTo(specOf(a.annot), rectToPdf(l, a.rect))
        : moveBy(specOf(a.annot), l, a.rect.x0 - a.base.x0, a.rect.y0 - a.base.y0);
      void edit(ipc.annotUpdate(doc.key, a.page, a.annot.id, spec), true).then(() => settle(() => setGhost(null)));
    } else if (a.t === "text") {
      const sel = viewOf(doc.key).sel;
      if (a.moved) {
        if (a.tool !== "select" && sel) void finishText(sel, a.tool);
        return;
      }
      setView(doc.key, { sel: null, picked: a.hit ? { page: a.page, id: a.hit.id } : null });
      const l = cachedLayer(doc, a.page);
      const link = a.hit || a.tool !== "select" ? undefined : l?.links.find((k) => contains(k.rect, toPdf(l, a.at)));
      if (link && link.page !== null) goTo(link.page);
      else if (link?.url) {
        const url = link.url;
        toast({
          tone: "info",
          title: "This link leads to",
          body: url,
          action: { label: "Open", run: () => void attempt(ipc.openLink(url)) },
        });
      }
    }
  };

  const double = (e: { clientX: number; clientY: number; target: EventTarget }) => {
    if ((e.target as HTMLElement).closest("[data-own]")) return;
    const w = locate(e);
    const v = viewOf(doc.key);
    if (!w?.inside || v.tool === "ink") return;
    const l = cachedLayer(doc, w.page);
    const hit = annotAt(w.page, w.at);
    if (l && hit?.kind === "text" && !hit.locked && doc.canAnnotate && v.tool === "select") {
      setWriting({ page: w.page, rect: rectToView(l, hit.rect), annot: hit });
      return;
    }
    const c = charAt(w.page, w.at);
    if (!l || !c || !(v.tool === "select" || markup(v.tool) || v.tool === "words") || v.mode === "edit") return;
    const [a, b] = wordAt(l.text.text, c.i);
    const sel = { from: { page: w.page, i: a }, to: { page: w.page, i: b } };
    if (v.tool === "select") setView(doc.key, { sel, picked: null });
    else void finishText(sel, v.tool);
  };

  const written = (text: string | null) => {
    const w = writing;
    setWriting(null);
    if (!w) return;
    if (!w.annot) setTool("select");
    const l = cachedLayer(doc, w.page);
    if (text === null || !l) return;
    if (w.annot) {
      if (!text.trim()) void edit(ipc.annotDelete(doc.key, [w.annot.id]), true);
      else if (text !== w.annot.text) void edit(ipc.annotUpdate(doc.key, w.page, w.annot.id, { ...specOf(w.annot), text }), true);
    } else if (text.trim()) {
      const size = app().styles.text?.fontSize ?? 12;
      const lines = text.split("\n").length;
      const r = { ...w.rect, y1: Math.max(w.rect.y1, w.rect.y0 + lines * size * 1.25 + 6) };
      void addAnnot(w.page, specFor("text", { rect: rectToPdf(l, r), text }), true);
    }
  };
  const cancel = () => {
    act.current = null;
    setDraft(null);
    setGhost(null);
  };

  const cursor =
    tool === "select"
      ? over || "default"
      : markup(tool) || tool === "words"
        ? "text"
        : tool === "sign" || tool === "stamp"
          ? "none"
          : "crosshair";
  return { down, move, up, cancel, double, written, draft, ghost, writing, cursor };
}

function stampBox([x, y]: Point): Rect {
  const h = (app().styles.stamp?.fontSize ?? 18) * 1.9;
  const w = (app().stamp.length * 0.68 + 1.2) * h * 0.52;
  return { x0: x - w / 2, y0: y - h / 2, x1: x + w / 2, y1: y + h / 2 };
}
function signBox([x, y]: Point, aspect: number): Rect {
  const w = Math.min(170, 60 * aspect);
  const h = w / aspect;
  return { x0: x - w / 2, y0: y - h / 2, x1: x + w / 2, y1: y + h / 2 };
}

/** Turn a text selection into one comment per page. */
export async function markText(kind: "highlight" | "underline" | "strike", sel: TextSel) {
  const d = activeDoc();
  if (!d) return;
  const { from, to } = ordered(sel);
  for (let p = from.page; p <= to.page; p++) {
    const now = activeDoc();
    if (!now) return;
    const l = await attempt(fetchLayer(now, p));
    const quads = l ? rectsOn(sel, p, l).filter((q) => width(q) > 0.5) : [];
    if (quads.length) await addAnnot(p, specFor(kind, { quads }), false);
  }
}
export function pickSignature(s: NonNullable<ReturnType<typeof app>["signing"]>) {
  setTool("sign");
  set({ signing: s });
}
