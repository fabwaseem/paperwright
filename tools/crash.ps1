# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# A real crash: edits a document in the running development app, ends that process without warning,
# starts it again and checks that the edit is offered back. Run after tools/e2e.ps1 or restart.ps1.
$root = Split-Path $PSScriptRoot; $exe = "$root\src-tauri\target\debug\paperwright.exe"
if (-not $env:PAPERWRIGHT_DATA_DIR) { $env:PAPERWRIGHT_DATA_DIR = "$root\.fixtures\e2e-data" }
$env:WEBVIEW2_USER_DATA_FOLDER = "$root\.fixtures\webview"; $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
$p = Get-CimInstance Win32_Process -Filter "Name='paperwright.exe'" | Where-Object ExecutablePath -eq $exe
if (@($p).Count -ne 1) { 'start the development app first'; exit 1 }
Set-Content "$root\.fixtures\crash1.js" @'
await page.reload(); await page.getByText("Try the sample lease").click();
await page.locator("[data-page] img").first().waitFor();
await page.keyboard.press("Alt+6"); await page.waitForTimeout(800);
await page.locator("[data-sheet]").first().click(); await page.keyboard.press("Delete");
await page.waitForTimeout(7000); log("edited and waited 7 s");
'@
Set-Content "$root\.fixtures\crash2.js" @'
await page.getByRole("dialog").waitFor({ timeout: 40000 }); log((await page.getByRole("dialog").innerText()).replace(/\n+/g, " | "));
await page.getByRole("button", { name: /^Open/ }).last().click();
await page.locator("[data-page] img").first().waitFor();
log("opened with " + (await page.getByText(/^of \d+$/).innerText()) + " pages, was 7");
'@
Push-Location $root
node tools/look.mjs .fixtures/crash1.js
Stop-Process -Id $p.ProcessId -Force; "ended process $($p.ProcessId), copies kept: $((Get-ChildItem $env:PAPERWRIGHT_DATA_DIR\recovery -Filter *.pdf).Name)"; Start-Sleep 2
Start-Process $exe
for ($i = 0; $i -lt 40; $i++) { try { Invoke-RestMethod http://127.0.0.1:9333/json/version | Out-Null; break } catch { Start-Sleep -Milliseconds 250 } }
Start-Sleep 3
node tools/look.mjs .fixtures/crash2.js
Start-Sleep 1; "copies kept: $((Get-ChildItem $env:PAPERWRIGHT_DATA_DIR\recovery -Filter *.pdf).Name)"
Pop-Location
