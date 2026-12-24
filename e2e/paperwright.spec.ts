// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { answer, attach, clean, click, drag, fresh, out, read } from "./app";

const fixture = (n: string) => resolve("src-tauri/tests/fixtures", n);
let browser: Browser;
let page: Page;
const noise: string[] = [];

test.beforeAll(async () => {
  clean();
  for (const f of ["form", "lease", "tricky", "scan", "locked", "broken", "rotated", "leaky", "letter", "draft-1", "draft-2"])
    copyFileSync(fixture(`${f}.pdf`), out(`${f}.pdf`));
  ({ browser, page } = await attach());
  page.setDefaultTimeout(5_000);
  page.on("pageerror", (e) => noise.push(e.message));
  page.on("console", (m) => m.type() === "error" && noise.push(m.text()));
  await page.emulateMedia({ colorScheme: "light" });
});
test.beforeEach(async () => {
  noise.length = 0;
  await fresh(page);
});
test.afterEach(() => {
  expect(noise).toEqual([]);
});
test.afterAll(async () => {
  await browser.close();
});

const button = (name: string | RegExp, exact = true) => page.getByRole("button", { name, exact });
const mode = (name: string) => page.getByRole("navigation", { name: "Mode" }).getByRole("button", { name, exact: true }).click();
const toast = (text: string | RegExp) => page.getByText(text).first();
async function open(name: string) {
  await answer(page, [out(name)]);
  await page.keyboard.press("Control+o");
  await expect(page.getByRole("tab", { name, exact: true })).toBeVisible();
  await expect(page.locator("[data-page] img").first()).toBeVisible();
}
async function saveAs(name: string) {
  await answer(page, out(name));
  await page.keyboard.press("Control+Shift+S");
  await expect(page.getByRole("tab", { name, exact: true })).toBeVisible();
  return read(out(name));
}

test("the sample opens and every tool simply works", async () => {
  await button("Try the sample lease").click();
  await expect(page.locator('[data-page="0"]')).toContainText("Marta Quillfeather");
  await mode("Tools");
  await button(/^Compress/).click();
  await answer(page, out("small.pdf"));
  await button("Save smaller copy…").click();
  await expect(toast(/is now/)).toBeVisible();
  // Data folders from before the app became free may still hold a licence or a trial. Neither shows.
  await expect(page.getByText(/trial|licence key|free edition/i)).toHaveCount(0);
});

test("viewer: outline, page field, zoom, two pages, search", async () => {
  await open("lease.pdf");
  await page.getByRole("tab", { name: "Contents" }).click();
  await button("5. Ending the lease").click();
  await expect(page.getByLabel("Page number")).toHaveValue("5");
  await page.getByLabel("Page number").fill("2");
  await page.keyboard.press("Enter");
  await expect(page.locator('[data-page="1"]')).toBeInViewport();
  await page.keyboard.press("Control+1");
  await expect(button(/^Zoom \d/)).toHaveText("100%");
  await button("Zoom in").click();
  await expect(button(/^Zoom \d/)).toHaveText("110%");
  await page.keyboard.press("Control+Shift+2");
  await page.keyboard.press("Control+0");
  await expect(page.locator('[data-page="1"]')).toBeInViewport();
  await page.keyboard.press("Control+Shift+2");
  await page.keyboard.press("Control+f");
  await page.getByLabel("Find text").fill("written notice");
  await page.keyboard.press("Enter");
  await expect(page.getByText(/^\d+ of 2\d$/)).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page.getByText(/^\d+ of 2\d$/)).toBeVisible();
  await page.getByLabel("Find text").fill("zebra");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Nothing found for “zebra”")).toBeVisible();
});

test("viewer: 1,000 pages stay smooth", async () => {
  copyFileSync(".fixtures/thousand.pdf", out("thousand.pdf"));
  const t = Date.now();
  await open("thousand.pdf");
  const opened = Date.now() - t;
  const frames = await page.evaluate(async () => {
    const el = document.querySelector<HTMLElement>("[role=document]");
    if (!el) throw new Error("no viewer");
    const gaps: number[] = [];
    let last = performance.now();
    for (let i = 0; i < 180; i++) {
      el.scrollTop += 260;
      await new Promise(requestAnimationFrame);
      const n = performance.now();
      gaps.push(n - last);
      last = n;
    }
    gaps.sort((a, b) => a - b);
    return { mid: gaps[90] ?? 0, p95: gaps[171] ?? 0, max: gaps[179] ?? 0 };
  });
  const j = Date.now();
  await page.keyboard.press("Control+End");
  await expect(page.locator('[data-page="999"] img')).toBeVisible();
  const jump = Date.now() - j;
  const f = Date.now();
  await page.keyboard.press("Control+f");
  await page.getByLabel("Find text").fill("ref 047999");
  await page.keyboard.press("Enter");
  await expect(page.getByText("1 of 1", { exact: true })).toBeVisible({ timeout: 30_000 });
  console.log(
    `1,000 pages: open ${opened} ms, frame median ${frames.mid.toFixed(1)} p95 ${frames.p95.toFixed(1)} max ${frames.max.toFixed(1)} ms, jump to end ${jump} ms, search all ${Date.now() - f} ms`,
  );
  expect(opened).toBeLessThan(3000);
  // The aim is 40 ms. The limit leaves room for a PC that is compiling something else.
  expect(frames.p95).toBeLessThan(80);
});

