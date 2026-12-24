// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Fetch the PDF engine for this system from its pinned release, check it, and unpack it to src-tauri/resources/pdfium.
// Nothing is downloaded when the right version is already there.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const RELEASE = "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8179/";
const files = {
  win32: ["pdfium-win-x64.tgz", "836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6", "bin/pdfium.dll"],
  linux: ["pdfium-linux-x64.tgz", "b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b", "lib/libpdfium.so"],
  // Works on Apple silicon and Intel.
  darwin: ["pdfium-mac-univ.tgz", "7512d05e5efdb977f00148b9325ebd788ec936a84751cb945c7135c6a2525383", "lib/libpdfium.dylib"],
};

const system = process.argv[2] ?? process.platform;
const file = files[system];
if (!file) throw new Error(`There is no PDFium build listed for ${system}. Add one to tools/pdfium.mjs.`);
if (system === "linux" && process.platform === "linux" && process.arch !== "x64") throw new Error("Only 64-bit Intel and AMD Linux is set up.");
const [name, hash, library] = file;
const out = resolve(import.meta.dirname, "../src-tauri/resources/pdfium");
const target = join(out, library.split("/").pop());
const stamp = join(out, "version.txt");
if (existsSync(target) && existsSync(stamp) && readFileSync(stamp, "utf8") === `${name} ${hash}\n`) process.exit(0);

const r = await fetch(RELEASE + name);
if (!r.ok) throw new Error(`PDFium could not be downloaded: ${r.status} ${r.statusText}`);
const bytes = Buffer.from(await r.arrayBuffer());
const got = createHash("sha256").update(bytes).digest("hex");
if (got !== hash) throw new Error(`The download of ${name} is not the expected file.\n  expected ${hash}\n  got      ${got}`);

const dir = mkdtempSync(join(tmpdir(), "pdfium-"));
try {
  writeFileSync(join(dir, "pdfium.tgz"), bytes);
  execFileSync("tar", ["-xzf", "pdfium.tgz"], { cwd: dir });
  mkdirSync(out, { recursive: true });
  copyFileSync(join(dir, library), target);
  // PDFium's own licence, then those of the libraries inside it.
  const more = existsSync(join(dir, "licenses")) ? readdirSync(join(dir, "licenses")).sort() : [];
  const text = [readFileSync(join(dir, "LICENSE"), "utf8"), ...more.map((f) => `==== ${f} ====\n\n${readFileSync(join(dir, "licenses", f), "utf8")}`)];
  writeFileSync(join(out, "LICENSE.txt"), text.join("\n\n"));
  writeFileSync(stamp, `${name} ${hash}\n`);
} finally {
  rmSync(dir, { recursive: true });
}
console.log(`PDFium: ${name}, checked`);
