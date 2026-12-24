// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import clsx from "clsx";
import { ChevronDown, Columns2, FileStack, FolderCog, Home, Plus, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { attempt, closeDoc, quit, saveDoc } from "@/app/actions";
import { keysOf, run } from "@/app/commands";
import { hover, useDrag } from "@/app/drag";
import { set, useApp } from "@/app/store";
import { Tip } from "@/components/ui/controls";
import { Context, type Entry, Menu } from "@/components/ui/overlays";
import { ipc } from "@/lib/ipc";
import { mac } from "@/lib/platform";

const cmd = (id: string, label: string): Entry => ({ label, keys: keysOf(id), run: () => run(id) });

export function Mark({ size = 18 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 32 32" aria-hidden="true">
      <path d="M7 4h13l6 6v18H7z" fill="var(--raised)" stroke="var(--bind)" strokeWidth="2.2" strokeLinejoin="round" />
      <path d="M7 4h4.5v24H7z" fill="var(--bind)" />
      <path d="M20 4v6h6" fill="none" stroke="var(--bind)" strokeWidth="2.2" strokeLinejoin="round" />
    </svg>
  );
}

function MainMenu() {
  const doc = useApp((s) => typeof s.active === "number");
  const able = useApp((s) => s.able);
  const file: Entry[] = [
    cmd("open", "Open…"),
    { ...(cmd("save", "Save") as object), off: !doc } as Entry,
    { ...(cmd("save-as", "Save as…") as object), off: !doc } as Entry,
    ...(able.print ? [{ ...(cmd("print", "Print…") as object), off: !doc } as Entry] : []),
    "-",
    cmd("check", "Check before sending"),
    cmd("compare", "Compare two versions"),
    cmd("many", "Redact many files"),
    "-",
    cmd("merge", "Merge PDFs…"),
    cmd("pictures", "PDF from pictures…"),
    cmd("batch", "Batch"),
    "-",
    cmd("palette", "Search commands"),
    cmd("shortcuts", "Keyboard shortcuts"),
    cmd("settings", "Settings"),
    "-",
    { label: mac ? "Quit Paperwright" : "Exit", keys: mac ? "Ctrl+Q" : "Alt+F4", run: () => void quit() },
  ];
  return (
    <Menu items={file}>
      <button
        type="button"
        aria-label="Main menu"
        className="grid h-full w-11 shrink-0 place-items-center transition-colors hover:bg-hover data-popup-open:bg-press"
      >
        <Mark />
      </button>
    </Menu>
  );
}

function Tabs() {
  const docs = useApp((s) => s.docs);
  const active = useApp((s) => s.active);
  const dragging = useDrag((s) => s.on);
  const box = useRef<HTMLDivElement>(null);
  const [over, setOver] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll when the active tab changes
  useEffect(() => {
    box.current?.querySelector("[data-on]")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [active]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a tab came or went
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setOver(el.scrollWidth > el.clientWidth + 1));
    o.observe(el);
    return () => o.disconnect();
  }, [docs.length]);
  return (
    <>
      <div
        ref={box}
        role="tablist"
        aria-label="Open documents"
        className="flex h-full min-w-0 items-end gap-px overflow-x-auto [scrollbar-width:none]"
        onWheel={(e) => {
          if (box.current) box.current.scrollLeft += e.deltaY;
        }}
      >
        {docs.map((d) => {
          const on = d.key === active;
          return (
            <Context
              key={d.key}
              items={() => [
                { label: "Save", keys: "Ctrl+S", run: () => void saveDoc(d.key), off: !d.dirty },
                { label: "Show in folder", run: () => void attempt(ipc.showInFolder(d.path ?? "")), off: !d.path },
                { label: "Copy file path", run: () => void navigator.clipboard.writeText(d.path ?? ""), off: !d.path },
                "-",
                { label: "Close", keys: "Ctrl+W", run: () => void closeDoc(d.key) },
                {
                  label: "Close others",
                  off: docs.length < 2,
                  run: () => {
                    for (const o of docs) if (o.key !== d.key) void closeDoc(o.key);
                  },
                },
              ]}
            >
              <div
                data-on={on || undefined}
                className={clsx(
                  "group shrink-0 flex h-[30px] max-w-56 min-w-28 items-center rounded-t-md border border-b-0 transition-colors",
                  on ? "border-edge bg-raised" : "border-transparent text-ink-2 hover:bg-hover",
                  dragging && !on && "outline-1 -outline-offset-1 outline-bind outline-dashed",
                )}
                onPointerEnter={() => dragging && hover(d.key)}
                onPointerLeave={() => dragging && hover(null)}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={on}
                  aria-description={d.dirty ? "Unsaved changes. Delete closes the tab." : "Delete closes the tab."}
                  title={d.path ?? d.name}
                  onKeyDown={(e) => {
                    if (e.key !== "Delete") return;
                    e.preventDefault();
                    e.stopPropagation();
                    void closeDoc(d.key);
                  }}
                  onClick={() => set({ active: d.key })}
                  onAuxClick={(e) => e.button === 1 && void closeDoc(d.key)}
                  className="h-full min-w-0 flex-1 truncate rounded-t-md pl-3 text-left focus-visible:-outline-offset-2"
                >
                  {d.name}
                </button>
                <button
                  type="button"
                  // A tab list may only hold tabs. With the keyboard, Delete on the tab or Ctrl+W does this.
                  aria-hidden="true"
                  tabIndex={-1}
                  title="Close"
                  onClick={() => void closeDoc(d.key)}
                  className="relative mx-1 grid size-5 shrink-0 place-items-center rounded hover:bg-press"
                >
                  {d.dirty && <span className="absolute size-1.5 rounded-full bg-bind group-hover:opacity-0" />}
                  <X
                    size={13}
                    className={clsx(d.dirty ? "opacity-0 group-hover:opacity-100" : on ? "" : "opacity-0 group-hover:opacity-100")}
                  />
                </button>
              </div>
            </Context>
          );
        })}
      </div>
      {over && (
        <Menu items={docs.map((d) => ({ label: d.name, run: () => set({ active: d.key }) }))}>
          <button type="button" aria-label="All open documents" title="All open documents" className={clsx(square, "ml-1")}>
            <ChevronDown size={16} strokeWidth={1.75} />
          </button>
        </Menu>
      )}
    </>
  );
}

