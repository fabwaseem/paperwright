// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
// Ad hoc look at the running app: node tools/look.mjs <file with an async (page, shot) body>
import { readFileSync } from "node:fs";
import { chromium } from "@playwright/test";
const b = await chromium.connectOverCDP("http://127.0.0.1:9333");
const page = b.contexts()[0].pages()[0];
page.setDefaultTimeout(6000);
const errs = [];
page.on("console", (m) => ["error", "warning"].includes(m.type()) && errs.push(m.text().slice(0, 400)));
page.on("pageerror", (e) => errs.push(`PAGE ${e.message}\n${e.stack?.slice(0, 500)}`));
const shot = (n) => page.screenshot({ path: `.fixtures/shots/${n}.png` });
const run = new Function("page", "shot", "log", `return (async () => {${readFileSync(process.argv[2], "utf8")}\n})()`);
try { await run(page, shot, console.log); } catch (e) { console.log("FAILED", e.message.slice(0, 900)); await shot("failed"); }
if (errs.length) console.log("ERRORS\n" + [...new Set(errs)].join("\n---\n"));
await b.close();
