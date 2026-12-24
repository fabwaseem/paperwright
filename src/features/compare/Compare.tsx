// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { ArrowLeftRight, Check, ChevronDown, ChevronUp, Flag, FolderOpen } from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { attempt, now, openPath, pickPdfs, runJob } from "@/app/actions";
import { app, toast, useApp } from "@/app/store";
import { Button, IconButton, Segments } from "@/components/ui/controls";
import { Menu } from "@/components/ui/overlays";
import { plan } from "@/lib/geometry";
import { type Change, type Comparison, ipc, type Matter, type Side, type Source, type Verdict } from "@/lib/ipc";
import { save as pickSave } from "@/lib/pick";
import { across, idOf, isKey, type Mark, type Marks, pairs, parseMarks, reviewed } from "./align";
import { Pane, type PaneHandle } from "./Pane";

const n = (x: number, one: string, many = `${one}s`) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
const names: Record<Change["kind"], string> = {
  changed: "Changed",
  added: "Added",
  removed: "Removed",
  moved: "Moved",
  small: "Capitals or punctuation",
  edge: "Page header or footer",
  picture: "Picture or drawing",
  field: "Form field",
};
const whys: Record<Matter, string> = { money: "Amount", date: "Date", number: "Number", limit: "Limiting word", duty: "Duty" };

interface Slot {
  source: Source;
  side: Side;
}
type Show = "key" | "all";

export function Compare() {
  const [slots, setSlots] = useState<[Slot | null, Slot | null]>([null, null]);
  const [result, setResult] = useState<Comparison | null>(null);
  const [failed, setFailed] = useState(false);
  const [marks, setMarks] = useState<Marks>({});
  const busy = useApp((s) => !!s.job);
  const held = useRef(slots);
  held.current = slots;
  const [old, next] = slots;

  const put = useCallback((v: [Slot | null, Slot | null]) => {
    // Pages of a version that is no longer shown are let go.
    const kept = new Set(v.map((s) => s?.side.key));
    for (const s of held.current) if (s && !kept.has(s.side.key)) void ipc.compareClose(s.side.key);
    held.current = v;
    setSlots(v);
    setResult(null);
    setFailed(false);
  }, []);
  const fill = useCallback(
    async (at: 0 | 1, source: Source) => {
      const side = await attempt(ipc.compareOpen(source));
      if (!side) return;
      const v: [Slot | null, Slot | null] = [...held.current];
      v[at] = { source, side };
      put(v);
    },
    [put],
  );
  /** Dropped or picked files fill the empty places first, old before new. */
  const take = useCallback(
    async (paths: string[]) => {
      for (const path of paths.slice(0, 2)) await fill(paths.length > 1 && path === paths[0] ? 0 : held.current[0] ? 1 : 0, { path });
    },
    [fill],
  );
  useEffect(() => {
    const files = (e: Event) => void take((e as CustomEvent<string[]>).detail);
    const open = (e: Event) => void fill(1, { open: (e as CustomEvent<number>).detail });
    window.addEventListener("compare-files", files);
    window.addEventListener("compare-doc", open);
    return () => {
      window.removeEventListener("compare-files", files);
      window.removeEventListener("compare-doc", open);
    };
  }, [take, fill]);

  const go = useCallback(async () => {
    const [a, b] = held.current;
    if (!a || !b) return;
    setFailed(false);
    const r = await runJob("Comparing the two versions", (job, tick) =>
      ipc.compareRun(a.side, b.side, [a.source, b.source], app().settings.ocrLanguage || null, job, tick),
    );
    if (held.current[0] !== a || held.current[1] !== b) return;
    if (!r) return setFailed(true);
    setMarks(parseMarks((await attempt(ipc.reviewGet(a.side.hash, b.side.hash))) ?? null));
    setResult(r);
  }, []);
  useEffect(() => {
    if (old && next) void go();
  }, [old, next, go]);

  const keep = (m: Marks) => {
    setMarks(m);
    if (old && next) void attempt(ipc.reviewSet(old.side.hash, next.side.hash, Object.keys(m).length ? JSON.stringify(m) : ""));
  };

  if (result && old && next)
    return (
      <Review
        key={`${old.side.key}.${next.side.key}`}
        old={old.side}
        next={next.side}
        result={result}
        marks={marks}
        onMarks={keep}
        onSwap={() => put([next, old])}
        onClear={() => put([null, null])}
      />
    );
  return (
    <main className="grid h-full place-items-center overflow-auto bg-bench p-8">
      <div className="w-full max-w-[720px]">
        <h1 className="text-xl font-semibold">Compare two versions</h1>
        <p className="mt-1.5 max-w-[62ch] text-ink-2">
          See every word, amount and picture that changed. New line breaks and page numbers are left out, because they change nothing.
        </p>
        <div className="mt-6 grid grid-cols-2 gap-px overflow-hidden rounded-lg border border-edge-strong/50 bg-edge-strong/50">
          <Place label="Old version" hint="What you had, or what you sent" slot={old} disabled={busy} onFill={(s) => void fill(0, s)} />
          <Place
            label="New version"
            hint="What came back, or what you are asked to sign"
            slot={next}
            disabled={busy}
            onFill={(s) => void fill(1, s)}
          />
        </div>
        <div className="mt-4 flex min-h-8 items-center gap-3">
          {failed && old && next ? (
            <>
              <Button tone="main" onClick={() => void go()}>
                Compare again
              </Button>
              <p className="text-ink-2">The comparison did not finish. Your files were not changed.</p>
            </>
          ) : (
            <p className="text-ink-2">
              {busy && old && next
                ? "Comparing…"
                : "The comparison starts when both are chosen. You can also drop two files here, old one first."}
            </p>
          )}
        </div>
      </div>
    </main>
  );
}

