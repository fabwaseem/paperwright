// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Capture every main screen of the running app into .fixtures/shots. A few of them are copied to docs/screenshots by hand.
// node tools/shots.mjs [light|dark|both] [width height scale] [only,these]
import { copyFileSync, existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { chromium } from "@playwright/test";

const [which = "both", w = "1440", h = "900", scale = "1", only = ""] = process.argv.slice(2);
const custom = w !== "1440" || scale !== "1";
const dir = ".fixtures/shots";
const tmp = resolve(".fixtures/shots-work");
for (const d of [dir, tmp]) mkdirSync(d, { recursive: true });
const names = { lease: "Alder Court lease", form: "Rental application", scan: "Committee minutes", tricky: "Tenancy file", locked: "Bank statement", broken: "Old invoice", leaky: "Reference letter", letter: "Employer letter", draft1: "Tenancy agreement, our draft", draft2: "Tenancy agreement, returned" };
let folder = "";
const fx = (n) => {
  const p = resolve(folder, `${names[n]}.pdf`);
  if (!existsSync(p)) copyFileSync(resolve("src-tauri/tests/fixtures", `${n.replace(/^draft/, "draft-")}.pdf`), p);
  return p;
};
const b = await chromium.connectOverCDP("http://127.0.0.1:9333");
const page = b.contexts()[0].pages()[0];
page.setDefaultTimeout(15000);
page.on("pageerror", (e) => console.log("PAGE ERROR", e.message));
page.on("console", (m) => m.type() === "error" && console.log("CONSOLE", m.text().slice(0, 300)));
const cdp = await page.context().newCDPSession(page);
await cdp.send("Emulation.setDeviceMetricsOverride", { width: +w, height: +h, deviceScaleFactor: +scale, mobile: false });
const btn = (name, exact = true) => page.getByRole("button", { name, exact });
const wait = (ms) => page.waitForTimeout(ms);
const key = (k) => page.keyboard.press(k);
const answer = (v) => page.evaluate((x) => { window.__answers = [...(window.__answers ?? []), x]; }, v);
const open = async (n) => { await answer([fx(n)]); await key("Control+o"); await page.getByRole("tab", { name: `${names[n]}.pdf`, exact: true }).waitFor(); await page.locator("[data-page] img").first().waitFor(); await wait(350); };
const at = async (n, x, y) => { const r = await page.locator(`[data-page="${n}"]`).boundingBox(); return [r.x + (x / 595) * r.width, r.y + (y / 842) * r.height]; };
const drag = async (n, a, c) => { const [p, q] = [await at(n, ...a), await at(n, ...c)]; await page.mouse.move(...p); await page.mouse.down(); await page.mouse.move(...q, { steps: 6 }); await page.mouse.up(); await wait(250); };
// Documents outlive a page reload in Rust, so close them first.
const reset = async () => {
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("setting_set", { key: "layout", value: "one" }));
  await page.reload({ timeout: 30000 }); await page.getByText("Open PDF", { exact: true }).waitFor({ timeout: 30000 });
  await page.evaluate(async () => { for (let key = 1; key < 600; key++) await window.__TAURI_INTERNALS__.invoke("close_doc", { key }); });
  await wait(250);
};
const palette = async (t) => { await key("Control+k"); await page.keyboard.type(t); await key("Enter"); await wait(300); };

// Pretend printers, understood by development builds only. No screenshot ever prints.
const pretendFile = resolve(process.env.PAPERWRIGHT_DATA_DIR ?? ".fixtures/e2e-data", "standin-printers.json");
const pretend = (p) => writeFileSync(pretendFile, JSON.stringify(p));
const print = async (doc, p) => { pretend({ names: ["Front desk", "Studio colour"], ...p }); await open(doc); await key("Control+p"); await page.getByRole("dialog").waitFor(); await wait(900); };

const compare = async (a, b) => { await key("Control+Shift+D"); await answer([fx(a)]); await btn(/^Choose file.*old version$/).click(); await page.getByRole("region", { name: "Old version" }).getByText(names[a]).waitFor(); await answer([fx(b)]); await btn(/^Choose file.*new version$/).click(); await page.getByRole("button", { name: "Compare others" }).waitFor({ timeout: 60000 }); await wait(900); };

