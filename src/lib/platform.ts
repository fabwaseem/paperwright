// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
/** What differs between Windows, macOS and Linux in the interface. */
const agent = typeof navigator === "undefined" ? "" : navigator.userAgent;
export const mac = /Macintosh/.test(agent);
const windows = !agent || /Windows/.test(agent);

/** The key that goes with a shortcut: Command on a Mac, Control elsewhere. */
export const mod = (e: { ctrlKey: boolean; metaKey: boolean }) => (mac ? e.metaKey : e.ctrlKey);

const signs: Record<string, string> = { Ctrl: "⌘", Shift: "⇧", Alt: "⌥", Delete: "⌫", Enter: "↩" };
/** Shortcuts are written the Windows way in the code and shown the way this system writes them. */
export function keysShown(keys: string, onMac = mac): string {
  if (!onMac) return keys;
  if (keys === "Ctrl+Y") return "⇧⌘Z";
  if (keys.endsWith("Tab")) return keys.includes("Shift") ? "⌃⇧Tab" : "⌃Tab";
  const parts = keys.split("+");
  const last = parts.pop() ?? "";
  const order = ["Alt", "Shift", "Ctrl"].filter((k) => parts.includes(k));
  return order.map((k) => signs[k]).join("") + (signs[last] ?? last);
}

/** Address of the program's own page pictures. */
export const pageHost = windows ? "http://page.localhost" : "page://localhost";