test("comments: every kind is saved as a standard annotation", async () => {
  await open("lease.pdf");
  await mode("Comment");
  await page.keyboard.press("h");
  await drag(page, 0, [100, 135], [300, 135]);
  await page.keyboard.press("u");
  await drag(page, 0, [100, 235], [300, 235]);
  await page.keyboard.press("k");
  await drag(page, 0, [102, 252], [300, 252]);
  await page.keyboard.press("r");
  await drag(page, 0, [330, 100], [420, 150]);
  await page.keyboard.press("e");
  await drag(page, 0, [440, 100], [530, 150]);
  await page.keyboard.press("l");
  await drag(page, 0, [330, 165], [420, 200]);
  await page.keyboard.press("a");
  await drag(page, 0, [440, 165], [530, 200]);
  await page.keyboard.press("d");
  await drag(page, 0, [340, 210], [420, 225]);
  await page.waitForTimeout(1300);
  await page.keyboard.press("s");
  await click(page, 0, 470, 215);
  await page.keyboard.press("t");
  await drag(page, 0, [400, 60], [540, 90]);
  await page.getByLabel("Text box", { exact: true }).last().fill("Checked by the office");
  await page.keyboard.press("Control+Enter");
  await page.keyboard.press("n");
  await click(page, 0, 60, 300);
  await page.getByLabel("Comment text").fill("Ask about the drains");
  await page.keyboard.press("Escape");
  await page.getByRole("tab", { name: "Comments" }).click();
  await expect(page.getByText("Ask about the drains")).toBeVisible();
  const kinds = (await saveAs("commented.pdf")).pages[0]?.annots ?? [];
  expect(kinds.map((k) => k[0]).sort()).toEqual(
    ["Circle", "FreeText", "Highlight", "Ink", "Line", "Line", "Square", "Stamp", "StrikeOut", "Text", "Underline"].sort(),
  );
  expect(kinds).toContainEqual(["Text", "Ask about the drains"]);
  expect(kinds).toContainEqual(["FreeText", "Checked by the office"]);
});

test("comments: move, recolour, delete and undo", async () => {
  await open("lease.pdf");
  await mode("Comment");
  await page.keyboard.press("r");
  await drag(page, 0, [330, 100], [420, 150]);
  await expect(button(/^Undo: /)).toBeEnabled();
  await page.keyboard.press("v");
  await click(page, 0, 330, 125);
  await expect(button("Delete comment")).toBeVisible();
  await drag(page, 0, [330, 125], [350, 165]);
  await expect(button(/^Undo: /)).toBeEnabled();
  await page.keyboard.press("Delete");
  await page.getByRole("tab", { name: "Comments" }).click();
  await expect(page.getByText("No comments yet")).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("tabpanel").getByText("Rectangle")).toBeVisible();
});

test("forms: fill every field, then flatten", async () => {
  await open("form.pdf");
  await expect(page.getByText("This PDF is a form.", { exact: false })).toBeVisible();
  await mode("Fill & sign");
  await page.getByLabel("name", { exact: true }).fill("Ada Quill");
  await page.getByLabel("email", { exact: true }).fill("ada@example.com");
  await page.getByLabel("movein", { exact: true }).fill("2027-01-15");
  await page.getByLabel("type", { exact: true }).selectOption({ label: "One bedroom" });
  await page.getByRole("checkbox", { name: /^pets/ }).click();
  await page.getByRole("radio", { name: /^job.*Student/ }).click();
  await page.getByLabel("notes", { exact: true }).fill("Two lines\nof notes");
  await page.getByLabel("notes", { exact: true }).blur();
  await expect(page.getByText(/All \d fields are filled|of \d fields are still empty/)).toBeVisible();
  // At a small zoom the typing boxes must still sit exactly on the printed ones.
  for (let i = 0; i < 6; i++) await page.keyboard.press("Control+-");
  const off = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>("[data-field]")].map((f) =>
      Math.abs(f.getBoundingClientRect().top - (f.firstElementChild?.getBoundingClientRect().top ?? 1e9)),
    ),
  );
  expect(Math.max(...off)).toBeLessThan(1);
  const a = await saveAs("filled.pdf");
  const f = a.pages[0]?.fields ?? {};
  expect(f).toMatchObject({ name: "Ada Quill", email: "ada@example.com", movein: "2027-01-15", type: "One bedroom" });
  await button("Flatten form fields").click();
  await expect(page.getByText("This PDF has no form fields.", { exact: false })).toBeVisible();
  const b = await saveAs("flat.pdf");
  expect(Object.keys(b.pages[0]?.fields ?? {})).toHaveLength(0);
  expect(b.pages[0]?.text).toContain("Ada Quill");
  expect(b.pages[0]?.text).toContain("One bedroom");
});

test("signature: drawn, typed and placed as a visual signature", async () => {
  await open("form.pdf");
  await mode("Fill & sign");
  await button("Create a signature").or(button("New signature")).first().click();
  await expect(page.getByRole("dialog")).toContainText("It is not a certificate");
  const pad = await page.getByRole("img", { name: "Signature pad" }).boundingBox();
  if (!pad) throw new Error("no pad");
  await page.mouse.move(pad.x + 80, pad.y + 110);
  await page.mouse.down();
  for (let i = 0; i < 30; i++) await page.mouse.move(pad.x + 80 + i * 9, pad.y + 90 + Math.sin(i / 1.6) * 34);
  await page.mouse.up();
  await button("Save and place").click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await click(page, 0, 300, 450);
  await expect(button(/^Undo: /)).toBeEnabled();
  await button("New signature").click();
  await page.getByRole("dialog").getByText("Type", { exact: true }).click();
  await page.getByLabel("Your name").fill("Ada Quill");
  await page.getByRole("radio", { name: "Handwriting 3" }).click();
  await button("Save and place").click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await click(page, 0, 420, 600);
  await page.waitForTimeout(400);
  const r = await saveAs("signed.pdf");
  expect(r.pages[0]?.annots.filter((x) => x[0] === "Stamp")).toHaveLength(2);
});