const screens = {
  "home-first": async () => {},
  read: async () => { await btn("Try the sample lease").click(); await wait(900); },
  "find-two-pages": async () => { await open("lease"); await key("Control+Shift+2"); await key("Control+0"); await key("Control+f"); await page.keyboard.type("written notice"); await key("Enter"); await wait(700); },
  comment: async () => {
    await open("lease"); await key("Alt+2"); await key("Control+0"); await wait(400); await key("h"); await drag(0, [172, 134], [270, 134]); await key("u"); await drag(0, [100, 235], [420, 235]);
    await key("r"); await drag(0, [58, 560], [290, 740]); await key("a"); await drag(0, [420, 640], [300, 660]);
    await key("t"); await drag(0, [425, 610], [560, 650]); await page.getByLabel("Text box", { exact: true }).last().fill("Compare with the photo from May"); await key("Control+Enter");
    await key("s"); await page.mouse.click(...(await at(0, 460, 105))); await wait(200);
    await key("n"); await page.mouse.click(...(await at(0, 40, 285))); await page.getByLabel("Comment text").fill("Ask the landlord which bank account to use."); await page.getByRole("tab", { name: "Comments" }).click(); await wait(500);
  },
  fill: async () => {
    await btn("Try the sample lease").click(); await wait(600); await key("Alt+3"); await key("Control+End"); await wait(700);
    await page.getByLabel("Full name").fill("Marta Quillfeather"); await page.getByLabel("Email", { exact: true }).fill("marta.q@example.com"); await key("Tab"); await wait(600);
    const s = btn(/^Place this signature/).first(); if (await s.count()) { await s.click(); await page.mouse.click(...(await at(6, 175, 445))); await wait(700); }
  },
  "signature-dialog": async () => { await open("form"); await key("Alt+3"); await btn("New signature").click(); await page.getByRole("dialog").getByText("Type", { exact: true }).click(); await page.getByLabel("Your name").fill("Marta Quillfeather"); await wait(300); },
  edit: async () => { await open("lease"); await key("Alt+4"); await wait(500); await btn("Edit: Harrow & Vane Lettings").click(); await wait(200); },
  redact: async () => { await open("lease"); await key("Alt+5"); await page.getByLabel("Word or name to mark").fill("Quillfeather"); await btn("Mark all").click(); await wait(600); await btn("Mark personal details").click(); await wait(500); await drag(0, [64, 566], [284, 731]); await wait(300); },
  "redact-proof": async () => { await screens.redact(); await answer(resolve(folder, "Alder Court lease redacted.pdf")); await btn("Save redacted copy…").click(); await page.getByText("Redacted copy saved and checked").waitFor({ timeout: 30000 }); await wait(300); },
  organise: async () => { await open("lease"); await key("Alt+6"); await wait(700); },
  "organise-carry": async () => {
    await screens.organise(); const s = (i) => page.locator(`[data-sheet="${i}"]`); await s(1).click(); for (const i of [3, 4]) await s(i).click({ modifiers: ["Control"] });
    const f = await s(3).boundingBox(); const t = await s(2).boundingBox(); await page.mouse.move(f.x + 80, f.y + 90); await page.mouse.down(); await page.mouse.move(f.x + 60, f.y + 95, { steps: 4 }); await page.mouse.move(t.x + 30, t.y + 210, { steps: 8 }); await wait(450);
  },
  tools: async () => { await open("lease"); await key("Alt+7"); await wait(500); },
  watermark: async () => { await screens.tools(); await btn(/^Watermark/).click(); await btn("Add watermark").click(); await wait(800); },
  protect: async () => { await screens.tools(); await btn(/^Protect/).click(); await page.getByRole("textbox", { name: "Password to open" }).fill("one"); await page.getByLabel("Type it again").fill("two"); await wait(200); },
  "recognised-scan": async () => { await open("scan"); await key("Alt+7"); await btn(/^Recognise text/).click(); await btn("Recognise text").last().click(); await page.getByText(/^Read \d+ words/).waitFor({ timeout: 20000 }); await wait(300); },
check: async () => { await open("leaky"); await key("Alt+7"); await btn(/^Check before sending/).click(); await page.getByText("3 problems to fix").waitFor({ timeout: 20000 }); await wait(500); },
  "check-clean": async () => { await open("lease"); await key("Alt+7"); await btn(/^Check before sending/).click(); await page.getByText("No hidden text was found").waitFor({ timeout: 20000 }); await wait(500); },
  "compare-empty": async () => { await key("Control+Shift+D"); await wait(400); },
  compare: async () => { await compare("draft1", "draft2"); },
  "compare-same": async () => { await compare("draft1", "draft1"); },
  "many-empty": async () => { await key("Control+Shift+M"); await wait(400); },
  many: async () => {
    await key("Control+Shift+M"); await answer(["lease", "tricky", "letter", "leaky", "locked"].map(fx)); await btn("Add files…").last().click();
    await page.getByLabel("Names and words, one on each line").fill("Marta Quillfeather\nQuillfeather"); await page.getByLabel("Email addresses").check(); await page.getByLabel("Bank accounts (IBAN)").check();
    await btn("Find them").click(); await page.getByRole("checkbox", { name: "Remove Marta Quillfeather" }).waitFor({ timeout: 90000 }); await wait(400);
  },
  "many-done": async () => {
    await screens.many(); await btn("Dismiss").first().click().catch(() => {});
    const o = resolve(folder, "For the new agent"); mkdirSync(o, { recursive: true }); await answer(o); await btn(/^Choose a folder for the copies/).click(); await btn(/^Save 5 redacted/).click(); await page.getByText(/^Saved 4 of 5/).waitFor({ timeout: 120000 }); await wait(400);
  },
  record: async () => { await screens["many-done"](); await btn("Open the record").click(); await page.locator("[data-page] img").first().waitFor(); await wait(700); },
  rescued: async () => { await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("rescued")); const k = resolve(".fixtures/e2e-data/recovery"); mkdirSync(k, { recursive: true }); copyFileSync(fx("lease"), resolve(k, "1a2b-7.pdf")); writeFileSync(resolve(k, "1a2b-7.json"), JSON.stringify({ name: "Alder Court lease.pdf", path: fx("lease"), when: Math.floor(Date.now() / 1000) - 240 })); await page.reload({ timeout: 30000 }); await page.getByRole("dialog").waitFor(); await wait(400); for (const e of ["pdf", "json"]) rmSync(resolve(k, `1a2b-7.${e}`), { force: true }); },
  "batch-empty": async () => { await key("Control+Shift+B"); await wait(300); },
  batch: async () => {
    await key("Control+Shift+B"); await answer(["lease", "form", "scan", "broken", "locked"].map(fx)); await btn("Add files…").click();
    for (const s of ["Recognise text", "Page numbers", "Compress"]) { await btn("Add step").click(); await page.getByRole("menuitem", { name: s }).click(); }
    const o = resolve(folder, "Finished"); if (existsSync(o)) rmSync(o, { recursive: true }); mkdirSync(o); await answer(o); await btn(/^Choose a folder for/).click(); await btn("Run on 5 files").click(); await page.getByText(/^Finished/).waitFor({ timeout: 30000 }); await wait(300);
  },
  merge: async () => { await btn(/^Merge PDFs/).click(); await answer(["lease", "form", "scan"].map(fx)); await btn("Add PDFs…").click(); await wait(300); },
  split: async () => { await open("lease"); await palette("split"); await page.getByRole("dialog").getByText("Page ranges").click(); await page.getByLabel("Ranges").fill("1-2, 9"); await wait(200); },
  print: async () => { await print("lease"); await btn("Range").click(); await page.getByLabel("Page range").fill("2-6"); await wait(600); },
  "print-marks": async () => { pretend({ names: ["Front desk"] }); await open("tricky"); await key("Alt+5"); await page.getByLabel("Word or name to mark").fill("Quillfeather"); await btn("Mark all").click(); await wait(500); await key("Control+p"); await wait(900); },
  "print-offline": async () => { await print("form", { trouble: "offline" }); },
  "print-no-printer": async () => { await print("lease", { names: [] }); },
  "print-failed": async () => { await print("lease", { breaksAt: 2 }); await page.getByRole("dialog").getByRole("button", { name: "Print", exact: true }).click(); await page.getByRole("alert").waitFor(); await wait(300); },
  "print-progress": async () => { await print("lease", { slowMs: 600 }); await page.getByRole("dialog").getByRole("button", { name: "Print", exact: true }).click(); await wait(1700); },
  settings: async () => { await key("Control+,"); await wait(300); },
  palette: async () => { await open("lease"); await key("Control+k"); await page.keyboard.type("page"); await wait(200); },
  shortcuts: async () => { await key("F1"); await wait(300); },
  password: async () => { await answer([fx("locked")]); await key("Control+o"); await page.getByRole("textbox", { name: "Password" }).fill("no"); await key("Enter"); await page.getByText("That password does not").waitFor(); },
  unsaved: async () => { await open("lease"); await key("Control+r"); await wait(500); await key("Control+w"); await wait(300); },
  "error-damaged": async () => { await answer([fx("broken")]); await key("Control+o"); await page.getByRole("alert").waitFor(); await wait(300); },
  home: async () => { await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("forget_recent", { path: null })); for (const n of ["scan", "form", "tricky", "lease"]) await open(n); await key("Control+End"); await wait(300); await reset(); },
  menu: async () => { await open("lease"); await btn("Main menu").click(); await wait(300); },
};
await reset();
await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("forget_recent", { path: null })).catch((e) => console.log(e.message));
const pick = only ? only.split(",") : Object.keys(screens);
for (const theme of which === "both" ? ["light", "dark"] : [which]) {
  await page.emulateMedia({ colorScheme: theme });
  for (const n of pick) {
    folder = resolve(tmp, `${theme}-${n}`, "Harrow Vane", "Lettings 2027");
    rmSync(resolve(tmp, `${theme}-${n}`), { recursive: true, force: true });
    mkdirSync(folder, { recursive: true });
    await reset();
    try { await screens[n](); } catch (e) { console.log("FAILED", theme, n, e.message.slice(0, 300)); }
    await page.screenshot({ path: custom ? `${dir}/${theme}-${n}-${w}.png` : `${dir}/${theme}-${n}.png` });
    await page.mouse.up().catch(() => {});
    rmSync(pretendFile, { force: true });
  }
}
await page.emulateMedia({ colorScheme: null });
await cdp.send("Emulation.clearDeviceMetricsOverride");
await b.close();
