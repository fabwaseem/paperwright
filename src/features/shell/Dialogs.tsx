// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import clsx from "clsx";
import { ArrowDown, ArrowUp, Check, Plus, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import {
  closeDoc,
  combine,
  forgetRescued,
  inFolder,
  openPath,
  pickFolder,
  pickPdfs,
  pickPictures,
  quit,
  rescue,
  runJob,
  saveDoc,
  saveRecord,
} from "@/app/actions";
import { available, type Command, commands, offered } from "@/app/commands";
import { activeDoc, app, type DialogState, openDialog, setView, showError, toast, useApp } from "@/app/store";
import { Button, Choice, IconButton, Kbd, NumberField, Segments, TextField } from "@/components/ui/controls";
import { Dialog } from "@/components/ui/overlays";
import { Print } from "@/features/print/Print";
import { Settings } from "@/features/settings/Settings";
import { SignatureDialog } from "@/features/sign/SignatureDialog";
import { bytes, fileName, when } from "@/lib/format";
import { parseGroups } from "@/lib/geometry";
import { ipc, type PageFit, type SplitBy, toError } from "@/lib/ipc";
import { keysShown } from "@/lib/platform";

const close = () => openDialog(null);

export function Dialogs() {
  const d = useApp((s) => s.dialog);
  if (!d) return null;
  switch (d.type) {
    case "rescued":
      return <Rescued />;
    case "password":
      return <Password key={d.path} d={d} />;
    case "changed":
      return <Changed d={d} />;
    case "close":
      return <Unsaved d={d} />;
    case "settings":
      return <Settings />;
    case "shortcuts":
      return <Shortcuts />;
    case "palette":
      return <Palette />;
    case "signature":
      return <SignatureDialog />;
    case "combine":
      return <Combine d={d} />;
    case "print":
      return <Print />;
    case "split":
      return <Split />;
    case "proof":
      return <Proof d={d} />;
    case "standin":
      return (
        <Dialog
          title="This font is missing some letters"
          text={d.error.message}
          onClose={close}
          footer={
            <>
              <Button onClick={close}>Keep the old text</Button>
              <Button
                tone="main"
                onClick={() => {
                  close();
                  void d.run();
                }}
              >
                Use a similar font
              </Button>
            </>
          }
        >
          <p className="text-ink-2">
            Paperwright can set this one line in a similar font. It may look slightly different from the text around it.
          </p>
        </Dialog>
      );
  }
}
type Of<T extends DialogState["type"]> = Extract<DialogState, { type: T }>;

function Password({ d }: { d: Of<"password"> }) {
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState(false);
  const name = fileName(d.path);
  const go = async () => {
    setBusy(true);
    const ok = await openPath(d.path, pw);
    setBusy(false);
    if (ok) close();
    else setPw("");
  };
  return (
    <Dialog
      title="This PDF needs a password"
      text={name}
      width={400}
      onClose={close}
      footer={
        <>
          <Button onClick={close}>Cancel</Button>
          <Button tone="main" disabled={!pw} busy={busy} onClick={() => void go()}>
            Open
          </Button>
        </>
      }
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (pw) void go();
        }}
      >
        <TextField
          label="Password"
          type="password"
          autoFocus
          value={pw}
          onValue={setPw}
          error={d.wrong && !pw ? "That password does not open this PDF. Check capital letters and try again." : undefined}
        />
      </form>
    </Dialog>
  );
}

function Changed({ d }: { d: Of<"changed"> }) {
  return (
    <Dialog
      title="Another program changed this file"
      text={`“${d.name}” is different on disk from when you opened it. Saving now would replace that newer version.`}
      onClose={close}
      footer={
        <>
          <Button
            onClick={() => {
              close();
              void saveDoc(d.key, false, true);
            }}
          >
            Replace it
          </Button>
          <Button
            tone="main"
            onClick={() => {
              close();
              void saveDoc(d.key, true);
            }}
          >
            Save under a new name…
          </Button>
        </>
      }
    />
  );
}

