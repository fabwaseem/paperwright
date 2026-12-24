// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import {
  ArrowUpRight,
  Circle,
  Copy,
  FileOutput,
  FilePlus2,
  Highlighter,
  type LucideIcon,
  Minus,
  MousePointer2,
  Pencil,
  RotateCcw,
  RotateCw,
  Scissors,
  Square,
  SquareDashedMousePointer,
  Stamp,
  StickyNote,
  Strikethrough,
  TextSelect,
  Trash2,
  Type,
  Underline,
} from "lucide-react";
import type { ReactNode } from "react";
import { deletePages, deletePicked, edit, setMarks, setStyle, setTool } from "@/app/actions";
import { keysOf, run } from "@/app/commands";
import { useAnnots } from "@/app/query";
import { type Style, set, type Tool, useApp, useView } from "@/app/store";
import { Button, css, IconButton, INKS, MARKERS, Swatches } from "@/components/ui/controls";
import { Menu } from "@/components/ui/overlays";
import { type Annot, type DocState, ipc } from "@/lib/ipc";

const tools: [Tool, LucideIcon, string][] = [
  ["select", MousePointer2, "Select"],
  ["highlight", Highlighter, "Highlight"],
  ["underline", Underline, "Underline"],
  ["strike", Strikethrough, "Strike out"],
  ["note", StickyNote, "Sticky note"],
  ["text", Type, "Text box"],
  ["ink", Pencil, "Draw"],
  ["rect", Square, "Rectangle"],
  ["ellipse", Circle, "Ellipse"],
  ["line", Minus, "Line"],
  ["arrow", ArrowUpRight, "Arrow"],
  ["stamp", Stamp, "Stamp"],
];
export const STAMPS = ["APPROVED", "PAID", "RECEIVED", "DRAFT", "COPY", "CONFIDENTIAL", "VOID", "SIGN HERE"];

const Sep = () => <div className="mx-1.5 h-5 w-px shrink-0 bg-edge" />;
const Hint = ({ children }: { children: ReactNode }) => <p className="truncate px-2 text-ink-2">{children}</p>;

const hints: Partial<Record<Tool, string>> = {
  select: "Click a comment to change it, or pick a tool.",
  note: "Click where the note belongs.",
  ink: "Draw on the page. Strokes close together become one drawing.",
};
const marker = (k: string) => k === "highlight" || k === "note";
const textual = (k: string) => k === "text" || k === "stamp";
const shaped = (k: string) => k === "rect" || k === "ellipse";
const stroked = (k: string) => shaped(k) || k === "line" || k === "arrow" || k === "ink";

function StyleControls({
  picked,
  kind,
  value,
  onValue,
}: {
  picked: boolean;
  kind: string;
  value: Style;
  onValue: (s: Partial<Style>) => void;
}) {
  return (
    <>
      <Swatches label="Colour" value={value.color} onValue={(color) => onValue({ color })} colors={marker(kind) ? MARKERS : INKS} />
      {stroked(kind) && (
        <Menu items={[1, 2, 3, 5, 8].map((w) => ({ label: `${w} pt`, run: () => onValue({ width: w }) }))}>
          <button
            type="button"
            aria-label="Line thickness"
            className="num flex h-[30px] items-center gap-2 rounded px-2 hover:bg-hover data-popup-open:bg-press"
          >
            <span className="w-5 rounded" style={{ height: Math.min(8, value.width), background: css(value.color) }} />
            {value.width} pt
          </button>
        </Menu>
      )}
      {textual(kind) && !(kind === "stamp" && picked) && (
        <Menu items={[8, 9, 10, 11, 12, 14, 18, 24, 36].map((n) => ({ label: `${n} pt`, run: () => onValue({ fontSize: n }) }))}>
          <button
            type="button"
            aria-label="Text size"
            className="num h-[30px] shrink-0 rounded px-2 hover:bg-hover data-popup-open:bg-press"
          >
            {Math.round(value.fontSize)} pt
          </button>
        </Menu>
      )}
      {shaped(kind) && (
        <Button
          tone="quiet"
          aria-pressed={!!value.fill}
          className={value.fill ? "bg-press" : ""}
          onClick={() => onValue({ fill: value.fill ? null : value.color })}
        >
          Filled
        </Button>
      )}
      {(marker(kind) || shaped(kind)) && kind !== "note" && (
        <Menu items={[0.25, 0.4, 0.55, 0.75, 1].map((o) => ({ label: `${o * 100}%`, run: () => onValue({ opacity: o }) }))}>
          <button type="button" aria-label="Opacity" className="num h-[30px] shrink-0 rounded px-2 hover:bg-hover data-popup-open:bg-press">
            {Math.round(value.opacity * 100)}%<span className="@max-[930px]:hidden"> opaque</span>
          </button>
        </Menu>
      )}
    </>
  );
}

