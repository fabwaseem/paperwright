// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Droplets, FileArchive, FileImage, FileText, Hash, Lock, type LucideIcon, ScanSearch, ScanText } from "lucide-react";
import { type ReactNode, useState } from "react";
import { attempt, changed, edit, inFolder, pickFolder, runJob, saveCopyAs, saveSetting } from "@/app/actions";
import { set, type ToolPage, toast, useApp, useView } from "@/app/store";
import { Button, Choice, Labeled, Range, Segments, TextField, Toggle } from "@/components/ui/controls";
import { bytes } from "@/lib/format";
import { parsePages } from "@/lib/geometry";
import { type DocState, ipc } from "@/lib/ipc";
import { save as pickSave } from "@/lib/pick";
import { CheckTool } from "./CheckPanel";
import { CompressForm, NumberingForm, ProtectForm, start, WatermarkForm } from "./forms";

type Id = ToolPage;
const items: [Id, LucideIcon, string, string][] = [
  ["check", ScanSearch, "Check before sending", "Find what this PDF hides"],
  ["compress", FileArchive, "Compress", "Save a smaller copy"],
  ["protect", Lock, "Protect", "Add a password and limits"],
  ["ocr", ScanText, "Recognise text", "Make scans searchable"],
  ["watermark", Droplets, "Watermark", "Print text across pages"],
  ["numbers", Hash, "Page numbers", "Add numbers to pages"],
  ["images", FileImage, "Export pictures", "Save pages as PNG or JPEG"],
  ["text", FileText, "Export text", "Save all text as a TXT file"],
];

/** A page range typed by the user. Empty means every page. */
function useRange(doc: DocState) {
  const [text, setText] = useState("");
  const pages = text.trim() ? parsePages(text, doc.pages.length) : [];
  const field = (
    <TextField
      label="Pages"
      placeholder={doc.pages.length > 1 ? `All ${doc.pages.length}` : "All"}
      value={text}
      onValue={setText}
      error={pages ? undefined : `Use numbers from 1 to ${doc.pages.length}, such as 1-3, 5.`}
    />
  );
  return { field, pages };
}

export function Frame({ title, back, children, action }: { title: string; back: () => void; children: ReactNode; action: ReactNode }) {
  return (
    <>
      <header className="flex h-9 shrink-0 items-center gap-1 border-b border-edge px-1.5">
        <button
          type="button"
          aria-label="Back to all tools"
          onClick={back}
          className="grid size-7 place-items-center rounded hover:bg-hover active:bg-press"
        >
          <ArrowLeft size={16} />
        </button>
        <h2 className="font-semibold">{title}</h2>
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-auto p-3">{children}</div>
      <footer className="flex shrink-0 flex-col border-t border-edge p-3">{action}</footer>
    </>
  );
}

export function ToolsPanel({ doc }: { doc: DocState }) {
  const at = useApp((s) => s.toolPage);
  const setAt = (toolPage: Id | null) => set({ toolPage });
  const { ocr } = useApp((s) => s.able);
  const offered = items.filter(([id]) => id !== "ocr" || ocr);
  const back = () => setAt(null);
  const p = { doc, back };
  if (at === "compress") return <CompressTool {...p} />;
  if (at === "protect") return <ProtectTool {...p} />;
  if (at === "ocr") return <OcrTool {...p} />;
  if (at === "watermark") return <WatermarkTool {...p} />;
  if (at === "numbers") return <NumbersTool {...p} />;
  if (at === "images") return <ImagesTool {...p} />;
  if (at === "text") return <TextTool {...p} />;
  if (at === "check") return <CheckTool {...p} />;
  return (
    <div className="flex-1 overflow-auto p-1.5">
      {offered.map(([id, Icon, title, text]) => (
        <button
          key={id}
          type="button"
          onClick={() => setAt(id)}
          className="flex w-full items-center gap-3 rounded px-2.5 py-2 text-left transition-colors hover:bg-hover active:bg-press"
        >
          <Icon size={18} strokeWidth={1.6} className="shrink-0 text-bind" />
          <span className="min-w-0">
            <span className="block font-medium">{title}</span>
            <span className="block truncate text-ink-2">{text}</span>
          </span>
        </button>
      ))}
    </div>
  );
}

