// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
/** Every call into Rust, typed by hand to match `src-tauri/src/commands`. */
import { Channel, invoke } from "@tauri-apps/api/core";
import { pageHost } from "./platform";

export interface AppError {
  code: string;
  message: string;
  hint: string;
}
export interface Rect {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}
export interface DocState {
  key: number;
  rev: number;
  name: string;
  path: string | null;
  dirty: boolean;
  undo: string | null;
  redo: string | null;
  encrypted: boolean;
  signed: boolean;
  size: number;
  pages: [number, number][];
  canModify: boolean;
  canAnnotate: boolean;
  canFill: boolean;
  canCopy: boolean;
  canPrint: boolean;
  canPrintFine: boolean;
}
export interface Printer {
  name: string;
  default: boolean;
  trouble: "offline" | "paused" | "paper" | "jam" | "toner" | "attention" | null;
  waiting: number;
  /** Writes a file, so it needs a name for it. */
  toFile: boolean;
}
export interface Abilities {
  color: boolean;
  twoSided: boolean;
  copies: number;
  collate: boolean;
  papers: { id: number; name: string; w: number; h: number }[];
  paper: number | null;
}
export interface PrintSetup {
  printer: string;
  copies: number;
  collate: boolean;
  /** Zero-based. Empty means every page. */
  pages: number[];
  parity: "all" | "odd" | "even";
  color: boolean;
  sides: "one" | "long" | "short";
  paper: number | null;
  turn: "auto" | "portrait" | "landscape";
  scale: { type: "fit" } | { type: "actual" } | { type: "custom"; percent: number };
}
/** A frozen copy of the document for one print. */
export interface PrintCopy {
  key: number;
  foreignMarks: number;
  coarse: boolean;
}
/** Sizes in points, from the top left corner of the paper. */
export interface PrintPreview {
  pages: number;
  sides: number;
  papers: number;
  page: number | null;
  sheet: { w: number; h: number; left: number; top: number; width: number; height: number } | null;
  place: { x: number; y: number; w: number; h: number; cut: boolean } | null;
}
export interface LinkInfo {
  rect: Rect;
  page: number | null;
  url: string | null;
}
export interface Layer {
  bounds: Rect;
  rotation: number;
  text: { text: string[]; boxes: number[] };
  links: LinkInfo[];
}
export interface OutlineItem {
  title: string;
  page: number | null;
  children: OutlineItem[];
}
export type AnnotKind =
  "highlight" | "underline" | "strike" | "note" | "rect" | "ellipse" | "line" | "arrow" | "ink" | "text" | "stamp" | "signature" | "other";
export type Rgb = [number, number, number];
export interface Spec {
  kind: AnnotKind;
  rect: Rect;
  quads: Rect[];
  points: [number, number][][];
  color: Rgb;
  fill: Rgb | null;
  width: number;
  opacity: number;
  text: string;
  fontSize: number;
  author: string;
}
export interface Annot extends Spec {
  id: string;
  subtype: string;
  locked: boolean;
}
export type SignatureArt =
  | { type: "drawn"; strokes: [number, number][][]; w: number; h: number; pen: number }
  | { type: "typed"; text: string; style: number }
  | { type: "image"; data: string };
export interface SavedSignature {
  id: number;
  art: SignatureArt;
  color: Rgb;
  aspect: number;
}
export type FieldKind = "text" | "multiline" | "checkbox" | "radio" | "combo" | "list" | "signature" | "button";
export interface Field {
  id: string;
  name: string;
  label: string;
  kind: FieldKind;
  value: string;
  options: [string, string][];
  maxLen: number | null;
  readOnly: boolean;
  required: boolean;
  fontSize: number;
  align: number;
  widgets: { page: number; rect: Rect; on: string | null }[];
}
export interface TextLine {
  id: number;
  text: string;
  rect: Rect;
  size: number;
  font: string;
  editable: boolean;
  reason: string | null;
}
export interface Hit {
  page: number;
  start: number;
  end: number;
  rects: Rect[];
  before: string;
  text: string;
  after: string;
  kind?: Personal;
}
export type Personal = "email" | "phone" | "card" | "iban" | "nationalId" | "date";
export type Query =
  { for: "text"; text: string; case: boolean; whole: boolean } | { for: "pattern"; text: string } | { for: "personal"; kinds: Personal[] };
