// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { CircleAlert, CircleCheck, FolderOpen, LoaderCircle, X } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { attempt, inFolder, now as moment, openPath, pickFolder, pickPdfs, runJob } from "@/app/actions";
import { app, toast, useApp } from "@/app/store";
import { Button, IconButton, Segments } from "@/components/ui/controls";
import { kinds } from "@/features/panels/RedactPanel";
import { fileName, folderOf } from "@/lib/format";
import { type FoundGroup, ipc, type Personal, type RedactedFile, type Scanned, type Wanted } from "@/lib/ipc";

const n = (x: number, one: string, many = `${one}s`) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
const idOf = (g: { kind: string | null; text: string }) => `${g.kind ?? ""}|${g.text.toLowerCase()}`;
const pageList = (p: number[]) =>
  `page${p.length === 1 ? "" : "s"} ${p
    .slice(0, 6)
    .map((x) => x + 1)
    .join(", ")}${p.length > 6 ? ` and ${p.length - 6} more` : ""}`;

/** What still needs a pair of eyes in one file. */
export function caution(f: Scanned): string {
  if (f.unread.length) return `Read ${pageList(f.unread)} yourself: there is a picture whose words could not be read`;
  if (f.read.length) return `Check ${pageList(f.read)}: read from a picture`;
  return "";
}

type Row = { head: string; count: number } | { group: FoundGroup };

