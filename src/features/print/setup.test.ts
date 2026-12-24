// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { describe, expect, it } from "vitest";
import type { Abilities, Printer, PrintSetup } from "@/lib/ipc";
import { amount, fileFor, pickPrinter, readHabits, suit, troubleOf } from "./setup";

const printer = (name: string, more: Partial<Printer> = {}): Printer => ({
  name,
  default: false,
  trouble: null,
  waiting: 0,
  toFile: false,
  ...more,
});
const setup: PrintSetup = {
  printer: "a",
  copies: 1,
  collate: true,
  pages: [],
  parity: "all",
  color: true,
  sides: "long",
  paper: 8,
  turn: "auto",
  scale: { type: "fit" },
};

describe("print setup", () => {
  it("falls back to the default printer when the last one is gone", () => {
    const all = [printer("a"), printer("b", { default: true })];
    expect(pickPrinter(all, "a")?.name).toBe("a");
    expect(pickPrinter(all, "gone")?.name).toBe("b");
    expect(pickPrinter([], "a")).toBeNull();
  });
  it("drops what the printer cannot do", () => {
    const can: Abilities = {
      color: false,
      twoSided: false,
      copies: 1,
      collate: false,
      papers: [{ id: 9, name: "A4", w: 595, h: 842 }],
      paper: 9,
    };
    expect(suit(setup, can)).toMatchObject({ color: false, sides: "one", paper: 9 });
    expect(suit(setup, { ...can, color: true, twoSided: true, papers: [{ id: 8, name: "A3", w: 1, h: 1 }] })).toEqual(setup);
  });
  it("survives damaged saved choices", () => {
    expect(readHabits("{oops")).toEqual({});
    expect(readHabits("null")).toEqual({});
    expect(readHabits('{"printer":"a"}')).toEqual({ printer: "a" });
  });
  it("explains itself", () => {
    expect(troubleOf(printer("a", { trouble: "offline" }))?.[0]).toMatch(/offline/);
    expect(troubleOf(printer("a"))).toBeUndefined();
    expect(fileFor("Microsoft Print to PDF", "Lease.pdf")).toMatchObject({ ext: "pdf", name: "Lease printed.pdf" });
    expect(amount(1, 1, 1, false)).toBe("1 page on 1 sheet");
    expect(amount(3, 2, 4, false)).toBe("2 copies of 3 pages on 4 sheets");
    expect(amount(3, 1, 3, true)).toBe("3 pages");
  });
});
