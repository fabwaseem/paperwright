// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import type { Abilities, Printer, PrintSetup } from "@/lib/ipc";

/** What is remembered from one print to the next. Pages and copies start fresh each time. */
export type Habits = Pick<PrintSetup, "printer" | "color" | "sides" | "paper" | "turn" | "scale">;

export function readHabits(json: string | undefined): Partial<Habits> {
  try {
    const v: unknown = JSON.parse(json ?? "{}");
    return v && typeof v === "object" ? (v as Partial<Habits>) : {};
  } catch {
    return {};
  }
}

/** The printer used last if it is still there, else the one Windows prefers. */
export const pickPrinter = (all: Printer[], last?: string) =>
  all.find((p) => p.name === last) ?? all.find((p) => p.default) ?? all[0] ?? null;

/** Leave out anything this printer cannot do. */
export function suit(s: PrintSetup, can: Abilities): PrintSetup {
  return {
    ...s,
    color: s.color && can.color,
    sides: can.twoSided ? s.sides : "one",
    paper: can.papers.some((p) => p.id === s.paper) ? s.paper : can.paper,
  };
}

const troubles: Record<string, [string, string]> = {
  offline: ["This printer is offline.", "You can still print. Windows keeps the job and sends it when the printer is back."],
  paused: ["This printer is paused.", "The job will wait until someone resumes the printer in Windows Settings."],
  paper: ["This printer needs paper.", "The job will wait until paper is added."],
  jam: ["Paper is stuck in this printer.", "Clear it first. The job will wait until then."],
  toner: ["This printer is out of toner or ink.", "Replace the cartridge, or choose another printer."],
  attention: ["This printer needs attention.", "Check its display. The job will wait until it is ready."],
};
export const troubleOf = (p: Printer | null) => (p?.trouble ? (troubles[p.trouble] ?? troubles.attention) : undefined);

/** File name and kind for printers that write a file. */
export function fileFor(printer: string, doc: string) {
  const ext = /xps/i.test(printer) ? "oxps" : /pdf/i.test(printer) ? "pdf" : "prn";
  const stem = doc.replace(/\.pdf$/i, "");
  return {
    ext,
    name: `${stem} printed.${ext}`,
    kind: ext === "pdf" ? "PDF documents" : ext === "oxps" ? "XPS documents" : "Printer files",
  };
}

/** "3 pages on 2 sheets of paper" */
export function amount(pages: number, copies: number, papers: number, toFile: boolean) {
  const n = (x: number, one: string, many: string) => `${x.toLocaleString("en-GB")} ${x === 1 ? one : many}`;
  const what = copies > 1 ? `${n(copies, "copy", "copies")} of ${n(pages, "page", "pages")}` : n(pages, "page", "pages");
  return toFile ? what : `${what} on ${n(papers, "sheet", "sheets")}`;
}
