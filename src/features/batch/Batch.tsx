// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { ArrowDown, ArrowUp, ChevronDown, ChevronRight, CircleAlert, CircleCheck, FolderOpen, LoaderCircle, Plus, X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { attempt, inFolder, openPath, pickFolder, pickPdfs, runJob } from "@/app/actions";
import { app, toast, useApp } from "@/app/store";
import { Button, IconButton, Range, Segments } from "@/components/ui/controls";
import { Menu } from "@/components/ui/overlays";
import { CompressForm, NumberingForm, ProtectForm, start, WatermarkForm } from "@/features/panels/forms";
import { LanguageChoice } from "@/features/panels/ToolsPanel";
import { bytes, fileName, folderOf } from "@/lib/format";
import { type BatchItem, type BatchStep, ipc } from "@/lib/ipc";

const names: Record<BatchStep["do"], string> = {
  compress: "Compress",
  watermark: "Watermark",
  number: "Page numbers",
  flatten: "Flatten forms and comments",
  sanitize: "Remove hidden details",
  ocr: "Recognise text",
  protect: "Protect with a password",
  images: "Export pictures",
  text: "Export text",
};
const fresh = (d: BatchStep["do"]): BatchStep => {
  switch (d) {
    case "compress":
      return { do: d, ...start.compress };
    case "watermark":
      return { do: d, ...start.watermark };
    case "number":
      return { do: d, ...start.numbering };
    case "protect":
      return { do: d, ...start.protect };
    case "ocr":
      return { do: d, language: null };
    case "images":
      return { do: d, format: "png", dpi: 150 };
    default:
      return { do: d } as BatchStep;
  }
};
function about(s: BatchStep): string {
  if (s.do === "compress") return `${s.dpi} dpi`;
  if (s.do === "watermark") return `“${s.text}”`;
  if (s.do === "number") return s.format.replace("{n}", "3").replace("{total}", "12");
  if (s.do === "protect") return s.openPassword ? "Password set" : "No password yet";
  if (s.do === "images") return `${s.format.toUpperCase()}, ${s.dpi} dpi`;
  return "";
}

function StepForm({ s, onValue }: { s: BatchStep; onValue: (s: BatchStep) => void }) {
  if (s.do === "compress") return <CompressForm value={s} onValue={(v) => onValue({ ...v, do: "compress" })} />;
  if (s.do === "watermark") return <WatermarkForm value={s} onValue={(v) => onValue({ ...v, do: "watermark" })} />;
  if (s.do === "number") return <NumberingForm value={s} onValue={(v) => onValue({ ...v, do: "number" })} />;
  if (s.do === "protect") return <ProtectForm value={s} onValue={(v) => onValue({ ...v, do: "protect" })} />;
  if (s.do === "ocr") return <LanguageChoice />;
  if (s.do === "images")
    return (
      <>
        <Segments
          label="Format"
          value={s.format}
          onValue={(format) => onValue({ ...s, format })}
          options={[
            ["png", "PNG"],
            ["jpeg", "JPEG"],
          ]}
        />
        <Range
          label="Sharpness"
          value={s.dpi}
          min={72}
          max={600}
          step={6}
          show={(n) => `${n} dpi`}
          onValue={(dpi) => onValue({ ...s, dpi })}
        />
      </>
    );
  return null;
}
const plain = (d: BatchStep["do"]) => d === "flatten" || d === "sanitize" || d === "text";

const Head = ({ children, aside }: { children: ReactNode; aside?: ReactNode }) => (
  <div className="flex h-10 shrink-0 items-center justify-between border-b border-edge pr-1.5 pl-4">
    <h2 className="font-semibold">{children}</h2>
    {aside}
  </div>
);

const kinds = Object.keys(names) as BatchStep["do"][];

