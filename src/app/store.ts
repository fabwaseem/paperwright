// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { create } from "zustand";
import type {
  Able,
  AppError,
  DocState,
  Field,
  Hit,
  Left,
  Progress,
  Recent,
  Rect,
  RedactResult,
  Region,
  Rgb,
  SignatureArt,
} from "@/lib/ipc";

export type Mode = "read" | "comment" | "fill" | "edit" | "redact" | "organise" | "tools";
export type Tool =
  | "select"
  | "highlight"
  | "underline"
  | "strike"
  | "note"
  | "rect"
  | "ellipse"
  | "line"
  | "arrow"
  | "ink"
  | "text"
  | "stamp"
  | "sign"
  | "area"
  | "words";
export type Zoom = number | "width" | "page";
export type LeftTab = "pages" | "outline" | "comments" | "find";

export interface TextSel {
  from: { page: number; i: number };
  to: { page: number; i: number };
}
export interface View {
  page: number;
  zoom: Zoom;
  /** What the zoom works out to right now, for display and stepping. */
  scale: number;
  mode: Mode;
  tool: Tool;
  picked: { page: number; id: string } | null;
  sheets: Set<number>;
  marks: Region[];
  markLog: Region[][];
  sel: TextSel | null;
  goto: { page: number; rect?: Rect; n: number } | null;
}
export interface Style {
  color: Rgb;
  fill: Rgb | null;
  width: number;
  opacity: number;
  fontSize: number;
}
export interface Toast {
  id: number;
  tone: "ok" | "error" | "info";
  title: string;
  body?: string;
  action?: { label: string; run: () => void };
}
export interface Job {
  id: string;
  title: string;
  progress: Progress | null;
  stopping: boolean;
}
export type DialogState =
  | { type: "password"; path: string; wrong: boolean }
  | { type: "changed"; key: number; name: string }
  | { type: "close"; keys: number[]; quit: boolean }
  | { type: "settings" }
  | { type: "shortcuts" }
  | { type: "palette" }
  | { type: "signature" }
  | { type: "combine"; kind: "merge" | "pictures"; paths: string[] }
  | { type: "split" }
  | { type: "print" }
  | { type: "rescued" }
  | { type: "proof"; result: RedactResult; original: string }
  | { type: "standin"; error: AppError; run: () => Promise<void> };

export interface FindState {
  text: string;
  case: boolean;
  whole: boolean;
  hits: Hit[];
  at: number;
  busy: boolean;
  searched: boolean;
  error: AppError | null;
}
export const noFind: FindState = { text: "", case: false, whole: false, hits: [], at: -1, busy: false, searched: false, error: null };

const BLACK: Rgb = [0.1, 0.1, 0.1];
export const defaultStyles: Record<string, Style> = {
  highlight: { color: [1, 0.84, 0.2], fill: null, width: 1, opacity: 0.55, fontSize: 12 },
  underline: { color: [0.1, 0.5, 0.35], fill: null, width: 1.5, opacity: 1, fontSize: 12 },
  strike: { color: [0.78, 0.16, 0.12], fill: null, width: 1.5, opacity: 1, fontSize: 12 },
  note: { color: [1, 0.84, 0.2], fill: null, width: 1, opacity: 1, fontSize: 12 },
  rect: { color: [0.78, 0.16, 0.12], fill: null, width: 2, opacity: 1, fontSize: 12 },
  ellipse: { color: [0.78, 0.16, 0.12], fill: null, width: 2, opacity: 1, fontSize: 12 },
  line: { color: [0.78, 0.16, 0.12], fill: null, width: 2, opacity: 1, fontSize: 12 },
  arrow: { color: [0.78, 0.16, 0.12], fill: null, width: 2, opacity: 1, fontSize: 12 },
  ink: { color: [0.08, 0.24, 0.55], fill: null, width: 2, opacity: 1, fontSize: 12 },
  text: { color: BLACK, fill: null, width: 0, opacity: 1, fontSize: 12 },
  stamp: { color: [0.78, 0.16, 0.12], fill: null, width: 2, opacity: 1, fontSize: 18 },
};