export type P = { doc: DocState; back: () => void };

function CompressTool({ doc, back }: P) {
  const [o, setO] = useState(start.compress);
  const go = async () => {
    const path = await saveCopyAs(doc, "small");
    if (!path) return;
    const r = await runJob("Compressing", (job) => ipc.compress(doc.key, o, path, job));
    if (r)
      toast({
        tone: "ok",
        title: `${bytes(r.before)} is now ${bytes(r.after)}`,
        body: `${Math.round((1 - r.after / r.before) * 100)}% smaller`,
        action: inFolder(r.path),
      });
  };
  return (
    <Frame
      title="Compress"
      back={back}
      action={
        <Button tone="main" onClick={() => void go()}>
          Save smaller copy…
        </Button>
      }
    >
      <p className="num text-ink-2">This PDF is {bytes(doc.size)}. Pictures take the most room, so scans shrink the most.</p>
      <CompressForm value={o} onValue={setO} />
    </Frame>
  );
}

function ProtectTool({ doc, back }: P) {
  const [o, setO] = useState(start.protect);
  const [again, setAgain] = useState("");
  const wrong = !!o.openPassword && again !== o.openPassword;
  const go = async () => {
    const path = await saveCopyAs(doc, "protected");
    if (!path) return;
    const r = await attempt(ipc.protect(doc.key, o, path));
    if (!r) return;
    setO(start.protect);
    setAgain("");
    toast({ tone: "ok", title: "Saved a protected copy", action: inFolder(r) });
  };
  return (
    <Frame
      title="Protect"
      back={back}
      action={
        <Button tone="main" disabled={wrong} onClick={() => void go()}>
          Save protected copy…
        </Button>
      }
    >
      <ProtectForm
        value={o}
        onValue={setO}
        confirm={
          o.openPassword && (
            <TextField
              label="Type it again"
              type="password"
              value={again}
              onValue={setAgain}
              error={again && wrong ? "The two passwords differ." : undefined}
            />
          )
        }
      />
    </Frame>
  );
}

export function useLanguages() {
  return useQuery({ queryKey: ["ocr-languages"], queryFn: ipc.ocrLanguages });
}
export function LanguageChoice() {
  const { data } = useLanguages();
  const lang = useApp((s) => s.settings.ocrLanguage) ?? "";
  if (!data) return null;
  if (!data.length)
    return (
      <p className="text-cut">
        Windows has no text recognition language installed. Add one in Windows Settings, under Time &amp; language, Language &amp; region.
      </p>
    );
  return (
    <Choice
      label="Language"
      value={data.some((l) => l[0] === lang) ? lang : ""}
      onValue={(v) => saveSetting("ocrLanguage", v)}
      options={[["", "Same as Windows"], ...data]}
    />
  );
}

function OcrTool({ doc, back }: P) {
  const range = useRange(doc);
  const [redo, setRedo] = useState(false);
  const { data } = useLanguages();
  const lang = useApp((s) => s.settings.ocrLanguage);
  const go = async () => {
    if (!range.pages) return;
    const pages = range.pages;
    const r = await runJob("Recognising text", (job, on) => ipc.ocr(doc.key, pages, redo, lang || null, job, on));
    if (!r) return;
    changed(r.state);
    toast({
      tone: "ok",
      title: `Read ${r.words.toLocaleString()} words on ${r.pages} ${r.pages === 1 ? "page" : "pages"}`,
      body: "You can now search, select and copy them. Save to keep the text.",
    });
  };
  return (
    <Frame
      title="Recognise text"
      back={back}
      action={
        <Button tone="main" disabled={!range.pages || !data?.length} onClick={() => void go()}>
          Recognise text
        </Button>
      }
    >
      <p className="text-ink-2">
        Reads scanned pages with the recognition built into Windows and lays invisible text over the picture. Nothing leaves this computer.
      </p>
      <LanguageChoice />
      {range.field}
      <Toggle label="Read pages that already have text" value={redo} onValue={setRedo} />
    </Frame>
  );
}