test("redaction: the saved copy no longer holds the words", async () => {
  await open("tricky.pdf");
  await mode("Redact");
  await page.getByLabel("Word or name to mark").fill("Quillfeather");
  await button("Mark all").click();
  await expect(toast(/^Marked \d+ matches/)).toBeVisible();
  await drag(page, 0, [72, 380], [272, 542]);
  await answer(page, out("tricky redacted.pdf"));
  await button("Save redacted copy…").click();
  const d = page.getByRole("dialog");
  await expect(d).toContainText("Redacted copy saved and checked", { timeout: 30_000 });
  await expect(d).toContainText("0 characters left under");
  const r = read(out("tricky redacted.pdf"));
  const all = r.pages.map((p) => p.text).join("\n");
  expect(all).not.toContain("Quillfeather");
  expect(all).toContain("This line stays exactly as it is.");
  expect(r.files).toBe(0);
  expect(JSON.stringify(r.meta)).not.toContain("Marta");
  expect(readFileSync(out("tricky redacted.pdf")).includes("Quillfeather")).toBe(false);
  expect(read(out("tricky.pdf")).pages[0]?.text).toContain("Quillfeather");
  await button("Open the copy").click();
  await expect(page.getByRole("tab", { name: "tricky redacted.pdf" })).toBeVisible();
});

test("redaction: personal details are found by pattern, marks can be undone", async () => {
  await open("lease.pdf");
  await mode("Redact");
  await button("Mark personal details").click();
  await expect(page.getByRole("heading", { name: "2 marks" })).toBeVisible();
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("heading", { name: "Marks" })).toBeVisible();
});

// ---- making files safe to hand over

test("check: says what a file hides, and helps to remove it", async () => {
  await answer(page, out("leaky.pdf"));
  await button(/^Before you send/).click();
  const panel = page.getByRole("complementary", { name: "Options" });
  await expect(panel).toContainText("3 problems to fix before you send this", { timeout: 20_000 });
  await expect(panel).toContainText("Marta Quillfeather");
  await expect(panel).toContainText("Previous rent: 1,310.00 a month");
  await expect(panel).toContainText("inventory.csv");
  await expect(panel).toContainText("Priya Raman");
  await button("Mark for redaction").click();
  await answer(page, out("leaky clean.pdf"));
  await button("Save redacted copy…").click();
  const d = page.getByRole("dialog");
  await expect(d).toContainText("Redacted copy saved and checked", { timeout: 30_000 });
  await answer(page, out("leaky record.pdf"));
  await button("Save a record…").click();
  await expect.poll(() => existsSync(out("leaky record.pdf")), { timeout: 15_000 }).toBe(true);
  const record = read(out("leaky record.pdf"))
    .pages.map((p) => p.text)
    .join("\n");
  expect(record).toContain("Redaction record");
  expect(record).toContain("leaky clean.pdf");
  expect(record).not.toContain("Quillfeather");
  const bytes = readFileSync(out("leaky clean.pdf"));
  expect(read(out("leaky clean.pdf")).pages[0]?.text).not.toMatch(/Quillfeather|GB82|raise the deposit/);
  expect(bytes.toString("latin1").match(/startxref/g)).toHaveLength(1);
});

test("check: hidden details go for free, and a clean file says so", async () => {
  await open("leaky.pdf");
  await page.keyboard.press("Control+k");
  await page.keyboard.type("hidden content");
  await page.keyboard.press("Enter");
  const panel = page.getByRole("complementary", { name: "Options" });
  await expect(panel).toContainText("earlier versions still inside", { timeout: 20_000 });
  await button("Remove hidden details").click();
  await expect(toast("Hidden details removed")).toBeVisible();
  const saved = await saveAs("leaky tidy.pdf");
  expect(saved.files).toBe(0);
  expect(JSON.stringify(saved.meta)).not.toContain("Priya");
  await expect(panel).toContainText("1 problem to fix", { timeout: 20_000 });
  await expect(panel).not.toContainText("earlier version");
  await open("lease.pdf");
  await page.keyboard.press("Alt+7");
  await expect(panel).toContainText("No hidden text was found", { timeout: 20_000 });
});

test("many files: find, choose, redact, scans included, with a record", async () => {
  await button(/^Before you hand over/).click();
  await answer(
    page,
    ["lease", "tricky", "letter", "locked"].map((n) => out(`${n}.pdf`)),
  );
  await button("Add files…").last().click();
  await expect(page.getByRole("heading", { name: "4 files" })).toBeVisible();
  await page.getByLabel("Names and words, one on each line").fill("Marta Quillfeather\nMarta");
  await page.getByLabel("Bank accounts (IBAN)").check();
  await page.getByLabel("Email addresses").check();
  await button("Find them").click();
  const mine = page.getByRole("checkbox", { name: "Remove Marta Quillfeather" });
  await expect(mine).toBeChecked({ timeout: 60_000 });
  await expect(page.getByText("Read from a picture").first()).toBeVisible();
  await page.getByRole("checkbox", { name: "Remove office@example.com" }).uncheck();
  mkdirSync(out("many"));
  await answer(page, out("many"));
  await button(/^Choose a folder for the copies/).click();
  await button("Save 4 redacted copies").click();
  await expect(toast("Saved 3 of 4 redacted copies")).toBeVisible({ timeout: 90_000 });
  await expect(page.getByText("This PDF needs a password.")).toBeVisible();
  const names = readdirSync(out("many")).sort();
  expect(names).toEqual(["Redaction record.pdf", "lease redacted.pdf", "letter redacted.pdf", "tricky redacted.pdf"]);
  for (const n of ["lease", "tricky"]) {
    const r = read(out(`many/${n} redacted.pdf`));
    expect(r.pages.map((p) => p.text).join("\n")).not.toMatch(/Quillfeather|marta/i);
  }
  await button("Open the record").click();
  await expect(page.locator('[data-page="0"]')).toContainText("Redaction record");
});

// ---- two versions