function Unsaved({ d }: { d: Of<"close"> }) {
  const docs = app().docs.filter((x) => d.keys.includes(x.key));
  const many = docs.length > 1;
  const finish = async () => {
    close();
    if (d.quit) await quit(true);
    else for (const k of d.keys) await closeDoc(k, true);
  };
  return (
    <Dialog
      title={many ? `Save changes to ${docs.length} documents?` : `Save changes to “${docs[0]?.name}”?`}
      text="Your changes are lost if you do not save them."
      onClose={close}
      footer={
        <>
          <Button className="mr-auto" onClick={() => void finish()}>
            Don’t save
          </Button>
          <Button onClick={close}>Cancel</Button>
          <Button
            tone="main"
            onClick={async () => {
              close();
              for (const k of d.keys) if (!(await saveDoc(k))) return;
              await finish();
            }}
          >
            {many ? "Save all" : "Save"}
          </Button>
        </>
      }
    >
      {many && (
        <ul className="list-disc pl-5">
          {docs.map((x) => (
            <li key={x.key} className="truncate">
              {x.name}
            </li>
          ))}
        </ul>
      )}
    </Dialog>
  );
}

export function rank(c: Pick<Command, "title" | "group">, q: string): number {
  const t = `${c.title} ${c.group}`.toLowerCase();
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.every((w) => t.includes(w))) return -1;
  return words.reduce((s, w) => s + (t.startsWith(w) ? 3 : t.includes(` ${w}`) ? 2 : 1), 0);
}

function Palette() {
  const [q, setQ] = useState("");
  const [at, setAt] = useState(0);
  const recents = useApp((s) => s.recents);
  const box = useRef<HTMLDivElement>(null);
  const rows = useMemo(() => {
    const own = commands
      .filter((c) => c.id !== "palette" && offered(c) && available(c))
      .map((c) => ({ id: c.id, title: c.title, side: c.group as string, keys: c.keys, run: c.run, n: q ? rank(c, q) : 0 }))
      .filter((c) => c.n >= 0)
      .sort((a, b) => b.n - a.n);
    const files = q
      ? recents
          .filter((r) => !r.missing && r.name.toLowerCase().includes(q.toLowerCase()))
          .slice(0, 5)
          .map((r) => ({ id: r.path, title: r.name, side: "Recent file", keys: undefined, run: () => void openPath(r.path), n: 0 }))
      : [];
    return [...own, ...files];
  }, [q, recents]);
  useEffect(() => {
    box.current?.querySelector(`#cmd-${at}`)?.scrollIntoView({ block: "nearest" });
  }, [at]);
  const go = (i: number) => {
    const r = rows[i];
    if (!r) return;
    close();
    // Let the dialog give focus back before the command takes it.
    setTimeout(r.run, 0);
  };
  return (
    <Dialog title="Search commands" bare width={560} onClose={close}>
      <div className="flex h-11 items-center gap-2.5 border-b border-edge px-3.5">
        <Search size={16} className="text-ink-2" />
        <input
          autoFocus
          role="combobox"
          aria-expanded="true"
          aria-controls="cmd-list"
          aria-activedescendant={`cmd-${at}`}
          aria-label="Search commands and recent files"
          placeholder="Search commands and recent files"
          spellCheck={false}
          value={q}
          onChange={(e) => {
            setQ(e.target.value);
            setAt(0);
          }}
          onKeyDown={(e) => {
            const d = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
            if (d) {
              e.preventDefault();
              setAt((at + d + rows.length) % Math.max(1, rows.length));
            } else if (e.key === "Enter") go(at);
          }}
          className="h-full flex-1 bg-transparent text-lg outline-none"
        />
      </div>
      <div ref={box} id="cmd-list" role="listbox" aria-label="Results" className="max-h-88 overflow-auto p-1.5">
        {rows.map((r, i) => (
          <button
            key={r.id}
            id={`cmd-${i}`}
            type="button"
            role="option"
            aria-selected={i === at}
            tabIndex={-1}
            onPointerMove={() => i !== at && setAt(i)}
            onClick={() => go(i)}
            className={clsx("flex h-8 w-full items-center gap-3 rounded px-2.5 text-left", i === at && "bg-bind text-on-bind")}
          >
            <span className="min-w-0 flex-1 truncate">{r.title}</span>
            <span className={clsx("text-sm", i === at ? "opacity-80" : "text-ink-2")}>{r.side}</span>
            <span className={clsx("num w-28 text-right text-sm", i === at ? "opacity-80" : "text-ink-2")}>
              {r.keys && keysShown(r.keys)}
            </span>
          </button>
        ))}
        {!rows.length && <p className="py-8 text-center text-ink-2">Nothing matches “{q}”.</p>}
      </div>
    </Dialog>
  );
}

