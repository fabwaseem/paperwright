// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { mac, mod } from "@/lib/platform";
import * as a from "./actions";
import { activeDoc, app, openDialog, set, type Tool, type ToolPage, toast, viewOf } from "./store";

export interface Command {
  id: string;
  title: string;
  group: "File" | "Edit" | "View" | "Pages" | "Comment" | "Mode" | "Tools" | "Help";
  keys?: string;
  /** Only makes sense with a document open. */
  doc?: boolean;
  when?: () => boolean;
  run: () => void;
}

export function showFind() {
  set({ leftOpen: true, leftTab: "find" });
  requestAnimationFrame(() => {
    const i = document.getElementById("find-text");
    if (i instanceof HTMLInputElement) {
      i.focus();
      i.select();
    }
  });
}

const tool = (id: Tool, title: string, keys: string): Command => ({
  id: `tool-${id}`,
  title,
  group: "Comment",
  keys,
  doc: true,
  run: () => a.setTool(id),
});
const page = (id: ToolPage, title: string): Command => ({
  id: `page-${id}`,
  title,
  group: "Tools",
  doc: true,
  run: () => {
    a.setMode("tools");
    set({ toolPage: id });
  },
});
const organising = () => {
  const d = activeDoc();
  return !!d && viewOf(d.key).mode === "organise";
};

