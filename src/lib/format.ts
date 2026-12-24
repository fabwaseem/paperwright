// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
export function bytes(n: number): string {
  if (n < 1000) return `${n} bytes`;
  const [v, u] = n < 1e6 ? [n / 1024, "KB"] : n < 1e9 ? [n / 1048576, "MB"] : [n / 1073741824, "GB"];
  return `${v.toLocaleString(undefined, { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u}`;
}
export function when(seconds: number, now = Date.now()): string {
  const d = new Date(seconds * 1000);
  const days = Math.floor((new Date(now).setHours(0, 0, 0, 0) - new Date(d).setHours(0, 0, 0, 0)) / 86400000);
  if (days <= 0) return `Today, ${d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`;
  if (days === 1) return "Yesterday";
  if (days < 7) return d.toLocaleDateString(undefined, { weekday: "long" });
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
}
/** The folder part of a path, shortened in the middle. */
export function folderOf(path: string): string {
  const parts = path.split(slash(path)).slice(0, -1);
  const [first] = parts;
  return parts.length > 4 ? [first, "…", ...parts.slice(-2)].join(slash(path)) : parts.join(slash(path)) || "/";
}
/** Windows paths start with a drive or two backslashes. A backslash elsewhere is just a letter in a name. */
const slash = (path: string) => (/^([a-z]:|\\\\)/i.test(path) ? "\\" : "/");
export const fileName = (path: string) => path.split(slash(path)).at(-1) ?? path;
export const folderPart = (path: string) => path.slice(0, path.lastIndexOf(slash(path)) + 1);
