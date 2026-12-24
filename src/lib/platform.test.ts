// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { expect, it } from "vitest";
import { keysShown } from "./platform";

it("writes shortcuts the way each system does", () => {
  expect(keysShown("Ctrl+Shift+S", false)).toBe("Ctrl+Shift+S");
  expect(keysShown("Ctrl+Shift+S", true)).toBe("⇧⌘S");
  expect(keysShown("Ctrl+Y", true)).toBe("⇧⌘Z");
  expect(keysShown("Ctrl+Tab", true)).toBe("⌃Tab");
  expect(keysShown("F1", true)).toBe("F1");
  expect(keysShown("Alt+arrows", true)).toBe("⌥arrows");
});
