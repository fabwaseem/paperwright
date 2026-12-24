# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Every static check and unit test. Stops this folder's development app first, because Windows locks its files.
$root = Split-Path $PSScriptRoot
Get-CimInstance Win32_Process -Filter "Name='paperwright.exe'" | Where-Object ExecutablePath -eq (Join-Path $root 'src-tauri\target\debug\paperwright.exe') | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
$web = Start-Job { Set-Location $using:root; pnpm tsc --noEmit 2>&1; "tsc $LASTEXITCODE"; pnpm biome check . 2>&1 | Select-Object -Last 25; "biome $LASTEXITCODE"; pnpm vitest run 2>&1 | Select-Object -Last 12; "vitest $LASTEXITCODE" }
Push-Location (Join-Path $root 'src-tauri')
cargo clippy --all-targets -- -D warnings 2>&1 | Select-Object -Last 40; "clippy $LASTEXITCODE"
cargo test 2>&1 | Select-String "test result|FAILED|panicked|error|1,000" ; "cargo test $LASTEXITCODE"
Pop-Location
Receive-Job $web -Wait -AutoRemoveJob
