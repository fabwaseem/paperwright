// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, CircleAlert, Printer as PrinterIcon } from "lucide-react";
import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { attempt, printDoc, setMode } from "@/app/actions";
import { activeDoc, app, openDialog, viewOf } from "@/app/store";
import { Button, Choice, IconButton, NumberField, Segments, TextField, Toggle } from "@/components/ui/controls";
import { Dialog } from "@/components/ui/overlays";
import { parsePages } from "@/lib/geometry";
import { type AppError, type DocState, ipc, type PrintCopy, type PrintSetup, pageUrl, toError } from "@/lib/ipc";
import { amount, pickPrinter, readHabits, suit, troubleOf } from "./setup";

const close = () => openDialog(null);

export function Print() {
  const [doc] = useState(activeDoc);
  const [copy, setCopy] = useState<PrintCopy | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    if (!doc) return;
    let gone = false;
    let mine: number | null = null;
    const drop = () => mine !== null && void ipc.printClose(mine).catch(() => {});
    ipc.printOpen(doc.key).then(
      (c) => {
        mine = c.key;
        if (gone) drop();
        else setCopy(c);
      },
      (e) => !gone && setError(toError(e)),
    );
    return () => {
      gone = true;
      drop();
    };
  }, [doc]);
  const printers = useQuery({ queryKey: ["printers"], queryFn: ipc.printers, staleTime: 0, gcTime: 0 });

  if (!doc) return null;
  if (error) {
    return (
      <Dialog
        title={error.code === "no_print" ? "Printing is not allowed" : "This document cannot be printed"}
        onClose={close}
        footer={
          <Button tone="main" onClick={close}>
            Close
          </Button>
        }
      >
        <p>{error.message}</p>
        <p className="mt-1 text-ink-2">{error.hint}</p>
      </Dialog>
    );
  }
  if (printers.error || printers.data?.length === 0) {
    const e = printers.error ? toError(printers.error) : null;
    return (
      <Dialog
        title={e ? "Printers could not be listed" : "No printer is set up"}
        onClose={close}
        footer={
          <>
            <Button onClick={() => void attempt(ipc.printerSettings())}>Open printer settings</Button>
            <Button tone="main" busy={printers.isFetching} onClick={() => void printers.refetch()}>
              Look again
            </Button>
          </>
        }
      >
        <p>{e?.message ?? "Windows does not know any printer on this computer."}</p>
        <p className="mt-1 text-ink-2">{e?.hint ?? "Add one in Windows Settings, then look again."}</p>
      </Dialog>
    );
  }
  return <Setup doc={doc} copy={copy} printers={printers.data ?? null} />;
}

function Notice({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="flex gap-2 rounded border border-brass/50 bg-brass-soft p-2.5">
      <CircleAlert size={16} className="mt-px shrink-0 text-brass" />
      <div className="min-w-0 flex-1">
        <p className="font-medium">{title}</p>
        {children}
      </div>
    </div>
  );
}

