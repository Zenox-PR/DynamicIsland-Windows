# Project-owned HWND messages only: no physical input, third-party launch or global setting.
param([int]$MeasureSeconds = 60)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$exe = Join-Path $root 'target/release/dynamic-island.exe'
if (Get-Process | Where-Object { $_.Path -like "$root\*" }) { throw 'Project process already active' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SystemChecks {
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr h, uint flags);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr h);
 public static IntPtr Own(string c, int pid) { var h = FindWindow(c, null); uint p; GetWindowThreadProcessId(h, out p); return p == pid ? h : IntPtr.Zero; }
 public static Rect Bounds(IntPtr h) { Rect r; if (!GetWindowRect(h, out r)) throw new Exception("Bounds"); return r; }
 public static void Send(IntPtr h, uint m, int w = 0, int l = 0) { if (h == IntPtr.Zero || !PostMessage(h, m, new IntPtr(w), new IntPtr(l))) throw new Exception("Invalid owned HWND"); }
}
'@
[void][SystemChecks]::SetThreadDpiAwarenessContext([IntPtr](-4))
$dir = Join-Path $root ('artifacts/system-p6/bench-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
[void](New-Item -ItemType Directory -Force -Path $dir)
$env:ISLAND_SETTINGS_PATH = Join-Path $dir 'settings.ini'
$env:ISLAND_SHORTCUTS_PATH = Join-Path $dir 'shortcuts.ini'
$env:ISLAND_DIAGNOSTICS_PATH = Join-Path $dir 'diagnostics.txt'
$checks = [Collections.Generic.List[object]]::new()
$summaries = [Collections.Generic.List[object]]::new()
function Check($name, $valid, $detail = '') { $checks.Add([pscustomobject]@{Test = $name; Passed = [bool]$valid; Detail = $detail }); Write-Output "$name : $valid" }
function Command([int]$id) { [SystemChecks]::Send($h, 0x111, $id); Start-Sleep -Milliseconds 400 }
function WriteSettings([string]$cpu, [string]$memory, [string]$battery, [string]$network) {
  $lines = 'version=6', 'monitor=', 'x=500000', 'y=180000', 'hotkey=none', 'concentration_hotkey=none',
    'media_enabled=false', 'active_page=system', 'timer_enabled=true', 'timer_mode=timer', 'timer_minutes=25',
    'work_minutes=25', 'short_minutes=5', 'long_minutes=15', 'launcher_enabled=true', 'system_enabled=true',
    "system_cpu=$cpu", "system_memory=$memory", "system_battery=$battery", "system_network=$network"
  [IO.File]::WriteAllText($env:ISLAND_SETTINGS_PATH, ($lines -join "`n") + "`n")
}
function Start-Island {
  $script:p = Start-Process $exe -WindowStyle Hidden -PassThru
  for ($i = 0; $i -lt 50; $i++) { $script:h = [SystemChecks]::Own('DynamicIsland.Native.Prototype', $p.Id); if ($h -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 100 }
  if ($h -eq [IntPtr]::Zero) { throw 'Prototype HWND missing' }
  Start-Sleep -Milliseconds 800
}
function Stop-Island { Command 2; if (-not $p.WaitForExit(5000)) { throw 'Normal shutdown timed out' } }
# Threads are counted by name through their count only: the probe worker exists or not.
function Resources { $p.Refresh(); [pscustomobject]@{Gdi = [SystemChecks]::GetGuiResources($p.Handle, 0); User = [SystemChecks]::GetGuiResources($p.Handle, 1); Handles = $p.HandleCount; Threads = $p.Threads.Count } }
function Collect($mode, $width, $height) {
  Start-Sleep -Seconds 3
  $p.Refresh(); $cpu = $p.TotalProcessorTime.TotalSeconds; $watch = [Diagnostics.Stopwatch]::StartNew()
  $rows = [Collections.Generic.List[object]]::new()
  while ($watch.Elapsed.TotalSeconds -lt $MeasureSeconds) {
    Start-Sleep -Seconds 1; $p.Refresh(); if ($p.HasExited) { throw 'Unexpected shutdown' }
    $r = [SystemChecks]::Bounds($h); $scale = [SystemChecks]::GetDpiForWindow($h) / 96.0
    $valid = if ($width -eq 0) { -not [SystemChecks]::IsWindowVisible($h) } else {
      [SystemChecks]::IsWindowVisible($h) -and ($r.Right - $r.Left) -eq [math]::Round($width * $scale) -and ($r.Bottom - $r.Top) -eq [math]::Round($height * $scale) }
    $rows.Add([pscustomobject]@{Cpu = $p.TotalProcessorTime.TotalSeconds; WorkingSet = $p.WorkingSet64; PrivateBytes = $p.PrivateMemorySize64; Handles = $p.HandleCount; Gdi = [SystemChecks]::GetGuiResources($p.Handle, 0); User = [SystemChecks]::GetGuiResources($p.Handle, 1); Valid = $valid })
  }
  $duration = $watch.Elapsed.TotalSeconds
  $summary = [ordered]@{Mode = $mode; Seconds = [math]::Round($duration, 2); Samples = $rows.Count; Valid = @($rows | Where-Object Valid).Count; CpuSeconds = [math]::Round($rows[-1].Cpu - $cpu, 4) }
  foreach ($metric in 'WorkingSet', 'PrivateBytes', 'Handles', 'Gdi', 'User') { $v = $rows | Measure-Object $metric -Minimum -Maximum -Average; $summary[$metric] = @{Min = $v.Minimum; Max = $v.Maximum; Mean = [math]::Round($v.Average) } }
  $summaries.Add([pscustomobject]$summary)
  Check "Measurement $mode kept its expected state" ($summary.Valid -eq $summary.Samples) "$($summary.Valid)/$($summary.Samples), cpu $($summary.CpuSeconds) s"
  # A busy loop once passed every size check: bound the CPU too (2 % of one core).
  Check "Measurement $mode stays idle between refreshes" ($summary.CpuSeconds -le 0.02 * $duration) "cpu $($summary.CpuSeconds) s in $($summary.Seconds) s"
}
$p = $null
try {
  WriteSettings 'true' 'true' 'true' 'true'
  Start-Island
  $closed = Resources
  Command 18; Start-Sleep -Seconds 2
  $open = Resources
  Check 'Probe thread is created only when the page opens' ($open.Threads -gt $closed.Threads) "$($closed.Threads) -> $($open.Threads)"
  if ($MeasureSeconds -gt 0) { Collect 'page-all' 384 168 }
  Command 1; Start-Sleep -Seconds 1
  if ($MeasureSeconds -gt 0) { Collect 'compact-after-page' 172 32 }
  $before = Resources
  for ($i = 0; $i -lt 20; $i++) { Command 1; Command 1 }
  Start-Sleep -Seconds 2
  $after = Resources
  Check 'GDI stable after twenty open and close cycles' ($before.Gdi -eq $after.Gdi) "$($before.Gdi)/$($before.User)/$($before.Handles) -> $($after.Gdi)/$($after.User)/$($after.Handles)"
  Command 1; Command 18; Command 6; Start-Sleep -Seconds 1
  Check 'Hidden window stays hidden while probes are stopped' (-not [SystemChecks]::IsWindowVisible($h))
  if ($MeasureSeconds -gt 0) { Collect 'hidden' 0 0 }
  Command 5
  Command 19; Command 18
  $text = Get-Content $env:ISLAND_SETTINGS_PATH -Raw
  Check 'Disabled module cannot navigate to its page' ($text -match 'system_enabled=false' -and $text -notmatch 'active_page=system')
  Command 19; Command 18
  Check 'Reactivated module reopens its page' ((Get-Content $env:ISLAND_SETTINGS_PATH -Raw) -match 'active_page=system')
  Stop-Island
  Check 'Normal shutdown with the page open' $p.HasExited
  if ($MeasureSeconds -gt 0) {
    foreach ($only in 'cpu', 'memory', 'battery', 'network', 'none') {
      WriteSettings "$($only -eq 'cpu')".ToLower() "$($only -eq 'memory')".ToLower() "$($only -eq 'battery')".ToLower() "$($only -eq 'network')".ToLower()
      Start-Island; Command 1; Start-Sleep -Seconds 1
      Collect "page-$only" 384 168
      Stop-Island
    }
  }
  Check 'No project process remains' (-not (Get-Process | Where-Object { $_.Path -like "$root\*" }))
}
finally {
  if ($p -and -not $p.HasExited) {
    $owned = [SystemChecks]::Own('DynamicIsland.Native.Prototype', $p.Id)
    if ($owned -ne [IntPtr]::Zero) { [SystemChecks]::Send($owned, 0x10); if (-not $p.WaitForExit(5000)) { Write-Warning 'Normal shutdown timed out' } }
  }
  @{Checks = $checks; Measurements = $summaries; Sha256 = (Get-FileHash $exe).Hash; LogicalProcessors = [Environment]::ProcessorCount; Note = 'Own HWND messages only; no physical-input certification.' } |
    ConvertTo-Json -Depth 6 | Set-Content (Join-Path $dir 'report.json')
  Write-Output "Evidence: $dir"
}
if (@($checks | Where-Object { -not $_.Passed }).Count) { exit 1 }
