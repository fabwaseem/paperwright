// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { ArrowRight, Search, X } from "lucide-react";
import { useState } from "react";
import { attempt, checkFile, openDialogFiles, openPath, openSample } from "@/app/actions";
import { openDialog, set, useApp } from "@/app/store";
import { Button, fieldClass, Kbd } from "@/components/ui/controls";
import { Context } from "@/components/ui/overlays";
import { folderOf, when } from "@/lib/format";
import { ipc } from "@/lib/ipc";
import { keysShown } from "@/lib/platform";

/** The moments a PDF can go wrong, in the order they come up. */
const moments = [
  {
    when: "Before you sign",
    title: "Compare two versions",
    text: "Every word, amount and picture that changed.",
    run: () => set({ active: "compare" }),
  },
  {
    when: "Before you send",
    title: "Check what a PDF hides",
    text: "Covered text, old versions, photo locations.",
    run: () => void checkFile(),
  },
  {
    when: "Before you hand over",
    title: "Redact many files",
    text: "One list of names, every file at once.",
    run: () => set({ active: "many" }),
  },
] as const;
const others = [
  ["Merge PDFs", () => openDialog({ type: "combine", kind: "merge", paths: [] })],
  ["PDF from pictures", () => openDialog({ type: "combine", kind: "pictures", paths: [] })],
  ["Batch for a folder", () => set({ active: "batch" })],
] as const;

export function Home() {
  const recents = useApp((s) => s.recents);
  const left = useApp((s) => s.left);
  const [q, setQ] = useState("");
  const shown = recents.filter((r) => r.path.toLowerCase().includes(q.toLowerCase()));
  const first = !recents.length;
  return (
    <main className="h-full overflow-auto bg-bench">
      <div className="mx-auto flex max-w-[880px] flex-col gap-7 px-8 pt-12 pb-10">
        <section className="flex items-center gap-8">
          <Sheets />
          <div>
            <h1 className="text-xl font-semibold">{first ? "Open a PDF to get started" : "What do you want to work on?"}</h1>
            <p className="mt-1.5 max-w-[52ch] text-ink-2">
              Drop files anywhere in this window. Everything happens on this computer, and nothing is uploaded.
            </p>
            <div className="mt-4 flex items-center gap-2">
              <Button tone="main" className="h-8 px-4" onClick={() => void openDialogFiles()}>
                Open PDF
              </Button>
              <Button className="h-8" onClick={() => void openSample()}>
                Try the sample lease
              </Button>
              <span className="ml-2 text-sm text-ink-2">
                <Kbd>{keysShown("Ctrl+K")}</Kbd> finds every command
              </span>
            </div>
          </div>
        </section>

        {left.length > 0 && (
          <div className="flex items-center gap-4 rounded-lg bg-brass-soft px-4 py-2.5">
            <p className="flex-1">
              {left.length === 1 ? `Unsaved work on “${left[0]?.name}” was kept.` : `Unsaved work on ${left.length} files was kept.`}
            </p>
            <Button onClick={() => openDialog({ type: "rescued" })}>Look at it</Button>
          </div>
        )}

        <section aria-label="Start with">
          <ul className="border-y border-edge-strong/40">
            {moments.map((m) => (
              <li key={m.title} className="border-t border-edge-strong/40 first:border-t-0">
                <button
                  type="button"
                  onClick={m.run}
                  className="group grid w-full grid-cols-[148px_200px_1fr_auto] items-baseline gap-4 px-4 py-3 text-left transition-colors hover:bg-chrome active:bg-raised"
                >
                  <span className="text-ink-2">{m.when}</span>
                  <span className="text-lg font-semibold">{m.title}</span>
                  <span className="text-ink-2">{m.text}</span>
                  <ArrowRight
                    size={16}
                    className="self-center text-ink-2 transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-ink"
                  />
                </button>
              </li>
            ))}
          </ul>
          <p className="mt-2.5 flex items-center gap-1 px-2 text-ink-2">
            <span className="px-2">Also</span>
            {others.map(([label, run]) => (
              <Button key={label} tone="quiet" className="px-2 text-ink" onClick={run}>
                {label}
              </Button>
            ))}
          </p>
        </section>

        {!first && (
          <section>
            <div className="mb-2 flex h-7 items-center justify-between">
              <h2 className="font-semibold">Recent files</h2>
              <div className="flex items-center gap-1">
                {recents.length > 6 && (
                  <div className="relative w-52">
                    <Search size={14} className="absolute top-1.5 left-2 text-ink-2" />
                    <input
                      aria-label="Filter recent files"
                      placeholder="Filter"
                      value={q}
                      onChange={(e) => setQ(e.target.value)}
                      className={`${fieldClass} pl-7`}
                    />
                  </div>
                )}
                <Button tone="quiet" onClick={() => void attempt(ipc.forgetRecent(null)).then((r) => r && set({ recents: r }))}>
                  Clear list
                </Button>
              </div>
            </div>
            <ul className="overflow-hidden rounded-lg bg-chrome">
              {shown.map((r) => (
                <li key={r.path} className="group relative border-t border-edge first:border-t-0">
                  <Context
                    items={() => [
                      { label: "Open", off: r.missing, run: () => void openPath(r.path) },
                      { label: "Show in folder", off: r.missing, run: () => void attempt(ipc.showInFolder(r.path)) },
                      "-",
                      {
                        label: "Remove from this list",
                        run: () => void attempt(ipc.forgetRecent(r.path)).then((x) => x && set({ recents: x })),
                      },
                    ]}
                  >
                    <button
                      type="button"
                      disabled={r.missing}
                      onClick={() => void openPath(r.path)}
                      className="flex h-11 w-full items-center gap-4 pr-11 pl-4 text-left transition-colors hover:bg-hover disabled:opacity-60 disabled:hover:bg-transparent"
                    >
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium" title={r.name}>
                          {r.name}
                        </span>
                        <span className="block truncate text-sm text-ink-2" title={r.path}>
                          {r.missing ? "Moved or deleted" : folderOf(r.path)}
                        </span>
                      </span>
                      <span className="num w-32 text-right text-ink-2">
                        {r.page > 0 ? `Page ${r.page + 1} of ${r.pages}` : `${r.pages} ${r.pages === 1 ? "page" : "pages"}`}
                      </span>
                      <span className="num w-32 text-right text-ink-2">{when(r.opened)}</span>
                    </button>
                  </Context>
                  <button
                    type="button"
                    aria-label={`Remove ${r.name} from this list`}
                    onClick={() => void attempt(ipc.forgetRecent(r.path)).then((x) => x && set({ recents: x }))}
                    className="absolute top-2.5 right-3 grid size-6 place-items-center rounded opacity-0 group-hover:opacity-100 hover:bg-press focus-visible:opacity-100"
                  >
                    <X size={14} />
                  </button>
                </li>
              ))}
            </ul>
            {!shown.length && <p className="py-6 text-center text-ink-2">No recent file matches “{q}”.</p>}
          </section>
        )}
      </div>
    </main>
  );
}

