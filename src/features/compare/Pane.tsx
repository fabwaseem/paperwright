// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import clsx from "clsx";
import { type Ref, useImperativeHandle, useLayoutEffect, useRef, useState } from "react";
import { SheetImage } from "@/features/viewer/SheetImage";
import { type Plan, rowAt } from "@/lib/geometry";
import type { Change, Side } from "@/lib/ipc";

export interface PaneHandle {
  /** Bring a height into the upper part of the view. */
  show: (y: number) => void;
  /** Follow the other pane without answering back. */
  follow: (y: number) => void;
  y: () => number;
  height: () => number;
}

const looks: Record<string, string> = {
  removed: "bg-cut/20 outline-cut",
  added: "bg-onpage/20 outline-onpage",
  moved: "bg-[oklch(0.75_0.12_80/0.28)] outline-[oklch(0.5_0.1_70)]",
  picture: "bg-transparent outline-[oklch(0.5_0.1_70)] outline-2",
};

/** One version, drawn page under page, with its side of every change marked. */
export function Pane({
  side,
  which,
  layout,
  changes,
  picked,
  onPick,
  onScroll,
  onLead,
  ref,
}: {
  side: Side;
  which: "old" | "new";
  layout: Plan;
  changes: Change[];
  picked: number;
  onPick: (i: number) => void;
  onScroll: () => void;
  onLead: () => void;
  ref: Ref<PaneHandle>;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState<[number, number]>([0, 2]);
  const look = () => {
    const el = box.current;
    if (!el) return;
    const n: [number, number] = [rowAt(layout.rows, el.scrollTop), rowAt(layout.rows, el.scrollTop + el.clientHeight)];
    setRange((r) => (r[0] === n[0] && r[1] === n[1] ? r : n));
  };
  useLayoutEffect(look, [layout]);
  useImperativeHandle(ref, () => ({
    show: (y) => {
      const el = box.current;
      if (el) el.scrollTop = y - el.clientHeight * 0.33;
    },
    follow: (y) => {
      const el = box.current;
      if (el) el.scrollTop = y;
    },
    y: () => box.current?.scrollTop ?? 0,
    height: () => box.current?.clientHeight ?? 0,
  }));
  const rows = layout.rows.slice(Math.max(0, range[0] - 1), range[1] + 2);
  return (
    <div
      ref={box}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: scrolls with the keyboard
      tabIndex={0}
      role="document"
      aria-label={`${which === "old" ? "Old" : "New"} version, ${side.name}`}
      className="relative min-w-0 flex-1 overflow-auto bg-bench focus-visible:-outline-offset-2"
      onScroll={() => {
        look();
        onScroll();
      }}
      onWheel={onLead}
      onPointerDown={onLead}
      onKeyDown={onLead}
    >
      <div className="relative" style={{ width: layout.width, height: layout.height }}>
        {rows.flatMap((r) =>
          r.pages.map((p) => (
            <div key={p.index} className="absolute bg-white shadow-sheet" style={{ left: p.left, top: r.top, width: p.w, height: p.h }}>
              <SheetImage doc={side.key} rev={0} page={p.index} width={p.w} />
              {changes.flatMap((c, i) =>
                c[which]
                  .filter((m) => m.page === p.index)
                  .map((m, k) => (
                    // biome-ignore lint/a11y/useKeyWithClickEvents: the list beside it does the same with the keyboard
                    <div
                      key={`${i}.${k}`}
                      data-change={i}
                      onClick={() => onPick(i)}
                      className={clsx(
                        "absolute rounded-[1px]",
                        c.kind === "picture"
                          ? `${looks.picture} outline-dashed`
                          : looks[c.kind === "moved" ? "moved" : which === "old" ? "removed" : "added"],
                        i === picked && "outline-2 outline-solid",
                      )}
                      style={{
                        left: `calc(${m.x0 * 100}% - 2px)`,
                        top: `calc(${m.y0 * 100}% - 1px)`,
                        width: `calc(${(m.x1 - m.x0) * 100}% + 4px)`,
                        height: `calc(${(m.y1 - m.y0) * 100}% + 2px)`,
                      }}
                    />
                  )),
              )}
            </div>
          )),
        )}
      </div>
    </div>
  );
}