export function Many() {
  const [files, setFiles] = useState<string[]>([]);
  const [text, setText] = useState("");
  const [on, setOn] = useState<Personal[]>([]);
  const [found, setFound] = useState<{ files: Record<string, Scanned>; groups: FoundGroup[] } | null>(null);
  const [keep, setKeep] = useState<Set<string>>(new Set());
  const [done, setDone] = useState<Record<string, RedactedFile>>({});
  const [record, setRecord] = useState<string | null>(null);
  const [view, setView] = useState<"files" | "found">("files");
  const [out, setOut] = useState("");
  const [at, setAt] = useState(-1);
  const busy = useApp((s) => !!s.job);
  const words = text.split("\n").filter((w) => /[\p{L}\p{N}]/u.test(w));

  /** The list of finds no longer fits what is asked. */
  const stale = () => {
    setFound(null);
    setKeep(new Set());
    setDone({});
    setRecord(null);
    setView("files");
  };
  const add = (p: string[]) => {
    if (!p.length) return;
    setFiles((f) => [...new Set([...f, ...[...p].sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))])]);
    stale();
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: `add` only uses stable setters
  useEffect(() => {
    const take = (e: Event) => add((e as CustomEvent<string[]>).detail);
    window.addEventListener("many-files", take);
    return () => window.removeEventListener("many-files", take);
  }, []);
  const folder = async () => {
    const d = await pickFolder();
    const f = d && (await attempt(ipc.listFolder(d)));
    if (!f) return;
    if (f.length) add(f);
    else toast({ tone: "info", title: "There are no PDFs in that folder.", body: "Folders inside it are not searched." });
  };

  const wanted = (): Wanted => ({
    words,
    kinds: on,
    keep: (found?.groups ?? []).filter((g) => keep.has(idOf(g))).map(({ kind, text }) => ({ kind, text })),
    language: app().settings.ocrLanguage || null,
  });
  const look = async () => {
    stale();
    const r = await runJob("Looking through the files", (job, tick) => ipc.survey(files, { ...wanted(), keep: [] }, job, tick));
    if (!r) return;
    setFound({ files: Object.fromEntries(r.files.map((f) => [f.source, f])), groups: r.groups });
    setView("found");
  };
  const go = async () => {
    setDone({});
    setRecord(null);
    setView("files");
    const r = await runJob("Redacting and checking each copy", (job, tick) =>
      ipc.redactMany(files, wanted(), out, moment(), job, (m) => {
        tick(m.progress);
        setAt(m.item ? -1 : m.progress.done);
        const i = m.item;
        if (i) setDone((d) => ({ ...d, [i.source]: i }));
      }),
    );
    setAt(-1);
    if (!r) return;
    setRecord(r.record);
    const good = r.files.filter((x) => x.output).length;
    toast({
      tone: good === files.length ? "ok" : "info",
      title: `Saved ${good === files.length ? "" : `${good} of `}${n(files.length, "redacted copy", "redacted copies")}`,
      body: good === files.length ? "Each was opened again and searched." : "The list says why the others were left out.",
      action: r.record ? inFolder(r.record) : undefined,
    });
  };

  const groups = found?.groups ?? [];
  const going = groups.filter((g) => !keep.has(idOf(g)));
  const places = going.reduce((a, g) => a + g.count, 0);
  const rows = useMemo<Row[]>(() => {
    const v: Row[] = [];
    for (const k of [null, ...kinds.map((x) => x[0])]) {
      const some = (found?.groups ?? []).filter((g) => g.kind === k).sort((a, b) => b.count - a.count);
      if (some.length)
        v.push(
          { head: k ? (kinds.find((x) => x[0] === k)?.[1] ?? "") : "Your words", count: some.length },
          ...some.map((group) => ({ group })),
        );
    }
    return v;
  }, [found]);
  const box = useRef<HTMLDivElement>(null);
  const shown = view === "found" ? rows.length : files.length;
  const list = useVirtualizer({
    count: shown,
    getScrollElement: () => box.current,
    estimateSize: (i) => (view === "files" ? 36 : rows[i] && "head" in rows[i] ? 34 : 48),
    getItemKey: (i) => (view === "files" ? (files[i] ?? i) : `r${i}`),
    overscan: 10,
  });
  // biome-ignore lint/correctness/useExhaustiveDependencies: row heights differ between the two lists
  useEffect(() => list.measure(), [view, rows]);

  const lacking = !files.length ? "Add some PDFs first." : !words.length && !on.length ? "Type a name, or tick a kind of detail." : "";
  const finished = Object.values(done);
  return (
    <main className="flex h-full bg-chrome">
      <section className="@container flex min-w-0 flex-1 flex-col" aria-label="Files and finds">
        <div className="flex min-h-10 shrink-0 items-center gap-x-3 border-b border-edge pr-1.5 pl-4 @max-[540px]:flex-wrap @max-[540px]:py-1.5">
          {found ? (
            <div className="w-64">
              <Segments
                label="Show"
                value={view}
                onValue={setView}
                options={[
                  ["found", `Found (${groups.length})`],
                  ["files", `Files (${files.length})`],
                ]}
              />
            </div>
          ) : (
            <h1 className="num font-semibold">{files.length ? n(files.length, "file") : "Redact many files"}</h1>
          )}
          <span className="ml-auto flex gap-1 @max-[540px]:ml-[-10px] @max-[540px]:flex-wrap">
            {record && (
              <Button tone="quiet" onClick={() => void openPath(record)}>
                Open the record
              </Button>
            )}
            {files.length > 0 && (
              <Button
                tone="quiet"
                disabled={busy}
                onClick={() => {
                  setFiles([]);
                  stale();
                }}
              >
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
        </div>
        {!files.length ? (
          <div className="grid flex-1 place-items-center">
            <div className="max-w-96 text-center">
              <h2 className="text-lg font-semibold">Take the same names out of every file</h2>
              <p className="mt-1.5 text-ink-2">
                Drop files here or add a folder. Paperwright shows what it finds, scans included, and you decide what goes. The originals
                are never changed.
              </p>
              <Button tone="main" className="mt-4" onClick={() => void folder()}>
                Add folder…
              </Button>
            </div>
          </div>
        ) : view === "found" && !groups.length ? (
          <div className="grid flex-1 place-items-center">
            <div className="max-w-96 text-center">
              <h2 className="text-lg font-semibold">None of it was found</h2>
              <p className="mt-1.5 text-ink-2">
                Check the spelling, or add other ways the name is written. The copies would still lose their hidden details.
              </p>
            </div>
          </div>
        ) : (
          <div ref={box} className="min-h-0 flex-1 overflow-auto">
            <ul className="relative" style={{ height: list.getTotalSize() }}>
              {list.getVirtualItems().map((r) => {
                const style = { transform: `translateY(${r.start}px)`, height: r.size };
                if (view === "files") {
                  const f = files[r.index] ?? "";
                  return (
                    <FileRow
                      key={r.key}
                      style={style}
                      path={f}
                      scan={found?.files[f]}
                      done={done[f]}
                      running={busy && at === r.index}
                      onRemove={
                        busy
                          ? undefined
                          : () => {
                              setFiles(files.filter((x) => x !== f));
                              stale();
                            }
                      }
                    />
                  );
                }
                const row = rows[r.index];
                if (!row) return null;
                if ("head" in row)
                  return (
                    <li key={r.key} style={style} className="num absolute inset-x-0 flex items-end gap-2 px-4 pb-1.5">
                      <h2 className="font-semibold">{row.head}</h2>
                      <span className="text-ink-2">{row.count}</span>
                    </li>
                  );
                const g = row.group;
                const off = keep.has(idOf(g));
                return (
                  <li key={r.key} style={style} className="absolute inset-x-0 border-b border-edge">
                    <label className={clsx("flex h-full items-center gap-3 px-4 hover:bg-hover", busy && "pointer-events-none")}>
                      <input
                        type="checkbox"
                        className="size-4 shrink-0 accent-bind"
                        aria-label={`Remove ${g.text}`}
                        checked={!off}
                        disabled={busy}
                        onChange={() => {
                          const k = new Set(keep);
                          if (off) k.delete(idOf(g));
                          else k.add(idOf(g));
                          setKeep(k);
                          setDone({});
                          setRecord(null);
                        }}
                      />
                      <span className="min-w-0 flex-1">
                        <span className={clsx("block truncate font-medium", off && "text-ink-2")}>{g.text}</span>
                        <span className="block truncate text-sm text-ink-2" title={g.around.join("")}>
                          {g.around[0].trimStart()}
                          <mark className="bg-brass-soft text-ink">{g.around[1]}</mark>
                          {g.around[2]}
                        </span>
                      </span>
                      <span className="num shrink-0 text-right text-ink-2">
                        <span className="block">
                          {n(g.count, "place")} in {n(g.files.length, "file")}
                        </span>
                        <span className="block text-sm">{off ? "Stays" : g.picture ? "Read from a picture" : ""}</span>
                      </span>
                    </label>
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </section>
      <section className="flex w-[330px] shrink-0 flex-col border-l border-edge" aria-label="What to remove">
        <Title>What to remove</Title>
        <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-auto p-4">
          <div className="flex min-h-36 flex-1 flex-col gap-1">
            <label htmlFor="many-words" className="text-ink-2">
              Names and words, one on each line
            </label>
            <textarea
              id="many-words"
              spellCheck={false}
              disabled={busy}
              value={text}
              onChange={(e) => {
                setText(e.target.value);
                if (found) stale();
              }}
              className="min-h-24 flex-1 resize-none rounded border border-edge-strong/70 bg-raised px-2 py-1.5 hover:border-edge-strong focus:border-bind focus:outline-1 focus:outline-bind disabled:opacity-60"
            />
            <p className="text-sm text-ink-2">Add each way a name is written. Capitals make no difference.</p>
          </div>
          <fieldset className="flex flex-col gap-1.5" disabled={busy}>
            <legend className="mb-1.5 text-ink-2">Personal details of any kind</legend>
            {kinds.map(([k, l]) => (
              <label key={k} className="flex items-center gap-2">
                <input
                  type="checkbox"
                  className="size-4 accent-bind"
                  checked={on.includes(k)}
                  onChange={(e) => {
                    setOn(e.target.checked ? [...on, k] : on.filter((x) => x !== k));
                    if (found) stale();
                  }}
                />
                {l}
              </label>
            ))}
          </fieldset>
        </div>
        <footer className="flex shrink-0 flex-col gap-2 border-t border-edge p-3">
          {found ? (
            <>
              <button
                type="button"
                disabled={busy}
                onClick={() => void pickFolder().then((d) => d && setOut(d))}
                className="flex h-8 items-center gap-2 rounded border border-edge-strong/60 bg-raised px-2.5 text-left hover:border-edge-strong disabled:opacity-50"
              >
                <FolderOpen size={15} className="shrink-0 text-ink-2" />
                <span className={clsx("truncate", !out && "text-ink-2")} title={out}>
                  {out || "Choose a folder for the copies…"}
                </span>
              </button>
              <Button
                tone={finished.length === files.length ? "plain" : "main"}
                className="h-8"
                disabled={busy || !out}
                onClick={() => void go()}
              >
                {busy
                  ? "Working…"
                  : finished.length === files.length
                    ? "Save them again"
                    : `Save ${n(files.length, "redacted copy", "redacted copies")}`}
              </Button>
              <p className="num min-h-8 text-sm text-ink-2">
                {finished.length === files.length
                  ? "Done. Read the copies before you send them."
                  : `${n(places, "place")} will be blacked out or removed. A record of what was done is saved with the copies.`}
              </p>
            </>
          ) : (
            <>
              <Button tone="main" className="h-8" disabled={!!lacking || busy} onClick={() => void look()}>
                {busy ? "Looking…" : "Find them"}
              </Button>
              <p className="min-h-8 text-sm text-ink-2">{lacking || "This only looks. You choose what goes in the next step."}</p>
            </>
          )}
        </footer>
      </section>
    </main>
  );
}

const Title = ({ children }: { children: ReactNode }) => (
  <div className="flex h-10 shrink-0 items-center border-b border-edge px-4">
    <h2 className="font-semibold">{children}</h2>
  </div>
);

function FileRow(p: {
  style: React.CSSProperties;
  path: string;
  scan?: Scanned;
  done?: RedactedFile;
  running: boolean;
  onRemove?: () => void;
}) {
  const s = p.done ?? p.scan;
  const warn = s && !s.error ? caution(s) : "";
  return (
    <li style={p.style} className="group absolute inset-x-0 flex items-center gap-3 border-b border-edge px-4">
      <span className="w-4 shrink-0">
        {p.running ? (
          <LoaderCircle size={16} className="animate-spin text-bind" aria-label="Working" />
        ) : s?.error ? (
          <CircleAlert size={16} className="text-cut" aria-label="Not done" />
        ) : p.done ? (
          <CircleCheck size={16} className="text-bind" aria-label="Done" />
        ) : null}
      </span>
      <span className="min-w-0 flex-1 truncate" title={p.path}>
        {fileName(p.path)}
        <span className="ml-2 text-sm text-ink-2">{folderOf(p.path)}</span>
      </span>
      {s?.error ? (
        <span className="max-w-[50%] truncate text-cut" title={`${s.error.message} ${s.error.hint}`}>
          {s.error.message}
        </span>
      ) : (
        s && (
          <span className="num flex max-w-[62%] items-center gap-3">
            {warn && (
              <span className="truncate text-brass" title={warn}>
                {warn}
              </span>
            )}
            <span className="shrink-0 text-ink-2">{s.places ? `${s.places} ${p.done ? "removed" : "found"}` : "Nothing found"}</span>
            {p.done?.output && (
              <Button tone="quiet" onClick={() => void openPath(p.done?.output ?? "")}>
                Open
              </Button>
            )}
          </span>
        )
      )}
      {p.onRemove && !p.done && (
        <IconButton
          icon={X}
          size={24}
          label="Remove from the list"
          className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
          onClick={p.onRemove}
        />
      )}
    </li>
  );
}