function CommentTray({ doc }: { doc: DocState }) {
  const v = useView(doc.key);
  const styles = useApp((s) => s.styles);
  const stamp = useApp((s) => s.stamp);
  const annots = useAnnots(doc.key, doc.rev, v.picked?.page ?? v.page);
  const picked = v.picked ? annots.data?.find((x) => x.id === v.picked?.id) : undefined;
  const kind = picked && picked.kind !== "other" ? picked.kind : v.tool;
  const style = picked ?? styles[v.tool];
  const change = (s: Partial<Style>) => {
    setStyle(kind, s);
    if (picked && v.picked) {
      const { id, subtype: _s, locked: _l, ...spec } = picked as Annot;
      void edit(ipc.annotUpdate(doc.key, v.picked.page, id, { ...spec, ...s }), true);
    }
  };
  return (
    <>
      {tools.map(([t, icon, label]) => (
        <IconButton
          key={t}
          icon={icon}
          label={label}
          keys={keysOf(`tool-${t}`)}
          on={v.tool === t}
          disabled={!doc.canAnnotate && t !== "select"}
          onClick={() => setTool(t)}
        />
      ))}
      <Sep />
      {style && kind !== "select" && kind !== "signature" ? (
        <StyleControls picked={!!picked} kind={kind} value={style} onValue={change} />
      ) : (
        <Hint>{doc.canAnnotate ? hints.select : "The author of this PDF does not allow comments."}</Hint>
      )}
      {v.tool === "stamp" && !picked && (
        <Menu items={STAMPS.map((s) => ({ label: s, run: () => set({ stamp: s }) }))}>
          <button
            type="button"
            aria-label="Stamp text"
            className="h-[30px] rounded px-2 font-semibold hover:bg-hover data-popup-open:bg-press"
          >
            {stamp}
          </button>
        </Menu>
      )}
      {!picked && hints[v.tool] && v.tool !== "select" && <Hint>{hints[v.tool]}</Hint>}
      {picked && (
        <>
          <Sep />
          <IconButton icon={Trash2} label="Delete comment" keys="Del" disabled={picked.locked} onClick={() => void deletePicked()} />
        </>
      )}
    </>
  );
}

function OrganiseTray({ doc }: { doc: DocState }) {
  const n = useView(doc.key).sheets.size;
  return (
    <>
      <IconButton icon={RotateCcw} label="Turn left" keys={keysOf("turn-left")} disabled={!n} onClick={() => run("turn-left")} />
      <IconButton icon={RotateCw} label="Turn right" keys={keysOf("turn-right")} disabled={!n} onClick={() => run("turn-right")} />
      <IconButton icon={Copy} label="Duplicate" keys={keysOf("duplicate")} disabled={!n} onClick={() => run("duplicate")} />
      <IconButton icon={Trash2} label="Delete" keys="Del" disabled={!n} onClick={() => void deletePages()} />
      <Sep />
      <Button tone="quiet" icon={FileOutput} disabled={!n} onClick={() => run("extract")}>
        Extract
      </Button>
      <Button tone="quiet" icon={FilePlus2} onClick={() => run("insert")}>
        Insert file
      </Button>
      <Button tone="quiet" onClick={() => run("blank")}>
        Insert blank
      </Button>
      <Button tone="quiet" icon={Scissors} onClick={() => run("split")}>
        Split
      </Button>
      <div className="flex-1" />
      <Hint>{n ? `${n} of ${doc.pages.length} selected` : "Drag sheets to reorder them. Drop PDFs here to insert them."}</Hint>
    </>
  );
}

export function Tray({ doc }: { doc: DocState }) {
  const v = useView(doc.key);
  if (v.mode === "read" || v.mode === "tools" || v.mode === "fill") return null;
  return (
    <div
      role="toolbar"
      aria-label="Tools"
      className="@container flex h-9 shrink-0 items-center gap-0.5 overflow-hidden whitespace-nowrap border-b border-edge bg-chrome px-1.5"
    >
      {v.mode === "comment" && <CommentTray doc={doc} />}
      {v.mode === "organise" && <OrganiseTray doc={doc} />}
      {v.mode === "edit" && (
        <Hint>
          {doc.canModify
            ? "Click a line of text to change it. Enter keeps the change, Esc leaves it as it was."
            : "The author of this PDF does not allow changes to its text."}
        </Hint>
      )}
      {v.mode === "redact" && (
        <>
          <Button
            tone="quiet"
            icon={SquareDashedMousePointer}
            aria-pressed={v.tool === "area"}
            className={v.tool === "area" ? "bg-press" : ""}
            onClick={() => setTool("area")}
          >
            Mark an area
          </Button>
          <Button
            tone="quiet"
            icon={TextSelect}
            aria-pressed={v.tool === "words"}
            className={v.tool === "words" ? "bg-press" : ""}
            onClick={() => setTool("words")}
          >
            Mark text
          </Button>
          <Sep />
          <Button
            tone="quiet"
            onClick={() => {
              const [w = 0, h = 0] = doc.pages[v.page] ?? [];
              void ipc
                .layer(doc.key, v.page)
                .then((l) => setMarks(doc.key, [...v.marks, { page: v.page, rect: l.bounds ?? { x0: 0, y0: 0, x1: w, y1: h } }]));
            }}
          >
            Mark whole page
          </Button>
          <Hint>Nothing is removed until you save the redacted copy.</Hint>
        </>
      )}
    </div>
  );
}
