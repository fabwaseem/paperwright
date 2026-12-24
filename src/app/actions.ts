// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { getCurrentWindow } from "@tauri-apps/api/window";
import { plan } from "@/features/organise/order";
import { fileFor, type Habits } from "@/features/print/setup";
import { fileName, folderPart } from "@/lib/format";
import {
  type Annot,
  type AppError,
  type DocState,
  ipc,
  type PageFit,
  type PrintSetup,
  type Progress,
  type RedactResult,
  type Region,
  type Slot,
  type Spec,
  toError,
} from "@/lib/ipc";
import { open as pickFile, save as pickSave } from "@/lib/pick";
import { cachedAnnots, carry, queries } from "./query";
import {
  activeDoc,
  app,
  type Mode,
  newView,
  openDialog,
  type Style,
  set,
  setFind,
  setView,
  showError,
  type Tool,
  toast,
  viewOf,
  type Zoom,
} from "./store";

const PDF = [{ name: "PDF documents", extensions: ["pdf"] }];
const PICTURES = [{ name: "Pictures", extensions: ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"] }];

/** Wait for work and tell the user in plain words when it fails. */
export async function attempt<T>(work: Promise<T>): Promise<T | undefined> {
  try {
    return await work;
  } catch (e) {
    fail(toError(e));
    return undefined;
  }
}

function fail(e: AppError) {
  if (e.code === "cancelled") return;
  showError(e);
}

export async function runJob<T>(title: string, work: (job: string, on: (p: Progress) => void) => Promise<T>): Promise<T | undefined> {
  if (app().job) {
    toast({ tone: "info", title: "Another task is still running.", body: "Wait for it to finish, or stop it first." });
    return undefined;
  }
  const id = crypto.randomUUID();
  set({ job: { id, title, progress: null, stopping: false } });
  try {
    return await attempt(work(id, (progress) => set((s) => (s.job?.id === id ? { job: { ...s.job, progress } } : s))));
  } finally {
    set((s) => (s.job?.id === id ? { job: null } : s));
  }
}
export function stopJob() {
  const j = app().job;
  if (!j) return;
  set({ job: { ...j, stopping: true } });
  void ipc.stop(j.id);
}

export function saveSetting(key: string, value: string) {
  set((s) => ({ settings: { ...s.settings, [key]: value } }));
  void attempt(ipc.set(key, value));
}

// ---- documents

function added(d: DocState, mode?: Mode) {
  const known = app().docs.some((x) => x.key === d.key);
  set((s) => {
    const v = newView();
    const r = s.recents.find((x) => x.path === d.path);
    if (r) {
      const z = Number(r.zoom);
      v.zoom = r.zoom === "page" || r.zoom === "width" ? r.zoom : z > 0 ? z : "width";
      if (r.page > 0 && r.page < d.pages.length) {
        v.page = r.page;
        v.goto = { page: r.page, n: 1 };
      }
    }
    if (mode) v.mode = mode;
    return {
      docs: known ? s.docs.map((x) => (x.key === d.key ? d : x)) : [...s.docs, d],
      views: known ? s.views : { ...s.views, [d.key]: v },
      active: d.key,
    };
  });
  void refreshRecents();
}

export async function refreshRecents() {
  const recents = await attempt(ipc.recents());
  if (recents) set({ recents });
}

export async function openPath(path: string, password?: string): Promise<boolean> {
  try {
    added(await ipc.openFile(path, password));
    return true;
  } catch (e) {
    const x = toError(e);
    if (x.code === "password" || x.code === "password_wrong") openDialog({ type: "password", path, wrong: x.code === "password_wrong" });
    else if (x.code === "engine") fail(x);
    else toast({ tone: "error", title: `“${fileName(path)}” did not open.`, body: `${x.message} ${x.hint}` });
    if (x.code === "not_found") void refreshRecents();
    return false;
  }
}
export async function openPaths(paths: string[]) {
  // A damaged file does not hold up the rest. A password question does, because it takes over the window.
  for (const p of paths) if (!(await openPath(p)) && app().dialog) break;
}
export async function openDialogFiles() {
  const p = await attempt(pickFile({ multiple: true, filters: PDF }));
  if (p) await openPaths(p);
}
export async function openSample() {
  const d = await attempt(ipc.openSample());
  if (d) added(d);
}

/** Take in the new state after an edit. */
/** `still`: pages kept their place, order and size. */
export function changed(d: DocState, still = false) {
  const old = app().docs.find((x) => x.key === d.key);
  // Answers can overtake each other. The newest state wins.
  if (old && d.rev < old.rev) return old;
  if (old && still) carry(d.key, old.rev, d.rev);
  set((s) => ({ docs: s.docs.map((x) => (x.key === d.key ? d : x)) }));
  void queries.invalidateQueries({ queryKey: ["doc", d.key], refetchType: "none" });
  const v = viewOf(d.key);
  if (old && old.pages.length !== d.pages.length) setView(d.key, { page: Math.min(v.page, d.pages.length - 1), sheets: new Set() });
  if (old && old.rev !== d.rev) setFind(d.key, { hits: [], at: -1, searched: false });
  return d;
}

/** Redaction marks are tied to page numbers, so they cannot outlive a reorder. */
export function pagesMoved(key: number) {
  if (!viewOf(key).marks.length) return;
  setView(key, { marks: [], markLog: [] });
  toast({ tone: "info", title: "Redaction marks were cleared.", body: "Pages moved, so the marks no longer match them." });
}

export async function edit(work: Promise<DocState>, still = false): Promise<DocState | undefined> {
  const d = await attempt(work);
  return d && changed(d, still);
}

export async function undo(redo = false) {
  const d = activeDoc();
  if (!d) return;
  const v = viewOf(d.key);
  if (v.mode === "redact" && !redo && v.markLog.length) {
    setView(d.key, { marks: v.markLog.at(-1) ?? [], markLog: v.markLog.slice(0, -1) });
    return;
  }
  const label = redo ? d.redo : d.undo;
  if (!label) return;
  const n = await edit(ipc.undo(d.key, redo));
  if (n) {
    setView(d.key, { picked: null, sheets: new Set() });
    if (/page|split|organ|turn|move|delete p|duplicate/i.test(label)) pagesMoved(d.key);
  }
}

export async function saveDoc(key: number, as = false, force = false): Promise<boolean> {
  const d = app().docs.find((x) => x.key === key);
  if (!d) return true;
  let path: string | null = null;
  if (as || !d.path) {
    path = (await attempt(pickSave({ filters: PDF, defaultPath: d.path ?? d.name }))) ?? null;
    if (!path) return false;
  }
  try {
    changed(await ipc.save(key, path, force));
    toast({ tone: "ok", title: `Saved ${app().docs.find((x) => x.key === key)?.name ?? ""}` });
    void refreshRecents();
    return true;
  } catch (e) {
    const x = toError(e);
    if (x.code === "changed") openDialog({ type: "changed", key, name: d.name });
    else fail(x);
    return false;
  }
}

function remember(key: number) {
  const s = app();
  const d = s.docs.find((x) => x.key === key);
  const v = s.views[key];
  if (d?.path && v) void ipc.rememberPosition(d.path, v.page, String(v.zoom)).catch(() => {});
}

export async function closeDoc(key: number, discard = false) {
  const s = app();
  const i = s.docs.findIndex((d) => d.key === key);
  const d = s.docs[i];
  if (!d) return;
  // A sample or a new file nobody touched is not worth a question.
  if (d.dirty && (d.undo || d.name !== "Sample lease.pdf") && !discard) {
    openDialog({ type: "close", keys: [key], quit: false });
    return;
  }
  remember(key);
  set((s) => {
    const docs = s.docs.filter((x) => x.key !== key);
    const { [key]: _v, ...views } = s.views;
    const { [key]: _f, ...finds } = s.finds;
    return { docs, views, finds, active: s.active === key ? ((docs[i] ?? docs[i - 1])?.key ?? "home") : s.active };
  });
  queries.removeQueries({ queryKey: ["doc", key] });
  await attempt(ipc.close(key));
  void refreshRecents();
}

export const unsaved = () => app().docs.filter((d) => d.dirty && (d.undo || d.name !== "Sample lease.pdf"));

export async function quit(force = false) {
  const u = unsaved();
  if (u.length && !force) {
    openDialog({ type: "close", keys: u.map((d) => d.key), quit: true });
    return;
  }
  for (const d of app().docs) remember(d.key);
  // Every unsaved file was decided on, so nothing is left to rescue.
  await ipc.leave().catch(() => {});
  await getCurrentWindow().destroy();
}

// ---- view

export function goTo(page: number, rect?: { x0: number; y0: number; x1: number; y1: number }) {
  const d = activeDoc();
  if (!d) return;
  const p = Math.max(0, Math.min(d.pages.length - 1, page));
  setView(d.key, { page: p, goto: { page: p, rect, n: (viewOf(d.key).goto?.n ?? 0) + 1 } });
}
const STEPS = [0.1, 0.25, 0.5, 0.67, 0.75, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5, 6.4];
/** Sheet widths on the organising bench. */
export const SHEETS = [92, 124, 168, 224, 300];
export function zoomTo(zoom: Zoom) {
  const d = activeDoc();
  if (d) setView(d.key, { zoom: typeof zoom === "number" ? Math.max(0.1, Math.min(6.4, zoom)) : zoom });
}
export function zoomStep(dir: 1 | -1) {
  const d = activeDoc();
  if (!d) return;
  if (viewOf(d.key).mode === "organise") {
    const size = app().sheetSize;
    const to = dir > 0 ? SHEETS.find((s) => s > size) : SHEETS.findLast((s) => s < size);
    if (to) set({ sheetSize: to, sheetPinned: true });
    return;
  }
  const now = viewOf(d.key).scale;
  const next = dir > 0 ? STEPS.find((s) => s > now * 1.02) : STEPS.findLast((s) => s < now * 0.98);
  if (next) zoomTo(next);
}

const firstTool: Record<Mode, Tool> = {
  read: "select",
  comment: "select",
  fill: "select",
  edit: "select",
  redact: "area",
  organise: "select",
  tools: "select",
};
export function setMode(mode: Mode) {
  const d = activeDoc();
  if (!d) return;
  if (viewOf(d.key).mode === "organise" && mode !== "organise") goTo(viewOf(d.key).page);
  setView(d.key, { mode, tool: firstTool[mode], picked: null, sel: null, sheets: new Set() });
  set({ signing: null });
}
export function setTool(tool: Tool) {
  const d = activeDoc();
  if (!d) return;
  const v = viewOf(d.key);
  const mode: Mode = tool === "area" || tool === "words" ? "redact" : tool === "sign" ? "fill" : tool === "select" ? v.mode : "comment";
  setView(d.key, { tool, mode, picked: null, sel: null });
  if (tool !== "sign") set({ signing: null });
}
export function toggleTwo() {
  const two = !app().two;
  set({ two });
  saveSetting("layout", two ? "two" : "one");
  const d = activeDoc();
  if (d) goTo(viewOf(d.key).page);
}

// ---- annotations

export function setStyle(tool: string, s: Partial<Style>) {
  const styles = { ...app().styles };
  const base = styles[tool];
  if (!base) return;
  styles[tool] = { ...base, ...s };
  set({ styles });
  saveSetting("annotStyle", JSON.stringify(styles));
}
export function specFor(kind: Spec["kind"], s: Partial<Spec>): Spec {
  const st = app().styles[kind];
  return {
    kind,
    rect: { x0: 0, y0: 0, x1: 0, y1: 0 },
    quads: [],
    points: [],
    color: st?.color ?? [0, 0, 0],
    fill: st?.fill ?? null,
    width: st?.width ?? 1,
    opacity: st?.opacity ?? 1,
    text: "",
    fontSize: st?.fontSize ?? 12,
    author: app().settings.author ?? "",
    ...s,
  };
}
export async function addAnnot(page: number, spec: Spec, pick = true) {
  const d = activeDoc();
  if (!d) return;
  const r = await attempt(ipc.annotCreate(d.key, page, spec));
  if (!r) return;
  const { key, rev } = r.state;
  changed(r.state, true);
  // Clickable at once, and marked as old so the true list replaces it.
  const at = ["doc", key, "annots", page, rev];
  const list = cachedAnnots(key, rev, page) ?? [];
  if (!list.some((x) => x.id === r.id))
    queries.setQueryData(at, [...list, { ...spec, id: r.id, subtype: "", locked: false } satisfies Annot]);
  void queries.invalidateQueries({ queryKey: at });
  if (pick) setView(d.key, { picked: { page, id: r.id } });
}
export async function deletePicked() {
  const d = activeDoc();
  const p = d && viewOf(d.key).picked;
  if (!d || !p) return;
  setView(d.key, { picked: null });
  if (await edit(ipc.annotDelete(d.key, [p.id]), true))
    toast({ tone: "info", title: "Comment deleted", action: { label: "Undo", run: () => void undo() } });
}

// ---- pages

export async function arrange(key: number, slots: Slot[], label: string) {
  const old = app().docs.find((x) => x.key === key);
  if (old)
    plan(
      key,
      old.rev,
      old.pages.length,
      slots.map((s) => s.from),
    );
  const d = await edit(ipc.arrange(key, slots, label));
  if (d) pagesMoved(key);
  return d;
}
const all = (d: DocState): Slot[] => d.pages.map((_, from) => ({ from, turn: 0 }));
export function pageTargets(d: DocState): number[] {
  const v = viewOf(d.key);
  return v.sheets.size ? [...v.sheets].sort((a, b) => a - b) : [v.page];
}
const plural = (n: number) => (n === 1 ? "page" : `${n} pages`);
export function turnPages(by: 90 | 270) {
  const d = activeDoc();
  if (!d) return Promise.resolve(undefined);
  const t = new Set(pageTargets(d));
  const keep = viewOf(d.key).sheets;
  set({ turning: { key: d.key, rev: d.rev, pages: t, by: by === 90 ? 90 : -90 } });
  return arrange(
    d.key,
    all(d).map((s) => (t.has(s.from) ? { ...s, turn: by } : s)),
    `Turn ${plural(t.size)}`,
  ).then((r) => {
    if (r) setView(d.key, { sheets: keep });
    else set({ turning: null });
    return r;
  });
}
export async function deletePages() {
  const d = activeDoc();
  if (!d) return;
  const t = new Set(pageTargets(d));
  if (t.size === d.pages.length) {
    toast({ tone: "info", title: "A PDF needs at least one page.", body: "Leave one page unselected." });
    return;
  }
  const r = await arrange(
    d.key,
    all(d).filter((s) => !t.has(s.from)),
    `Delete ${plural(t.size)}`,
  );
  if (r) toast({ tone: "info", title: `Deleted ${plural(t.size)}`, action: { label: "Undo", run: () => void undo() } });
}
export async function duplicatePages() {
  const d = activeDoc();
  if (!d) return;
  const t = new Set(pageTargets(d));
  await arrange(
    d.key,
    all(d).flatMap((s) => (t.has(s.from) ? [s, s] : [s])),
    `Duplicate ${plural(t.size)}`,
  );
}
export async function insertFiles(at?: number, paths?: string[]) {
  const d = activeDoc();
  if (!d) return;
  const p = paths ?? (await attempt(pickFile({ multiple: true, filters: PDF })));
  if (!p?.length) return;
  if (await edit(ipc.insertFiles(d.key, p, at ?? (pageTargets(d).at(-1) ?? 0) + 1))) pagesMoved(d.key);
}
export async function insertBlank() {
  const d = activeDoc();
  if (d && (await edit(ipc.insertBlank(d.key, (pageTargets(d).at(-1) ?? 0) + 1)))) pagesMoved(d.key);
}
const stem = (n: string) => n.replace(/\.pdf$/i, "");
export const inFolder = (path: string) => ({ label: "Show in folder", run: () => void attempt(ipc.showInFolder(path)) });

export async function saveCopyAs(d: DocState, suffix: string) {
  const dir = d.path ? folderPart(d.path) : "";
  return (await attempt(pickSave({ filters: PDF, defaultPath: `${dir}${stem(d.name)} ${suffix}.pdf` }))) ?? undefined;
}
export async function extractPages() {
  const d = activeDoc();
  if (!d) return;
  const t = pageTargets(d);
  const path = await saveCopyAs(d, t.length === 1 ? `page ${(t[0] ?? 0) + 1}` : `${t.length} pages`);
  if (!path) return;
  const r = await attempt(ipc.extract(d.key, t, path));
  if (r)
    toast({
      tone: "ok",
      title: `Saved ${t.length === 1 ? "1 page" : plural(t.length)} to a new PDF`,
      action: { label: "Open", run: () => void openPath(r) },
    });
}
export async function pickFolder(): Promise<string | undefined> {
  return (await attempt(pickFile({ directory: true }))) ?? undefined;
}
export async function pickPdfs() {
  return (await attempt(pickFile({ multiple: true, filters: PDF }))) ?? [];
}
export async function pickPictures() {
  return (await attempt(pickFile({ multiple: true, filters: PICTURES }))) ?? [];
}
export async function combine(kind: "merge" | "pictures", paths: string[], fit: PageFit) {
  const d = await attempt(kind === "merge" ? ipc.merge(paths) : ipc.imagesToPdf(paths, fit));
  if (d) added(d, kind === "merge" ? "organise" : undefined);
  return !!d;
}

// ---- redaction

export function setMarks(key: number, marks: Region[]) {
  const v = viewOf(key);
  setView(key, { marks, markLog: [...v.markLog.slice(-99), v.marks] });
}
export async function redact() {
  const d = activeDoc();
  if (!d) return;
  const marks = viewOf(d.key).marks;
  const path = await saveCopyAs(d, "redacted");
  if (!path) return;
  const result = await runJob("Redacting and checking the copy", () => ipc.redact(d.key, marks, path));
  if (result) openDialog({ type: "proof", result: { ...result, marks }, original: d.name });
}

/** Say what a PDF hides: the one in front, or one to choose. */
export async function checkFile() {
  if (!activeDoc()) {
    const p = await attempt(pickFile({ filters: PDF }));
    if (!p || !(await openPath(p))) return;
  }
  setMode("tools");
  set({ toolPage: "check" });
}
export function redactMany(path: string | null) {
  set({ active: "many" });
  if (path) window.dispatchEvent(new CustomEvent("many-files", { detail: [path] }));
}
/** Put the open document in as the new version. */
export function compareWith(key: number) {
  set({ active: "compare" });
  window.dispatchEvent(new CustomEvent("compare-doc", { detail: key }));
}
export async function rescue(id: string, password: string | null) {
  const d = await ipc.rescueOpen(id, password);
  added(d);
  set((s) => ({ left: s.left.filter((l) => l.id !== id) }));
}
export async function forgetRescued(id: string) {
  await attempt(ipc.rescueForget(id));
  set((s) => ({ left: s.left.filter((l) => l.id !== id) }));
}
export const now = () => new Date().toLocaleString(undefined, { dateStyle: "long", timeStyle: "short" });
/** A PDF that says what was redacted and how it was checked. */
export async function saveRecord(r: RedactResult, original: string) {
  const areas = new Map<number, number>();
  for (const m of r.marks) areas.set(m.page, (areas.get(m.page) ?? 0) + 1);
  const copy = fileName(r.path);
  const path = await attempt(pickSave({ filters: PDF, defaultPath: r.path.replace(/\.pdf$/i, " record.pdf") }));
  if (!path) return;
  const done = await attempt(
    ipc.saveRecord(
      {
        original,
        originalHash: r.originalHash,
        copy,
        copyHash: r.proof.hash,
        pages: r.pages,
        areas: [...areas].sort((a, b) => a[0] - b[0]),
        comments: r.annotations,
        attachments: r.attachments,
        scripts: r.scripts,
        pictures: r.flattened.map((f) => f.page),
      },
      path,
      now(),
    ),
  );
  if (done) toast({ tone: "ok", title: "Redaction record saved", action: { label: "Open", run: () => void openPath(done) } });
}

export function clearPicks(key: number) {
  setView(key, { picked: null, sel: null, sheets: new Set() });
}

/** Print in the background. The dialog closes and the progress card takes over. */
export async function printDoc(d: DocState, setup: PrintSetup, toFile: boolean) {
  let path: string | null = null;
  if (toFile) {
    const f = fileFor(setup.printer, d.name);
    path = (await attempt(pickSave({ filters: [{ name: f.kind, extensions: [f.ext] }], defaultPath: f.name }))) ?? null;
    if (!path) return;
  }
  openDialog(null);
  const { printer, color, sides, paper, turn, scale } = setup;
  saveSetting("print", JSON.stringify({ printer, color, sides, paper, turn, scale } satisfies Habits));
  const r = await runJob(`Printing ${d.name}`, async (job, on) => {
    try {
      return await ipc.print(d.key, setup, path, job, on);
    } catch (x) {
      const e = toError(x);
      if (e.code === "cancelled") {
        toast({
          tone: "info",
          title: "Printing stopped",
          body: path ? "No file was made." : "Pages the printer already has may still come out.",
        });
      } else {
        toast({
          tone: "error",
          title: e.message,
          body: e.hint,
          // A waiting job prints by itself, so offering it again would print it twice.
          action:
            e.code === "print_waiting" || app().active !== d.key
              ? undefined
              : { label: "Try again", run: () => openDialog({ type: "print" }) },
        });
      }
      return undefined;
    }
  });
  if (!r) return;
  if (path) toast({ tone: "ok", title: "Printed to a file", action: inFolder(path) });
  else toast({ tone: "ok", title: `Sent to ${printer}` });
}
