// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
/** Every main screen against the WCAG 2.2 A and AA rules of axe-core, in both themes, and a walk with the keyboard. */
import { appendFileSync, copyFileSync, mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, expect, type Page, test } from "@playwright/test";
import { answer, attach, fresh, out } from "./app";

const axe = readFileSync(resolve("node_modules/axe-core/axe.min.js"), "utf8");
const log = resolve(".fixtures/axe.txt");
let browser: Browser;
let page: Page;

test.beforeAll(async () => {
  mkdirSync(out(""), { recursive: true });
  for (const f of ["lease", "form", "leaky", "draft-1", "draft-2"])
    copyFileSync(resolve("src-tauri/tests/fixtures", `${f}.pdf`), out(`${f}.pdf`));
  ({ browser, page } = await attach());
  page.setDefaultTimeout(5_000);
});
test.afterAll(async () => {
  await page.emulateMedia({ colorScheme: null, forcedColors: null });
  await browser.close();
});

const button = (name: string | RegExp) => page.getByRole("button", { name, exact: true });
async function open(name: string) {
  await answer(page, [out(name)]);
  await page.keyboard.press("Control+o");
  await expect(page.locator("[data-page] img").first()).toBeVisible();
}
const mode = (n: number, name: string) => async () => {
  await open(name);
  await page.keyboard.press(`Alt+${n}`);
};
const dialog = (keys: string) => async () => {
  await open("lease.pdf");
  await page.keyboard.press(keys);
  await expect(page.getByRole("dialog")).toBeVisible();
};
const compare = async () => {
  await page.keyboard.press("Control+Shift+d");
  await answer(page, [out("draft-1.pdf")]);
  await button(/^Choose file.*old version$/).click();
  await expect(page.getByRole("region", { name: "Old version" })).toContainText("draft-1.pdf");
  await answer(page, [out("draft-2.pdf")]);
  await button(/^Choose file.*new version$/).click();
  await expect(page.getByRole("listbox", { name: "Changes" })).toBeVisible({ timeout: 30_000 });
};
const many = async () => {
  await page.keyboard.press("Control+Shift+m");
  await answer(page, [out("lease.pdf"), out("leaky.pdf")]);
  await button("Add files…").last().click();
  await page.getByLabel("Names and words, one on each line").fill("Marta Quillfeather");
  await button("Find them").click();
  await expect(page.getByRole("checkbox", { name: "Remove Marta Quillfeather" })).toBeVisible({ timeout: 60_000 });
};
const screens: Record<string, () => Promise<unknown>> = {
  start: async () => {},
  read: () => open("lease.pdf"),
  comment: mode(2, "lease.pdf"),
  fill: mode(3, "form.pdf"),
  edit: mode(4, "lease.pdf"),
  redact: mode(5, "lease.pdf"),
  organise: mode(6, "lease.pdf"),
  tools: mode(7, "lease.pdf"),
  check: async () => {
    await mode(7, "leaky.pdf")();
    await button(/^Check before sending/).click();
    await expect(page.getByText("3 problems to fix before you send this")).toBeVisible({ timeout: 20_000 });
  },
  "compare-empty": () => page.keyboard.press("Control+Shift+d"),
  compare,
  many,
  batch: () => page.keyboard.press("Control+Shift+b"),
  settings: dialog("Control+,"),
  shortcuts: dialog("F1"),
  commands: dialog("Control+k"),
  print: dialog("Control+p"),
};

for (const theme of ["light", "dark"] as const)
  for (const [name, go] of Object.entries(screens))
    test(`${theme}: ${name} meets WCAG 2.2 AA rules`, async () => {
      await page.emulateMedia({ colorScheme: theme });
      await fresh(page);
      await go();
      await page.waitForTimeout(400);
      await page.evaluate(axe);
      const bad = await page.evaluate(async () => {
        const a = (
          window as unknown as {
            axe: {
              run(
                c: object,
                o: object,
              ): Promise<{ violations: { id: string; help: string; nodes: { html: string; failureSummary: string }[] }[] }>;
            };
          }
        ).axe;
        const r = await a.run(document, {
          runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] },
        });
        return r.violations.map(
          (v) =>
            `${v.id}: ${v.help} (${v.nodes.length})\n${v.nodes
              .slice(0, 4)
              .map((n) => `   ${n.html.slice(0, 200)}\n   ${n.failureSummary.replace(/\n/g, " ").slice(0, 260)}`)
              .join("\n")}`,
        );
      });
      appendFileSync(log, `${theme} ${name}: ${bad.length ? `\n${bad.join("\n")}` : "clean"}\n`);
      expect(bad).toEqual([]);
    });

test("Tab reaches a visible, focused control on every step and dialogs give focus back", async () => {
  await fresh(page);
  await compare();
  const seen = new Set<string>();
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  for (let i = 0; i < 40; i++) {
    await page.keyboard.press("Tab");
    const at = await page.evaluate(() => {
      const e = document.activeElement as HTMLElement;
      const r = e.getBoundingClientRect();
      const s = getComputedStyle(e);
      return {
        name: `${e.tagName} ${e.getAttribute("aria-label") ?? e.textContent?.slice(0, 40)}`,
        shown: r.width > 0 && r.bottom > 0 && r.top < innerHeight,
        ring: s.outlineStyle !== "none" || e.tagName === "BODY" || !!e.closest("[data-base-ui-focus-guard]"),
      };
    });
    if (at.name.startsWith("BODY")) continue;
    expect(at, at.name).toMatchObject({ shown: true, ring: true });
    seen.add(at.name);
  }
  expect([...seen].join("\n")).toMatch(/Next change[\s\S]*Raise it|Raise it/);
  await button("Main menu").focus();
  await page.keyboard.press("F1");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(button("Main menu")).toBeFocused();
});
