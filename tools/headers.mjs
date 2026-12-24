// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Check that every hand-written source file starts with the licence header. With --fix, add it where it is missing.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { extname, join, relative, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const skip = new Set(["node_modules", "target", "dist", "gen", ".git", ".fixtures", ".internal"]);
const lines = ["SPDX-License-Identifier: AGPL-3.0-only", "Copyright (C) 2026 Waseem Anjum"];
const slashes = lines.map((l) => `// ${l}\n`).join("");
const hashes = lines.map((l) => `# ${l}\n`).join("");
const styles = {
  ".rs": slashes, ".ts": slashes, ".tsx": slashes, ".js": slashes, ".mjs": slashes,
  ".py": hashes, ".ps1": hashes, ".sh": hashes,
  ".css": `/* ${lines[0]}\n   ${lines[1]} */\n`,
  ".html": `<!-- ${lines[0]}\n     ${lines[1]} -->\n`,
};
const first = /^(#![^[].*|<!doctype.*)\r?\n/i; // A shebang or doctype has to stay on top. Rust's #![…] does not.

function* files(dir) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory()) {
      if (!skip.has(e.name)) yield* files(join(dir, e.name));
    } else if (styles[extname(e.name)]) yield join(dir, e.name);
  }
}
const missing = [];
for (const f of files(root)) {
  const text = readFileSync(f, "utf8");
  const top = text.match(first)?.[0] ?? "";
  const rest = text.slice(top.length);
  const header = styles[extname(f)];
  if (rest.replaceAll("\r\n", "\n").startsWith(header)) continue;
  missing.push(relative(root, f));
  if (process.argv.includes("--fix")) writeFileSync(f, `${top}${header}${rest}`);
}
if (missing.length) {
  console.log(`${process.argv.includes("--fix") ? "Added" : "Missing"} the licence header in ${missing.length} files:\n${missing.join("\n")}`);
  if (!process.argv.includes("--fix")) process.exit(1);
} else console.log("Every source file has its licence header.");
