// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { saveSetting } from "@/app/actions";
import { set, useApp } from "@/app/store";

export function usePanelWidth(setting: "leftWidth" | "rightWidth", fallback: number) {
  const n = Number(useApp((s) => s.settings[setting]));
  return n >= 180 && n <= 480 ? n : fallback;
}

/** A splitter: drag it, or focus it and use the arrow keys. */
export function Resizer({ setting, width, side }: { setting: "leftWidth" | "rightWidth"; width: number; side: "left" | "right" }) {
  const apply = (w: number, keep: boolean) => {
    const v = String(Math.round(Math.max(180, Math.min(480, w))));
    if (keep) saveSetting(setting, v);
    else set((s) => ({ settings: { ...s.settings, [setting]: v } }));
  };
  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={side === "left" ? "Resize left panel" : "Resize right panel"}
      aria-valuenow={width}
      aria-valuemin={180}
      aria-valuemax={480}
      tabIndex={0}
      className="group relative z-10 -mx-1 w-2 shrink-0 cursor-col-resize focus-visible:outline-none"
      onPointerDown={(e) => {
        e.currentTarget.setPointerCapture(e.pointerId);
        const from = e.clientX;
        const el = e.currentTarget;
        let w = width;
        el.onpointermove = (m) => {
          w = width + (m.clientX - from) * (side === "left" ? 1 : -1);
          apply(w, false);
        };
        el.onpointerup = el.onpointercancel = () => {
          el.onpointermove = el.onpointerup = el.onpointercancel = null;
          apply(w, true);
        };
      }}
      onKeyDown={(e) => {
        const d = e.key === "ArrowRight" ? 16 : e.key === "ArrowLeft" ? -16 : 0;
        if (d) apply(width + (side === "left" ? d : -d), true);
      }}
    >
      <div className="mx-auto h-full w-px bg-edge transition-colors group-hover:w-0.5 group-hover:bg-bind group-focus-visible:w-0.5 group-focus-visible:bg-bind" />
    </div>
  );
}