function Setup({
  doc,
  copy,
  printers,
}: {
  doc: DocState;
  copy: PrintCopy | null;
  printers: Awaited<ReturnType<typeof ipc.printers>> | null;
}) {
  const [view] = useState(() => viewOf(doc.key));
  const [habits] = useState(() => readHabits(app().settings.print));
  const [name, setName] = useState(habits.printer);
  const [which, setWhich] = useState<"all" | "this" | "some">(view.sheets.size ? "some" : "all");
  const [range, setRange] = useState(() =>
    [...view.sheets]
      .sort((a, b) => a - b)
      .map((p) => p + 1)
      .join(", "),
  );
  const [parity, setParity] = useState<PrintSetup["parity"]>("all");
  const [copies, setCopies] = useState(1);
  const [collate, setCollate] = useState(true);
  const [color, setColor] = useState(habits.color ?? true);
  const [sides, setSides] = useState<PrintSetup["sides"]>(habits.sides ?? "one");
  const [paper, setPaper] = useState<number | null>(habits.paper ?? null);
  const [turn, setTurn] = useState<PrintSetup["turn"]>(habits.turn ?? "auto");
  const [size, setSize] = useState<PrintSetup["scale"]["type"]>(habits.scale?.type ?? "fit");
  const [percent, setPercent] = useState(habits.scale?.type === "custom" ? habits.scale.percent : 100);
  const [anyway, setAnyway] = useState(false);
  const [at, setAt] = useState(0);

  const printer = pickPrinter(printers ?? [], name);
  const can = useQuery({
    queryKey: ["printer", printer?.name],
    queryFn: () => ipc.printerAbilities(printer?.name ?? ""),
    enabled: !!printer,
    staleTime: 0,
  });
  const total = doc.pages.length;
  const listed = useMemo(
    () => (which === "some" ? parsePages(range, total) : which === "this" ? [view.page] : []),
    [which, range, total, view],
  );
  const setup = useMemo<PrintSetup | null>(
    () =>
      printer && can.data && listed
        ? suit(
            {
              printer: printer.name,
              copies,
              collate,
              pages: listed,
              parity: which === "this" ? "all" : parity,
              color,
              sides,
              paper,
              turn,
              scale: size === "custom" ? { type: size, percent } : { type: size },
            },
            can.data,
          )
        : null,
    [printer, can.data, listed, copies, collate, which, parity, color, sides, paper, turn, size, percent],
  );
  const preview = useQuery({
    queryKey: ["print", copy?.key, setup, at],
    queryFn: () => ipc.printPreview(doc.key, setup as PrintSetup, at),
    enabled: !!setup && !!copy,
    placeholderData: keepPreviousData,
    gcTime: 0,
  });
  const p = setup ? preview.data : undefined;
  const pages = p?.pages ?? 0;
  const here = Math.min(at, Math.max(0, pages - 1));

  const trouble = troubleOf(printer);
  const marks = view.marks.length;
  const covered = marks + (copy?.foreignMarks ?? 0);
  const bad = can.error ?? preview.error;
  const ready = !!setup && !!copy && pages > 0 && !preview.isPlaceholderData && !bad && (!covered || anyway);

  return (
    <Dialog
      title="Print"
      text={<span className="block truncate">{doc.name}</span>}
      width={860}
      onClose={close}
      footer={
        <>
          <p className="num mr-auto self-center text-ink-2" role="status">
            {p && pages > 0 && amount(pages, copies, p.papers, !!printer?.toFile)}
          </p>
          <Button onClick={close}>Cancel</Button>
          <Button tone="main" icon={PrinterIcon} disabled={!ready} onClick={() => setup && void printDoc(doc, setup, !!printer?.toFile)}>
            {printer?.toFile ? "Print to a file…" : "Print"}
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-[minmax(0,1fr)_320px] gap-5">
        <div className="sticky top-0 self-start">
          <Preview copy={copy} p={p} grey={!setup?.color} failed={!!bad} />
          <div className="mt-2 flex items-center justify-center gap-2">
            <IconButton icon={ChevronLeft} label="Previous printed page" disabled={here === 0} onClick={() => setAt(here - 1)} />
            <span className="num min-w-28 text-center text-ink-2">{pages ? `${here + 1} of ${pages}` : "Nothing to print"}</span>
            <IconButton icon={ChevronRight} label="Next printed page" disabled={here >= pages - 1} onClick={() => setAt(here + 1)} />
          </div>
        </div>
        <div className="flex flex-col gap-3 pb-1">
          {covered > 0 && (
            <Notice title={`${covered} redaction ${covered === 1 ? "mark is" : "marks are"} not applied`}>
              <p className="mt-0.5">
                The words under {covered === 1 ? "it" : "them"} will be readable on paper. Marks do not hide anything yet.
              </p>
              <div className="mt-2">
                <Toggle label="Print the words anyway" value={anyway} onValue={setAnyway} />
              </div>
              {marks > 0 && (
                <Button
                  className="mt-2"
                  onClick={() => {
                    close();
                    setMode("redact");
                  }}
                >
                  Go back and redact
                </Button>
              )}
            </Notice>
          )}
          {printers ? (
            <Choice label="Printer" value={printer?.name ?? ""} options={printers.map((x) => [x.name, x.name])} onValue={setName} />
          ) : (
            <div className="skeleton h-12 rounded" />
          )}
          {trouble && (
            <Notice title={trouble[0]}>
              <p className="mt-0.5">{trouble[1]}</p>
            </Notice>
          )}
          {bad && (
            <Notice title={toError(bad).message}>
              <p className="mt-0.5">{toError(bad).hint}</p>
            </Notice>
          )}
          <div className="grid grid-cols-2 items-end gap-3">
            <NumberField label="Copies" value={copies} min={1} max={999} onValue={(n) => setCopies(Math.round(n))} />
            {copies > 1 && (
              <div className="pb-1">
                <Toggle label="Keep sets together" value={collate} onValue={setCollate} />
              </div>
            )}
          </div>
          <Segments
            label="Pages"
            value={which}
            onValue={(v) => {
              setWhich(v);
              setAt(0);
            }}
            options={[
              ["all", "All pages"],
              ["this", `Page ${view.page + 1}`],
              ["some", "Range"],
            ]}
          />
          {which === "some" && (
            <TextField
              label="Page range"
              placeholder="1-3, 5, 8-"
              autoFocus
              value={range}
              onValue={(v) => {
                setRange(v);
                setAt(0);
              }}
              error={range && !listed ? `Use numbers from 1 to ${total}, such as 1-3, 5.` : undefined}
            />
          )}
          {which !== "this" && (
            <Choice
              label="Odd or even"
              value={parity}
              onValue={(v) => {
                setParity(v);
                setAt(0);
              }}
              options={[
                ["all", "Odd and even pages"],
                ["odd", "Odd pages only"],
                ["even", "Even pages only"],
              ]}
            />
          )}
          <div className="grid grid-cols-2 gap-3">
            <Choice
              label="Paper"
              value={String(setup?.paper ?? "")}
              options={can.data?.papers.map((x) => [String(x.id), x.name]) ?? []}
              onValue={(v) => setPaper(Number(v))}
            />
            <Choice
              label="Orientation"
              value={turn}
              onValue={setTurn}
              options={[
                ["auto", "Follow each page"],
                ["portrait", "Upright"],
                ["landscape", "Sideways"],
              ]}
            />
            <Choice
              label="Size"
              value={size}
              onValue={setSize}
              options={[
                ["fit", "Fit to paper"],
                ["actual", "Actual size"],
                ["custom", "Custom scale"],
              ]}
            />
            {size === "custom" && <NumberField label="Scale" value={percent} min={1} max={1000} unit="%" onValue={setPercent} />}
          </div>
          {p?.place?.cut && <p className="text-brass">Part of this page falls outside the area this printer can reach.</p>}
          {can.data?.color ? (
            <Segments
              label="Colour"
              value={color ? "color" : "grey"}
              onValue={(v) => setColor(v === "color")}
              options={[
                ["color", "Colour"],
                ["grey", "Grey"],
              ]}
            />
          ) : (
            can.data && <p className="text-ink-2">This printer prints in grey only.</p>
          )}
          {can.data?.twoSided ? (
            <Choice
              label="Sides"
              value={sides}
              onValue={setSides}
              options={[
                ["one", "One side"],
                ["long", "Both sides, turn on the long edge"],
                ["short", "Both sides, turn on the short edge"],
              ]}
            />
          ) : (
            can.data && <p className="text-ink-2">This printer prints on one side only.</p>
          )}
          {copy?.coarse && <p className="text-ink-2">The author of this PDF only allows printing at low quality.</p>}
        </div>
      </div>
    </Dialog>
  );
}

type Seen = Awaited<ReturnType<typeof ipc.printPreview>>;

/** The paper as it will come out, with the edge the printer cannot reach. */
function Preview({ copy, p, grey, failed }: { copy: PrintCopy | null; p?: Seen; grey: boolean; failed: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<[number, number]>([0, 0]);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const o = new ResizeObserver(() => setRoom([el.clientWidth - 32, el.clientHeight - 32]));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  const s = p?.sheet;
  const k = s ? Math.min(room[0] / s.w, room[1] / s.h) : 0;
  return (
    <div
      ref={box}
      className="grid h-[clamp(200px,calc(100vh-290px),460px)] place-items-center overflow-hidden rounded border border-edge bg-bench"
    >
      {s && p.place && p.page !== null && copy && k > 0 ? (
        <div
          role="img"
          aria-label={`Preview of page ${p.page + 1} on paper`}
          data-preview={p.page}
          className="relative overflow-hidden bg-white shadow-sheet"
          style={{ width: s.w * k, height: s.h * k }}
        >
          <div className="absolute overflow-hidden" style={{ left: s.left * k, top: s.top * k, width: s.width * k, height: s.height * k }}>
            <img
              key={p.page}
              alt=""
              draggable={false}
              src={pageUrl(copy.key, 0, p.page, p.place.w * k * devicePixelRatio)}
              className="absolute max-w-none"
              style={{
                left: (p.place.x - s.left) * k,
                top: (p.place.y - s.top) * k,
                width: p.place.w * k,
                height: p.place.h * k,
                filter: grey ? "grayscale(1)" : undefined,
              }}
            />
          </div>
        </div>
      ) : (
        !failed && !p && <div className="skeleton h-4/5 w-1/2 rounded" />
      )}
    </div>
  );
}