export function Batch() {
  const [files, setFiles] = useState<string[]>([]);
  const [steps, setSteps] = useState<BatchStep[]>([]);
  const [open, setOpen] = useState(0);
  const [out, setOut] = useState("");
  const [done, setDone] = useState<Record<string, BatchItem>>({});
  const [now, setNow] = useState(-1);
  const busy = useApp((s) => !!s.job);
  const box = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({ count: files.length, getScrollElement: () => box.current, estimateSize: () => 36, overscan: 8 });
  const add = (p: string[]) => {
    setFiles((f) => [...new Set([...f, ...[...p].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))])]);
    setDone({});
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: `add` only uses stable setters
  useEffect(() => {
    const on = (e: Event) => add((e as CustomEvent<string[]>).detail);
    window.addEventListener("batch-files", on);
    return () => window.removeEventListener("batch-files", on);
  }, []);
  const folder = async () => {
    const d = await pickFolder();
    if (!d) return;
    const f = await attempt(ipc.listFolder(d));
    if (!f) return;
    if (f.length) add(f);
    else toast({ tone: "info", title: "There are no PDFs in that folder.", body: "Folders inside it are not searched." });
  };
  const go = async () => {
    setDone({});
    const lang = app().settings.ocrLanguage || null;
    const r = await runJob("Batch", (job, tick) =>
      ipc.batch(
        files,
        steps.map((s) => (s.do === "ocr" ? { ...s, language: lang } : s)),
        out,
        job,
        (m) => {
          tick(m.progress);
          setNow(m.item ? -1 : m.progress.done);
          const i = m.item;
          if (i) setDone((d) => ({ ...d, [i.source]: i }));
        },
      ),
    );
    setNow(-1);
    if (!r) return;
    const bad = r.filter((x) => x.error).length;
    const good = r.find((x) => x.output);
    toast({
      tone: bad ? "info" : "ok",
      title: `Finished ${r.length - bad} of ${files.length} files`,
      body: bad ? `${bad} could not be processed. The list says why.` : undefined,
      action: good?.output ? inFolder(good.output) : undefined,
    });
  };
  const lacking = !files.length
    ? "Add some PDFs first."
    : !steps.length
      ? "Add at least one step."
      : !out
        ? "Choose where the results go."
        : steps.some((s) => s.do === "protect" && !s.openPassword)
          ? "Enter a password in the Protect step."
          : "";
  const addStep = (d: BatchStep["do"]) => {
    setSteps([...steps, fresh(d)]);
    setOpen(steps.length);
    setDone({});
  };
  const swap = (i: number, j: number) => {
    const n = [...steps];
    const [a, b] = [n[i], n[j]];
    if (!a || !b) return;
    n[i] = b;
    n[j] = a;
    setSteps(n);
    setOpen(open === i ? j : open === j ? i : open);
  };
  return (
    <main className="flex h-full bg-chrome">
      <section className="flex min-w-0 flex-1 flex-col" aria-label="Files">
        <Head
          aside={
            <span className="flex gap-1">
              {files.length > 0 && (
                <Button tone="quiet" disabled={busy} onClick={() => setFiles([])}>
                  Clear
                </Button>
              )}
              <Button tone="quiet" disabled={busy} onClick={() => void pickPdfs().then(add)}>
                Add files…
              </Button>
              <Button tone="quiet" icon={FolderOpen} disabled={busy} onClick={() => void folder()}>
                Add folder…
              </Button>
            </span>
          }
        >
          <span className="num">{files.length ? `${files.length} ${files.length === 1 ? "file" : "files"}` : "Files"}</span>
        </Head>
        {files.length ? (
          <div ref={box} className="min-h-0 flex-1 overflow-auto">
            <ul className="relative" style={{ height: list.getTotalSize() }}>
              {list.getVirtualItems().map((r) => {
                const f = files[r.index] ?? "";
                const d = done[f];
                const running = busy && now === r.index;
                return (
                  <li
                    key={f}
                    className="group absolute inset-x-0 flex h-9 items-center gap-3 border-b border-edge px-4"
                    style={{ transform: `translateY(${r.start}px)` }}
                  >
                    <span className="w-4 shrink-0">
                      {running ? (
                        <LoaderCircle size={16} className="animate-spin text-bind" />
                      ) : d?.error ? (
                        <CircleAlert size={16} className="text-cut" />
                      ) : d ? (
                        <CircleCheck size={16} className="text-bind" />
                      ) : null}
                    </span>
                    <span className="min-w-0 flex-1 truncate" title={f}>
                      {fileName(f)}
                      <span className="ml-2 text-sm text-ink-2">{folderOf(f)}</span>
                    </span>
                    {d?.error ? (
                      <span className="max-w-[45%] truncate text-cut" title={`${d.error.message} ${d.error.hint}`}>
                        {d.error.message}
                      </span>
                    ) : (
                      d && (
                        <span className="num flex items-center gap-2 text-ink-2">
                          {d.after ? `${bytes(d.before)} → ${bytes(d.after)}` : "Done"}
                          {d.output?.toLowerCase().endsWith(".pdf") && (
                            <Button tone="quiet" onClick={() => void openPath(d.output ?? "")}>
                              Open
                            </Button>
                          )}
                        </span>
                      )
                    )}
                    {!busy && !d && (
                      <IconButton
                        icon={X}
                        size={24}
                        label="Remove"
                        className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                        onClick={() => setFiles(files.filter((x) => x !== f))}
                      />
                    )}
                  </li>
                );
              })}
            </ul>
          </div>
        ) : (
          <div className="grid flex-1 place-items-center">
            <div className="max-w-80 text-center">
              <h3 className="text-lg font-semibold">Run the same steps on many PDFs</h3>
              <p className="mt-1.5 text-ink-2">
                Drop files here or add a folder. Results go to a folder you choose, and the originals are never changed.
              </p>
              <Button tone="main" className="mt-4" onClick={() => void folder()}>
                Add folder…
              </Button>
            </div>
          </div>
        )}
      </section>
      <section className="flex w-[330px] shrink-0 flex-col border-l border-edge" aria-label="Steps">
        <Head
          aside={
            <Menu
              align="end"
              items={kinds
                .filter((d) => (d !== "ocr" || app().able.ocr) && !steps.some((s) => s.do === d))
                .map((d) => ({ label: names[d], run: () => addStep(d) }))}
            >
              <Button tone="quiet" icon={Plus} disabled={busy || steps.length === kinds.length}>
                Add step
              </Button>
            </Menu>
          }
        >
          Steps
        </Head>
        <ol className="min-h-0 flex-1 overflow-auto">
          {steps.map((s, i) => {
            const on = open === i && !plain(s.do);
            return (
              <li key={s.do} className="border-b border-edge">
                <div className="flex h-10 items-center gap-1 pr-1.5 pl-2">
                  <button
                    type="button"
                    aria-expanded={plain(s.do) ? undefined : on}
                    onClick={() => setOpen(on ? -1 : i)}
                    className={clsx(
                      "flex h-8 min-w-0 flex-1 items-center gap-2 rounded px-1.5 text-left",
                      !plain(s.do) && "hover:bg-hover",
                    )}
                  >
                    <span className="w-4 text-ink-2">
                      {plain(s.do) ? null : on ? <ChevronDown size={15} /> : <ChevronRight size={15} />}
                    </span>
                    <span className="truncate font-medium">
                      {i + 1}. {names[s.do]}
                    </span>
                    {!on && <span className="truncate text-ink-2">{about(s)}</span>}
                  </button>
                  <IconButton icon={ArrowUp} size={24} label="Do earlier" disabled={busy || i === 0} onClick={() => swap(i, i - 1)} />
                  <IconButton
                    icon={ArrowDown}
                    size={24}
                    label="Do later"
                    disabled={busy || i === steps.length - 1}
                    onClick={() => swap(i, i + 1)}
                  />
                  <IconButton
                    icon={X}
                    size={24}
                    label="Remove step"
                    disabled={busy}
                    onClick={() => setSteps(steps.filter((_, k) => k !== i))}
                  />
                </div>
                {on && (
                  <div className="flex flex-col gap-3 px-4 pb-4">
                    <StepForm
                      s={s}
                      onValue={(v) => {
                        setSteps(steps.map((x, k) => (k === i ? v : x)));
                        setDone({});
                      }}
                    />
                  </div>
                )}
              </li>
            );
          })}
          {!steps.length && (
            <li className="p-1.5">
              <p className="px-2.5 pt-1.5 pb-2 text-ink-2">Pick what to do. Steps run from top to bottom on every file.</p>
              {kinds.map((d) => (
                <button
                  key={d}
                  type="button"
                  onClick={() => addStep(d)}
                  className="flex h-8 w-full items-center gap-2.5 rounded px-2.5 text-left transition-colors hover:bg-hover active:bg-press"
                >
                  <Plus size={15} className="text-bind" />
                  {names[d]}
                </button>
              ))}
            </li>
          )}
        </ol>
        <footer className="flex flex-col gap-2 border-t border-edge p-3">
          <button
            type="button"
            disabled={busy}
            onClick={() => void pickFolder().then((d) => d && setOut(d))}
            className="flex h-8 items-center gap-2 rounded border border-edge-strong/60 bg-raised px-2.5 text-left hover:border-edge-strong disabled:opacity-50"
          >
            <FolderOpen size={15} className="shrink-0 text-ink-2" />
            <span className={clsx("truncate", !out && "text-ink-2")} title={out}>
              {out || "Choose a folder for the results…"}
            </span>
          </button>
          <Button tone="main" className="h-8" disabled={!!lacking || busy} onClick={() => void go()}>
            {busy ? "Running…" : `Run on ${files.length || "all"} ${files.length === 1 ? "file" : "files"}`}
          </Button>
          <p className="min-h-4 text-sm text-ink-2">{lacking || "Existing files in the folder are never overwritten."}</p>
        </footer>
      </section>
    </main>
  );
}
