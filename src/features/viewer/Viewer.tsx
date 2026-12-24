// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { zoomTo } from "@/app/actions";
import { setView, useApp, useView } from "@/app/store";
import { GAP, type Plan, plan, rectToView, rowAt, UNIT } from "@/lib/geometry";
import type { DocState } from "@/lib/ipc";
import { mod } from "@/lib/platform";
import { PageView } from "./PageView";
import { fetchLayer } from "./selection";
import { usePen } from "./usePen";

interface Anchor {
  page: number;
  fx: number;
  fy: number;
  cx: number;
  cy: number;
}
/** Reading position of every open document, kept while other tabs are in front. */
const anchors = new Map<number, Anchor>();
const PAD = 20;

function anchorAt(p: Plan, el: HTMLElement, cx: number, cy: number): Anchor | null {
  const row = p.rows[rowAt(p.rows, el.scrollTop + cy)];
  if (!row) return null;
  const x = el.scrollLeft + cx;
  const page = row.pages.findLast((q) => q.left <= x) ?? row.pages[0];
  return page ? { page: page.index, fx: (x - page.left) / page.w, fy: (el.scrollTop + cy - row.top) / row.height, cx, cy } : null;
}

export function Viewer({ doc }: { doc: DocState }) {
  const v = useView(doc.key);
  const two = useApp((s) => s.two);
  const box = useRef<HTMLDivElement>(null);
  const [vp, setVp] = useState({ w: 0, h: 0 });
  const [range, setRange] = useState<[number, number]>([0, 0]);
  /** A page asked for by name stays current until the reader scrolls. */
  const pinned = useRef<number | null>(null);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const read = () => setVp({ w: el.clientWidth, h: el.clientHeight });
    read();
    const o = new ResizeObserver(read);
    o.observe(el);
    el.focus({ preventScroll: true });
    return () => o.disconnect();
  }, []);

  const scale = useMemo(() => {
    if (typeof v.zoom === "number") return v.zoom;
    if (!vp.w) return 1;
    // The usual page decides, so one wide drawing does not shrink every letter.
    const rows = plan(doc.pages, 1, two, 0).rows.map((r) => [r.pages.reduce((s, p) => s + p.w, 0), r.height] as const);
    const mid = rows.toSorted((a, b) => a[0] - b[0])[rows.length >> 1] ?? [595, 842];
    const w = (vp.w - PAD * 2 - (two ? GAP : 0)) / (mid[0] * UNIT);
    return Math.max(0.1, v.zoom === "width" ? Math.min(w, two ? 3 : 2) : Math.min(w, (vp.h - PAD * 1.5) / (mid[1] * UNIT)));
  }, [v.zoom, vp, two, doc.pages]);
  const layout = useMemo(() => plan(doc.pages, scale * UNIT, two, vp.w, 14, PAD), [doc.pages, scale, two, vp.w]);
  const now = useRef(layout);
  now.current = layout;

  useEffect(() => setView(doc.key, { scale }), [scale, doc.key]);

  const look = () => {
    const el = box.current;
    if (!el?.clientHeight || !vp.w) return;
    const p = now.current;
    const a = rowAt(p.rows, el.scrollTop);
    const b = rowAt(p.rows, el.scrollTop + el.clientHeight);
    setRange((r) => (r[0] === a && r[1] === b ? r : [a, b]));
    // At the very top, stay at the top.
    const mid = anchorAt(p, el, el.clientWidth / 2, el.scrollTop < PAD ? 0 : el.clientHeight * 0.4);
    if (mid) anchors.set(doc.key, mid);
    const page = pinned.current ?? p.rows[rowAt(p.rows, el.scrollTop + el.clientHeight * 0.4)]?.pages[0]?.index;
    if (page !== undefined && page !== v.page) setView(doc.key, { page });
  };

  // Keep the same spot of the page under the same spot of the window.
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs when the layout changes
  useLayoutEffect(() => {
    const el = box.current;
    const a = anchors.get(doc.key);
    if (el && a && vp.w) {
      const row = layout.rows[layout.rowOf[a.page] ?? -1];
      const p = row?.pages.find((q) => q.index === a.page);
      if (row && p) {
        el.scrollTop = row.top + a.fy * row.height - a.cy;
        el.scrollLeft = p.left + a.fx * p.w - a.cx;
      }
    }
    look();
  }, [layout, vp.w > 0]);

  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new request moves the page
  useEffect(() => {
    const el = box.current;
    const g = v.goto;
    if (!el || !g || !vp.w) return;
    const row = layout.rows[layout.rowOf[g.page] ?? 0];
    if (!row) return;
    pinned.current = g.page;
    let live = true;
    if (g.rect) {
      const r = g.rect;
      void fetchLayer(doc, g.page).then((l) => {
        if (!live) return;
        const p = row.pages.find((q) => q.index === g.page);
        const s = rectToView(l, r);
        const [y0, y1] = [row.top + s.y0 * scale * UNIT, row.top + s.y1 * scale * UNIT];
        // Leave the page alone when the place is already in view.
        if (y0 < el.scrollTop + 40 || y1 > el.scrollTop + el.clientHeight - 60) el.scrollTop = y0 - el.clientHeight * 0.3;
        const x = (p?.left ?? 0) + s.x0 * scale * UNIT;
        if (x < el.scrollLeft || x > el.scrollLeft + el.clientWidth - 80) el.scrollLeft = x - el.clientWidth * 0.3;
        look();
      });
    } else el.scrollTop = row.top - 12;
    look();
    return () => {
      live = false;
    };
  }, [v.goto?.n, vp.w > 0]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let zoom = 0;
    const wheel = (e: WheelEvent) => {
      pinned.current = null;
      if (!e.ctrlKey && !mod(e)) return; // A pinch arrives as Ctrl and wheel on every system.
      e.preventDefault();
      const b = el.getBoundingClientRect();
      const a = anchorAt(now.current, el, e.clientX - b.left, e.clientY - b.top);
      if (a) anchors.set(doc.key, a);
      const base = zoom || Number(el.dataset.scale);
      zoom = Math.max(0.1, Math.min(6.4, base * Math.exp(-Math.max(-120, Math.min(120, e.deltaY)) * 0.0018)));
      requestAnimationFrame(() => {
        if (zoom) zoomTo(zoom);
        zoom = 0;
      });
    };
    const free = () => {
      pinned.current = null;
    };
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("pointerdown", free);
    el.addEventListener("keydown", free);
    return () => {
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("pointerdown", free);
      el.removeEventListener("keydown", free);
    };
  }, [doc.key]);

  const pen = usePen(doc, box, now, scale * UNIT);
  const from = Math.max(0, range[0] - 1);
  const rows = layout.rows.slice(from, range[1] + 2);
  return (
    <div
      ref={box}
      data-scale={scale}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: scrolls with the keyboard
      tabIndex={0}
      role="document"
      aria-label={doc.name}
      className="relative h-full overflow-auto bg-bench focus-visible:outline-none"
      style={{ cursor: pen.cursor }}
      onScroll={look}
      onPointerDown={pen.down}
      onPointerMove={pen.move}
      onPointerUp={pen.up}
      onPointerCancel={pen.cancel}
      onDoubleClick={pen.double}
    >
      <svg width="0" height="0" className="absolute" aria-hidden="true">
        <defs>
          <pattern id="redact-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
            <rect width="6" height="6" fill="#111" fillOpacity="0.28" />
            <rect width="2.4" height="6" fill="#111" fillOpacity="0.55" />
          </pattern>
        </defs>
      </svg>
      <div className="relative" style={{ width: layout.width, height: layout.height }}>
        {rows.flatMap((r) =>
          r.pages.map((p) => (
            <PageView
              key={p.index}
              doc={doc}
              page={p.index}
              left={p.left}
              top={r.top + (r.height - p.h) / 2}
              w={p.w}
              h={p.h}
              px={scale * UNIT}
              view={v}
              draft={pen.draft?.page === p.index ? pen.draft : null}
              ghost={pen.ghost?.page === p.index ? pen.ghost : null}
              writing={pen.writing?.page === p.index ? pen.writing : null}
              onWritten={pen.written}
            />
          )),
        )}
      </div>
    </div>
  );
}