export interface Progress {
  done: number;
  total: number;
  note: string;
}
export interface Region {
  page: number;
  rect: Rect;
}
/** What a file carries that its pages do not show. */
export interface Findings {
  unseen: { text: string; why: "covered" | "blank" | "outside"; regions: Region[] }[];
  unseenCount: number;
  versions: { count: number; lost: number; samples: string[] };
  files: string[];
  scripts: number;
  details: [string, string][];
  xmp: boolean;
  photos: number;
  places: number;
  layers: number;
  comments: number;
  hiddenComments: number;
  scans: number[];
  visible: { kind: Personal; count: number; pages: number }[];
}
/** A box on a page, as fractions of the page. */
export interface Spot extends Rect {
  page: number;
}
export type ChangeKind = "changed" | "added" | "removed" | "moved" | "small" | "edge" | "picture" | "field";
export type Matter = "money" | "date" | "number" | "limit" | "duty";
export interface Change {
  kind: ChangeKind;
  before: string;
  after: string;
  lead: string;
  tail: string;
  old: Spot[];
  new: Spot[];
  /** Page and height, old and new. */
  at: [[number, number], [number, number]];
  matters: Matter[];
  unsure: boolean;
}
export interface Side {
  key: number;
  name: string;
  pages: [number, number][];
  hash: string;
}
export type Source = { path: string } | { open: number };
export interface Comparison {
  changes: Change[];
  anchors: [number, number, number, number][];
  read: [number[], number[]];
  unlooked: number[];
  /** Pages that are pictures and gave no words, old and new. */
  unread: [number[], number[]];
  words: [number, number];
}
export type Verdict = "open" | "fine" | "raise";
export interface Reviewed {
  change: Change;
  verdict: Verdict;
  note: string;
}
/** Unsaved work kept from a run that did not end properly. */
export interface Left {
  id: string;
  name: string;
  path: string | null;
  when: number;
}
/** `kind` is null for the words typed by the user. */
export interface Found {
  kind: Personal | null;
  text: string;
}
export interface Wanted {
  words: string[];
  kinds: Personal[];
  keep: Found[];
  language: string | null;
}
export interface FoundGroup extends Found {
  count: number;
  files: number[];
  around: [string, string, string];
  picture: boolean;
}
export interface Scanned {
  source: string;
  places: number;
  pages: number;
  read: number[];
  unread: number[];
  error: AppError | null;
}
export interface RedactedFile extends Scanned {
  output: string | null;
}
export interface RecordEntry {
  original: string;
  originalHash: string | null;
  copy: string;
  copyHash: string;
  pages: number;
  areas: [number, number][];
  comments: number;
  attachments: number;
  scripts: number;
  pictures: number[];
}
export interface RedactResult {
  path: string;
  pages: number;
  originalHash: string | null;
  regions: number;
  glyphs: number;
  images: number;
  drawings: number;
  annotations: number;
  fields: number;
  attachments: number;
  scripts: number;
  bookmarks: number;
  metadata: boolean;
  flattened: { page: number; reason: string }[];
  elsewhere: { text: string; pages: number[] }[];
  /** What was marked, added by the interface. */
  marks: Region[];
  proof: { areas: number; lettersLeft: number; areasSolid: number; infoLeft: number; bytes: number; hash: string };
}
export interface Compress {
  dpi: number;
  quality: number;
  strip: boolean;
}
export interface Protect {
  openPassword: string;
  ownerPassword: string;
  allowPrint: boolean;
  allowCopy: boolean;
  allowEdit: boolean;
  allowAnnotate: boolean;
}
export interface Watermark {
  text: string;
  size: number;
  angle: number;
  opacity: number;
  color: Rgb;
  behind: boolean;
  pages: number[];
}
export interface Numbering {
  format: string;
  align: "left" | "center" | "right";
  top: boolean;
  size: number;
  margin: number;
  start: number;
  skipFirst: boolean;
  pages: number[];
}
export type SplitBy = { by: "every"; pages: number } | { by: "ranges"; ranges: number[][] } | { by: "bookmarks" };
export interface Slot {
  from: number;
  turn: number;
}
export type PageFit = "image" | "a4" | "letter";
export type BatchStep =
  | ({ do: "compress" } & Compress)
  | ({ do: "watermark" } & Watermark)
  | ({ do: "number" } & Numbering)
  | { do: "flatten" }
  | { do: "sanitize" }
  | { do: "ocr"; language: string | null }
  | ({ do: "protect" } & Protect)
  | { do: "images"; format: "png" | "jpeg"; dpi: number }
  | { do: "text" };
export interface BatchItem {
  source: string;
  output: string | null;
  before: number;
  after: number;
  error: AppError | null;
}
export interface Recent {
  path: string;
  name: string;
  opened: number;
  pages: number;
  page: number;
  zoom: string;
  missing: boolean;
}
export interface Boot {
  settings: Record<string, string>;
  recents: Recent[];
  version: string;
  dataDir: string;
  open: string[];
  engineError: AppError | null;
  able: Able;
}
/** What this system can do. Printing and text recognition exist on Windows only so far. */
export interface Able {
  print: boolean;
  ocr: boolean;
}

