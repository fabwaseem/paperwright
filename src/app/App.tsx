// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect } from "react";
import { Button } from "@/components/ui/controls";
import { Notices } from "@/components/ui/overlays";
import { Resizer, usePanelWidth } from "@/components/ui/Resizer";
import { Batch } from "@/features/batch/Batch";
import { Compare } from "@/features/compare/Compare";
import { Home } from "@/features/home/Home";
import { Many } from "@/features/many/Many";
import { Hand, Organise } from "@/features/organise/Organise";
import { hasPanel, RightPanel } from "@/features/panels/RightPanel";
import { applyTheme } from "@/features/settings/Settings";
import { Dialogs } from "@/features/shell/Dialogs";
import { ModeBar } from "@/features/shell/ModeBar";
import { TitleBar } from "@/features/shell/TitleBar";
import { Tray } from "@/features/shell/Tray";
import { LeftPanel } from "@/features/sidebar/LeftPanel";
import { copySelection, selectAll } from "@/features/viewer/selection";
import { Viewer } from "@/features/viewer/Viewer";
import { type DocState, ipc, toError } from "@/lib/ipc";
import { mod } from "@/lib/platform";
import { attempt, insertFiles, openPaths, quit, setMode } from "./actions";
import { onKey } from "./commands";
import { useDrag } from "./drag";
import { useFields } from "./query";
import { activeDoc, app, defaultStyles, openDialog, type Style, set, showError, toast, useApp, useDoc, useView, viewOf } from "./store";

async function boot() {
  try {
    const b = await ipc.boot();
    let styles = defaultStyles;
    try {
      styles = { ...defaultStyles, ...(JSON.parse(b.settings.annotStyle ?? "{}") as Record<string, Style>) };
    } catch {
      // Unreadable tool colours fall back to the defaults.
    }
    applyTheme(b.settings.theme);
    // Before the window shows, so it never jumps.
    if (b.settings.size) await ipc.interfaceSize(Number(b.settings.size) || 100).catch(() => {});
    set({
      ready: true,
      settings: b.settings,
      recents: b.recents,
      version: b.version,
      dataDir: b.dataDir,
      engineError: b.engineError,
      able: b.able,
      two: b.settings.layout === "two",
      styles,
    });
    const left = await attempt(ipc.rescued());
    if (left?.length) {
      set({ left });
      openDialog({ type: "rescued" });
    }
    if (b.open.length) void openPaths(b.open);
  } catch (e) {
    applyTheme(undefined);
    set({ ready: true, engineError: toError(e) });
  }
  // Two frames, so the window appears already painted.
  requestAnimationFrame(() => requestAnimationFrame(() => void getCurrentWindow().show()));
}

const pdf = (p: string) => /\.pdf$/i.test(p);
const picture = (p: string) => /\.(png|jpe?g|webp|bmp|tiff?)$/i.test(p);

function dropped(paths: string[], at: number | null) {
  const pdfs = paths.filter(pdf);
  const pictures = paths.filter(picture);
  const d = activeDoc();
  const { active } = app();
  if (typeof active === "string" && active !== "home" && pdfs.length)
    window.dispatchEvent(new CustomEvent(`${active}-files`, { detail: pdfs }));
  else if (d && viewOf(d.key).mode === "organise" && pdfs.length) void insertFiles(at ?? d.pages.length, pdfs);
  else if (pdfs.length) void openPaths(pdfs);
  else if (pictures.length) openDialog({ type: "combine", kind: "pictures", paths: pictures });
  else toast({ tone: "info", title: "Paperwright opens PDFs and pictures.", body: "Pictures can be PNG, JPEG, WebP, BMP or TIFF." });
}