export const commands: Command[] = [
  { id: "open", title: "Open PDF…", group: "File", keys: "Ctrl+O", run: () => void a.openDialogFiles() },
  { id: "save", title: "Save", group: "File", keys: "Ctrl+S", doc: true, run: () => void a.saveDoc(activeDoc()?.key ?? 0) },
  {
    id: "save-as",
    title: "Save as…",
    group: "File",
    keys: "Ctrl+Shift+S",
    doc: true,
    run: () => void a.saveDoc(activeDoc()?.key ?? 0, true),
  },
  { id: "print", title: "Print…", group: "File", keys: "Ctrl+P", doc: true, run: print },
  { id: "close", title: "Close document", group: "File", keys: "Ctrl+W", doc: true, run: () => void a.closeDoc(activeDoc()?.key ?? 0) },
  { id: "merge", title: "Merge PDFs…", group: "File", run: () => openDialog({ type: "combine", kind: "merge", paths: [] }) },
  {
    id: "pictures",
    title: "Make a PDF from pictures…",
    group: "File",
    run: () => openDialog({ type: "combine", kind: "pictures", paths: [] }),
  },
  { id: "check", title: "Check a PDF before you send it", group: "File", keys: "Ctrl+Shift+K", run: () => void a.checkFile() },
  {
    id: "compare",
    title: "Compare two versions",
    group: "File",
    keys: "Ctrl+Shift+D",
    run: () => {
      const d = activeDoc();
      if (d) a.compareWith(d.key);
      else set({ active: "compare" });
    },
  },
  { id: "many", title: "Redact many files at once", group: "File", keys: "Ctrl+Shift+M", run: () => set({ active: "many" }) },
  { id: "batch", title: "Batch: process a folder", group: "File", keys: "Ctrl+Shift+B", run: () => set({ active: "batch" }) },
  { id: "home", title: "Go to the start page", group: "File", keys: "Ctrl+Shift+H", run: () => set({ active: "home" }) },
  { id: "sample", title: "Open the sample lease", group: "File", run: () => void a.openSample() },

  { id: "undo", title: "Undo", group: "Edit", keys: "Ctrl+Z", doc: true, run: () => void a.undo() },
  { id: "redo", title: "Redo", group: "Edit", keys: "Ctrl+Y", doc: true, run: () => void a.undo(true) },
  { id: "find", title: "Find in document", group: "Edit", keys: "Ctrl+F", doc: true, run: showFind },

  { id: "zoom-in", title: "Zoom in", group: "View", keys: "Ctrl+=", doc: true, run: () => a.zoomStep(1) },
  { id: "zoom-out", title: "Zoom out", group: "View", keys: "Ctrl+-", doc: true, run: () => a.zoomStep(-1) },
  { id: "zoom-100", title: "Actual size", group: "View", keys: "Ctrl+1", doc: true, run: () => a.zoomTo(1) },
  { id: "zoom-width", title: "Fit width", group: "View", keys: "Ctrl+2", doc: true, run: () => a.zoomTo("width") },
  { id: "zoom-page", title: "Fit page", group: "View", keys: "Ctrl+0", doc: true, run: () => a.zoomTo("page") },
  { id: "two", title: "One or two pages side by side", group: "View", keys: "Ctrl+Shift+2", doc: true, run: a.toggleTwo },
  {
    id: "panel",
    title: "Show or hide the left panel",
    group: "View",
    keys: "Ctrl+B",
    doc: true,
    run: () => set((s) => ({ leftOpen: !s.leftOpen })),
  },
  { id: "next", title: "Next page", group: "View", keys: "Ctrl+PageDown", doc: true, run: () => step(1) },
  { id: "prev", title: "Previous page", group: "View", keys: "Ctrl+PageUp", doc: true, run: () => step(-1) },
  { id: "first", title: "First page", group: "View", keys: "Ctrl+Home", doc: true, run: () => a.goTo(0) },
  { id: "last", title: "Last page", group: "View", keys: "Ctrl+End", doc: true, run: () => a.goTo(1e9) },
  { id: "tab-next", title: "Next tab", group: "View", keys: "Ctrl+Tab", when: () => app().docs.length > 0, run: () => tab(1) },
  { id: "tab-prev", title: "Previous tab", group: "View", keys: "Ctrl+Shift+Tab", when: () => app().docs.length > 0, run: () => tab(-1) },

  { id: "mode-read", title: "Read", group: "Mode", keys: "Alt+1", doc: true, run: () => a.setMode("read") },
  { id: "mode-comment", title: "Comment", group: "Mode", keys: "Alt+2", doc: true, run: () => a.setMode("comment") },
  { id: "mode-fill", title: "Fill and sign", group: "Mode", keys: "Alt+3", doc: true, run: () => a.setMode("fill") },
  { id: "mode-edit", title: "Edit text", group: "Mode", keys: "Alt+4", doc: true, run: () => a.setMode("edit") },
  { id: "mode-redact", title: "Redact", group: "Mode", keys: "Alt+5", doc: true, run: () => a.setMode("redact") },
  { id: "mode-organise", title: "Organise pages", group: "Mode", keys: "Alt+6", doc: true, run: () => a.setMode("organise") },
  {
    id: "mode-tools",
    title: "Tools",
    group: "Mode",
    keys: "Alt+7",
    doc: true,
    run: () => a.setMode("tools"),
  },

  page("compress", "Compress into a smaller copy"),
  page("protect", "Protect with a password"),
  page("ocr", "Recognise text in scans (OCR)"),
  page("watermark", "Add a watermark"),
  page("numbers", "Add page numbers"),
  page("images", "Export pages as pictures"),
  page("text", "Export text"),
  page("check", "Check for hidden content before sending"),
  {
    id: "signature",
    title: "New visual signature…",
    group: "Tools",
    doc: true,
    run: () => {
      a.setMode("fill");
      openDialog({ type: "signature" });
    },
  },

  tool("select", "Select", "V"),
  tool("highlight", "Highlight text", "H"),
  tool("underline", "Underline text", "U"),
  tool("strike", "Strike out text", "K"),
  tool("note", "Sticky note", "N"),
  tool("text", "Text box", "T"),
  tool("ink", "Draw", "D"),
  tool("rect", "Rectangle", "R"),
  tool("ellipse", "Ellipse", "E"),
  tool("line", "Line", "L"),
  tool("arrow", "Arrow", "A"),
  tool("stamp", "Stamp", "S"),

  { id: "turn-right", title: "Turn pages right", group: "Pages", keys: "Ctrl+R", doc: true, run: () => void a.turnPages(90) },
  { id: "turn-left", title: "Turn pages left", group: "Pages", keys: "Ctrl+Shift+R", doc: true, run: () => void a.turnPages(270) },
  {
    id: "duplicate",
    title: "Duplicate pages",
    group: "Pages",
    keys: "Ctrl+D",
    doc: true,
    when: organising,
    run: () => void a.duplicatePages(),
  },
  {
    id: "extract",
    title: "Extract pages to a new PDF…",
    group: "Pages",
    keys: "Ctrl+Shift+E",
    doc: true,
    run: () => void a.extractPages(),
  },
  { id: "insert", title: "Insert pages from a file…", group: "Pages", keys: "Ctrl+Shift+I", doc: true, run: () => void a.insertFiles() },
  { id: "blank", title: "Insert a blank page", group: "Pages", doc: true, run: () => void a.insertBlank() },
  { id: "delete-pages", title: "Delete pages", group: "Pages", doc: true, run: () => void a.deletePages() },
  { id: "split", title: "Split into several files…", group: "Pages", doc: true, run: () => openDialog({ type: "split" }) },

  { id: "palette", title: "Search every command", group: "Help", keys: "Ctrl+K", run: () => openDialog({ type: "palette" }) },
  { id: "shortcuts", title: "Keyboard shortcuts", group: "Help", keys: "F1", run: () => openDialog({ type: "shortcuts" }) },
  { id: "settings", title: "Settings", group: "Help", keys: "Ctrl+,", run: () => openDialog({ type: "settings" }) },
];

