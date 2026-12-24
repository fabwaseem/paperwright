// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import clsx from "clsx";
import { ChevronDown, Columns2, PanelLeft, Printer, Redo2, Save, Search, Undo2, ZoomIn, ZoomOut } from "lucide-react";
import { useEffect, useState } from "react";
import { goTo, SHEETS, setMode, zoomTo } from "@/app/actions";
import { keysOf, run, showFind } from "@/app/commands";
import { type Mode, set, useApp, useView } from "@/app/store";
import { IconButton, Tip } from "@/components/ui/controls";
import { Menu } from "@/components/ui/overlays";
import type { DocState } from "@/lib/ipc";

const modes: [Mode, string][] = [
  ["read", "Read"],
  ["comment", "Comment"],
  ["fill", "Fill & sign"],
  ["edit", "Edit text"],
  ["redact", "Redact"],
  ["organise", "Organise"],
  ["tools", "Tools"],
];

function PageField({ doc, page }: { doc: DocState; page: number }) {
  const [text, setText] = useState<string | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: typed text is dropped when the page moves
  useEffect(() => setText(null), [page, doc.key]);
  return (
    <div className="num flex items-center gap-1.5 px-1 text-ink-2">
      <input
        aria-label="Page number"
        inputMode="numeric"
        value={text ?? page + 1}
        style={{ width: `${Math.max(3, String(doc.pages.length).length + 2)}ch` }}
        onFocus={(e) => e.target.select()}
        onChange={(e) => setText(e.target.value.replace(/\D/g, ""))}
        onBlur={() => setText(null)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && text) {
            goTo(Number(text) - 1);
            e.currentTarget.blur();
          } else if (e.key === "Escape") e.currentTarget.blur();
        }}
        className="h-6 rounded border border-edge-strong/60 bg-raised text-center text-ink hover:border-edge-strong focus:border-bind focus:outline-1 focus:outline-bind"
      />
      <span className="whitespace-nowrap">of {doc.pages.length}</span>
    </div>
  );
}

export function ModeBar({ doc }: { doc: DocState }) {
  const v = useView(doc.key);
  const two = useApp((s) => s.two);
  const able = useApp((s) => s.able);
  const leftOpen = useApp((s) => s.leftOpen);
  const size = useApp((s) => s.sheetSize);
  const sheets = v.mode === "organise";
  return (
    <div
      role="toolbar"
      aria-label="Document"
      className="@container flex h-10 shrink-0 items-center gap-0.5 border-b border-edge bg-chrome px-1.5"
    >
      <IconButton
        icon={PanelLeft}
        label={leftOpen ? "Hide left panel" : "Show left panel"}
        keys={keysOf("panel")}
        disabled={sheets}
        onClick={() => run("panel")}
      />
      <IconButton icon={Save} label="Save" keys="Ctrl+S" disabled={!doc.dirty} onClick={() => run("save")} />
      {able.print && <IconButton icon={Printer} label="Print" keys="Ctrl+P" onClick={() => run("print")} />}
      <IconButton
        icon={Undo2}
        label={doc.undo ? `Undo: ${doc.undo.toLowerCase()}` : "Undo"}
        keys="Ctrl+Z"
        disabled={!doc.undo && !(v.mode === "redact" && v.markLog.length)}
        onClick={() => run("undo")}
      />
      <IconButton
        icon={Redo2}
        label={doc.redo ? `Redo: ${doc.redo.toLowerCase()}` : "Redo"}
        keys="Ctrl+Y"
        disabled={!doc.redo}
        onClick={() => run("redo")}
      />
      <div className="mx-1.5 h-5 w-px shrink-0 bg-edge" />
      <nav aria-label="Mode" className="flex min-w-0 gap-0.5 @max-[740px]:hidden">
        {modes.map(([m, label]) => (
          <Tip key={m} label={label} keys={keysOf(`mode-${m}`)}>
            <button
              type="button"
              aria-current={v.mode === m || undefined}
              onClick={() => setMode(m)}
              className={clsx(
                "relative h-[30px] rounded px-2.5 whitespace-nowrap @max-[930px]:px-1.5 @max-[800px]:px-1 transition-colors duration-100",
                v.mode === m ? "bg-bind-soft font-medium text-ink" : "text-ink-2 hover:bg-hover hover:text-ink active:bg-press",
              )}
            >
              {label}
            </button>
          </Tip>
        ))}
      </nav>
      {/* With a large interface in a small window the modes become one menu. */}
      <span className="hidden @max-[740px]:block">
        <Menu items={modes.map(([m, label]) => ({ label, keys: keysOf(`mode-${m}`), run: () => setMode(m) }))}>
          <button
            type="button"
            className="flex h-[30px] items-center gap-1.5 rounded bg-bind-soft px-2.5 font-medium whitespace-nowrap hover:bg-hover data-popup-open:bg-press"
          >
            {modes.find(([m]) => m === v.mode)?.[1]}
            <ChevronDown size={14} aria-hidden="true" />
          </button>
        </Menu>
      </span>
      <div className="flex-1" />
      {sheets && (
        <>
          <IconButton icon={ZoomOut} label="Smaller sheets" keys="Ctrl+-" disabled={size === SHEETS[0]} onClick={() => run("zoom-out")} />
          <IconButton icon={ZoomIn} label="Larger sheets" keys="Ctrl+=" disabled={size === SHEETS.at(-1)} onClick={() => run("zoom-in")} />
        </>
      )}
      {!sheets && (
        <>
          <PageField doc={doc} page={v.page} />
          <div className="mx-1.5 h-5 w-px shrink-0 bg-edge" />
          {/* In a narrow window the two steps, and then two pages, move into the zoom menu. */}
          <span className="@max-[870px]:hidden">
            <IconButton icon={ZoomOut} label="Zoom out" keys="Ctrl+-" onClick={() => run("zoom-out")} />
          </span>
          <Menu
            align="end"
            items={[
              { label: "Zoom in", keys: "Ctrl+=", run: () => run("zoom-in") },
              { label: "Zoom out", keys: "Ctrl+-", run: () => run("zoom-out") },
              "-",
              { label: "Fit width", keys: "Ctrl+2", run: () => zoomTo("width") },
              { label: "Fit page", keys: "Ctrl+0", run: () => zoomTo("page") },
              { label: "Actual size", keys: "Ctrl+1", run: () => zoomTo(1) },
              { label: two ? "One page at a time" : "Two pages side by side", keys: keysOf("two"), run: () => run("two") },
              "-",
              ...[0.5, 0.75, 1.25, 1.5, 2, 4].map((z) => ({ label: `${z * 100}%`, run: () => zoomTo(z) })),
            ]}
          >
            <button
              type="button"
              aria-label={`Zoom ${Math.round(v.scale * 100)}%`}
              className="num h-[30px] w-13 rounded text-center transition-colors hover:bg-hover data-popup-open:bg-press"
            >
              {Math.round(v.scale * 100)}%
            </button>
          </Menu>
          <span className="@max-[870px]:hidden">
            <IconButton icon={ZoomIn} label="Zoom in" keys="Ctrl+=" onClick={() => run("zoom-in")} />
          </span>
          <span className="@max-[800px]:hidden">
            <IconButton icon={Columns2} label="Two pages" keys={keysOf("two")} on={two} onClick={() => run("two")} />
          </span>
          <IconButton
            icon={Search}
            label="Find"
            keys="Ctrl+F"
            onClick={() => {
              set({ leftOpen: true });
              showFind();
            }}
          />
        </>
      )}
    </div>
  );
}