export function App() {
  const { ready, active, engineError, dropping } = useApp();
  const doc = useDoc();
  useEffect(() => {
    void boot();
    const media = matchMedia("(prefers-color-scheme: dark)");
    const theme = () => applyTheme(app().settings.theme);
    media.addEventListener("change", theme);
    const key = (e: KeyboardEvent) => {
      const field = e.target instanceof HTMLElement && /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName);
      if (mod(e) && !e.shiftKey && !e.altKey && !field && !app().dialog && activeDoc()) {
        if (e.key === "c") return void copySelection();
        if (e.key === "a" && viewOf(activeDoc()?.key ?? 0).mode !== "organise") {
          e.preventDefault();
          return void selectAll();
        }
      }
      onKey(e);
    };
    window.addEventListener("keydown", key);
    const menu = (e: Event) => {
      if (!(e.target instanceof HTMLElement && e.target.matches("input,textarea"))) e.preventDefault();
    };
    window.addEventListener("contextmenu", menu);
    const off = [
      getCurrentWindow().onCloseRequested((e) => {
        e.preventDefault();
        void quit();
      }),
      listen("quit", () => void quit()), // From the menu at the top of a Mac's screen.
      listen<string[]>("open-files", (e) => void openPaths(e.payload)),
      getCurrentWebview().onDragDropEvent(({ payload: p }) => {
        if (p.type === "leave") {
          useDrag.setState({ on: false, at: null });
          return set({ dropping: false });
        }
        if (p.type === "drop") {
          const { at } = useDrag.getState();
          useDrag.setState({ on: false, at: null });
          set({ dropping: false });
          return dropped(p.paths, at);
        }
        const { x, y } = p.position.toLogical(devicePixelRatio);
        const d = activeDoc();
        if (d && viewOf(d.key).mode === "organise") useDrag.setState({ on: true, from: null, pages: [], x, y });
        set({ dropping: true });
      }),
    ];
    return () => {
      media.removeEventListener("change", theme);
      window.removeEventListener("keydown", key);
      window.removeEventListener("contextmenu", menu);
      for (const o of off) void o.then((f) => f());
    };
  }, []);
  useEffect(() => {
    const t = doc ? `${doc.name} - Paperwright` : "Paperwright";
    void getCurrentWindow().setTitle(t);
  }, [doc]);
  if (!ready) return <div className="h-full bg-bench" />;
  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="relative min-h-0 flex-1">
        {engineError ? (
          <Broken />
        ) : active === "home" ? (
          <Home />
        ) : typeof active === "string" ? null : (
          doc && <Workspace key={doc.key} doc={doc} />
        )}
        {/* Kept alive so a running batch and its list survive a look at another tab. */}
        {!engineError && (
          <div className={active === "batch" ? "h-full" : "hidden"}>
            <Batch />
          </div>
        )}
        {!engineError && (
          <div className={active === "many" ? "h-full" : "hidden"}>
            <Many />
          </div>
        )}
        {!engineError && (
          <div className={active === "compare" ? "h-full" : "hidden"}>
            <Compare />
          </div>
        )}
        {dropping && !(doc && viewOf(doc.key).mode === "organise") && (
          <div className="pointer-events-none absolute inset-2 z-30 grid place-items-center rounded-lg border-2 border-dashed border-bind bg-bench/85">
            <p className="text-lg font-semibold">
              {active === "batch" || active === "many"
                ? "Drop to add to the list"
                : active === "compare"
                  ? "Drop to compare"
                  : "Drop to open"}
            </p>
          </div>
        )}
      </div>
      <Hand />
      <Dialogs />
      <Notices />
    </div>
  );
}

function Broken() {
  const e = useApp((s) => s.engineError);
  return (
    <main className="grid h-full place-items-center bg-bench">
      <div className="max-w-100 text-center">
        <h1 className="text-lg font-semibold">{e?.message}</h1>
        <p className="mt-1.5 text-ink-2">{e?.hint}</p>
        <Button
          className="mt-4"
          onClick={() =>
            void navigator.clipboard
              .writeText(`${e?.code}: ${e?.message}`)
              .then(() => e && showError({ ...e, message: "Copied the details", hint: "" }))
          }
        >
          Copy details
        </Button>
      </div>
    </main>
  );
}

/** One line above the page that says what this document needs from you. */
function Notice({ doc }: { doc: DocState }) {
  const { mode } = useView(doc.key);
  const { data } = useFields(doc.key, doc.rev);
  const [gone, hide] = [
    useApp((s) => s.settings[`hidden-${doc.key}`]),
    () => set((s) => ({ settings: { ...s.settings, [`hidden-${doc.key}`]: "1" } })),
  ];
  if (gone) return null;
  const form = mode === "read" && data?.fields.some((f) => !f.readOnly && f.kind !== "button" && f.kind !== "signature");
  const text =
    doc.signed && doc.undo
      ? "This PDF carries a certificate signature. Your changes will make that signature invalid."
      : form && doc.canFill
        ? "This PDF is a form. Click a field to fill it in."
        : !doc.canModify && mode !== "read"
          ? "The author limited what can be changed in this PDF. Open it with the owner password to lift the limits."
          : null;
  if (!text) return null;
  return (
    <div className="flex h-8 shrink-0 items-center gap-3 border-b border-edge bg-bind-soft px-3">
      <p className="flex-1 truncate">{text}</p>
      {form && (
        <Button tone="quiet" className="h-6 underline underline-offset-2" onClick={() => setMode("fill")}>
          Fill &amp; sign
        </Button>
      )}
      <Button tone="quiet" className="h-6" onClick={hide}>
        Hide
      </Button>
    </div>
  );
}

function Workspace({ doc }: { doc: DocState }) {
  const { mode } = useView(doc.key);
  const leftOpen = useApp((s) => s.leftOpen);
  const left = usePanelWidth("leftWidth", 220);
  // A small window, or a large interface, keeps its room for the page. The panel still opens on request.
  useEffect(() => {
    const m = window.matchMedia("(max-width: 800px)");
    const roomy = () => m.matches && set({ leftOpen: false });
    roomy();
    m.addEventListener("change", roomy);
    return () => m.removeEventListener("change", roomy);
  }, []);
  const right = usePanelWidth("rightWidth", 290);
  const sheets = mode === "organise";
  return (
    <div className="flex h-full flex-col">
      <ModeBar doc={doc} />
      <Tray doc={doc} />
      <Notice doc={doc} />
      <div className="flex min-h-0 flex-1">
        {leftOpen && !sheets && (
          <>
            <LeftPanel doc={doc} width={left} />
            <Resizer setting="leftWidth" width={left} side="left" />
          </>
        )}
        <main className="min-w-0 flex-1">{sheets ? <Organise doc={doc} /> : <Viewer doc={doc} />}</main>
        {hasPanel(mode) && (
          <>
            <Resizer setting="rightWidth" width={right} side="right" />
            <RightPanel doc={doc} width={right} />
          </>
        )}
      </div>
    </div>
  );
}
