// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { Bookmark, ChevronDown, ChevronRight, ChevronUp, FileStack, type LucideIcon, MessageSquareText, Search, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { deletePicked, goTo } from "@/app/actions";
import { useAllAnnots, useOutline } from "@/app/query";
import { type LeftTab, set, setView, useApp, useFind, useView } from "@/app/store";
import { css, fieldClass, IconButton, Toggle } from "@/components/ui/controls";
import { Context } from "@/components/ui/overlays";
import { usePanelWidth } from "@/components/ui/Resizer";
import { SheetImage } from "@/features/viewer/SheetImage";
import type { Annot, DocState, OutlineItem } from "@/lib/ipc";
import { clearFind, runFind, showHit, stepHit } from "./find";
import { pageMenu } from "./pageMenu";

const tabs: [LeftTab, LucideIcon, string][] = [
  ["pages", FileStack, "Pages"],
  ["outline", Bookmark, "Contents"],
  ["comments", MessageSquareText, "Comments"],
  ["find", Search, "Find"],
];

const Empty = ({ title, text }: { title: string; text: string }) => (
  <div className="px-4 pt-8 text-center">
    <p className="font-medium">{title}</p>
    <p className="mt-1 text-ink-2">{text}</p>
  </div>
);

function Thumbs({ doc }: { doc: DocState }) {
  const box = useRef<HTMLDivElement>(null);
  const { page } = useView(doc.key);
  const width = usePanelWidth("leftWidth", 220) - 84;
  const size = (i: number) => {
    const [w, h] = doc.pages[i] ?? [1, 1.4];
    const k = Math.min(width / w, (width * 1.42) / h);
    return [w * k, h * k] as const;
  };
  const list = useVirtualizer({
    count: doc.pages.length,
    getScrollElement: () => box.current,
    estimateSize: (i) => size(i)[1] + 18,
    overscan: 2,
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: sizes depend on the panel width
  useEffect(() => list.measure(), [width, doc.rev]);
  useEffect(() => list.scrollToIndex(page, { align: "auto" }), [page, list]);
  return (
    <div
      ref={box}
      className="h-full overflow-auto py-2"
      role="listbox"
      aria-label="Pages"
      tabIndex={0}
      onKeyDown={(e) => {
        const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
        if (d) {
          e.preventDefault();
          goTo(page + d);
        }
      }}
    >
      <div className="relative" style={{ height: list.getTotalSize() }}>
        {list.getVirtualItems().map((r) => {
          const [w, h] = size(r.index);
          return (
            <Context key={r.key} items={() => pageMenu(doc, r.index)} className="absolute inset-x-0">
              <button
                type="button"
                role="option"
                aria-selected={page === r.index}
                tabIndex={-1}
                aria-label={`Page ${r.index + 1}`}
                onClick={() => goTo(r.index)}
                className="group absolute inset-x-0 flex items-center gap-2 pr-6 pl-2"
                style={{ transform: `translateY(${r.start}px)`, height: h + 10 }}
              >
                <span className={clsx("num w-10 text-right text-sm", page === r.index ? "font-semibold text-bind" : "text-ink-2")}>
                  {r.index + 1}
                </span>
                <span className="grid flex-1 place-items-center">
                  <span
                    className={clsx(
                      "relative block bg-white shadow-sheet outline-offset-2",
                      page === r.index ? "outline-2 outline-bind" : "group-hover:outline-1 group-hover:outline-edge-strong",
                    )}
                    style={{ width: w, height: h }}
                  >
                    <SheetImage doc={doc.key} rev={doc.rev} page={r.index} width={w} />
                  </span>
                </span>
              </button>
            </Context>
          );
        })}
      </div>
    </div>
  );
}

function Branch({ item, depth, page }: { item: OutlineItem; depth: number; page: number }) {
  const [open, setOpen] = useState(depth < 1);
  const kids = item.children.length > 0;
  return (
    <li>
      <div
        className={clsx("flex h-7 items-center rounded pr-2 hover:bg-hover", item.page === page && "bg-bind-soft")}
        style={{ paddingLeft: depth * 14 + 4 }}
      >
        {kids ? (
          <button
            type="button"
            aria-label={open ? "Collapse" : "Expand"}
            aria-expanded={open}
            onClick={() => setOpen(!open)}
            className="grid size-5 shrink-0 place-items-center rounded hover:bg-press"
          >
            {open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
          </button>
        ) : (
          <span className="w-5 shrink-0" />
        )}
        <button
          type="button"
          title={item.title}
          disabled={item.page === null}
          onClick={() => item.page !== null && goTo(item.page)}
          className="h-full min-w-0 flex-1 truncate pl-1 text-left disabled:text-ink-2"
        >
          {item.title}
        </button>
        {item.page !== null && <span className="num pl-2 text-sm text-ink-2">{item.page + 1}</span>}
      </div>
      {open && kids && (
        <ul>
          {item.children.map((c, i) => (
            <Branch key={i} item={c} depth={depth + 1} page={page} />
          ))}
        </ul>
      )}
    </li>
  );
}

function Outline({ doc }: { doc: DocState }) {
  const { data } = useOutline(doc.key, doc.rev);
  const { page } = useView(doc.key);
  if (!data) return null;
  if (!data.length)
    return <Empty title="No table of contents" text="This PDF was made without bookmarks. Use the page thumbnails or Find instead." />;
  return (
    <ul className="h-full overflow-auto p-1.5">
      {data.map((o, i) => (
        <Branch key={i} item={o} depth={0} page={page} />
      ))}
    </ul>
  );
}

const names: Record<Annot["kind"], string> = {
  highlight: "Highlight",
  underline: "Underline",
  strike: "Strike-out",
  note: "Note",
  rect: "Rectangle",
  ellipse: "Ellipse",
  line: "Line",
  arrow: "Arrow",
  ink: "Drawing",
  text: "Text box",
  stamp: "Stamp",
  signature: "Visual signature",
  other: "Comment",
};
function Comments({ doc }: { doc: DocState }) {
  const { data } = useAllAnnots(doc.key, doc.rev);
  const v = useView(doc.key);
  const box = useRef<HTMLDivElement>(null);
  const rows = (data ?? []).flatMap((p) => p.items.map((a) => ({ page: p.page, a })));
  const list = useVirtualizer({ count: rows.length, getScrollElement: () => box.current, estimateSize: () => 52, overscan: 6 });
  if (!data) return null;
  if (!rows.length) return <Empty title="No comments yet" text="Highlights, notes and drawings you add will be listed here." />;
  return (
    <div ref={box} className="h-full overflow-auto">
      <ul className="relative" style={{ height: list.getTotalSize() }}>
        {list.getVirtualItems().map((r) => {
          const row = rows[r.index];
          if (!row) return null;
          const { a, page } = row;
          return (
            <li key={a.id} className="absolute inset-x-1.5" style={{ transform: `translateY(${r.start}px)`, height: 52 }}>
              <button
                type="button"
                onClick={() => {
                  setView(doc.key, { mode: "comment", tool: "select" });
                  goTo(page, a.rect);
                  setView(doc.key, { picked: { page, id: a.id } });
                }}
                onKeyDown={(e) => {
                  if (e.key === "Delete" && v.picked?.id === a.id) {
                    e.stopPropagation();
                    void deletePicked();
                  }
                }}
                className={clsx(
                  "flex h-[50px] w-full items-start gap-2 rounded px-2 py-1.5 text-left hover:bg-hover",
                  v.picked?.id === a.id && "bg-bind-soft",
                )}
              >
                <span className="mt-1 size-2.5 shrink-0 rounded-full border border-edge-strong" style={{ background: css(a.color) }} />
                <span className="min-w-0 flex-1">
                  <span className="flex justify-between gap-2">
                    <span className="truncate font-medium">{names[a.kind]}</span>
                    <span className="num text-sm text-ink-2">{page + 1}</span>
                  </span>
                  <span className="block truncate text-ink-2">{a.text || a.author || (a.kind === "other" ? a.subtype : "No text")}</span>
                </span>
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}

function Find({ doc }: { doc: DocState }) {
  const f = useFind(doc.key);
  const [text, setText] = useState(f.text);
  const [whole, setWhole] = useState(f.whole);
  const [exact, setExact] = useState(f.case);
  const box = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({ count: f.hits.length, getScrollElement: () => box.current, estimateSize: () => 48, overscan: 6 });
  const go = () => void runFind(doc.key, text, exact, whole);
  useEffect(() => {
    if (f.at >= 0) list.scrollToIndex(f.at, { align: "auto" });
  }, [f.at, list]);
  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-col gap-2 border-b border-edge p-2.5">
        <div className="relative">
          <input
            id="find-text"
            type="text"
            aria-label="Find text"
            placeholder="Find text"
            spellCheck={false}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                if (text === f.text && f.searched && f.hits.length) stepHit(doc.key, e.shiftKey ? -1 : 1);
                else go();
              } else if (e.key === "Escape") e.currentTarget.blur();
            }}
            className={clsx(fieldClass, "pr-7")}
          />
          {text && (
            <button
              type="button"
              aria-label="Clear"
              onClick={() => {
                setText("");
                clearFind(doc.key);
              }}
              className="absolute top-1 right-1 grid size-5 place-items-center rounded hover:bg-hover"
            >
              <X size={13} />
            </button>
          )}
        </div>
        <Toggle label="Match capitals" value={exact} onValue={setExact} />
        <Toggle label="Whole words" value={whole} onValue={setWhole} />
      </div>
      {f.searched && (
        <div className="num flex h-9 shrink-0 items-center justify-between border-b border-edge pr-1 pl-3 text-ink-2" aria-live="polite">
          <span>
            {f.hits.length ? `${f.at + 1} of ${f.hits.length}` : f.busy ? "Searching…" : "No matches"}
            {f.busy && f.hits.length ? "…" : ""}
          </span>
          <span className="flex">
            <IconButton
              icon={ChevronUp}
              size={26}
              label="Previous match"
              keys="Shift+Enter"
              disabled={!f.hits.length}
              onClick={() => stepHit(doc.key, -1)}
            />
            <IconButton
              icon={ChevronDown}
              size={26}
              label="Next match"
              keys="Enter"
              disabled={!f.hits.length}
              onClick={() => stepHit(doc.key, 1)}
            />
          </span>
        </div>
      )}
      <div ref={box} className="min-h-0 flex-1 overflow-auto">
        {f.error && <Empty title={f.error.message} text={f.error.hint} />}
        {f.searched && !f.busy && !f.hits.length && !f.error && (
          <Empty title={`Nothing found for “${f.text}”`} text="If this is a scan, recognise its text first in Tools." />
        )}
        <ul className="relative" style={{ height: list.getTotalSize() }}>
          {list.getVirtualItems().map((r) => {
            const h = f.hits[r.index];
            return (
              h && (
                <li key={r.key} className="absolute inset-x-1.5" style={{ transform: `translateY(${r.start}px)` }}>
                  <button
                    type="button"
                    onClick={() => showHit(doc.key, r.index)}
                    className={clsx(
                      "flex h-[46px] w-full gap-2 rounded px-2 py-1 text-left hover:bg-hover",
                      f.at === r.index && "bg-bind-soft",
                    )}
                  >
                    <span className="line-clamp-2 min-w-0 flex-1 break-words text-ink-2">
                      {/* Start on a whole word. */}
                      {h.before.replace(/^\S+\s+/, "")}
                      <b className="font-semibold text-ink">{h.text}</b>
                      {h.after}
                    </span>
                    <span className="num text-sm text-ink-2">{h.page + 1}</span>
                  </button>
                </li>
              )
            );
          })}
        </ul>
      </div>
    </div>
  );
}

export function LeftPanel({ doc, width }: { doc: DocState; width: number }) {
  const tab = useApp((s) => s.leftTab);
  return (
    <aside style={{ width }} className="flex shrink-0 flex-col bg-chrome" aria-label="Document panel">
      <div role="tablist" className="flex h-9 shrink-0 items-center gap-0.5 border-b border-edge px-1.5">
        {tabs.map(([t, Icon, l]) => (
          <button
            key={t}
            type="button"
            role="tab"
            title={l}
            aria-label={l}
            aria-selected={t === tab}
            onClick={() => set({ leftTab: t })}
            className={clsx(
              "flex h-6.5 items-center justify-center gap-1.5 rounded px-2 transition-colors",
              t === tab ? "bg-press font-medium" : "text-ink-2 hover:bg-hover",
            )}
          >
            <Icon size={16} strokeWidth={1.75} />
            {t === tab && l}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1" role="tabpanel">
        {tab === "pages" && <Thumbs doc={doc} />}
        {tab === "outline" && <Outline doc={doc} />}
        {tab === "comments" && <Comments doc={doc} />}
        {tab === "find" && <Find key={doc.key} doc={doc} />}
      </div>
    </aside>
  );
}