export function toError(e: unknown): AppError {
  if (e && typeof e === "object" && "message" in e && "hint" in e) return e as AppError;
  return { code: "internal", message: "Something went wrong inside Paperwright.", hint: `Try again. (${String(e)})` };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toError(e);
  }
}

function channel<T>(on: (m: T) => void): Channel<T> {
  const c = new Channel<T>();
  c.onmessage = on;
  return c;
}

type On<T> = (m: T) => void;

export const ipc = {
  boot: () => call<Boot>("boot"),
  openFile: (path: string, password?: string) => call<DocState>("open_file", { path, password: password ?? null }),
  openSample: () => call<DocState>("open_sample"),
  close: (key: number) => call<void>("close_doc", { key }),
  save: (key: number, path: string | null, force: boolean) => call<DocState>("save_doc", { key, path, force }),
  undo: (key: number, redo: boolean) => call<DocState>("undo", { key, redo }),
  layer: (key: number, page: number) => call<Layer>("page_layer", { key, page }),
  outline: (key: number) => call<OutlineItem[]>("outline", { key }),
  annots: (key: number, page: number) => call<Annot[]>("page_annots", { key, page }),
  allAnnots: (key: number) => call<{ page: number; items: Annot[] }[]>("all_annots", { key }),
  fields: (key: number) => call<{ fields: Field[]; xfa: boolean }>("form_fields", { key }),
  lines: (key: number, page: number) => call<TextLine[]>("text_lines", { key, page }),
  find: (key: number, job: string, query: Query, on: On<{ progress: Progress; hits: Hit[] }>) =>
    call<number>("find", { key, job, query, on: channel(on) }),
  listFolder: (path: string) => call<string[]>("list_folder", { path }),

  annotCreate: (key: number, page: number, spec: Spec) => call<{ state: DocState; id: string }>("annot_create", { key, page, spec }),
  annotUpdate: (key: number, page: number, id: string, spec: Spec) => call<DocState>("annot_update", { key, page, id, spec }),
  annotDelete: (key: number, ids: string[]) => call<DocState>("annot_delete", { key, ids }),
  sign: (key: number, page: number, rect: Rect, art: SignatureArt, color: Rgb) =>
    call<{ state: DocState; id: string }>("sign", { key, page, rect, art, color }),
  fieldSet: (key: number, id: string, value: string) => call<DocState>("field_set", { key, id, value }),
  flatten: (key: number, what: "forms" | "annotations" | "everything") => call<DocState>("flatten", { key, what }),
  arrange: (key: number, slots: Slot[], label: string) => call<DocState>("arrange", { key, slots, label }),
  insertFiles: (key: number, paths: string[], at: number) => call<DocState>("insert_files", { key, paths, at }),
  insertFrom: (key: number, source: number, pages: number[], at: number) => call<DocState>("insert_from", { key, source, pages, at }),
  insertBlank: (key: number, at: number) => call<DocState>("insert_blank", { key, at }),
  merge: (paths: string[]) => call<DocState>("merge_files", { paths }),
  extract: (key: number, pages: number[], path: string) => call<string>("extract_pages", { key, pages, path }),
  split: (key: number, by: SplitBy, dir: string, job: string, on: On<Progress>) =>
    call<string[]>("split_doc", { key, by, dir, job, on: channel(on) }),
  textReplace: (key: number, page: number, id: number, old: string, next: string, standin: boolean) =>
    call<DocState>("text_replace", { key, page, id, old, new: next, standin }),
  redact: (key: number, regions: Region[], path: string) => call<Omit<RedactResult, "marks">>("redact", { key, regions, path }),
  watermark: (key: number, opts: Watermark) => call<DocState>("watermark", { key, opts }),
  numberPages: (key: number, opts: Numbering) => call<DocState>("number_pages", { key, opts }),
  sanitize: (key: number) => call<DocState>("sanitize", { key }),
  compress: (key: number, opts: Compress, path: string, job: string) =>
    call<{ path: string; before: number; after: number; images: number }>("compress_copy", { key, opts, path, job }),
  protect: (key: number, opts: Protect, path: string) => call<string>("protect_copy", { key, opts, path }),

  stop: (job: string) => call<void>("stop_job", { job }),
  ocrLanguages: () => call<[string, string][]>("ocr_languages"),
  ocr: (key: number, pages: number[], redo: boolean, language: string | null, job: string, on: On<Progress>) =>
    call<{ state: DocState; pages: number; words: number }>("ocr_doc", { key, pages, redo, language, job, on: channel(on) }),
  exportImages: (key: number, pages: number[], dir: string, format: "png" | "jpeg", dpi: number, job: string, on: On<Progress>) =>
    call<string[]>("export_images", { key, pages, dir, format, dpi, job, on: channel(on) }),
  exportText: (key: number, path: string, job: string, on: On<Progress>) =>
    call<number>("export_text", { key, path, job, on: channel(on) }),
  imagesToPdf: (paths: string[], fit: PageFit) => call<DocState>("images_to_pdf", { paths, fit }),
  batch: (files: string[], steps: BatchStep[], out: string, job: string, on: On<{ progress: Progress; item: BatchItem | null }>) =>
    call<BatchItem[]>("batch", { files, steps, out, job, on: channel(on) }),

  inspect: (key: number, job: string, on: On<Progress>) => call<Findings>("inspect", { key, job, on: channel(on) }),
  survey: (paths: string[], wanted: Wanted, job: string, on: On<Progress>) =>
    call<{ files: Scanned[]; groups: FoundGroup[] }>("survey", { paths, wanted, job, on: channel(on) }),
  redactMany: (
    paths: string[],
    wanted: Wanted,
    out: string,
    when: string,
    job: string,
    on: On<{ progress: Progress; item: RedactedFile | null }>,
  ) => call<{ files: RedactedFile[]; record: string | null }>("redact_many", { paths, wanted, out, when, job, on: channel(on) }),
  saveRecord: (entry: RecordEntry, path: string, when: string) => call<string>("save_record", { entry, path, when }),

  compareOpen: (source: Source) => call<Side>("compare_open", { source }),
  compareClose: (key: number) => call<void>("compare_close", { key }),
  compareRun: (old: Side, next: Side, sources: [Source, Source], language: string | null, job: string, on: On<Progress>) =>
    call<Comparison>("compare_run", { old, new: next, sources, language, job, on: channel(on) }),
  compareReport: (old: string, next: string, changes: Reviewed[], skipped: [number, number], path: string, when: string) =>
    call<string>("compare_report", { old, new: next, changes, skipped, path, when }),
  reviewGet: (old: string, next: string) => call<string | null>("review_get", { old, new: next }),
  reviewSet: (old: string, next: string, body: string) => call<void>("review_set", { old, new: next, body }),
  rescued: () => call<Left[]>("rescued"),
  rescueOpen: (id: string, password: string | null) => call<DocState>("rescue_open", { id, password }),
  rescueForget: (id: string) => call<void>("rescue_forget", { id }),
  interfaceSize: (percent: number) => call<void>("interface_size", { percent }),
  leave: () => call<void>("leave"),

  printers: () => call<Printer[]>("printers"),
  printerAbilities: (printer: string) => call<Abilities>("printer_abilities", { printer }),
  printerSettings: () => call<void>("printer_settings"),
  printOpen: (key: number) => call<PrintCopy>("print_open", { key }),
  printClose: (copy: number) => call<void>("print_close", { copy }),
  printPreview: (key: number, setup: PrintSetup, at: number) => call<PrintPreview>("print_preview", { key, setup, at }),
  print: (key: number, setup: PrintSetup, output: string | null, job: string, on: On<Progress>) =>
    call<{ pages: number; copies: number }>("print_doc", { key, setup, output, job, on: channel(on) }),

  set: (key: string, value: string) => call<void>("setting_set", { key, value }),
  recents: () => call<Recent[]>("list_recents"),
  forgetRecent: (path: string | null) => call<Recent[]>("forget_recent", { path }),
  rememberPosition: (path: string, page: number, zoom: string) => call<void>("remember_position", { path, page, zoom }),
  signatures: () => call<SavedSignature[]>("signatures"),
  signatureAdd: (art: SignatureArt, color: Rgb) => call<SavedSignature[]>("signature_add", { art, color }),
  signatureDelete: (id: number) => call<SavedSignature[]>("signature_delete", { id }),
  exportData: (path: string) => call<void>("export_data", { path }),
  showDataFolder: () => call<void>("show_data_folder"),
  showLicences: () => call<void>("show_licences"),
  showInFolder: (path: string) => call<void>("show_in_folder", { path }),
  openLink: (url: string) => call<void>("open_link", { url }),
};

/** Address of a page picture. A new revision gives a new address. */
export const pageUrl = (key: number, rev: number, page: number, width: number, annots = true) =>
  `${pageHost}/${key}/${rev}/${page}/${Math.round(width)}/${annots ? 1 : 0}`;