const KeyRow = ({ t, k }: { t: string; k: string }) => (
  <div className="flex items-center justify-between gap-3 py-[3px]">
    <dt className="truncate">{t}</dt>
    <dd>
      <Kbd>{keysShown(k)}</Kbd>
    </dd>
  </div>
);

function Shortcuts() {
  const groups = Object.groupBy(
    commands.filter((c) => c.keys && offered(c)),
    (c) => c.group,
  );
  const extra: [string, string][] = [
    ["Zoom at the pointer", "Ctrl+wheel"],
    ["Move selected sheets", "Alt+arrows"],
    ["Select a range of sheets", "Shift+click"],
    ["Keep shapes square or straight", "Shift+drag"],
    ["Copy selected text", "Ctrl+C"],
    ["Cancel, or drop the tool", "Esc"],
  ];
  return (
    <Dialog title="Keyboard shortcuts" width={1010} onClose={close}>
      <div className="columns-3 gap-9 pb-4">
        {Object.entries(groups).map(([g, list]) => (
          <section key={g} className="mb-4 break-inside-avoid">
            <h3 className="mb-1 font-semibold">{g}</h3>
            <dl>
              {list?.map((c) => (
                <KeyRow key={c.id} t={c.title.replace("…", "")} k={c.keys ?? ""} />
              ))}
            </dl>
          </section>
        ))}
        <section className="break-inside-avoid">
          <h3 className="mb-1 font-semibold">With the mouse and keys</h3>
          <dl>
            {extra.map(([t, k]) => (
              <KeyRow key={t} t={t} k={k} />
            ))}
          </dl>
        </section>
      </div>
    </Dialog>
  );
}

function Combine({ d }: { d: Of<"combine"> }) {
  const merge = d.kind === "merge";
  const [paths, setPaths] = useState(d.paths);
  const [fit, setFit] = useState<PageFit>("a4");
  const [busy, setBusy] = useState(false);
  const add = async () => {
    const p = await (merge ? pickPdfs() : pickPictures());
    setPaths((x) => [...x, ...p.sort((a, b) => a.localeCompare(b, undefined, { numeric: true }))]);
  };
  const swap = (i: number, j: number) => {
    const n = [...paths];
    const [a, b] = [n[i], n[j]];
    if (a === undefined || b === undefined) return;
    n[i] = b;
    n[j] = a;
    setPaths(n);
  };
  const enough = paths.length >= (merge ? 2 : 1);
  return (
    <Dialog
      title={merge ? "Merge PDFs" : "PDF from pictures"}
      text={merge ? "The files are joined from top to bottom into a new document." : "Each picture becomes one page, from top to bottom."}
      width={520}
      onClose={close}
      footer={
        <>
          <Button className="mr-auto" icon={Plus} onClick={() => void add()}>
            Add {merge ? "PDFs" : "pictures"}…
          </Button>
          <Button onClick={close}>Cancel</Button>
          <Button
            tone="main"
            disabled={!enough}
            busy={busy}
            onClick={async () => {
              setBusy(true);
              const ok = await combine(d.kind, paths, fit);
              setBusy(false);
              if (ok) close();
            }}
          >
            {merge ? (enough ? `Merge ${paths.length} files` : "Merge") : "Make PDF"}
          </Button>
        </>
      }
    >
      {!merge && (
        <div className="mb-3 w-56">
          <Choice
            label="Page size"
            value={fit}
            onValue={setFit}
            options={[
              ["a4", "A4"],
              ["letter", "US Letter"],
              ["image", "Same as the picture"],
            ]}
          />
        </div>
      )}
      <ol className="max-h-72 min-h-40 overflow-auto rounded border border-edge-strong/50 bg-chrome">
        {paths.map((p, i) => (
          <li key={`${p}-${i}`} className="flex h-8 items-center gap-2 border-b border-edge pr-1 pl-3">
            <span className="num w-5 text-ink-2">{i + 1}</span>
            <span className="min-w-0 flex-1 truncate" title={p}>
              {fileName(p)}
            </span>
            <IconButton icon={ArrowUp} size={24} label="Move up" disabled={i === 0} onClick={() => swap(i, i - 1)} />
            <IconButton icon={ArrowDown} size={24} label="Move down" disabled={i === paths.length - 1} onClick={() => swap(i, i + 1)} />
            <IconButton icon={X} size={24} label="Remove" onClick={() => setPaths(paths.filter((_, k) => k !== i))} />
          </li>
        ))}
        {!paths.length && (
          <li className="grid h-40 place-items-center">
            <Button onClick={() => void add()}>Choose {merge ? "PDFs" : "pictures"}…</Button>
          </li>
        )}
      </ol>
    </Dialog>
  );
}

