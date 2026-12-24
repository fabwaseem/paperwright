// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import * as a from "@/app/actions";
import { keysOf } from "@/app/commands";
import { setView, viewOf } from "@/app/store";
import type { Entry } from "@/components/ui/overlays";
import type { DocState } from "@/lib/ipc";

/** Right-click menu of a page or of the selected pages. */
export function pageMenu(doc: DocState, page: number): Entry[] {
  const v = viewOf(doc.key);
  const pick = () => {
    if (v.mode !== "organise") setView(doc.key, { page, sheets: new Set() });
    else if (!v.sheets.has(page)) setView(doc.key, { sheets: new Set([page]) });
  };
  const n = v.mode === "organise" && v.sheets.has(page) ? v.sheets.size : 1;
  const what = n > 1 ? `${n} pages` : "page";
  const act = (label: string, f: () => unknown, keys?: string, danger?: boolean): Entry => ({
    label,
    keys,
    danger,
    run: () => {
      pick();
      f();
    },
  });
  return [
    act("Turn right", () => a.turnPages(90), keysOf("turn-right")),
    act("Turn left", () => a.turnPages(270), keysOf("turn-left")),
    act(`Duplicate ${what}`, a.duplicatePages),
    "-",
    act(`Extract ${what}…`, a.extractPages),
    act("Insert file after…", () => a.insertFiles()),
    act("Insert blank after", a.insertBlank),
    "-",
    act(`Delete ${what}`, a.deletePages, undefined, true),
  ];
}