function Place({
  label,
  hint,
  slot,
  disabled,
  onFill,
}: {
  label: string;
  hint: string;
  slot: Slot | null;
  disabled: boolean;
  onFill: (s: Source) => void;
}) {
  const docs = useApp((s) => s.docs);
  const pick = () => void pickPdfs().then((p) => p[0] && onFill({ path: p[0] }));
  return (
    <section aria-label={label} className="flex min-h-40 min-w-0 flex-col bg-chrome p-5">
      <h2 className="font-semibold">{label}</h2>
      {slot ? (
        <p className="mt-1 min-w-0">
          <span className="block truncate font-medium" title={slot.side.name}>
            {slot.side.name}
          </span>
          <span className="num text-ink-2">{n(slot.side.pages.length, "page")}</span>
        </p>
      ) : (
        <p className="mt-1 text-ink-2">{hint}</p>
      )}
      <div className="mt-auto flex gap-2 pt-4">
        <Button icon={FolderOpen} disabled={disabled} onClick={pick}>
          {slot ? "Change…" : "Choose file…"}
          <span className="sr-only"> for the {label.toLowerCase()}</span>
        </Button>
        {docs.length > 0 && (
          <Menu items={docs.map((d) => ({ label: d.name, run: () => onFill({ open: d.key }) }))}>
            <Button tone="quiet" disabled={disabled}>
              Open tab
              <span className="sr-only"> for the {label.toLowerCase()}</span>
              <ChevronDown size={14} />
            </Button>
          </Menu>
        )}
      </div>
    </section>
  );
}

