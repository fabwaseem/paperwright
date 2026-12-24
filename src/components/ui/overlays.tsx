// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { ContextMenu } from "@base-ui/react/context-menu";
import { Dialog as D } from "@base-ui/react/dialog";
import { Menu as M } from "@base-ui/react/menu";
import clsx from "clsx";
import { CircleAlert, CircleCheck, Info, X } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { type ReactElement, type ReactNode, useRef } from "react";
import { stopJob } from "@/app/actions";
import { dismiss, useApp } from "@/app/store";
import { keysShown } from "@/lib/platform";
import { Button } from "./controls";

export function Dialog({
  title,
  text,
  width = 440,
  onClose,
  children,
  footer,
  bare,
}: {
  title: string;
  text?: ReactNode;
  width?: number;
  onClose: () => void;
  children?: ReactNode;
  footer?: ReactNode;
  bare?: boolean;
}) {
  const popup = useRef<HTMLDivElement>(null);
  return (
    <D.Root open onOpenChange={(o) => !o && onClose()}>
      <D.Portal>
        <D.Backdrop className="fixed inset-0 z-40 bg-black/35 transition-opacity duration-150 data-ending-style:opacity-0 data-starting-style:opacity-0" />
        <D.Popup
          ref={popup}
          // Start on a field that asked for it, else on the main button, else nowhere loud.
          initialFocus={() => {
            const el = popup.current;
            if (el?.contains(document.activeElement)) return false;
            return el?.querySelector<HTMLElement>("[data-main]:not(:disabled)") ?? el ?? true;
          }}
          style={{ width }}
          className={clsx(
            "pop fixed left-1/2 z-40 flex max-h-[calc(100vh-64px)] max-w-[calc(100vw-32px)] -translate-x-1/2 flex-col rounded-lg border border-edge bg-raised shadow-float outline-none",
            bare ? "top-20" : "top-1/2 -translate-y-1/2",
          )}
        >
          {bare ? (
            <D.Title className="sr-only">{title}</D.Title>
          ) : (
            <header className="flex items-start gap-4 px-5 pt-4 pb-2">
              <div className="min-w-0 flex-1">
                <D.Title className="text-lg font-semibold">{title}</D.Title>
                {text && <D.Description className="mt-1 text-ink-2">{text}</D.Description>}
              </div>
              <D.Close
                aria-label="Close"
                className="-mt-0.5 -mr-2 grid size-7 shrink-0 place-items-center rounded hover:bg-hover active:bg-press"
              >
                <X size={16} />
              </D.Close>
            </header>
          )}
          {children && <div className={clsx("min-h-0 flex-1 overflow-auto", !bare && "px-5 py-2")}>{children}</div>}
          {footer && <footer className="flex justify-end gap-2 px-5 pt-3 pb-4">{footer}</footer>}
        </D.Popup>
      </D.Portal>
    </D.Root>
  );
}

export type Entry = { label: string; keys?: string; run: () => void; off?: boolean; danger?: boolean } | "-";
const list = "pop z-50 min-w-52 rounded-lg border border-edge bg-raised p-1 shadow-float outline-none";
const row =
  "flex h-7 items-center justify-between gap-8 rounded px-2.5 outline-none data-highlighted:bg-bind data-highlighted:text-on-bind data-disabled:opacity-40";

function entries(items: Entry[]) {
  return items.map((e, i) =>
    e === "-" ? (
      <M.Separator key={i} className="mx-1 my-1 h-px bg-edge" />
    ) : (
      <M.Item key={`${i} ${e.label}`} disabled={e.off} onClick={e.run} className={clsx(row, e.danger && "text-cut")}>
        <span className="max-w-96 truncate">{e.label}</span>
        {e.keys && <span className="num text-sm opacity-70">{keysShown(e.keys)}</span>}
      </M.Item>
    ),
  );
}

export function Menu({ items, children, align = "start" }: { items: Entry[]; children: ReactElement; align?: "start" | "end" }) {
  return (
    <M.Root>
      <M.Trigger render={children as ReactElement<Record<string, unknown>>} />
      <M.Portal>
        <M.Positioner sideOffset={4} align={align} className="z-50 outline-none">
          <M.Popup className={list}>{entries(items)}</M.Popup>
        </M.Positioner>
      </M.Portal>
    </M.Root>
  );
}

export function Context({ items, children, className }: { items: () => Entry[]; children: ReactNode; className?: string }) {
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger className={className}>{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50 outline-none">
          <Lazy items={items} />
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}
// Built only when the menu opens, so entries reflect what was clicked.
const Lazy = ({ items }: { items: () => Entry[] }) => <ContextMenu.Popup className={list}>{entries(items())}</ContextMenu.Popup>;

const icons = { ok: CircleCheck, error: CircleAlert, info: Info };

export function Notices() {
  const toasts = useApp((s) => s.toasts);
  const job = useApp((s) => s.job);
  const p = job?.progress;
  const part = p?.total ? p.done / p.total : null;
  return (
    <div className="pointer-events-none fixed bottom-4 left-1/2 z-50 flex w-96 -translate-x-1/2 flex-col gap-2">
      <AnimatePresence>
        {toasts.map((t) => {
          const Icon = icons[t.tone];
          return (
            <motion.div
              key={t.id}
              role={t.tone === "error" ? "alert" : "status"}
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              transition={{ duration: 0.16 }}
              className="pointer-events-auto flex gap-2.5 rounded-lg border border-edge bg-raised p-3 shadow-float"
            >
              <Icon size={17} className={clsx("mt-px shrink-0", t.tone === "error" ? "text-cut" : "text-bind")} />
              <div className="selectable min-w-0 flex-1 break-words">
                <p className="font-medium">{t.title}</p>
                {t.body && <p className="mt-0.5 text-ink-2">{t.body}</p>}
              </div>
              {t.action && (
                <Button
                  tone="quiet"
                  className="-my-1 text-bind"
                  onClick={() => {
                    t.action?.run();
                    dismiss(t.id);
                  }}
                >
                  {t.action.label}
                </Button>
              )}
              <button
                type="button"
                aria-label="Dismiss"
                onClick={() => dismiss(t.id)}
                className="-my-0.5 grid size-6 shrink-0 place-items-center rounded hover:bg-hover"
              >
                <X size={14} />
              </button>
            </motion.div>
          );
        })}
      </AnimatePresence>
      {job && (
        <div role="status" className="pointer-events-auto rounded-lg border border-edge bg-raised p-3 shadow-float">
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <p className="font-medium">{job.title}</p>
              <p className="num truncate text-sm text-ink-2">
                {job.stopping
                  ? "Stopping…"
                  : p
                    ? [p.total > 1 && `${p.done} of ${p.total}`, p.note].filter(Boolean).join(" · ") || "Working…"
                    : "Working…"}
              </p>
            </div>
            <Button onClick={stopJob} disabled={job.stopping}>
              Stop
            </Button>
          </div>
          <div className="mt-2.5 h-1 overflow-hidden rounded bg-press">
            <div
              className={clsx("h-full rounded bg-bind", part === null ? "skeleton w-full" : "transition-[width] duration-200")}
              style={part === null ? undefined : { width: `${part * 100}%` }}
            />
          </div>
        </div>
      )}
    </div>
  );
}
