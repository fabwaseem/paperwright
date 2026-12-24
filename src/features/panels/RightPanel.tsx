// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { ReactNode } from "react";
import { useView } from "@/app/store";
import type { DocState } from "@/lib/ipc";
import { FillPanel } from "./FillPanel";
import { RedactPanel } from "./RedactPanel";
import { ToolsPanel } from "./ToolsPanel";

export const hasPanel = (mode: string) => mode === "fill" || mode === "redact" || mode === "tools";

export function RightPanel({ doc, width }: { doc: DocState; width: number }) {
  const { mode } = useView(doc.key);
  return (
    <aside style={{ width }} aria-label="Options" className="flex shrink-0 flex-col overflow-hidden bg-chrome">
      {mode === "fill" && <FillPanel doc={doc} />}
      {mode === "redact" && <RedactPanel doc={doc} />}
      {mode === "tools" && <ToolsPanel doc={doc} />}
    </aside>
  );
}

export function Part({ title, aside, children }: { title: string; aside?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 border-b border-edge px-3 pt-3 pb-4 last:border-0">
      <div className="flex h-6 items-center justify-between">
        <h2 className="font-semibold">{title}</h2>
        {aside}
      </div>
      {children}
    </section>
  );
}
