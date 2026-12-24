// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { useVirtualizer } from "@tanstack/react-virtual";
import { X } from "lucide-react";
import { useRef, useState } from "react";
import { goTo, redact, redactMany, runJob, setMarks } from "@/app/actions";
import { app, toast, useView } from "@/app/store";
import { Button, fieldClass } from "@/components/ui/controls";
import { type DocState, type Hit, ipc, type Personal, type Query } from "@/lib/ipc";
import { Part } from "./RightPanel";

export const kinds: [Personal, string][] = [
  ["email", "Email addresses"],
  ["phone", "Phone numbers"],
  ["card", "Card numbers"],
  ["iban", "Bank accounts (IBAN)"],
  ["nationalId", "National ID numbers"],
  ["date", "Dates"],
];

export function RedactPanel({ doc }: { doc: DocState }) {
  const { marks } = useView(doc.key);
  const [text, setText] = useState("");
  const [on, setOn] = useState<Personal[]>(["email", "phone", "card", "iban", "nationalId"]);
  const box = useRef<HTMLDivElement>(null);
  const order = marks.map((m, i) => ({ m, i })).sort((a, b) => a.m.page - b.m.page || b.m.rect.y1 - a.m.rect.y1);
  const list = useVirtualizer({ count: order.length, getScrollElement: () => box.current, estimateSize: () => 28, overscan: 8 });
  const mark = async (query: Query, what: string) => {
    const hits: Hit[] = [];
    const n = await runJob("Looking for text to mark", (job, tick) =>
      ipc.find(doc.key, job, query, (m) => {
        hits.push(...m.hits);
        tick(m.progress);
      }),
    );
    if (n === undefined) return;
    const near = (a: number, b: number) => Math.abs(a - b) < 0.5;
    const fresh = hits
      .flatMap((h) => h.rects.map((rect) => ({ page: h.page, rect })))
      .filter(
        (r) =>
          !marks.some((m) => m.page === r.page && near(m.rect.x0, r.rect.x0) && near(m.rect.y0, r.rect.y0) && near(m.rect.x1, r.rect.x1)),
      );
    if (fresh.length) setMarks(doc.key, [...marks, ...fresh]);
    const pages = new Set(hits.map((h) => h.page)).size;
    toast(
      hits.length
        ? {
            tone: "ok",
            title: `Marked ${hits.length} ${hits.length === 1 ? "match" : "matches"} on ${pages} ${pages === 1 ? "page" : "pages"}`,
            body: "Check them before saving.",
          }
        : {
            tone: "info",
            title: `No ${what} found`,
            body: `Text inside pictures and scans is not searched. ${app().able.ocr ? "Recognise text first, or mark" : "Mark"} those areas by hand.`,
          },
    );
  };
  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col overflow-auto">
        <Part title="Find and mark">
          <form
            className="flex gap-1.5"
            onSubmit={(e) => {
              e.preventDefault();
              if (text.trim()) void mark({ for: "text", text, case: false, whole: false }, `“${text}”`);
            }}
          >
            <input
              aria-label="Word or name to mark"
              placeholder="Word or name"
              spellCheck={false}
              value={text}
              onChange={(e) => setText(e.target.value)}
              className={fieldClass}
            />
            <Button type="submit" disabled={!text.trim()}>
              Mark all
            </Button>
          </form>
          <fieldset className="mt-1 flex flex-col gap-1.5">
            <legend className="mb-1.5 text-sm text-ink-2">Personal details</legend>
            {kinds.map(([k, l]) => (
              <label key={k} className="flex items-center gap-2">
                <input
                  type="checkbox"
                  className="size-4 accent-bind"
                  checked={on.includes(k)}
                  onChange={(e) => setOn(e.target.checked ? [...on, k] : on.filter((x) => x !== k))}
                />
                {l}
              </label>
            ))}
          </fieldset>
          <Button disabled={!on.length} onClick={() => void mark({ for: "personal", kinds: on }, "personal details")}>
            Mark personal details
          </Button>
          <p className="text-sm text-ink-2">
            This finds common patterns and can miss some. Always read the document yourself. To search scans and photos too, or several
            files,{" "}
            <button type="button" className="underline underline-offset-2" onClick={() => redactMany(doc.path)}>
              use Redact many files
            </button>
            .
          </p>
        </Part>
        <section className="flex min-h-40 flex-1 flex-col">
          <div className="num flex h-9 shrink-0 items-center justify-between px-3">
            <h2 className="font-semibold">{marks.length ? `${marks.length} ${marks.length === 1 ? "mark" : "marks"}` : "Marks"}</h2>
            {marks.length > 0 && (
              <Button tone="quiet" className="-mr-2" onClick={() => setMarks(doc.key, [])}>
                Clear all
              </Button>
            )}
          </div>
          {marks.length ? (
            <div ref={box} className="min-h-0 flex-1 overflow-auto px-1.5">
              <ul className="relative" style={{ height: list.getTotalSize() }}>
                {list.getVirtualItems().map((r) => {
                  const row = order[r.index];
                  if (!row) return null;
                  const { m, i } = row;
                  return (
                    <li
                      key={r.key}
                      className="absolute inset-x-0 flex h-7 items-center rounded hover:bg-hover"
                      style={{ transform: `translateY(${r.start}px)` }}
                    >
                      <button
                        type="button"
                        className="num flex h-full flex-1 items-center gap-2 pl-1.5 text-left"
                        onClick={() => goTo(m.page, m.rect)}
                      >
                        <span
                          className="h-3 rounded-[1px] border border-edge-strong bg-black"
                          style={{ width: Math.max(8, Math.min(64, (m.rect.x1 - m.rect.x0) / 4)) }}
                        />
                        Page {m.page + 1}
                      </button>
                      <button
                        type="button"
                        aria-label={`Remove mark on page ${m.page + 1}`}
                        className="mr-1 grid size-5 place-items-center rounded hover:bg-press"
                        onClick={() =>
                          setMarks(
                            doc.key,
                            marks.filter((_, k) => k !== i),
                          )
                        }
                      >
                        <X size={13} />
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          ) : (
            <p className="px-3 text-ink-2">Drag over the parts to remove, or let Paperwright find them.</p>
          )}
        </section>
      </div>
      <footer className="flex shrink-0 flex-col gap-2 border-t border-edge p-3">
        <Button tone="main" className="h-8" disabled={!marks.length || !doc.canModify} onClick={() => void redact()}>
          Save redacted copy…
        </Button>
        <p className="text-sm text-ink-2">
          {doc.canModify
            ? `Text and pixels under each mark are deleted, along with hidden details about the file. ${doc.path ? "Your original stays as it is." : ""}`
            : "The author of this PDF does not allow changes to its content."}
        </p>
      </footer>
    </>
  );
}
