// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Times the heavy jobs through the app's own commands: node tools/look.mjs tools/speed.js (after tools/speed_files.py .fixtures/speed)
const base = "D:\\code\\random\\apps\\paperwright\\.fixtures\\speed\\";
const out = await page.evaluate(async (base) => {
  const t = window.__TAURI_INTERNALS__, lines = [];
  // A channel that records when the first progress message came.
  const chan = () => { let first = 0; const t0 = performance.now(); const id = t.transformCallback(() => { first ||= performance.now() - t0; }); return { c: `__CHANNEL__:${id}`, first: () => Math.round(first) }; };
  const time = async (name, f) => { const a = performance.now(); const r = await f(); lines.push(`${name}: ${Math.round(performance.now() - a)} ms${r ? `, ${r}` : ""}`); };
  const src = (p) => ({ path: base + p });
  let a, b;
  await time("compare: open both", async () => { a = await t.invoke("compare_open", { source: src("contract old.pdf") }); b = await t.invoke("compare_open", { source: src("contract new.pdf") }); });
  await time("compare: 300 against 302 pages", async () => { const c = chan(); const r = await t.invoke("compare_run", { old: a, new: b, sources: [src("contract old.pdf"), src("contract new.pdf")], language: null, job: "s1", on: c.c }); return `${r.changes.length} changes in ${r.words} words, first progress after ${c.first()} ms`; });
  for (const s of [a, b]) await t.invoke("compare_close", { key: s.key });
  let d;
  await time("open 1,000 pages", async () => { d = await t.invoke("open_file", { path: base + "thousand.pdf", password: null }); });
  await time("check before sending, 1,000 pages", async () => { const c = chan(); const r = await t.invoke("inspect", { key: d.key, job: "s2", on: c.c }); return `${r.unseenCount} hidden, first progress after ${c.first()} ms`; });
  await t.invoke("close_doc", { key: d.key });
  const paths = Array.from({ length: 50 }, (_, i) => `${base}pile\\tenant ${String(i).padStart(2, "0")}.pdf`);
  const wanted = { words: ["Marta Quillfeather", "Quillfeather"], kinds: ["iban", "email"], keep: [], language: null };
  await time("look through 50 files, 10 of them scans", async () => { const c = chan(); await t.invoke("survey", { paths, wanted, job: "s3", on: c.c }); return `first progress after ${c.first()} ms`; });
  await time("redact and prove 50 copies", async () => { const c = chan(); const r = await t.invoke("redact_many", { paths, wanted, out: `${base}copies`, when: "now", job: "s4", on: c.c }); return `${r.files.filter((f) => !f.error).length} saved`; });
  return lines;
}, base);
log(out.join("\n"));
