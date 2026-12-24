# SPDX-License-Identifier: AGPL-3.0-only
# Copyright (C) 2026 Waseem Anjum
# Cold start, idle memory and window memory of the release program. Does not install anything.
$root = Split-Path $PSScriptRoot; $exe = "$root\src-tauri\target\release\paperwright.exe"
$env:PAPERWRIGHT_DATA_DIR = "$root\.fixtures\release-data"; $env:WEBVIEW2_USER_DATA_FOLDER = "$root\.fixtures\release-webview"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
Get-CimInstance Win32_Process -Filter "Name='paperwright.exe'" | Where-Object ExecutablePath -eq $exe | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }; Start-Sleep 1
foreach ($d in $env:PAPERWRIGHT_DATA_DIR, $env:WEBVIEW2_USER_DATA_FOLDER) { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Win { public struct R { public int L, T, Rt, B; }
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
 delegate bool Each(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(Each e, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
 // Not Process.MainWindowHandle: early on that is the toolkit's own 22 pixel helper window.
 public static IntPtr Main(int pid) { IntPtr f = IntPtr.Zero; EnumWindows((h, l) => { uint p; R r; GetWindowThreadProcessId(h, out p);
  if (p == pid && IsWindowVisible(h) && GetWindowRect(h, out r) && r.Rt - r.L > 500) { f = h; return false; } return true; }, IntPtr.Zero); return f; } }
'@
function Start-App {
  $t = [Diagnostics.Stopwatch]::StartNew(); $p = Start-Process $exe -PassThru
  do { Start-Sleep -Milliseconds 10; $h = [Win]::Main($p.Id) } until ($h -ne 0 -or $t.ElapsedMilliseconds -gt 20000)
  [pscustomobject]@{ P = $p; H = $h; Ms = $t.ElapsedMilliseconds }
}
function Get-Tree($id) { $all = Get-CimInstance Win32_Process; $ids = @($id); do { $n = $ids.Count; $ids += $all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object ProcessId } while ($ids.Count -gt $n); $ids }
function Read-Rect($h) { $r = New-Object Win+R; [void][Win]::GetWindowRect($h, [ref]$r); "$($r.L),$($r.T) $($r.Rt - $r.L)x$($r.B - $r.T)" }
$a = Start-App; "first start ever: $($a.Ms) ms"; Start-Sleep 12
$ids = Get-Tree $a.P.Id
$w = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object IDProcess -in $ids | Measure-Object WorkingSetPrivate -Sum).Sum / 1MB
"idle: $($ids.Count) processes, private memory {0:n0} MB, program alone {1:n0} MB" -f $w, ((Get-Process -Id $a.P.Id).PrivateMemorySize64 / 1MB)
[void][Win]::SetWindowPos($a.H, 0, 140, 90, 1180, 760, 0x14); Start-Sleep 1
"moved to $(Read-Rect $a.H)"; [void][Win]::PostMessageW($a.H, 0x10, 0, 0); "closed: $($a.P.WaitForExit(8000))"
foreach ($i in 1..3) {
  Start-Sleep 2; $b = Start-App; "start $($i): $($b.Ms) ms, window $(Read-Rect $b.H)"
  if ($i -lt 3) { Start-Sleep 2; [void][Win]::PostMessageW($b.H, 0x10, 0, 0); [void]$b.P.WaitForExit(8000) } else { "left running as $($b.P.Id)" }
}