/** Three loose sheets with a stitched fold, drawn for this page. */
function Sheets() {
  return (
    <svg
      width="132"
      height="132"
      viewBox="0 0 132 132"
      className="shrink-0"
      aria-hidden="true"
      style={{ filter: "drop-shadow(0 3px 5px oklch(0.2 0.02 170 / 0.28))" }}
    >
      <rect x="34" y="16" width="70" height="98" fill="#e9edeb" transform="rotate(8 69 65)" />
      <rect x="32" y="16" width="70" height="98" fill="#f4f6f5" transform="rotate(3 67 65)" />
      <g transform="rotate(-2 65 65)">
        <rect x="30" y="16" width="70" height="98" fill="#fff" />
        <path d="M30 16h9v98h-9z" fill="var(--bind)" opacity="0.9" />
        <path d="M34.500 26v9m0 8v9m0 8v9m0 8v9m0 8v9" stroke="#fff" strokeWidth="1.300" strokeLinecap="round" />
        <path d="M48 32h40M48 40h34M48 48h40M48 56h22M48 72h40M48 80h36" stroke="#c4ccc8" strokeWidth="3" />
        <path d="M48 62h26v5H48z" fill="#141816" />
        <path d="M62 100c5-9 9-9 7-2s4 2 7-3 3 5 10 1" fill="none" stroke="#1f3f8c" strokeWidth="1.800" strokeLinecap="round" />
      </g>
    </svg>
  );
}
