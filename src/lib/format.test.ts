// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { expect, it } from "vitest";
import { bytes, fileName, folderOf, folderPart, when } from "./format";

it("writes sizes", () => {
  expect(bytes(512)).toBe("512 bytes");
  expect(bytes(1048576 * 3.25)).toMatch(/^3[.,]3 MB$/);
});
it("writes days", () => {
  const now = new Date(2026, 5, 10, 9).getTime();
  expect(when(new Date(2026, 5, 9, 23).getTime() / 1000, now)).toBe("Yesterday");
  expect(when(new Date(2026, 5, 10, 8).getTime() / 1000, now)).toMatch(/^Today/);
});
it("shortens folders", () => {
  expect(folderOf("C:\\Users\\a\\b\\c\\d\\x.pdf")).toBe("C:\\…\\c\\d");
  expect(folderOf("C:\\a\\x.pdf")).toBe("C:\\a");
});
it("knows the paths of every system", () => {
  expect(folderOf("/home/a/b/c/d/x.pdf")).toBe("/…/c/d");
  expect(folderOf("/x.pdf")).toBe("/");
  expect(fileName("/home/a/odd\\name.pdf")).toBe("odd\\name.pdf");
  expect(fileName("\\\\server\\share\\x.pdf")).toBe("x.pdf");
  expect(folderPart("C:\\a\\x.pdf")).toBe("C:\\a\\");
});