function Split() {
  const doc = activeDoc();
  const total = doc?.pages.length ?? 0;
  const [by, setBy] = useState<SplitBy["by"]>("every");
  const [n, setN] = useState(1);
  const [text, setText] = useState("");
  const groups = parseGroups(text, total);
  if (!doc) return null;
  const files = by === "every" ? Math.ceil(total / n) : by === "ranges" ? (groups?.length ?? 0) : null;
  const go = async () => {
    const dir = await pickFolder();
    if (!dir) return;
    close();
    const how: SplitBy = by === "every" ? { by, pages: n } : by === "ranges" ? { by, ranges: groups ?? [] } : { by };
    const r = await runJob("Splitting", (job, on) => ipc.split(doc.key, how, dir, job, on));
    if (r?.[0]) toast({ tone: "ok", title: `Saved ${r.length} ${r.length === 1 ? "file" : "files"}`, action: inFolder(r[0]) });
  };
  return (
    <Dialog
      title="Split into several files"
      text={`“${doc.name}” has ${total} pages. It stays as it is.`}
      onClose={close}
      footer={
        <>
          <Button onClick={close}>Cancel</Button>
          <Button tone="main" disabled={files === 0} onClick={() => void go()}>
            Choose folder and split…
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <Segments
          label="Split by"
          value={by}
          onValue={setBy}
          options={[
            ["every", "Every few pages"],
            ["ranges", "Page ranges"],
            ["bookmarks", "Contents"],
          ]}
        />
        {by === "every" && <NumberField label="Pages in each file" value={n} min={1} max={Math.max(1, total - 1)} onValue={setN} />}
        {by === "ranges" && (
          <TextField
            label="Ranges"
            placeholder="1-3, 4-8, 9-"
            autoFocus
            value={text}
            onValue={setText}
            error={text && !groups ? `Use numbers from 1 to ${total}, such as 1-3, 4-8.` : undefined}
            hint="Each range becomes one file."
          />
        )}
        {by === "bookmarks" && <p className="text-ink-2">Each top entry in the table of contents starts a new file.</p>}
        {files !== null && files > 0 && (
          <p className="num">
            Makes {files} {files === 1 ? "file" : "files"}.
          </p>
        )}
      </div>
    </Dialog>
  );
}

function Proof({ d }: { d: Of<"proof"> }) {
  const r = d.result;
  const name = fileName(r.path);
  const n = (x: number, one: string, many = `${one}s`) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
  const removed = [
    r.glyphs && n(r.glyphs, "character"),
    r.images && n(r.images, "picture area"),
    r.drawings && n(r.drawings, "drawing"),
    r.annotations && n(r.annotations, "comment"),
    r.fields && n(r.fields, "form field"),
    r.bookmarks && n(r.bookmarks, "bookmark"),
    r.attachments && n(r.attachments, "attachment"),
    r.scripts && n(r.scripts, "script"),
    "file details",
  ].filter(Boolean) as string[];
  const checks = [
    `${r.proof.lettersLeft} characters left under ${n(r.proof.areas, "mark")}`,
    `${r.proof.areasSolid} of ${n(r.proof.areas, "area")} solid black`,
    r.proof.infoLeft === 0 ? "No author, history or attachments left" : "Some file details remain",
  ];
  const show = (page: number) => {
    close();
    const o = activeDoc();
    if (o) setView(o.key, { goto: { page, n: Date.now() }, page });
  };
  return (
    <Dialog
      title="Redacted copy saved and checked"
      text={
        <span className="selectable break-all">
          {name}, {bytes(r.proof.bytes)}. “{d.original}” was not changed.
        </span>
      }
      width={500}
      onClose={close}
      footer={
        <>
          <Button className="mr-auto" onClick={() => void saveRecord(r, d.original)}>
            Save a record…
          </Button>
          <Button onClick={() => inFolder(r.path).run()}>Show in folder</Button>
          <Button
            tone="main"
            onClick={() => {
              close();
              void openPath(r.path);
            }}
          >
            Open the copy
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <section>
          <h3 className="mb-1.5 font-semibold">After saving, the file was opened again and read twice</h3>
          <ul className="flex flex-col gap-1">
            {checks.map((c) => (
              <li key={c} className="num flex items-center gap-2">
                <Check size={16} strokeWidth={2.25} className="shrink-0 text-bind" />
                {c}
              </li>
            ))}
          </ul>
        </section>
        <section>
          <h3 className="mb-1 font-semibold">Removed</h3>
          <p className="num text-ink-2">{removed.join(", ")}.</p>
        </section>
        {r.elsewhere.length > 0 && (
          <section className="rounded border border-brass/50 bg-brass-soft p-3">
            <h3 className="font-semibold">The same words still appear elsewhere</h3>
            <p className="mt-0.5">You marked these in one place, but they are also here:</p>
            <ul className="mt-2 flex max-h-32 flex-col gap-1 overflow-auto">
              {r.elsewhere.map((e) => (
                <li key={e.text} className="num flex justify-between gap-3">
                  <b className="selectable truncate font-semibold">{e.text}</b>
                  <button type="button" className="shrink-0 underline underline-offset-2" onClick={() => show(e.pages[0] ?? 0)}>
                    {e.pages.length > 4 ? `${e.pages.length} pages` : `page ${e.pages.map((p) => p + 1).join(", ")}`}
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
        {r.flattened.length > 0 && (
          <section>
            <h3 className="mb-1 font-semibold">Pages turned into pictures</h3>
            <p className="text-ink-2">
              {r.flattened.map((f) => `Page ${f.page + 1}: ${f.reason}`).join(" ")} Text on{" "}
              {r.flattened.length === 1 ? "that page" : "those pages"} can no longer be selected.
            </p>
          </section>
        )}
      </div>
    </Dialog>
  );
}

/** Work that was open when the last run ended without a goodbye. */
function Rescued() {
  const left = useApp((s) => s.left);
  const [asked, setAsked] = useState<Record<string, string>>({});
  const [wrong, setWrong] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    if (!left.length) close();
  }, [left]);
  const open = async (ids: string[]) => {
    setBusy(true);
    for (const id of ids) {
      try {
        await rescue(id, asked[id] ?? null);
        setWrong(null);
      } catch (e) {
        const x = toError(e);
        if (x.code === "password" || x.code === "password_wrong") {
          setAsked((a) => ({ ...a, [id]: a[id] ?? "" }));
          if (x.code === "password_wrong") setWrong(id);
        } else showError(x);
      }
    }
    setBusy(false);
  };
  return (
    <Dialog
      title="Your unsaved work was kept"
      text="Paperwright did not close properly last time. Open these to carry on, then save them. The files on your disk are unchanged."
      width={520}
      onClose={close}
      footer={
        <>
          <Button onClick={close}>Decide later</Button>
          <Button tone="main" busy={busy} onClick={() => void open(left.map((l) => l.id))}>
            {left.length === 1 ? "Open it" : `Open all ${left.length}`}
          </Button>
        </>
      }
    >
      <ul>
        {left.map((l) => (
          <li key={l.id} className="border-t border-edge py-2.5 first:border-0">
            <div className="flex items-center gap-3">
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium" title={l.path ?? l.name}>
                  {l.name}
                </p>
                <p className="num text-sm text-ink-2">Last change {when(l.when)}</p>
              </div>
              <Button tone="quiet" disabled={busy} onClick={() => void forgetRescued(l.id)} aria-label={`Discard ${l.name}`}>
                Discard
              </Button>
            </div>
            {l.id in asked && (
              <div className="mt-2">
                <TextField
                  label="Password of this file"
                  type="password"
                  error={wrong === l.id ? "That password did not open it." : undefined}
                  value={asked[l.id] ?? ""}
                  onValue={(v) => setAsked((a) => ({ ...a, [l.id]: v }))}
                />
              </div>
            )}
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