function step(by: number) {
  const d = activeDoc();
  if (d) a.goTo(viewOf(d.key).page + by);
}
function tab(by: number) {
  const { docs, active } = app();
  const i = docs.findIndex((d) => d.key === active);
  const d = docs[(i + by + docs.length) % docs.length];
  if (d) set({ active: d.key });
}

function print() {
  if (app().able.print) openDialog({ type: "print" });
  else
    toast({
      tone: "info",
      title: "Paperwright can only print on Windows for now.",
      body: "Save the PDF and print it from another program.",
    });
}

/** Left out of lists where this system cannot do it. The shortcut still explains why. */
export const offered = (c: Command) => c.id !== "print" || app().able.print;
export const available = (c: Command) => (!c.doc || !!activeDoc()) && (!c.when || c.when());
export const byId = (id: string) => commands.find((c) => c.id === id);
export const run = (id: string) => byId(id)?.run();
export const keysOf = (id: string) => byId(id)?.keys;

function chord(e: KeyboardEvent): string {
  const k = e.key === "+" ? "=" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  // Shift changes digits into symbols, so digits are read from the key itself.
  const key = /^Digit\d$/.test(e.code) ? e.code.slice(5) : k;
  if (mac && e.metaKey && e.shiftKey && key === "Z") return "Ctrl+Y";
  return [(mod(e) || (e.ctrlKey && key === "Tab")) && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean).join("+");
}

const typing = (t: EventTarget | null) =>
  t instanceof HTMLElement &&
  (t.isContentEditable ||
    /^(TEXTAREA|SELECT)$/.test(t.tagName) ||
    (t instanceof HTMLInputElement && !/^(checkbox|radio|range|button)$/.test(t.type)));

export function onKey(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing) return;
  if (e.key === "F5" || (mod(e) && !e.shiftKey && (e.key === "g" || e.key === "j"))) {
    e.preventDefault(); // The web view's own reload, print and find have no place here.
    return;
  }
  // Never the web view's own print window, which would print the interface.
  if (mod(e) && e.key.toLowerCase() === "p") e.preventDefault();
  const c = chord(e);
  const cmd = commands.find((x) => x.keys === c && available(x));
  const inField = typing(e.target);
  const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
  if (app().dialog && cmd?.id !== "palette") return;
  if (inField && (plain || ["undo", "redo"].includes(cmd?.id ?? "")) && e.key !== "F1") return;
  if (cmd) {
    e.preventDefault();
    cmd.run();
    return;
  }
  const d = activeDoc();
  if (!d || !plain) return;
  const v = viewOf(d.key);
  if (e.key === "Delete" || e.key === "Backspace") {
    if (v.mode === "organise" && v.sheets.size) void a.deletePages();
    else if (v.picked) void a.deletePicked();
    else return;
    e.preventDefault();
  } else if (e.key === "Escape") {
    if (v.tool !== "select" && v.tool !== "area") a.setTool("select");
    else if (v.picked || v.sel || v.sheets.size) a.clearPicks(d.key);
  }
}
