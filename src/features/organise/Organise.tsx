// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import clsx from "clsx";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { goTo, SHEETS, setMode } from "@/app/actions";
import { pickUp, place, useDrag } from "@/app/drag";
import { app, set, setView, useApp, useView } from "@/app/store";
import { Context } from "@/components/ui/overlays";
import { pageMenu } from "@/features/sidebar/pageMenu";
import { SheetImage } from "@/features/viewer/SheetImage";
import type { DocState } from "@/lib/ipc";
import { mod } from "@/lib/platform";
import { gapAt, grid, idsFor, spot, tilt } from "./order";

function fitSheet(p: [number, number] | undefined, size: number): [number, number] {
  const [w, h] = p ?? [1, 1.41];
  const k = Math.min(size / w, (size * 1.42) / h);
  return [w * k, h * k];
}

const Sheet = memo(function Sheet({
  doc,
  page,
  id,
  label,
  picked,
  lifted,
}: {
  doc: DocState;
  page: number;
  id: number;
  label: number;
  picked: boolean;
  lifted?: boolean;
}) {
  const turning = useApp((s) => s.turning);
  const wide = useApp((s) => s.sheetSize);
  const size = fitSheet(doc.pages[page], wide);
  const [shown, setShown] = useState({ rev: doc.rev, dims: doc.pages[page] });
  const [snap, setSnap] = useState(false);
  const turn = turning && turning.key === doc.key && turning.pages.has(page) && shown.rev <= turning.rev ? turning.by : 0;
  // Until the turned picture is here, the old one turns in its old shape.
  const [w, h] = turn ? fitSheet(shown.dims, wide) : size;
  useEffect(() => {
    if (!snap) return;
    const t = requestAnimationFrame(() => requestAnimationFrame(() => setSnap(false)));
    return () => cancelAnimationFrame(t);
  }, [snap]);
  return (
    <div className="flex h-full flex-col items-center">
      <div className="grid w-full place-items-center" style={{ height: wide * 1.42 }}>
        <div
          className={clsx(
            "sheet relative bg-white",
            lifted ? "shadow-lift" : "shadow-sheet",
            picked && !lifted && "outline-[2.5px] outline-offset-3 outline-bind",
          )}
          style={{ width: w, height: h, transform: `rotate(${turn || (picked ? 0 : tilt(id))}deg)`, transition: snap ? "none" : undefined }}
        >
          <SheetImage
            doc={doc.key}
            rev={doc.rev}
            page={page}
            width={size[0]}
            onShown={(rev) => {
              if (turn) setSnap(true);
              setShown({ rev, dims: app().docs.find((d) => d.key === doc.key)?.pages[page] });
            }}
          />
        </div>
      </div>
      <span className={clsx("num mt-2.5 rounded px-1.5 text-sm", picked ? "bg-bind text-on-bind" : "text-ink")}>{label}</span>
    </div>
  );
});