function Review({
  old,
  next,
  result,
  marks,
  onMarks,
  onSwap,
  onClear,
}: {
  old: Side;
  next: Side;
  result: Comparison;
  marks: Marks;
  onMarks: (m: Marks) => void;
  onSwap: () => void;
  onClear: () => void;
}) {
  const all = result.changes;
  const words = useMemo(() => all.filter((c) => c.kind !== "small"), [all]);
  const key = useMemo(() => words.filter(isKey), [words]);
  const [show, setShow] = useState<Show>("all");
  const [small, setSmall] = useState(false);
  const list = useMemo(() => (show === "key" ? key : small ? all : words), [show, small, all, key, words]);
  const [at, setAt] = useState(0);
  const picked = Math.min(at, list.length - 1);
  const busy = useApp((s) => !!s.job);

  const panes = useRef<HTMLDivElement>(null);
  const [vp, setVp] = useState(0);
  useLayoutEffect(() => {
    const el = panes.current;
    if (!el) return;
    const o = new ResizeObserver(() => setVp(Math.floor(el.clientWidth / 2) - 14));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  // Both sides share one scale, so equal text has equal size.
  const [a, b] = useMemo(() => {
    const mid =
      [...old.pages, ...next.pages].map((p) => p[0]).toSorted((x, y) => x - y)[(old.pages.length + next.pages.length) >> 1] ?? 595;
    const scale = Math.max(0.2, (vp - 24) / mid);
    return [plan(old.pages, scale, false, vp, 14, 12), plan(next.pages, scale, false, vp, 14, 12)] as const;
  }, [old, next, vp]);
  const match = useMemo(() => pairs(a, b, result.anchors), [a, b, result]);
  const [left, right] = [useRef<PaneHandle>(null), useRef<PaneHandle>(null)];
  /** The side the reader moves. The other one follows and never answers. */
  const lead = useRef<0 | 1>(1);
  const scrolled = (from: 0 | 1) => {
    const [me, other] = from ? [right.current, left.current] : [left.current, right.current];
    if (lead.current !== from || !me || !other) return;
    const eye = me.height() * 0.33;
    other.follow(across(match, me.y() + eye, from) - eye);
  };

  const y = useCallback((p: typeof a, [page, f]: [number, number]) => {
    const r = p.rows[p.rowOf[page] ?? -1];
    return r ? r.top + f * r.height : 0;
  }, []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new layout keeps the reader's place by the same rule
  const go = useCallback(
    (i: number) => {
      const c = list[Math.max(0, Math.min(list.length - 1, i))];
      if (!c) return;
      setAt(Math.max(0, Math.min(list.length - 1, i)));
      // Moved text sits far apart, so each side goes to its own place.
      lead.current = 1;
      left.current?.show(y(a, c.at[0]));
      right.current?.show(y(b, c.at[1]));
      requestAnimationFrame(() => left.current?.show(y(a, c.at[0])));
    },
    [list, a, b],
  );
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, when the pages have a size
  useEffect(() => {
    if (vp) go(0);
  }, [vp > 0]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key !== "F7" || app().active !== "compare" || app().dialog) return;
      e.preventDefault();
      go(picked + (e.shiftKey ? -1 : 1));
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [go, picked]);

  const current = list[picked];
  const mark = current ? marks[idOf(current)] : undefined;
  const say = (m: Partial<Mark>) => {
    if (!current) return;
    const id = idOf(current);
    const v = { verdict: "open" as Verdict, note: "", ...marks[id], ...m };
    const { [id]: _gone, ...rest } = marks;
    onMarks(v.verdict === "open" && !v.note.trim() ? rest : { ...rest, [id]: v });
  };
  const decide = (v: Verdict) => {
    const same = mark?.verdict === v;
    say({ verdict: same ? "open" : v });
    if (!same && v === "fine" && picked < list.length - 1) go(picked + 1);
  };
  const report = async () => {
    const path = await attempt(
      pickSave({ filters: [{ name: "PDF documents", extensions: ["pdf"] }], defaultPath: next.name.replace(/\.pdf$/i, " changes.pdf") }),
    );
    if (!path) return;
    const rows = reviewed(small ? all : words, marks);
    const done = await attempt(ipc.compareReport(old.name, next.name, rows, [result.unlooked.length, unread], path, now()));
    if (done) toast({ tone: "ok", title: "List of changes saved", action: { label: "Open", run: () => void openPath(done) } });
  };

  const unread = result.unread[0].length + result.unread[1].length;
  const count = (v: Verdict) => words.filter((c) => marks[idOf(c)]?.verdict === v).length;
  const nothing = !all.length;
  const smalls = all.length - words.length;
  const unreadable = `${n(unread, "page")} (old and new together) ${unread === 1 ? "is a picture" : "are pictures"} whose words could not be read. Compare ${unread === 1 ? "it" : "them"} yourself.`;
  const read = result.read[0].length + result.read[1].length;
  return (
    <main className="flex h-full bg-chrome">
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-10 shrink-0 items-center border-b border-edge">
          <Name label="Old" name={old.name} />
          <IconButton icon={ArrowLeftRight} label="Swap old and new" disabled={busy} onClick={onSwap} />
          <Name label="New" name={next.name} />
          <Button tone="quiet" className="mr-1.5" disabled={busy} onClick={onClear}>
            Compare others
          </Button>
        </div>
        <div ref={panes} className="flex min-h-0 flex-1 divide-x divide-edge-strong/60">
          <Pane
            ref={left}
            side={old}
            which="old"
            layout={a}
            changes={list}
            picked={picked}
            onPick={go}
            onScroll={() => scrolled(0)}
            onLead={() => {
              lead.current = 0;
            }}
          />
          <Pane
            ref={right}
            side={next}
            which="new"
            layout={b}
            changes={list}
            picked={picked}
            onPick={go}
            onScroll={() => scrolled(1)}
            onLead={() => {
              lead.current = 1;
            }}
          />
        </div>
      </div>
      <section className="flex w-[340px] shrink-0 flex-col border-l border-edge" aria-label="Changes">
        <div className="flex h-10 shrink-0 items-center gap-1 border-b border-edge pr-1.5 pl-4">
          <h1 className="num flex-1 truncate font-semibold" role="status">
            {nothing ? "No changes" : n(words.length, "change")}
          </h1>
          {list.length > 0 && (
            <>
              <span className="num text-ink-2">
                {picked + 1} of {list.length}
              </span>
              <IconButton
                icon={ChevronUp}
                label="Previous change"
                keys="Shift+F7"
                size={28}
                disabled={picked < 1}
                onClick={() => go(picked - 1)}
              />
              <IconButton
                icon={ChevronDown}
                label="Next change"
                keys="F7"
                size={28}
                disabled={picked >= list.length - 1}
                onClick={() => go(picked + 1)}
              />
            </>
          )}
        </div>
        {nothing ? (
          <div className="flex-1 p-4">
            <h2 className="text-lg font-semibold">{unread ? "No change found in what could be read" : "The two versions say the same"}</h2>
            <p className="num mt-1.5 text-ink-2">
              {n(result.words[1], "word")} on {n(next.pages.length, "page")} were compared.
              {result.unlooked.length > 0 && " Pictures were not compared on pages where the text moved."}
              {unread > 0 && ` ${unreadable}`}
            </p>
          </div>
        ) : (
          <>
            {(key.length > 0 || smalls > 0) && (
              <div className="flex shrink-0 flex-col gap-2 border-b border-edge px-4 py-2.5">
                {key.length > 0 && key.length < words.length && (
                  <Segments<Show>
                    label="Which changes"
                    value={show}
                    onValue={(v) => {
                      setShow(v);
                      setAt(0);
                    }}
                    options={[
                      ["all", `All (${words.length})`],
                      ["key", `Numbers and limits (${key.length})`],
                    ]}
                  />
                )}
                {show === "all" && smalls > 0 && (
                  <label className="num flex items-center gap-2">
                    <input
                      type="checkbox"
                      className="size-4 accent-bind"
                      checked={small}
                      onChange={(e) => {
                        setSmall(e.target.checked);
                        setAt(0);
                      }}
                    />
                    Also show capitals and punctuation ({smalls})
                  </label>
                )}
              </div>
            )}
            <List list={list} marks={marks} picked={picked} onPick={go} />
            {(result.unlooked.length > 0 || read > 0 || unread > 0) && (
              <p className="num shrink-0 border-t border-edge px-4 py-2 text-sm text-ink-2">
                {read > 0 && `${n(read, "page")} read from pictures, so letters can be misread. `}
                {unread > 0 && `${unreadable} `}
                {result.unlooked.length > 0 &&
                  `Pictures were not compared on ${n(result.unlooked.length, "page")}, because the text there moved.`}
              </p>
            )}
          </>
        )}
        {current && (
          <div className="flex shrink-0 flex-col gap-2 border-t border-edge p-3">
            <div className="flex gap-2">
              <Button
                icon={Check}
                aria-pressed={mark?.verdict === "fine"}
                className={clsx("flex-1", mark?.verdict === "fine" && "border-bind bg-bind-soft")}
                onClick={() => decide("fine")}
              >
                Fine
              </Button>
              <Button
                icon={Flag}
                aria-pressed={mark?.verdict === "raise"}
                className={clsx("flex-1", mark?.verdict === "raise" && "border-brass bg-brass-soft")}
                onClick={() => decide("raise")}
              >
                Raise it
              </Button>
            </div>
            <textarea
              key={idOf(current)}
              aria-label="Note about this change"
              placeholder="Note about this change"
              rows={2}
              maxLength={2000}
              defaultValue={mark?.note ?? ""}
              onBlur={(e) => e.target.value !== (mark?.note ?? "") && say({ note: e.target.value })}
              className="resize-none rounded border border-edge-strong/70 bg-raised px-2 py-1.5 hover:border-edge-strong focus:border-bind focus:outline-1 focus:outline-bind"
            />
          </div>
        )}
        {!nothing && (
          <footer className="flex shrink-0 items-center gap-3 border-t border-edge p-3">
            <p className="num flex-1 text-sm text-ink-2">
              {count("raise")} to raise, {count("fine")} fine
            </p>
            <Button tone="main" disabled={busy} onClick={() => void report()}>
              Save list as PDF…
            </Button>
          </footer>
        )}
      </section>
    </main>
  );
}

const Name = ({ label, name }: { label: string; name: string }) => (
  <p className="flex min-w-0 flex-1 gap-2 px-4">
    <span className="text-ink-2">{label}</span>
    <span className="truncate font-medium" title={name}>
      {name}
    </span>
  </p>
);

const cut = (s: string, max: number) => (s.length > max ? `${s.slice(0, max).trimEnd()}…` : s);

/** A sentence with what went out struck through and what came in underlined. */
function Words({ c }: { c: Change }) {
  if (c.kind === "picture") return <span className="text-ink-2">Something here looks different.</span>;
  if (c.kind === "moved") return <span>{cut(c.after, 170)}</span>;
  const field = c.kind === "field";
  const edge = c.kind === "edge";
  return (
    <span>
      {field && c.lead && <span className="block text-ink-2">{c.lead}</span>}
      {!field && !edge && c.lead && <span className="text-ink-2">… {c.lead} </span>}
      {(c.before || field) && (
        <del className="decoration-cut decoration-[1.5px]">
          <span className="sr-only">before: </span>
          {cut(c.before, 150) || "empty"}
        </del>
      )}{" "}
      {(c.after || field) && (
        <ins className="font-semibold underline decoration-bind decoration-[1.5px] underline-offset-2">
          <span className="sr-only">after: </span>
          {cut(c.after, 150) || "empty"}
        </ins>
      )}
      {!field && !edge && c.tail && <span className="text-ink-2"> {c.tail} …</span>}
    </span>
  );
}

function List({ list, marks, picked, onPick }: { list: Change[]; marks: Marks; picked: number; onPick: (i: number) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({ count: list.length, getScrollElement: () => box.current, estimateSize: () => 92, overscan: 6 });
  useEffect(() => {
    if (picked >= 0) rows.scrollToIndex(picked, { align: "auto" });
  }, [picked, rows]);
  const page = (c: Change) => {
    const [p, q] = [c.at[0][0] + 1, c.at[1][0] + 1];
    if (c.kind === "added") return `Page ${q}`;
    if (c.kind === "removed") return `Old page ${p}`;
    return p === q ? `Page ${p}` : `Page ${p}, now ${q}`;
  };
  return (
    <div
      ref={box}
      role="listbox"
      aria-label="Changes"
      tabIndex={0}
      aria-activedescendant={picked >= 0 ? `change-${picked}` : undefined}
      className="min-h-0 flex-1 overflow-auto focus-visible:-outline-offset-2"
      onKeyDown={(e) => {
        const to = { ArrowDown: picked + 1, ArrowUp: picked - 1, Home: 0, End: list.length - 1 }[e.key];
        if (to === undefined) return;
        e.preventDefault();
        onPick(to);
      }}
    >
      <div className="relative" style={{ height: rows.getTotalSize() }}>
        {rows.getVirtualItems().map((r) => {
          const c = list[r.index];
          if (!c) return null;
          const m = marks[idOf(c)];
          return (
            // biome-ignore lint/a11y/useKeyWithClickEvents: the list handles the arrow keys
            <div
              key={r.key}
              ref={rows.measureElement}
              id={`change-${r.index}`}
              data-index={r.index}
              role="option"
              aria-selected={r.index === picked}
              tabIndex={-1}
              onClick={() => onPick(r.index)}
              style={{ transform: `translateY(${r.start}px)` }}
              className={clsx(
                "absolute inset-x-0 border-b border-edge px-4 py-2.5",
                r.index === picked ? "bg-bind-soft" : "hover:bg-hover",
              )}
            >
              <div className={clsx("num mb-0.5 flex items-center gap-2 text-sm", r.index === picked ? "text-ink" : "text-ink-2")}>
                <span className="font-semibold text-ink">{names[c.kind]}</span>
                {c.matters.length > 0 && (
                  <span className={clsx("font-medium", r.index !== picked && "text-brass")}>
                    {c.matters.map((x) => whys[x]).join(", ")}
                  </span>
                )}
                <span className="ml-auto shrink-0">{page(c)}</span>
                {m?.verdict === "fine" && <Check size={14} className="shrink-0 text-bind" aria-label="Fine" />}
                {m?.verdict === "raise" && <Flag size={14} className="shrink-0 text-brass" aria-label="To raise" />}
              </div>
              <Words c={c} />
              {c.unsure && <span className="mt-0.5 block text-sm text-ink-2">Read from a picture. Check it on the page.</span>}
              {m?.note && <span className="mt-0.5 block truncate text-sm text-ink-2">Note: {m.note}</span>}
            </div>
          );
        })}
      </div>
    </div>
  );
}