function WatermarkTool({ doc, back }: P) {
  const [o, setO] = useState(start.watermark);
  const range = useRange(doc);
  return (
    <Frame
      title="Watermark"
      back={back}
      action={
        <Button
          tone="main"
          disabled={!range.pages || !o.text.trim()}
          onClick={() => range.pages && void edit(ipc.watermark(doc.key, { ...o, pages: range.pages }))}
        >
          Add watermark
        </Button>
      }
    >
      <WatermarkForm value={o} onValue={setO} />
      {range.field}
    </Frame>
  );
}

function NumbersTool({ doc, back }: P) {
  const [o, setO] = useState(start.numbering);
  const range = useRange(doc);
  return (
    <Frame
      title="Page numbers"
      back={back}
      action={
        <Button
          tone="main"
          disabled={!range.pages}
          onClick={() => range.pages && void edit(ipc.numberPages(doc.key, { ...o, pages: range.pages }))}
        >
          Add page numbers
        </Button>
      }
    >
      <NumberingForm value={o} onValue={setO} />
      {range.field}
    </Frame>
  );
}

function ImagesTool({ doc, back }: P) {
  const [format, setFormat] = useState<"png" | "jpeg">("png");
  const [dpi, setDpi] = useState(150);
  const range = useRange(doc);
  const { page } = useView(doc.key);
  const go = async () => {
    const dir = range.pages && (await pickFolder());
    if (!dir || !range.pages) return;
    const pages = range.pages;
    const r = await runJob("Saving pictures", (job, on) => ipc.exportImages(doc.key, pages, dir, format, dpi, job, on));
    if (r?.[0]) toast({ tone: "ok", title: `Saved ${r.length} ${r.length === 1 ? "picture" : "pictures"}`, action: inFolder(r[0]) });
  };
  const [w = 595, h = 842] = doc.pages[page] ?? [];
  return (
    <Frame
      title="Export pictures"
      back={back}
      action={
        <Button tone="main" disabled={!range.pages} onClick={() => void go()}>
          Choose folder and save…
        </Button>
      }
    >
      <Labeled label="Format">
        {() => (
          <Segments
            label="Format"
            value={format}
            onValue={setFormat}
            options={[
              ["png", "PNG"],
              ["jpeg", "JPEG"],
            ]}
          />
        )}
      </Labeled>
      <Range label="Sharpness" value={dpi} min={72} max={600} step={6} show={(n) => `${n} dpi`} onValue={setDpi} />
      <p className="num text-ink-2">
        The current page will be {Math.round((w / 72) * dpi)} × {Math.round((h / 72) * dpi)} pixels.
      </p>
      {range.field}
    </Frame>
  );
}

function TextTool({ doc, back }: P) {
  const go = async () => {
    const path = await attempt(
      pickSave({ filters: [{ name: "Text", extensions: ["txt"] }], defaultPath: doc.name.replace(/\.pdf$/i, ".txt") }),
    );
    if (!path) return;
    const n = await runJob("Exporting text", (job, on) => ipc.exportText(doc.key, path, job, on));
    if (n) toast({ tone: "ok", title: `Saved ${n.toLocaleString()} characters`, action: inFolder(path) });
  };
  return (
    <Frame
      title="Export text"
      back={back}
      action={
        <Button tone="main" disabled={!doc.canCopy} onClick={() => void go()}>
          Save text…
        </Button>
      }
    >
      <p className="text-ink-2">
        Saves the text of all {doc.pages.length} pages in reading order. Layout, pictures and tables are not kept.
      </p>
      {!doc.canCopy && <p className="text-cut">The author of this PDF does not allow copying text.</p>}
    </Frame>
  );
}