export function Organise({ doc }: { doc: DocState }) {
  const box = useRef<HTMLDivElement>(null);
  const { sheets, page } = useView(doc.key);
  const drag = useDrag();
  const SIZE = useApp((s) => s.sheetSize);
  const TALL = SIZE * 1.42;
  const [width, setWidth] = useState(0);
  const [span, setSpan] = useState<[number, number]>([0, 0]);
  const [focus, setFocus] = useState(page);
  const [lasso, setLasso] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  const n = doc.pages.length;
  const ids = idsFor(doc.key, doc.rev, n);
  const g = grid(width, SIZE);
  const pending = drag.pending && drag.pending.key === doc.key && drag.pending.rev === doc.rev ? drag.pending.order : null;
  const order = pending ?? doc.pages.map((_, i) => i);
  const held = drag.on && drag.from === doc.key ? new Set(drag.pages) : null;
  const lying = held ? order.filter((i) => !held.has(i)) : order;
  const at = drag.on ? drag.at : null;

  const look = () => {
    const el = box.current;
    if (!el?.clientHeight) return;
    const a = Math.max(0, Math.floor(el.scrollTop / g.row) - 1);
    const b = Math.ceil((el.scrollTop + el.clientHeight) / g.row) + 1;
    setSpan((s) => (s[0] === a && s[1] === b ? s : [a, b]));
  };
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const read = () => {
      setWidth(el.clientWidth);
      // A short document gets bigger sheets, as long as all of them stay in view.
      if (app().sheetPinned || !el.clientHeight) return;
      const fits = (s: number) => {
        const t = grid(el.clientWidth, s);
        return Math.ceil(n / t.cols) * t.row + 24 <= el.clientHeight;
      };
      set({ sheetSize: SHEETS.findLast((s) => s > 168 && fits(s)) ?? 168 });
    };
    read();
    const o = new ResizeObserver(read);
    o.observe(el);
    return () => o.disconnect();
  }, [n]);
  useEffect(() => box.current?.focus({ preventScroll: true }), []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: start where the reader was
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || !width) return;
    const y = spot(g, page).y;
    if (y > el.clientHeight - g.row) el.scrollTop = y - el.clientHeight / 3;
    look();
  }, [width > 0]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the visible rows depend on the grid
  useLayoutEffect(look, [width, n, SIZE]);

  // Work out the gap under the hand, and scroll when it nears an edge.
  // biome-ignore lint/correctness/useExhaustiveDependencies: follows the pointer
  useEffect(() => {
    const el = box.current;
    if (!drag.on || !el || !width) return;
    const b = el.getBoundingClientRect();
    const inside = drag.x > b.left && drag.x < b.right && drag.y > b.top - 10 && drag.y < b.bottom + 20;
    const read = () => useDrag.setState({ at: inside ? gapAt(g, drag.x - b.left, drag.y - b.top + el.scrollTop, lying.length) : null });
    read();
    const pull = drag.y < b.top + 50 ? -14 : drag.y > b.bottom - 50 ? 14 : 0;
    if (!pull || !inside) return;
    const t = setInterval(() => {
      el.scrollTop += pull;
      read();
    }, 16);
    return () => clearInterval(t);
  }, [drag.on, drag.x, drag.y, width]);

  const select = (i: number, e: { ctrlKey: boolean; shiftKey: boolean }) => {
    let next: Set<number>;
    if (e.shiftKey) {
      const [a, b] = [Math.min(focus, i), Math.max(focus, i)];
      next = new Set(e.ctrlKey ? sheets : []);
      for (let k = a; k <= b; k++) next.add(k);
    } else if (e.ctrlKey) {
      next = new Set(sheets);
      if (!next.delete(i)) next.add(i);
      setFocus(i);
    } else {
      next = new Set([i]);
      setFocus(i);
    }
    setView(doc.key, { sheets: next, page: i });
  };
  const show = (i: number) => {
    const el = box.current;
    if (!el) return;
    const y = spot(g, i).y;
    if (y < el.scrollTop) el.scrollTop = y - 16;
    else if (y + g.row > el.scrollTop + el.clientHeight) el.scrollTop = y + g.row - el.clientHeight;
  };

  const down = (e: React.PointerEvent) => {
    const el = box.current;
    if (e.button !== 0 || !el || drag.pending) return;
    const b = el.getBoundingClientRect();
    if (e.clientX > b.left + el.clientWidth) return;
    const [sx, sy] = [e.clientX, e.clientY];
    const hit = (e.target as HTMLElement).closest<HTMLElement>("[data-sheet]");
    if (!hit) {
      const [x0, y0] = [sx - b.left, sy - b.top + el.scrollTop];
      const base = mod(e) || e.shiftKey ? sheets : new Set<number>();
      setView(doc.key, { sheets: base });
      el.setPointerCapture(e.pointerId);
      el.onpointermove = (m) => {
        const [x1, y1] = [m.clientX - b.left, m.clientY - b.top + el.scrollTop];
        const r = { x0: Math.min(x0, x1), y0: Math.min(y0, y1), x1: Math.max(x0, x1), y1: Math.max(y0, y1) };
        setLasso(r);
        const s = new Set(base);
        for (let i = 0; i < n; i++) {
          const p = spot(g, i);
          if (p.x + 12 < r.x1 && p.x + g.cell - 12 > r.x0 && p.y < r.y1 && p.y + TALL > r.y0) s.add(i);
        }
        setView(doc.key, { sheets: s });
      };
      el.onpointerup = el.onpointercancel = () => {
        el.onpointermove = el.onpointerup = el.onpointercancel = null;
        setLasso(null);
      };
      return;
    }
    const i = Number(hit.dataset.sheet);
    const mods = { ctrlKey: mod(e), shiftKey: e.shiftKey };
    const already = sheets.has(i);
    if (!already || mods.ctrlKey || mods.shiftKey) select(i, mods);
    if (mods.ctrlKey || mods.shiftKey) return;
    const move = (m: PointerEvent) => {
      if (Math.hypot(m.clientX - sx, m.clientY - sy) < 6) return;
      stop();
      const now = app().views[doc.key]?.sheets ?? new Set([i]);
      const pages = [...now].sort((a, b) => a - b);
      if (doc.canModify) pickUp(doc.key, pages, m.clientX, m.clientY);
    };
    const up = () => {
      stop();
      if (already) select(i, mods);
    };
    const stop = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };

  const key = (e: React.KeyboardEvent) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -g.cols, ArrowDown: g.cols, Home: -n, End: n }[e.key];
    if (e.key === "a" && mod(e)) {
      e.preventDefault();
      e.stopPropagation();
      setView(doc.key, { sheets: new Set(doc.pages.keys()) });
    } else if (e.key === "Enter") {
      setMode("read");
      goTo(focus);
    } else if (e.key === " ") {
      e.preventDefault();
      select(focus, { ctrlKey: true, shiftKey: false });
    } else if (step !== undefined) {
      e.preventDefault();
      if (e.altKey && sheets.size && doc.canModify && !drag.pending) {
        // Move the sheets themselves.
        const first = Math.min(...sheets);
        const to = Math.max(0, Math.min(n - sheets.size, first + step));
        void place(doc.key, sheets, to).then(() => {
          setFocus(to);
          show(to);
        });
        return;
      }
      const to = Math.max(0, Math.min(n - 1, focus + step));
      if (e.shiftKey) {
        const s = new Set(sheets);
        for (let k = Math.min(focus, to); k <= Math.max(focus, to); k++) s.add(k);
        setView(doc.key, { sheets: s, page: to });
      } else if (!mod(e)) setView(doc.key, { sheets: new Set([to]), page: to });
      setFocus(to);
      show(to);
    }
  };

  const slots = lying.length + (at !== null ? 1 : 0);
  const rows = Math.ceil(Math.max(slots, 1) / g.cols);
  const gap = at !== null ? spot(g, at) : null;
  return (
    <div
      ref={box}
      tabIndex={0}
      role="listbox"
      aria-multiselectable="true"
      aria-label="Pages. Arrow keys move, Alt with arrow keys moves the selected pages, Enter opens."
      aria-activedescendant={`sheet-${focus}`}
      className="relative h-full overflow-auto bg-bench focus-visible:outline-none"
      onScroll={look}
      onPointerDown={down}
      onKeyDown={key}
      onDoubleClick={(e) => {
        const s = (e.target as HTMLElement).closest<HTMLElement>("[data-sheet]");
        if (!s) return;
        setMode("read");
        goTo(Number(s.dataset.sheet));
      }}
    >
      <div className="relative" style={{ height: rows * g.row + 24 }}>
        {gap && (
          <div
            className="absolute rounded-sm border-2 border-dashed border-bind/70 transition-transform duration-150"
            style={{ width: SIZE, height: TALL, left: (g.cell - SIZE) / 2, transform: `translate(${gap.x}px, ${gap.y}px)` }}
          />
        )}
        {width > 0 &&
          lying.map((p, k) => {
            const pos = at !== null && k >= at ? k + 1 : k;
            const row = Math.floor(pos / g.cols);
            if (row < span[0] || row > span[1]) return null;
            const s = spot(g, pos);
            const id = ids[p] ?? p;
            const on = pending ? !!held?.has(p) || sheets.has(p) : sheets.has(p);
            return (
              <div
                key={id}
                id={`sheet-${p}`}
                data-sheet={p}
                role="option"
                tabIndex={-1}
                aria-selected={on}
                aria-label={`Page ${p + 1}`}
                className={clsx("absolute transition-transform duration-[180ms] ease-out", focus === p && "[&_.num]:underline")}
                style={{ width: g.cell, height: g.row, transform: `translate(${s.x}px, ${s.y}px)` }}
              >
                <Context items={() => pageMenu(doc, p)} className="block size-full">
                  <Sheet
                    doc={doc}
                    page={p}
                    id={id}
                    label={held || pending ? k + 1 + (at !== null && k >= at ? (held?.size ?? 0) : 0) : p + 1}
                    picked={on}
                  />
                </Context>
              </div>
            );
          })}
        {lasso && (
          <div
            className="absolute border border-bind bg-bind/10"
            style={{ left: lasso.x0, top: lasso.y0, width: lasso.x1 - lasso.x0, height: lasso.y1 - lasso.y0 }}
          />
        )}
      </div>
    </div>
  );
}

