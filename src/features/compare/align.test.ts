// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { expect, test } from "vitest";
import { plan } from "@/lib/geometry";
import type { Change } from "@/lib/ipc";
import { across, idOf, isKey, pairs, parseMarks, reviewed } from "./align";

const change = (c: Partial<Change>): Change => ({
  kind: "changed",
  before: "a",
  after: "b",
  lead: "",
  tail: "",
  old: [],
  new: [],
  at: [
    [0, 0.1],
    [0, 0.1],
  ],
  matters: [],
  unsure: false,
  ...c,
});

test("both sides meet at matching places and at both ends", () => {
  const a = plan([[600, 800]], 1, false, 700);
  const b = plan(
    [
      [600, 800],
      [600, 800],
    ],
    1,
    false,
    700,
  );
  const p = pairs(a, b, [
    [0, 0.5, 1, 0],
    [0, 0.4, 1, 0.5],
    [0, 0.75, 1, 0.5],
  ]);
  const y = (l: typeof a, page: number, f: number) => (l.rows[page]?.top ?? 0) + f * 800;
  expect(across(p, y(a, 0, 0.5), 0)).toBeCloseTo(y(b, 1, 0));
  expect(across(p, y(b, 1, 0.5), 1)).toBeCloseTo(y(a, 0, 0.75));
  expect(across(p, 0, 0)).toBe(0);
  expect(across(p, 1e9, 0)).toBeCloseTo(b.height);
  let last = -1;
  for (let i = 0; i < a.height; i += 7) {
    const n = across(p, i, 0);
    expect(n).toBeGreaterThanOrEqual(last);
    last = n;
  }
});

test("notes find their change again and bad ones are dropped", () => {
  const c = change({});
  const marks = parseMarks(JSON.stringify({ [idOf(c)]: { verdict: "raise", note: "Why?" }, x: { verdict: "bad", note: 4 }, y: null }));
  expect(marks.x).toEqual({ verdict: "open", note: "" });
  expect(reviewed([c, change({ after: "z" })], marks).map((r) => [r.verdict, r.note])).toEqual([
    ["raise", "Why?"],
    ["open", ""],
  ]);
  expect(parseMarks("not json")).toEqual({});
});

test("amounts, limits, pictures and fields are looked at first", () => {
  expect(isKey(change({ matters: ["money"] }))).toBe(true);
  expect(isKey(change({ kind: "picture" }))).toBe(true);
  expect(isKey(change({}))).toBe(false);
});