const win = getCurrentWindow();
const control = "grid h-full w-[46px] place-items-center transition-colors duration-100 focus-visible:-outline-offset-2";

function Controls() {
  const [max, setMax] = useState(false);
  const [hot, setHot] = useState(false);
  useEffect(() => {
    const read = () => void win.isMaximized().then(setMax);
    read();
    window.addEventListener("resize", read);
    // Windows owns the pointer over this button, so it can offer its snap layouts.
    const off = listen<boolean>("maximise-hover", (e) => setHot(e.payload));
    return () => {
      window.removeEventListener("resize", read);
      void off.then((f) => f());
    };
  }, []);
  return (
    <div className="flex h-full shrink-0">
      <button
        type="button"
        aria-label="Minimise"
        className={clsx(control, "hover:bg-hover active:bg-press")}
        onClick={() => void win.minimize()}
      >
        <svg width="10" height="10" aria-hidden="true">
          <path d="M0 5.5h10" stroke="currentColor" />
        </svg>
      </button>
      <button
        data-hot={hot || undefined}
        type="button"
        aria-label={max ? "Restore" : "Maximise"}
        className={clsx(control, "hover:bg-hover active:bg-press data-hot:bg-hover")}
        onClick={() => void win.toggleMaximize()}
      >
        <svg width="10" height="10" fill="none" stroke="currentColor" aria-hidden="true">
          {max ? <path d="M2.5 2.5v-2h7v7h-2M.5 2.5h7v7h-7z" /> : <path d="M.5.5h9v9h-9z" />}
        </svg>
      </button>
      <button
        type="button"
        aria-label="Close"
        className={clsx(control, "hover:bg-[#c42b1c] hover:text-white active:bg-[#b2271a] active:text-white")}
        onClick={() => void quit()}
      >
        <svg width="10" height="10" aria-hidden="true">
          <path d="M0 0l10 10M10 0L0 10" stroke="currentColor" />
        </svg>
      </button>
    </div>
  );
}

const square =
  "mb-0.5 grid size-7 shrink-0 place-items-center self-end rounded transition-colors hover:bg-hover active:bg-press aria-pressed:bg-raised aria-pressed:text-bind";

export function TitleBar() {
  const active = useApp((s) => s.active);
  return (
    <header className="relative z-20 flex h-9 shrink-0 items-center border-b border-edge bg-chrome" data-tauri-drag-region>
      {mac && <div className="h-full w-[76px] shrink-0" data-tauri-drag-region />}
      <MainMenu />
      <Tip label="Start page" keys={keysOf("home")}>
        <button
          type="button"
          aria-label="Start page"
          aria-pressed={active === "home"}
          className={square}
          onClick={() => set({ active: "home" })}
        >
          <Home size={16} strokeWidth={1.75} />
        </button>
      </Tip>
      <Tip label="Compare two versions" keys={keysOf("compare")}>
        <button
          type="button"
          aria-label="Compare two versions"
          aria-pressed={active === "compare"}
          className={square}
          onClick={() => set({ active: "compare" })}
        >
          <Columns2 size={16} strokeWidth={1.75} />
        </button>
      </Tip>
      <Tip label="Redact many files" keys={keysOf("many")}>
        <button
          type="button"
          aria-label="Redact many files"
          aria-pressed={active === "many"}
          className={square}
          onClick={() => set({ active: "many" })}
        >
          <FileStack size={16} strokeWidth={1.75} />
        </button>
      </Tip>
      <Tip label="Batch" keys={keysOf("batch")}>
        <button
          type="button"
          aria-label="Batch"
          aria-pressed={active === "batch"}
          className={clsx(square, "mr-2")}
          onClick={() => set({ active: "batch" })}
        >
          <FolderCog size={16} strokeWidth={1.75} />
        </button>
      </Tip>
      <Tabs />
      <Tip label="Open PDF" keys="Ctrl+O">
        <button type="button" aria-label="Open PDF" className={clsx(square, "ml-1")} onClick={() => run("open")}>
          <Plus size={16} strokeWidth={1.75} />
        </button>
      </Tip>
      <div className="h-full min-w-10 flex-1" data-tauri-drag-region />
      {!mac && <Controls />}
    </header>
  );
}
