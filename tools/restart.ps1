# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Rebuild and restart the development app with its own data folder and test port.
# Stops only the copy built in this folder.
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'src-tauri\target\debug\paperwright.exe'
Get-CimInstance Win32_Process -Filter "Name='paperwright.exe'" | Where-Object ExecutablePath -eq $exe | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
Start-Sleep -Milliseconds 400
Push-Location (Join-Path $root 'src-tauri')
cargo build --no-default-features 2>&1 | Select-Object -Last 40 | Out-String -Width 200
$ok = $LASTEXITCODE -eq 0
Pop-Location
if (-not $ok) { exit 1 }
if (-not $env:PAPERWRIGHT_DATA_DIR) { $env:PAPERWRIGHT_DATA_DIR = Join-Path $root '.fixtures\app' }
$env:WEBVIEW2_USER_DATA_FOLDER = Join-Path $root '.fixtures\webview'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
Start-Process $exe -ArgumentList $args
for ($i = 0; $i -lt 40; $i++) { try { Invoke-RestMethod http://127.0.0.1:9333/json/version | Out-Null; 'ready'; exit 0 } catch { Start-Sleep -Milliseconds 250 } }
'no answer on 9333'; exit 1
