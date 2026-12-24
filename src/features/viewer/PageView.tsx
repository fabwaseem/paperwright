// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import clsx from "clsx";
import { Copy as CopyIcon, Highlighter, SquareDashedMousePointer, Strikethrough, Underline } from "lucide-react";
import { type FocusEvent, memo, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { attempt, changed, edit, setMarks, setMode } from "@/app/actions";
import { useAnnots, useFields, useLayer, useLines } from "@/app/query";
import { openDialog, setView, toast, useApp, useFind, type View } from "@/app/store";
import { css, IconButton } from "@/components/ui/controls";
import { Context, type Entry } from "@/components/ui/overlays";
import { SignatureArtView } from "@/features/sign/SignatureArtView";
import { rect as box, height, rectToView, width } from "@/lib/geometry";
import { type Annot, type DocState, type Field, ipc, type Layer, type Rect, type TextLine, toError } from "@/lib/ipc";
import { mod } from "@/lib/platform";
import { specOf } from "./reshape";
import { SheetImage } from "./SheetImage";
import { copySelection, fetchLayer, ordered, rectsOn } from "./selection";
import { type Draft, type Ghost, markText, type Writing } from "./usePen";

interface Props {
  doc: DocState;
  page: number;
  left: number;
  top: number;
  w: number;
  h: number;
  px: number;
  view: View;
  draft: Draft | null;
  ghost: Ghost | null;
  writing: Writing | null;
  onWritten: (text: string | null) => void;
}

const place = (r: Rect, px: number) => ({ left: r.x0 * px, top: r.y0 * px, width: width(r) * px, height: height(r) * px });

function Box({ at: r, ...p }: { at: Rect } & React.SVGProps<SVGRectElement>) {
  return <rect x={r.x0} y={r.y0} width={width(r)} height={height(r)} {...p} />;
}

function DraftShape({ d }: { d: Draft }) {
  const s = useApp((x) => x.styles[d.tool]);
  const r = box(d.a, d.b);
  const stroke = s ? css(s.color) : "#111";
  const common = {
    stroke,
    strokeWidth: s?.width ?? 1,
    fill: s?.fill ? css(s.fill) : "none",
    opacity: s?.opacity ?? 1,
    strokeLinecap: "round",
    strokeLinejoin: "round",
  } as const;
  if (d.tool === "area") return <Box at={r} className="redact-mark" />;
  if (d.tool === "text") return <Box at={r} fill="none" stroke="var(--onpage)" strokeDasharray="3 2" />;
  if (d.tool === "ink")
    return d.strokes.map((p, i) => (
      <path key={i} d={`M${p.map((q) => q.join(" ")).join("L")}${p.length === 1 ? "h.01" : ""}`} {...common} fill="none" />
    ));
  if (d.tool === "line" || d.tool === "arrow") return <path d={`M${d.a.join(" ")}L${d.b.join(" ")}`} {...common} />;
  if (d.tool === "ellipse")
    return <ellipse cx={(r.x0 + r.x1) / 2} cy={(r.y0 + r.y1) / 2} rx={width(r) / 2} ry={height(r) / 2} {...common} />;
  return <Box at={r} {...common} />;
}

function Hits({ doc, page, layer }: { doc: DocState; page: number; layer: Layer }) {
  const f = useFind(doc.key);
  const open = useApp((s) => s.leftOpen && s.leftTab === "find");
  if (!open || !f.hits.length) return null;
  return f.hits.map(
    (h, i) =>
      h.page === page &&
      h.rects.map((r, k) => (
        <Box
          key={`${i}-${k}`}
          at={rectToView(layer, r)}
          fill={i === f.at ? "#f28c18" : "#ffd84d"}
          fillOpacity={i === f.at ? 0.6 : 0.45}
          style={{ mixBlendMode: "multiply" }}
        />
      )),
  );
}

/** The comment's own text, beside the comment. */
function NoteCard({ doc, page, a, at, px, w }: { doc: DocState; page: number; a: Annot; at: Rect; px: number; w: number }) {
  const [text, setText] = useState(a.text);
  const latest = useRef(text);
  latest.current = text;
  const saved = useRef(a.text);
  const mine = !a.locked && doc.canAnnotate;
  const keep = () => {
    if (!mine || latest.current === saved.current) return;
    saved.current = latest.current;
    void edit(ipc.annotUpdate(doc.key, page, a.id, { ...specOf(a), text: latest.current }), true);
  };
  const leave = useRef(keep);
  leave.current = keep;
  useEffect(() => () => leave.current(), []);
  const right = at.x1 * px + 248 < w + 200;
  return (
    <div
      data-own
      style={{ left: right ? at.x1 * px + 10 : at.x0 * px - 250, top: at.y0 * px - 4, width: 240 }}
      className="absolute z-20 rounded-lg border border-edge bg-raised p-2 shadow-float"
    >
      <div className="mb-1 flex justify-between px-0.5 text-sm text-ink-2">
        <span className="truncate">{a.author || "Comment"}</span>
      </div>
      <textarea
        // biome-ignore lint/a11y/noAutofocus: a new note is there to be written in
        autoFocus={a.kind === "note" && !a.text}
        aria-label="Comment text"
        readOnly={!mine}
        value={text}
        rows={3}
        placeholder={mine ? "Write a comment" : "No text"}
        onChange={(e) => setText(e.target.value)}
        onBlur={keep}
        onKeyDown={(e) => {
          if (e.key === "Escape" || (e.key === "Enter" && mod(e))) {
            e.preventDefault();
            setView(doc.key, { picked: null });
          }
        }}
        className="selectable block w-full resize-y rounded border border-edge-strong/50 bg-chrome px-2 py-1 focus:border-onpage focus:outline-1 focus:outline-onpage"
      />
    </div>
  );
}

function Picked({
  doc,
  page,
  a,
  layer,
  px,
  w,
  mode,
  tool,
  ghost,
}: {
  doc: DocState;
  page: number;
  a: Annot;
  layer: Layer;
  px: number;
  w: number;
  mode: View["mode"];
  tool: View["tool"];
  ghost: boolean;
}) {
  const r = rectToView(layer, a.rect);
  const movable = !a.locked && !a.quads.length && doc.canAnnotate && (mode === "comment" || mode === "fill");
  const sizable = movable && a.kind !== "note";
  return (
    <>
      <div className="pointer-events-none absolute z-10 outline-[1.5px] outline-offset-2 outline-onpage" style={place(r, px)}>
        {sizable &&
          (["nw", "ne", "sw", "se"] as const).map((c) => (
            <span
              key={c}
              data-corner={c}
              style={{ cursor: c === "nw" || c === "se" ? "nwse-resize" : "nesw-resize" }}
              className={clsx(
                "pointer-events-auto absolute size-2.5 rounded-[2px] border-[1.5px] border-onpage bg-white",
                c.startsWith("n") ? "-top-2" : "-bottom-2",
                c.endsWith("w") ? "-left-2" : "-right-2",
              )}
            />
          ))}
      </div>
      {!ghost && (tool === "select" || a.kind === "note") && a.kind !== "text" && a.kind !== "stamp" && a.kind !== "signature" && (
        <NoteCard key={a.id} doc={doc} page={page} a={a} at={r} px={px} w={w} />
      )}
    </>
  );
}

function Writer({ w, px, onDone }: { w: Writing; px: number; onDone: (t: string | null) => void }) {
  const own = useApp((s) => s.styles.text);
  const s = w.annot ?? own;
  const [text, setText] = useState(w.annot?.text ?? "");
  const done = useRef(false);
  const end = (t: string | null) => {
    if (done.current) return;
    done.current = true;
    onDone(t);
  };
  const ref = useRef<HTMLTextAreaElement>(null);
  useLayoutEffect(() => ref.current?.focus({ preventScroll: true }), []);
  // biome-ignore lint/correctness/useExhaustiveDependencies: grows with the text
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.max(el.scrollHeight, height(w.rect) * px)}px`;
  }, [text, px]);
  return (
    <textarea
      ref={ref}
      data-own
      aria-label="Text box"
      value={text}
      onChange={(e) => setText(e.target.value)}
      onBlur={() => end(text)}
      onKeyDown={(e) => {
        if (e.key === "Escape") end(w.annot ? null : text);
        if (e.key === "Enter" && mod(e)) end(text);
      }}
      className="selectable absolute z-20 resize-none overflow-hidden bg-white/95 outline-[1.5px] outline-onpage"
      style={{
        ...place(w.rect, px),
        color: s ? css(s.color) : "#111",
        fontFamily: "Arial, Helvetica, sans-serif",
        fontSize: (s?.fontSize ?? 12) * px,
        lineHeight: 1.2,
        padding: 2 * px,
      }}
    />
  );
}

const input =
  "block size-full bg-[oklch(0.62_0.09_165/0.16)] px-[0.25em] text-transparent outline-none hover:bg-[oklch(0.62_0.09_165/0.26)] focus:bg-white focus:text-black focus:outline-2 focus:outline-solid focus:outline-onpage";

function FieldBox({ doc, f, r, on, px }: { doc: DocState; f: Field; r: Rect; on: string | null; px: number }) {
  const [text, setText] = useState(f.value);
  useEffect(() => setText(f.value), [f.value]);
  const off = f.readOnly || !doc.canFill;
  const keep = (value: string) => {
    if (value !== f.value) void edit(ipc.fieldSet(doc.key, f.id, value), true);
  };
  const label = `${f.label || f.name}${f.required ? " (required)" : ""}`;
  const size = Math.min(f.fontSize || Math.min(12, height(r) * 0.62), height(r) * 0.8) * px;
  const style = {
    fontSize: size,
    textAlign: (["left", "center", "right"] as const)[f.align] ?? "left",
    fontFamily: "Arial, sans-serif",
  } as const;
  let body: ReactNode;
  if (f.kind === "checkbox" || f.kind === "radio") {
    const set = f.value === on;
    body = (
      // biome-ignore lint/a11y/useAriaPropsSupportedByRole: the role is checkbox or radio
      <button
        type="button"
        role={f.kind}
        aria-checked={set}
        aria-label={f.kind === "radio" ? `${label}: ${on}` : label}
        disabled={off}
        onClick={() => keep(set && f.kind === "checkbox" ? "Off" : (on ?? "Yes"))}
        className="block size-full bg-[oklch(0.62_0.09_165/0.16)] outline-offset-2 hover:bg-[oklch(0.62_0.09_165/0.32)] focus-visible:outline-2 focus-visible:outline-onpage"
      />
    );
  } else if (f.kind === "combo" || f.kind === "list")
    body = (
      <select
        aria-label={label}
        disabled={off}
        value={f.value}
        onChange={(e) => keep(e.target.value)}
        className={clsx(input, "appearance-none [&>option]:text-black")}
        style={style}
      >
        {!f.options.some((o) => o[0] === f.value) && <option value={f.value}>{f.value || "Choose…"}</option>}
        {f.options.map(([v, l]) => (
          <option key={v} value={v}>
            {l}
          </option>
        ))}
      </select>
    );
  else if (f.kind === "text" || f.kind === "multiline") {
    const p = {
      "aria-label": label,
      "aria-required": f.required,
      disabled: off,
      value: text,
      maxLength: f.maxLen ?? undefined,
      spellCheck: false,
      // Escape puts the old value back first.
      onBlur: (e: FocusEvent<HTMLInputElement | HTMLTextAreaElement>) => keep(e.target.value),
      className: clsx("selectable", input, "resize-none"),
      style,
    };
    body =
      f.kind === "text" ? (
        <input
          type="text"
          {...p}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") keep(text);
            if (e.key === "Escape") {
              setText(f.value);
              e.currentTarget.value = f.value;
              e.currentTarget.blur();
            }
          }}
        />
      ) : (
        <textarea {...p} onChange={(e) => setText(e.target.value)} />
      );
  } else return null;
  return (
    <div data-own data-field={f.name} className="absolute z-10" style={place(r, px)}>
      {body}
    </div>
  );
}

function Fields({ doc, page, layer, px }: { doc: DocState; page: number; layer: Layer; px: number }) {
  const { data } = useFields(doc.key, doc.rev);
  return data?.fields.flatMap((f) =>
    f.widgets.map(
      (w, i) => w.page === page && <FieldBox key={`${f.id}-${i}`} doc={doc} f={f} r={rectToView(layer, w.rect)} on={w.on} px={px} />,
    ),
  );
}

function EditLines({ doc, page, layer, px }: { doc: DocState; page: number; layer: Layer; px: number }) {
  const { data, error } = useLines(doc.key, doc.rev, page, true);
  const [at, setAt] = useState<TextLine | null>(null);
  const [text, setText] = useState("");
  useEffect(() => {
    if (error) toast({ tone: "error", title: toError(error).message, body: toError(error).hint });
  }, [error]);
  const save = async (line: TextLine, next: string, standin: boolean) => {
    try {
      changed(await ipc.textReplace(doc.key, page, line.id, line.text, next, standin));
    } catch (e) {
      const x = toError(e);
      if (x.code === "font_missing") openDialog({ type: "standin", error: x, run: () => save(line, next, true) });
      else await attempt(Promise.reject(x));
    }
  };
  return data?.map((l) => {
    const r = rectToView(layer, l.rect);
    if (at?.id === l.id && at.text === l.text) {
      const done = (keep: boolean) => {
        setAt(null);
        if (keep && text !== l.text) void save(l, text, false);
      };
      return (
        <input
          key={l.id}
          data-own
          // biome-ignore lint/a11y/noAutofocus: opened by clicking this very line
          autoFocus
          aria-label="Edit text"
          spellCheck={false}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onBlur={() => done(true)}
          onKeyDown={(e) => {
            if (e.key === "Enter") done(true);
            if (e.key === "Escape") done(false);
          }}
          className="selectable absolute z-20 bg-white text-black outline-2 outline-onpage"
          style={{
            ...place(r, px),
            width: Math.max(width(r) * px + 40, 120),
            fontSize: l.size * px,
            fontFamily: `"${l.font
              .replace(/^[A-Z]{6}\+/, "")
              .replace(/-.*/, "")
              .replace(/([a-z])([A-Z])/g, "$1 $2")
              .replace(/["\\]/g, "")}", ${
              /times|serif|roman|georgia/i.test(l.font)
                ? "Times New Roman, serif"
                : /cour|mono/i.test(l.font)
                  ? "Courier New, monospace"
                  : "Arial, sans-serif"
            }`,
            fontWeight: /bold/i.test(l.font) ? 700 : 400,
          }}
        />
      );
    }
    return (
      <button
        key={l.id}
        type="button"
        data-own
        aria-label={l.editable ? `Edit: ${l.text}` : `Cannot edit: ${l.text}`}
        title={l.reason ?? undefined}
        onClick={() => {
          if (!l.editable)
            toast({ tone: "info", title: l.reason ?? "This text cannot be edited.", body: "You can cover it and add a text box instead." });
          else if (doc.canModify) {
            setText(l.text);
            setAt(l);
          }
        }}
        className={clsx(
          "absolute z-10 outline-1 outline-offset-1",
          l.editable
            ? "cursor-text outline-[oklch(0.5_0.08_165/0.35)] hover:bg-[oklch(0.62_0.09_165/0.16)] hover:outline-onpage"
            : "cursor-not-allowed outline-transparent hover:outline-dashed hover:outline-neutral-500",
        )}
        style={place(r, px)}
      />
    );
  });
}

function SelectionBar({ doc, at, px, w }: { doc: DocState; at: Rect; px: number; w: number }) {
  const sel = useApp((s) => s.views[doc.key]?.sel);
  const mark = async (k: "highlight" | "underline" | "strike") => {
    if (!sel) return;
    setView(doc.key, { sel: null });
    await markText(k, sel);
  };
  const x = Math.max(4, Math.min(w - 180, ((at.x0 + at.x1) / 2) * px - 85));
  return (
    <div
      data-own
      role="toolbar"
      aria-label="Selected text"
      className="absolute z-20 flex rounded-lg border border-edge bg-raised p-0.5 shadow-float"
      style={{ left: x, top: at.y0 * px > 44 ? at.y0 * px - 42 : at.y1 * px + 8 }}
    >
      <IconButton icon={CopyIcon} label="Copy" keys="Ctrl+C" side="top" onClick={() => void copySelection()} />
      <IconButton icon={Highlighter} label="Highlight" side="top" disabled={!doc.canAnnotate} onClick={() => void mark("highlight")} />
      <IconButton icon={Underline} label="Underline" side="top" disabled={!doc.canAnnotate} onClick={() => void mark("underline")} />
      <IconButton icon={Strikethrough} label="Strike out" side="top" disabled={!doc.canAnnotate} onClick={() => void mark("strike")} />
      <IconButton
        icon={SquareDashedMousePointer}
        label="Mark for redaction"
        side="top"
        disabled={!doc.canModify}
        onClick={() => {
          if (sel) void markForRedaction(doc, sel);
        }}
      />
    </div>
  );
}
async function markForRedaction(doc: DocState, sel: NonNullable<View["sel"]>) {
  const { from, to } = ordered(sel);
  const out = [];
  for (let p = from.page; p <= to.page; p++) out.push(...rectsOn(sel, p, await fetchLayer(doc, p)).map((rect) => ({ page: p, rect })));
  setMode("redact");
  const v = useApp.getState().views[doc.key];
  setMarks(doc.key, [...(v?.marks ?? []), ...out]);
}

export const PageView = memo(function PageView({ doc, page, left, top, w, h, px, view, draft, ghost, writing, onWritten }: Props) {
  const { data: layer } = useLayer(doc.key, doc.rev, page);
  const { data: annots } = useAnnots(doc.key, doc.rev, page);
  const signing = useApp((s) => s.signing);
  const stamp = useApp((s) => s.stamp);
  const stampStyle = useApp((s) => s.styles.stamp);
  const [vw, vh] = [w / px, h / px];
  const sel = layer && view.sel ? rectsOn(view.sel, page, layer).map((r) => rectToView(layer, r)) : [];
  const { sel: s } = view;
  const last = s && (s.from.page < s.to.page || (s.from.page === s.to.page && s.from.i <= s.to.i) ? s.to.page : s.from.page);
  const picked = view.picked?.page === page ? annots?.find((a) => a.id === view.picked?.id) : undefined;
  const menu = (): Entry[] => [
    { label: "Copy", keys: "Ctrl+C", off: !view.sel, run: () => void copySelection() },
    {
      label: "Highlight",
      off: !view.sel || !doc.canAnnotate,
      run: () => view.sel && void markText("highlight", view.sel).then(() => setView(doc.key, { sel: null })),
    },
    "-",
    { label: "Comment", keys: "Alt+2", run: () => setMode("comment") },
    { label: "Redact", keys: "Alt+5", run: () => setMode("redact") },
    { label: "Organise pages", keys: "Alt+6", run: () => setMode("organise") },
  ];
  return (
    <Context items={menu}>
      <section
        aria-label={`Page ${page + 1}`}
        data-page={page}
        className="absolute bg-white shadow-sheet"
        style={{ left, top, width: w, height: h }}
      >
        <SheetImage doc={doc.key} rev={doc.rev} page={page} width={w} />
        {layer && <p className="sr-only">{layer.text.text.join("")}</p>}
        <svg className="pointer-events-none absolute inset-0 size-full overflow-visible" viewBox={`0 0 ${vw} ${vh}`} aria-hidden="true">
          {layer && <Hits doc={doc} page={page} layer={layer} />}
          {sel.map((r, i) => (
            <Box key={i} at={r} fill={view.tool === "words" ? "#111" : "oklch(0.6 0.11 165)"} fillOpacity="0.35" />
          ))}
          {draft && <DraftShape d={draft} />}
          {ghost && view.tool === "select" && (
            <Box
              at={ghost.rect}
              fill="var(--onpage)"
              fillOpacity="0.1"
              stroke="var(--onpage)"
              strokeWidth={1.5 / px}
              strokeDasharray={`${4 / px} ${3 / px}`}
            />
          )}
        </svg>
        {ghost && view.tool === "sign" && signing && (
          <div className="pointer-events-none absolute z-20 opacity-80" style={place(ghost.rect, px)}>
            <SignatureArtView art={signing.art} color={signing.color} />
          </div>
        )}
        {ghost && view.tool === "stamp" && stampStyle && (
          <div
            className="pointer-events-none absolute z-20 grid place-items-center font-bold whitespace-nowrap opacity-80"
            style={{
              ...place(ghost.rect, px),
              color: css(stampStyle.color),
              border: `${2 * px}px solid`,
              fontSize: height(ghost.rect) * 0.52 * px,
            }}
          >
            {stamp}
          </div>
        )}
        {layer && view.mode === "redact" && <Marks doc={doc} page={page} layer={layer} px={px} view={view} />}
        {layer && (view.mode === "read" || view.mode === "fill") && view.tool !== "sign" && (
          <Fields doc={doc} page={page} layer={layer} px={px} />
        )}
        {layer && view.mode === "edit" && <EditLines doc={doc} page={page} layer={layer} px={px} />}
        {layer && picked && !writing && (
          <Picked doc={doc} page={page} a={picked} layer={layer} px={px} w={w} mode={view.mode} tool={view.tool} ghost={!!ghost} />
        )}
        {writing && <Writer w={writing} px={px} onDone={onWritten} />}
        {sel.length > 0 && last === page && view.tool === "select" && sel.at(-1) && (
          <SelectionBar doc={doc} at={sel.at(-1) as Rect} px={px} w={w} />
        )}
      </section>
    </Context>
  );
});

function Marks({ doc, page, layer, px, view }: { doc: DocState; page: number; layer: Layer; px: number; view: View }) {
  return view.marks.map((m, i) => {
    if (m.page !== page) return null;
    const r = rectToView(layer, m.rect);
    return (
      <div key={i} className="group absolute z-10" style={place(r, px)}>
        <svg className="absolute inset-0 size-full" aria-hidden="true">
          <rect width="100%" height="100%" className="redact-mark" />
        </svg>
        <button
          type="button"
          data-own
          aria-label="Remove this mark"
          title="Remove this mark"
          onClick={() =>
            setMarks(
              doc.key,
              view.marks.filter((_, k) => k !== i),
            )
          }
          className="absolute -top-2.5 -right-2.5 grid size-5 place-items-center rounded-full bg-ink text-chrome opacity-0 shadow-sheet transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
        >
          <svg width="8" height="8" aria-hidden="true">
            <path d="M0 0l8 8M8 0L0 8" stroke="currentColor" strokeWidth="1.5" />
          </svg>
        </button>
      </div>
    );
  });
}