test("compare: a new draft shows what truly changed, decisions stay, and the list saves", async () => {
  await button(/^Before you sign/).click();
  await answer(page, [out("draft-1.pdf")]);
  await button(/^Choose file.*old version$/).click();
  await expect(page.getByRole("region", { name: "Old version" })).toContainText("draft-1.pdf");
  await answer(page, [out("draft-2.pdf")]);
  await button(/^Choose file.*new version$/).click();
  const list = page.getByRole("listbox", { name: "Changes" });
  await expect(list).toBeVisible({ timeout: 30_000 });
  await expect(list.getByRole("option").first()).toContainText("£1,540");
  await expect(list.getByRole("option").first()).toContainText("Amount");
  await button("Raise it").click();
  await page.getByLabel("Note about this change").fill("We agreed on 1,450");
  // The keyboard alone walks through the changes, and both pages follow.
  await list.focus();
  await page.keyboard.press("ArrowDown");
  await expect(list.getByRole("option").nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("F7");
  await expect(list.getByRole("option").nth(2)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("End");
  await expect(
    page
      .getByRole("document", { name: /^New version/ })
      .locator("[data-change]")
      .last(),
  ).toBeInViewport();
  await answer(page, out("changes.pdf"));
  await button("Save list as PDF…").click();
  await expect(toast("List of changes saved")).toBeVisible();
  const text = read(out("changes.pdf"))
    .pages.map((p) => p.text)
    .join("\n");
  expect(text).toMatch(/1\. To raise: Changed \(amount\)/);
  expect(text).toContain("We agreed on 1,450");
  // The same two files again bring the decision back.
  await button("Compare others").click();
  await answer(page, [out("draft-1.pdf")]);
  await button(/^Choose file.*old version$/).click();
  await expect(page.getByRole("region", { name: "Old version" })).toContainText("draft-1.pdf");
  await answer(page, [out("draft-2.pdf")]);
  await button(/^Choose file.*new version$/).click();
  await expect(page.getByText("1 to raise, 0 fine")).toBeVisible({ timeout: 30_000 });
});

test("compare: an open document against its own file says nothing changed", async () => {
  await open("lease.pdf");
  await page.keyboard.press("Control+Shift+d");
  await expect(page.getByRole("region", { name: "New version" })).toContainText("lease.pdf");
  await answer(page, [out("lease.pdf")]);
  await button(/^Choose file.*old version$/).click();
  await expect(page.getByRole("heading", { name: "The two versions say the same" })).toBeVisible({ timeout: 30_000 });
});

// ---- the three jobs without a mouse

/** Tab, or Shift+Tab, until the control with this name has the focus. */
async function tabTo(name: RegExp, back = false) {
  for (let i = 0; i < 90; i++) {
    await page.keyboard.press(back ? "Shift+Tab" : "Tab");
    const at = await page.evaluate(() => {
      const e = document.activeElement as HTMLElement;
      const label = (e as HTMLInputElement).labels?.[0]?.textContent;
      return `${e.getAttribute("aria-label") ?? label ?? e.textContent ?? ""}`;
    });
    if (name.test(at)) return;
  }
  throw new Error(`Tab never reached ${name}`);
}

test("keyboard alone: compare and raise, check and redact, redact many", async () => {
  test.setTimeout(240_000);
  const key = (k: string) => page.keyboard.press(k);
  // Compare, raise the first change with a note, save the list.
  await key("Control+Shift+d");
  await answer(page, [out("draft-1.pdf")]);
  await tabTo(/^Choose file.*old version$/);
  await key("Enter");
  await expect(page.getByRole("region", { name: "Old version" })).toContainText("draft-1.pdf");
  await answer(page, [out("draft-2.pdf")]);
  await tabTo(/^Choose file.*new version$/);
  await key("Enter");
  await expect(page.getByRole("listbox", { name: "Changes" })).toBeVisible({ timeout: 30_000 });
  await key("F7");
  await tabTo(/^Raise it/);
  await key("Space");
  await tabTo(/^Note about this change/);
  await page.keyboard.type("Why did this change?");
  await answer(page, out("keys changes.pdf"));
  await tabTo(/^Save list as PDF/);
  await key("Enter");
  await expect(toast("List of changes saved")).toBeVisible();
  expect(
    read(out("keys changes.pdf"))
      .pages.map((p) => p.text)
      .join("\n"),
  ).toContain("Why did this change?");
  // Check a letter, mark what it hides, save a clean copy.
  await answer(page, [out("leaky.pdf")]);
  await key("Control+o");
  await expect(page.getByRole("tab", { name: "leaky.pdf" })).toBeVisible();
  await key("Control+Shift+k");
  await expect(page.getByText("problems to fix before you send this")).toBeVisible({ timeout: 20_000 });
  await tabTo(/^Mark for redaction$/);
  await key("Enter");
  await answer(page, out("keys clean.pdf"));
  await tabTo(/^Save redacted copy/);
  await key("Enter");
  await expect(page.getByRole("dialog")).toContainText("Redacted copy saved and checked", { timeout: 30_000 });
  expect(read(out("keys clean.pdf")).pages[0]?.text).not.toMatch(/Quillfeather/);
  await key("Escape");
  await expect(page.getByRole("dialog")).toBeHidden();
  // The same name out of two files.
  await key("Control+Shift+m");
  await answer(page, [out("lease.pdf"), out("tricky.pdf")]);
  await tabTo(/^Add files/);
  await key("Enter");
  await expect(page.getByRole("heading", { name: "2 files" })).toBeVisible();
  await tabTo(/^Names and words/);
  await page.keyboard.type("Quillfeather");
  await tabTo(/^Find them$/);
  await key("Enter");
  await expect(page.getByRole("checkbox", { name: "Remove Quillfeather" })).toBeChecked({ timeout: 60_000 });
  mkdirSync(out("many keys"));
  await answer(page, out("many keys"));
  await tabTo(/^Choose a folder/);
  await key("Enter");
  await tabTo(/^Save 2 redacted copies$/);
  await key("Enter");
  await expect(toast("Saved 2 redacted copies")).toBeVisible({ timeout: 60_000 });
});

// ---- after a crash

test("work from a crashed run is offered back and opens as unsaved", async () => {
  const kept = resolve(".fixtures/e2e-data/recovery");
  mkdirSync(kept, { recursive: true });
  copyFileSync(out("lease.pdf"), resolve(kept, "1a2b-7.pdf"));
  const left = { name: "Lease draft.pdf", path: out("rescued target.pdf"), when: Math.floor(Date.now() / 1000) - 60 };
  writeFileSync(resolve(kept, "1a2b-7.json"), JSON.stringify(left));
  await page.reload();
  const d = page.getByRole("dialog");
  await expect(d).toContainText("Your unsaved work was kept");
  await button("Decide later").click();
  await button("Look at it").click();
  await button("Open it").click();
  await expect(page.getByRole("tab", { name: "Lease draft.pdf" })).toBeVisible();
  await expect(d).toBeHidden();
  expect(existsSync(resolve(kept, "1a2b-7.pdf"))).toBe(false);
  await expect.poll(() => readdirSync(kept).length, { timeout: 12_000 }).toBe(2); // Held again under this run until it is saved.
  await page.keyboard.press("Control+s");
  await expect(toast(/^Saved/)).toBeVisible();
  expect(existsSync(out("rescued target.pdf"))).toBe(true);
  await expect.poll(() => readdirSync(kept).length, { timeout: 12_000 }).toBe(0);
});

// ---- printing. Real jobs go only to the virtual printer; troubles come from pretend printers.

const VIRTUAL = "Microsoft Print to PDF";
const PRETEND = resolve(".fixtures/e2e-data/standin-printers.json");
const pretend = (p: object) => writeFileSync(PRETEND, JSON.stringify(p));
const sheet = () => page.getByRole("dialog");
const pick = async (label: string, option: string) => {
  await sheet().getByRole("combobox", { name: label }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
};
async function printTo(name: string) {
  // Nothing here may reach a printer that uses paper.
  await expect(sheet().getByRole("combobox", { name: "Printer" })).toHaveText(VIRTUAL);
  await answer(page, out(name));
  await button("Print to a file…").click();
  await expect(toast("Printed to a file")).toBeVisible({ timeout: 60_000 });
  return read(out(name));
}

test("print: every way in, live preview, options and a real job", async () => {
  await open("lease.pdf");
  await button("Print").click();
  await expect(sheet()).toContainText("6 pages", { timeout: 10_000 });
  await page.keyboard.press("Escape");
  await expect(sheet()).toBeHidden();
  await page.keyboard.press("Control+k");
  await page.keyboard.type("print");
  await page.keyboard.press("Enter");
  await expect(sheet().getByRole("heading", { name: "Print" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet()).toBeHidden();
  await button("Main menu").click();
  await page.getByRole("menuitem", { name: /^Print…/ }).click();
  await expect(sheet().getByRole("heading", { name: "Print" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(sheet()).toBeHidden();

  await page.keyboard.press("Control+p");
  await pick("Printer", VIRTUAL);
  await pick("Paper", "A4");
  const shown = sheet().locator("[data-preview]");
  await expect(shown).toHaveAttribute("data-preview", "0");
  const tall = await shown.boundingBox();
  await pick("Orientation", "Sideways");
  await expect.poll(async () => ((await shown.boundingBox())?.width ?? 0) / ((await shown.boundingBox())?.height ?? 1)).toBeGreaterThan(1);
  await pick("Orientation", "Follow each page");
  await expect.poll(async () => (await shown.boundingBox())?.height).toBe(tall?.height);

  await button("Range").click();
  await sheet().getByLabel("Page range").fill("9");
  await expect(sheet()).toContainText("Use numbers from 1 to 6");
  await expect(button("Print to a file…")).toBeDisabled();
  await sheet().getByLabel("Page range").fill("2-6");
  await pick("Odd or even", "Even pages only");
  await expect(sheet()).toContainText("3 pages");
  await expect(shown).toHaveAttribute("data-preview", "1");
  await button("Next printed page").click();
  await expect(shown).toHaveAttribute("data-preview", "3");
  await button("Grey").click();
  await expect(shown.locator("img")).toHaveCSS("filter", "grayscale(1)");
  await pick("Size", "Custom scale");
  const full = await shown.locator("img").boundingBox();
  await sheet().getByLabel("Scale").fill("50");
  await expect.poll(async () => (await shown.locator("img").boundingBox())?.width).toBeCloseTo((full?.width ?? 0) / 2, 0);
  const r = await printTo("lease printed.pdf");
  expect(r.count).toBe(3);
  expect(Math.round(r.pages[0]?.w ?? 0)).toBe(595);
  // The next print starts from the same choices, but from all pages and one copy.
  await page.keyboard.press("Control+p");
  await expect(sheet()).toContainText("6 pages");
  await expect(button("Grey")).toHaveAttribute("aria-pressed", "true");
  await button("Colour").click();
  await pick("Size", "Fit to paper");
  await sheet().getByLabel("Copies").fill("2");
  await expect(sheet()).toContainText("2 copies of 6 pages");
  expect((await printTo("lease twice.pdf")).count).toBe(12);
});

test("print: marks that are not applied give a warning first and never look final", async () => {
  await open("tricky.pdf");
  await mode("Redact");
  await page.getByLabel("Word or name to mark").fill("Quillfeather");
  await button("Mark all").click();
  await expect(toast(/^Marked \d+ matches/)).toBeVisible();
  await page.keyboard.press("Control+p");
  await expect(sheet()).toContainText(/\d+ redaction marks are not applied/);
  await expect(sheet().locator("[data-preview] img")).toBeVisible();
  await expect(button("Print to a file…")).toBeDisabled();
  await button("Go back and redact").click();
  await expect(sheet()).toBeHidden();
  await page.keyboard.press("Control+p");
  await sheet().getByRole("switch", { name: "Print the words anyway" }).click();
  await expect(button("Print to a file…")).toBeEnabled();
  await printTo("tricky printed.pdf");
});

test("print: a protected file refuses, and says why", async () => {
  await open("form.pdf");
  await mode("Tools");
  await button(/^Protect/).click();
  await page.getByLabel("Password to open").fill("");
  await page.getByRole("switch", { name: /print/i }).click();
  await answer(page, out("no printing.pdf"));
  await button("Save protected copy…").click();
  await expect.poll(() => existsSync(out("no printing.pdf"))).toBe(true);
  await open("no printing.pdf");
  await page.keyboard.press("Control+p");
  await expect(sheet()).toContainText("The author of this PDF does not allow printing.");
  await expect(button("Print")).toHaveCount(0);
});

test("print: no printer, a printer that is offline, a failed job and a stopped one", async () => {
  try {
    await open("lease.pdf");
    pretend({ names: [] });
    await page.keyboard.press("Control+p");
    await expect(sheet()).toContainText("No printer is set up");
    pretend({ names: ["Pretend Office"], trouble: "offline" });
    await button("Look again").click();
    await expect(sheet()).toContainText("This printer is offline.");
    await pick("Sides", "Both sides, turn on the long edge");
    await expect(sheet()).toContainText("6 pages on 3 sheets");
    await page.keyboard.press("Escape");

    pretend({ names: ["Pretend Office"], breaksAt: 3 });
    await page.keyboard.press("Control+p");
    await sheet().getByRole("button", { name: "Print", exact: true }).click();
    await expect(toast("The printer did not accept the job.")).toBeVisible({ timeout: 20_000 });
    pretend({ names: ["Pretend Office"], slowMs: 700 });
    await button("Try again").click();
    await sheet().getByRole("button", { name: "Print", exact: true }).click();
    await expect(page.getByText(/\d of 6 · Page \d/)).toBeVisible();
    await button("Stop").click();
    await expect(toast("Printing stopped")).toBeVisible({ timeout: 10_000 });
    pretend({ names: ["Pretend Office"] });
    await page.keyboard.press("Control+p");
    await sheet().getByRole("button", { name: "Print", exact: true }).click();
    await expect(toast("Sent to Pretend Office")).toBeVisible({ timeout: 20_000 });
  } finally {
    rmSync(PRETEND, { force: true });
  }
});

test("edit text: a line changes in its own font, a missing letter is explained", async () => {
  await open("lease.pdf");
  await mode("Edit text");
  await button("Edit: Harrow & Vane Lettings").click();
  await page.getByLabel("Edit text", { exact: true }).fill("Harrow & Vane Rentals");
  await page.keyboard.press("Enter");
  await expect(button("Edit: Harrow & Vane Rentals")).toBeVisible();
  await button("Edit: Marta Quillfeather").click();
  await page.getByLabel("Edit text", { exact: true }).fill("Zoë Żółć");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toContainText("missing some letters");
  await button("Use a similar font").click();
  await expect(button("Edit: Zoë Żółć")).toBeVisible();
  const r = await saveAs("edited.pdf");
  expect(r.pages[0]?.text).toContain("Harrow & Vane Rentals");
  expect(r.pages[0]?.text).toContain("Zoë Żółć");
  expect(r.pages[0]?.text).not.toContain("Quillfeather");
});

test("organise: drag sheets, turn, duplicate, delete, insert, undo", async () => {
  await open("lease.pdf");
  await mode("Organise");
  const s = (i: number) => page.locator(`[data-sheet="${i}"]`);
  await s(3).click();
  await s(4).click({ modifiers: ["Control"] });
  const [from, to] = [await s(3).boundingBox(), await s(0).boundingBox()];
  if (!from || !to) throw new Error("no sheets");
  await page.mouse.move(from.x + 80, from.y + 90);
  await page.mouse.down();
  await page.mouse.move(from.x + 40, from.y + 80, { steps: 5 });
  await page.mouse.move(to.x + 12, to.y + 100, { steps: 8 });
  await page.mouse.up();
  await expect(button("Undo: move 2 pages")).toBeEnabled();
  await page.keyboard.press("Control+r");
  await expect(button(/^Undo: turn/)).toBeEnabled();
  await s(5).click();
  await page.keyboard.press("Control+d");
  await expect(s(6)).toBeVisible();
  await s(2).click();
  await page.keyboard.press("Delete");
  await expect(s(6)).toHaveCount(0);
  await answer(page, [out("form.pdf")]);
  await s(5).click();
  await button("Insert file").click();
  await expect(s(6)).toBeVisible();
  const r = await saveAs("organised.pdf");
  const title = (i: number) => r.pages[i]?.text.match(/\d\. [A-Z][a-z ]+|Rental application/)?.[0]?.trim();
  expect(r.pages.map((_, i) => title(i))).toEqual([
    "4. Care of the property",
    "5. Ending the lease",
    "2. Term and rent",
    "3. Deposit",
    "6. Schedule of contents",
    "6. Schedule of contents",
    "Rental application",
  ]);
  expect(r.pages.map((p) => p.rotation)).toEqual([90, 90, 0, 0, 0, 0, 0]);
  await page.keyboard.press("Control+z");
  await expect(s(6)).toHaveCount(0);
});

test("organise: carry sheets to another document through its tab", async () => {
  await open("form.pdf");
  await open("lease.pdf");
  await mode("Organise");
  const s = page.locator('[data-sheet="1"]');
  await s.click();
  const [b, t] = [await s.boundingBox(), await page.getByRole("tab", { name: "form.pdf" }).boundingBox()];
  if (!b || !t) throw new Error("layout");
  await page.mouse.move(b.x + 80, b.y + 90);
  await page.mouse.down();
  await page.mouse.move(b.x + 60, b.y + 60, { steps: 4 });
  await page.mouse.move(t.x + 30, t.y + 12, { steps: 8 });
  await expect(page.getByRole("tab", { name: "form.pdf" })).toHaveAttribute("aria-selected", "true");
  const g = await page.locator('[data-sheet="0"]').boundingBox();
  if (!g) throw new Error("layout");
  await page.mouse.move(g.x + g.width - 6, g.y + 100, { steps: 8 });
  await page.waitForTimeout(100);
  await page.mouse.up();
  await expect(page.locator('[data-sheet="1"]')).toBeVisible();
  const r = await saveAs("carried.pdf");
  expect(r.pages[1]?.text).toContain("2. Term and rent");
});

test("organise: extract, split and merge", async () => {
  await open("lease.pdf");
  await mode("Organise");
  await page.locator('[data-sheet="2"]').click();
  await answer(page, out("page3.pdf"));
  await button("Extract").click();
  await expect(toast("Saved 1 page to a new PDF")).toBeVisible();
  expect(read(out("page3.pdf")).count).toBe(1);
  await button("Split").click();
  await page.getByRole("dialog").getByText("Page ranges").click();
  await page.getByLabel("Ranges").fill("1-2, 9");
  await expect(page.getByText(/Use numbers from 1 to 6/)).toBeVisible();
  await page.getByLabel("Ranges").fill("1-2, 3-6");
  await answer(page, out(""));
  await button("Choose folder and split…").click();
  await expect(toast("Saved 2 files")).toBeVisible();
  await page.keyboard.press("Control+Shift+H");
  await button(/^Merge PDFs/).click();
  await answer(page, [out("form.pdf"), out("lease.pdf")]);
  await button("Add PDFs…").click();
  await button("Merge 2 files").click();
  await expect(page.getByRole("tab", { name: "form merged.pdf" })).toBeVisible();
  expect((await saveAs("merged.pdf")).count).toBe(7);
});

test("tools: compress, protect, watermark, numbers, hidden details", async () => {
  await open("tricky.pdf");
  await mode("Tools");
  await button(/^Compress/).click();
  await answer(page, out("small.pdf"));
  await button("Save smaller copy…").click();
  await expect(toast(/ is now /)).toBeVisible();
  expect(statSync(out("small.pdf")).size).toBeLessThan(statSync(out("tricky.pdf")).size);
  await button("Back to all tools").click();
  await button(/^Protect/).click();
  await page.getByRole("textbox", { name: "Password to open" }).fill("quiet harbour");
  await expect(button("Save protected copy…")).toBeDisabled();
  await page.getByLabel("Type it again").fill("quiet harbour");
  await answer(page, out("protected.pdf"));
  await button("Save protected copy…").click();
  await expect(toast("Saved a protected copy")).toBeVisible();
  expect(read(out("protected.pdf"), "quiet harbour")).toMatchObject({ locked: true, count: 2 });
  await button("Back to all tools").click();
  await button(/^Watermark/).click();
  await page.getByLabel("Text", { exact: true }).fill("COPY ONLY");
  await button("Add watermark").click();
  await expect(button("Undo: watermark").or(button(/^Undo: .*watermark/))).toBeEnabled();
  await button("Back to all tools").click();
  await button(/^Page numbers/).click();
  await button("Add page numbers").click();
  await expect(button(/^Undo: .*number/)).toBeEnabled();
  await button("Back to all tools").click();
  await button(/^Check before sending/).click();
  await expect(page.getByText("Tenancy file for Marta Quillfeather")).toBeVisible();
  await button("Remove hidden details").click();
  await expect(toast("Hidden details removed")).toBeVisible();
  const r = await saveAs("tooled.pdf");
  expect(r.pages[0]?.text).toContain("COPY ONLY");
  expect(r.pages[1]?.text).toContain("Page 2 of 2");
  expect(r.files).toBe(0);
  expect(JSON.stringify(r.meta)).not.toContain("Marta");
});

test("tools: recognise text in a scan, then find it", async () => {
  await open("scan.pdf");
  await mode("Tools");
  await button(/^Recognise text/).click();
  await button("Recognise text").last().click();
  await expect(toast(/^Read \d+ words on 1 page/)).toBeVisible({ timeout: 30_000 });
  await page.keyboard.press("Control+f");
  await page.getByLabel("Find text").fill("north roof");
  await page.keyboard.press("Enter");
  await expect(page.getByText("1 of 1", { exact: true })).toBeVisible();
  expect((await saveAs("searchable.pdf")).pages[0]?.text).toContain("committee");
});

test("tools: pictures and text out, pictures in", async () => {
  await open("lease.pdf");
  await mode("Tools");
  await button(/^Export pictures/).click();
  await page.getByRole("textbox", { name: "Pages" }).fill("1-2");
  await answer(page, out(""));
  await button("Choose folder and save…").click();
  await expect(toast("Saved 2 pictures")).toBeVisible();
  const pics = readdirSync(out("")).filter((f) => f.endsWith(".png"));
  expect(pics).toHaveLength(2);
  await button("Back to all tools").click();
  await button(/^Export text/).click();
  await answer(page, out("lease.txt"));
  await button("Save text…").click();
  await expect(toast(/^Saved .* characters/)).toBeVisible();
  expect(readFileSync(out("lease.txt"), "utf8")).toContain("Marta Quillfeather");
  await page.keyboard.press("Control+Shift+H");
  await button(/^PDF from pictures/).click();
  await answer(
    page,
    pics.map((p) => out(p)),
  );
  await button("Add pictures…").click();
  await button("Make PDF").click();
  await expect(page.locator("[data-page] img").first()).toBeVisible();
  const r = await saveAs("from pictures.pdf");
  expect(r.count).toBe(2);
  expect(r.pages[0]).toMatchObject({ w: 595, h: 842 });
});

test("batch: several steps on several files, one of them broken", async () => {
  await page.keyboard.press("Control+Shift+B");
  await answer(page, [out("lease.pdf"), out("form.pdf"), out("broken.pdf"), out("locked.pdf")]);
  await button("Add files…").click();
  for (const step of ["Watermark", "Page numbers", "Compress"]) {
    await button("Add step").click();
    await page.getByRole("menuitem", { name: step }).click();
  }
  mkdirSync(out("batch"));
  await answer(page, out("batch"));
  await button(/^Choose a folder for the results/).click();
  await button("Run on 4 files").click();
  await expect(toast(/^Finished 2 of 4 files/)).toBeVisible({ timeout: 15_000 });
  const done = readdirSync(out("batch"));
  expect(done).toHaveLength(2);
  expect(read(out(`batch/${done.find((d) => d.startsWith("lease"))}`)).pages[0]?.text).toContain("DRAFT");
});

test("files: locked, broken, changed on disk, unsaved", async () => {
  await answer(page, [out("locked.pdf")]);
  await page.keyboard.press("Control+o");
  await page.getByRole("textbox", { name: "Password" }).fill("wrong");
  await page.keyboard.press("Enter");
  await expect(page.getByText("That password does not open this PDF.", { exact: false })).toBeVisible();
  await page.getByRole("textbox", { name: "Password" }).fill("open sesame");
  await page.keyboard.press("Enter");
  await expect(page.locator('[data-page="0"]')).toContainText("Parties and property");
  await answer(page, [out("broken.pdf"), out("rotated.pdf")]);
  await page.keyboard.press("Control+o");
  await expect(page.getByText(/damaged|cannot be read|could not be read/i).first()).toBeVisible();
  await expect(page.getByText("“broken.pdf” did not open.")).toBeVisible();
  await expect(page.getByRole("tab", { name: "rotated.pdf", exact: true })).toBeVisible();
  await expect(page.locator("[data-page] img").first()).toBeVisible();
  await page.keyboard.press("Control+Shift+R");
  await expect(button(/^Undo: turn/)).toBeEnabled();
  writeFileSync(out("rotated.pdf"), readFileSync(fixture("lease.pdf")));
  await page.keyboard.press("Control+s");
  await expect(page.getByRole("dialog")).toContainText("Another program changed this file");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+w");
  await expect(page.getByRole("dialog")).toContainText("Save changes to “rotated.pdf”?");
  await button("Don’t save").click();
  await expect(page.getByRole("tab", { name: "rotated.pdf" })).toHaveCount(0);
});

test("keyboard: palette, shortcuts sheet, copying text", async () => {
  await open("lease.pdf");
  await page.keyboard.press("Control+k");
  await page.keyboard.type("last page");
  await page.keyboard.press("Enter");
  await expect(page.getByLabel("Page number")).toHaveValue("6");
  await page.keyboard.press("F1");
  await expect(page.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+Home");
  await page.evaluate(() => {
    const w = window as unknown as { copied: string };
    navigator.clipboard.writeText = async (t: string) => {
      w.copied = t;
    };
  });
  await drag(page, 0, [170, 126], [290, 126]);
  await page.keyboard.press("Control+c");
  await expect.poll(() => page.evaluate(() => (window as unknown as { copied: string }).copied)).toContain("Lettings");
});

test("settings: theme, author and export survive a restart of the page", async () => {
  await page.keyboard.press("Control+,");
  await page.getByRole("dialog").getByText("Dark", { exact: true }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.getByLabel("Name", { exact: true }).fill("Office");
  await answer(page, out("export.json"));
  await button("Export…").click();
  await expect(toast(/^Exported your settings/)).toBeVisible();
  expect(existsSync(out("export.json"))).toBe(true);
  await fresh(page);
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(page.getByText("lease.pdf").first()).toBeVisible();
  await page.keyboard.press("Control+,");
  await page.getByRole("dialog").getByText("System", { exact: true }).click();
});

test("signature: a photo of a signature is imported without its white paper", async () => {
  const photo = out("ink.png");
  execFileSync("python", [
    "-c",
    "import sys;from PIL import Image,ImageDraw as D;i=Image.new('RGB',(600,200),'white');D.Draw(i).line([(40,150),(200,40),(330,160),(560,60)],fill=(20,40,120),width=9);i.save(sys.argv[1])",
    photo,
  ]);
  await open("form.pdf");
  await mode("Fill & sign");
  await button("Create a signature").or(button("New signature")).first().click();
  await page.getByRole("dialog").getByText("Import", { exact: true }).click();
  await page.locator("input[type=file]").setInputFiles(photo);
  await expect(page.getByAltText("Imported signature")).toBeVisible();
  await button("Save and place").click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await click(page, 0, 300, 450);
  await expect(button(/^Undo: /)).toBeEnabled();
  const r = await saveAs("signed-photo.pdf");
  expect(r.pages[0]?.annots.filter((x) => x[0] === "Stamp")).toHaveLength(1);
});

test("a long job can be stopped and leaves the document as it was", async () => {
  copyFileSync(".fixtures/thousand.pdf", out("thousand.pdf"));
  await open("thousand.pdf");
  await mode("Tools");
  await button(/^Recognise text/).click();
  await page.getByRole("switch", { name: /already have text/ }).click();
  await button("Recognise text").last().click();
  const stop = button("Stop");
  await expect(stop).toBeVisible();
  await page.waitForTimeout(800);
  await stop.click();
  await expect(stop).toBeHidden({ timeout: 10_000 });
  await expect(button(/^Undo/).first()).toBeDisabled();
});