interface State {
  ready: boolean;
  engineError: AppError | null;
  version: string;
  dataDir: string;
  /** Unsaved work kept from a run that did not end properly. */
  left: Left[];
  settings: Record<string, string>;
  able: Able;
  recents: Recent[];
  docs: DocState[];
  views: Record<number, View>;
  finds: Record<number, FindState>;
  /** Which form a document has, once known. */
  forms: Record<number, Field[]>;
  active: number | "home" | "batch" | "many" | "compare";
  leftOpen: boolean;
  leftTab: LeftTab;
  two: boolean;
  styles: Record<string, Style>;
  stamp: string;
  signing: { art: SignatureArt; color: Rgb; aspect: number } | null;
  dialog: DialogState | null;
  toasts: Toast[];
  job: Job | null;
  /** The open page of the Tools panel. */
  toolPage: ToolPage | null;
  /** Width of a sheet on the organising bench. */
  sheetSize: number;
  /** The person chose a sheet size, so stop fitting it to the window. */
  sheetPinned: boolean;
  /** Files are being held over the window. */
  dropping: boolean;
  /** Sheets that are being turned right now, until their new pictures arrive. */
  turning: { key: number; rev: number; pages: Set<number>; by: number } | null;
}

export const newView = (): View => ({
  page: 0,
  zoom: "width",
  scale: 1,
  mode: "read",
  tool: "select",
  picked: null,
  sheets: new Set(),
  marks: [],
  markLog: [],
  sel: null,
  goto: null,
});

export const useApp = create<State>(() => ({
  ready: false,
  engineError: null,
  version: "",
  dataDir: "",
  left: [],
  settings: {},
  able: { print: false, ocr: false },
  recents: [],
  docs: [],
  views: {},
  finds: {},
  forms: {},
  active: "home",
  leftOpen: true,
  leftTab: "pages",
  two: false,
  styles: defaultStyles,
  stamp: "APPROVED",
  signing: null,
  dialog: null,
  toasts: [],
  job: null,
  toolPage: null,
  sheetSize: 168,
  sheetPinned: false,
  dropping: false,
  turning: null,
}));

export const app = useApp.getState;
export const set = useApp.setState;

export const activeDoc = () => {
  const s = app();
  return s.docs.find((d) => d.key === s.active) ?? null;
};
export const useDoc = () => useApp((s) => s.docs.find((d) => d.key === s.active) ?? null);
const blank = newView();
export const viewOf = (key: number) => app().views[key] ?? blank;
export const useView = (key: number) => useApp((s) => s.views[key] ?? blank);
export const useFind = (key: number) => useApp((s) => s.finds[key] ?? noFind);

export function setView(key: number, v: Partial<View>) {
  set((s) => (s.views[key] ? { views: { ...s.views, [key]: { ...s.views[key], ...v } } } : s));
}
export function setFind(key: number, f: Partial<FindState>) {
  set((s) => ({ finds: { ...s.finds, [key]: { ...(s.finds[key] ?? noFind), ...f } } }));
}

let toastId = 0;
export function toast(t: Omit<Toast, "id">) {
  const id = ++toastId;
  // Good news replaces older good news. Problems stay until read.
  set((s) => ({ toasts: [...s.toasts.filter((x) => x.tone === "error").slice(-2), { ...t, id }] }));
  const life = t.tone === "error" ? 12000 : t.action ? 8000 : 4000;
  setTimeout(() => dismiss(id), life);
}
export const dismiss = (id: number) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) }));
export const showError = (e: AppError) => toast({ tone: "error", title: e.message, body: e.hint });
export type ToolPage = "compress" | "protect" | "ocr" | "watermark" | "numbers" | "images" | "text" | "check";

export const openDialog = (dialog: DialogState | null) =>
  set((s) => ({ dialog, toasts: dialog ? s.toasts.filter((t) => t.tone === "error") : s.toasts }));
