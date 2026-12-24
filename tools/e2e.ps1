# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Run the end-to-end tests against the real app with a clean data folder.
# Needs the page server on 1433 (pnpm dev) and Python with pymupdf.
$root = Split-Path $PSScriptRoot
$data = Join-Path $root '.fixtures\e2e-data'
$env:PAPERWRIGHT_DATA_DIR = $data
Get-CimInstance Win32_Process -Filter "Name='paperwright.exe'" | Where-Object ExecutablePath -eq (Join-Path $root 'src-tauri\target\debug\paperwright.exe') | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Start-Sleep -Milliseconds 500
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
& (Join-Path $PSScriptRoot 'restart.ps1')
if ($LASTEXITCODE) { exit 1 }
Push-Location $root
node node_modules/@playwright/test/cli.js test $args
$code = $LASTEXITCODE
Pop-Location
exit $code
