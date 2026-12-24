// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, chromium, type Page } from "@playwright/test";

export const OUT = resolve(".fixtures/e2e");
export const out = (name: string) => resolve(OUT, name);

export function clean() {
  if (existsSync(OUT)) rmSync(OUT, { recursive: true });
  mkdirSync(OUT, { recursive: true });
}

/** Attach to the running app through WebView2's debugging port. */
export async function attach(): Promise<{ browser: Browser; page: Page }> {
  const browser = await chromium.connectOverCDP("http://127.0.0.1:9333");
  const page = browser
    .contexts()[0]
    ?.pages()
    .find((p) => /localhost:1433|tauri/.test(p.url()));
  if (!page) throw new Error("Paperwright is not running with its test port open.");
  // The window remembers its last size, so the tests set their own.
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1320, height: 860, deviceScaleFactor: 1, mobile: false });
  return { browser, page };
}

/**
 * Windows file pickers cannot be driven from a page, so the next picker answers
 * with these paths. Every other call reaches the real program.
 */
export async function answer(page: Page, value: string | string[] | null) {
  await page.evaluate((v) => {
    const w = window as unknown as { __answers?: unknown[] };
    w.__answers = [...(w.__answers ?? []), v];
  }, value);
}

/** Start from the start page with no documents open. */
export async function fresh(page: Page) {
  await page.reload({ timeout: 30_000 });
  await page.getByText("Open PDF", { exact: true }).waitFor({ timeout: 20_000 });
  // Documents outlive a page reload in Rust. Close them once nothing on screen asks for their pages.
  await page.evaluate(async () => {
    const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke(c: string, a: object): Promise<unknown> } })
      .__TAURI_INTERNALS__;
    for (let key = 1; key < 600; key++) await invoke("close_doc", { key });
  });
}

export interface Pdf {
  locked: boolean;
  count: number;
  meta: Record<string, string>;
  permissions: number;
  files: number;
  pages: {
    text: string;
    rotation: number;
    w: number;
    h: number;
    annots: [string, string][];
    fields: Record<string, string>;
    images: number;
  }[];
}
/** What another PDF engine finds in a saved file. */
export function read(file: string, password = ""): Pdf {
  return JSON.parse(
    execFileSync("python", ["-X", "utf8", "-W", "ignore", "tools/read_pdf.py", file, password], { encoding: "utf8" }),
  ) as Pdf;
}

/** Screen position of a spot on a page, in points from the top left corner of an upright A4 page. */
export async function spot(page: Page, n: number, x: number, y: number) {
  const b = await page.locator(`[data-page="${n}"]`).boundingBox();
  if (!b) throw new Error(`Page ${n + 1} is not on screen`);
  return { x: b.x + (x / 595.28) * b.width, y: b.y + (y / 841.89) * b.height };
}
export async function drag(page: Page, n: number, a: [number, number], b: [number, number]) {
  const [p, q] = [await spot(page, n, ...a), await spot(page, n, ...b)];
  await page.mouse.move(p.x, p.y);
  await page.mouse.down();
  await page.mouse.move((p.x + q.x) / 2, (p.y + q.y) / 2, { steps: 5 });
  await page.mouse.move(q.x, q.y, { steps: 5 });
  await page.mouse.up();
}
export async function click(page: Page, n: number, x: number, y: number) {
  const p = await spot(page, n, x, y);
  await page.mouse.click(p.x, p.y);
}