/** The stack in the hand: up to four sheets fanned out, with a count. */
export function Hand() {
  const { on, from, pages, x, y } = useDrag();
  const SIZE = useApp((s) => s.sheetSize);
  const TALL = SIZE * 1.42;
  const doc = useApp((s) => s.docs.find((d) => d.key === from));
  if (!on || !doc) return null;
  const top = pages.slice(0, 4).reverse();
  return (
    <div
      className="pointer-events-none fixed top-0 left-0 z-50"
      style={{ transform: `translate(${x - SIZE / 2}px, ${y - TALL / 2}px)` }}
      aria-hidden="true"
    >
      <div
        className="relative grid place-items-center motion-safe:animate-[lift_180ms_var(--ease-out)]"
        style={{ width: SIZE, height: TALL }}
      >
        {top.map((p, i) => {
          const k = top.length - 1 - i;
          const [w, h] = fitSheet(doc.pages[p], SIZE);
          return (
            <div
              key={p}
              className="absolute bg-white shadow-lift"
              style={{
                width: w,
                height: h,
                transform: `translate(${k * 5}px, ${k * 3}px) rotate(${k * 3.2 - (top.length > 1 ? 2 : -1.6)}deg)`,
              }}
            >
              <SheetImage doc={doc.key} rev={doc.rev} page={p} width={w} />
            </div>
          );
        })}
        {pages.length > 1 && (
          <span className="num absolute -top-2 -right-3 grid h-6 min-w-6 place-items-center rounded-full bg-bind px-1.5 font-semibold text-on-bind shadow-float">
            {pages.length}
          </span>
        )}
      </div>
    </div>
  );
}
