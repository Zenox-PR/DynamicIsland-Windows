# Click-through of the closed island, on the Release build.
# The test island is placed under the pointer, which is never moved and never clicks: a mouse
# report with no movement is injected to wake the island. Do not touch the mouse during the run.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$exe = Join-Path $root 'target/release/dynamic-island.exe'
if (Get-Process | Where-Object { $_.Path -like "$root\*" }) { throw 'Project process already active' }
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ThroughChecks {
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
 [StructLayout(LayoutKind.Sequential)] public struct Point { public int X, Y; }
 [StructLayout(LayoutKind.Sequential)] struct MouseInput { public int dx, dy; public uint data, flags, time; public IntPtr extra; }
 [StructLayout(LayoutKind.Sequential)] struct Input { public uint type; public MouseInput mouse; }
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
 [DllImport("user32.dll")] public static extern bool GetCursorPos(out Point p);
 [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point p);
 [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr GetWindowLongPtr(IntPtr h, int i);
 [DllImport("user32.dll")] static extern uint SendInput(uint n, Input[] inputs, int size);
 [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint p, ref Rect r, uint f);
 [DllImport("user32.dll")] public static extern uint GetDpiForSystem();
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr h);
 public static IntPtr Own(string c, int pid) { var h = FindWindow(c, null); uint p; GetWindowThreadProcessId(h, out p); return p == pid ? h : IntPtr.Zero; }
 public static Rect Bounds(IntPtr h) { Rect r; if (!GetWindowRect(h, out r)) throw new Exception("Bounds"); return r; }
 public static void Send(IntPtr h, uint m, int w = 0, int l = 0) { if (h == IntPtr.Zero || !PostMessage(h, m, new IntPtr(w), new IntPtr(l))) throw new Exception("Invalid owned HWND"); }
 // Relative movement of zero: a real mouse report that leaves the pointer where it is.
 public static void Nudge() { var i = new Input[1]; i[0].mouse.flags = 1; if (SendInput(1, i, Marshal.SizeOf(typeof(Input))) != 1) throw new Exception("SendInput"); }
}
'@
[void][ThroughChecks]::SetThreadDpiAwarenessContext([IntPtr](-4))
$dir = Join-Path $root ('artifacts/click-through/bench-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
[void](New-Item -ItemType Directory -Force -Path $dir)
$env:ISLAND_SETTINGS_PATH = Join-Path $dir 'settings.ini'
$env:ISLAND_SHORTCUTS_PATH = Join-Path $dir 'shortcuts.ini'
$env:ISLAND_SHELF_PATH = Join-Path $dir 'files.ini'
$env:ISLAND_DIAGNOSTICS_PATH = Join-Path $dir 'diagnostics.txt'
$checks = [Collections.Generic.List[object]]::new()
function Check($name, $valid, $detail = '') { $checks.Add([pscustomobject]@{Test = $name; Passed = [bool]$valid; Detail = $detail }); Write-Output "$name : $valid $detail" }

$scale = [ThroughChecks]::GetDpiForSystem() / 96.0
$width = [math]::Round(172 * $scale); $height = [math]::Round(32 * $scale); $margin = [math]::Round(8 * $scale)
$work = New-Object ThroughChecks+Rect
[void][ThroughChecks]::SystemParametersInfo(0x30, 0, [ref]$work, 0)
$cursor = New-Object ThroughChecks+Point
[void][ThroughChecks]::GetCursorPos([ref]$cursor)
function Fraction($value, $span) { [int][math]::Min(1000000, [math]::Max(0, [math]::Round($value * 1000000.0 / $span))) }
$x = Fraction ($cursor.X - $width / 2 - $work.Left) ($work.Right - $work.Left - $width)
$y = Fraction ($cursor.Y - $height / 2 - $work.Top - $margin) ($work.Bottom - $work.Top - $margin - $height)

function WriteSettings([string[]]$extra) {
  $lines = @('version=7', 'monitor=', "x=$x", "y=$y", 'hotkey=none', 'concentration_hotkey=none',
    'media_enabled=false', 'active_page=home', 'timer_enabled=true', 'timer_mode=timer', 'timer_minutes=25',
    'work_minutes=25', 'short_minutes=5', 'long_minutes=15', 'launcher_enabled=true', 'system_enabled=true',
    'system_cpu=true', 'system_memory=true', 'system_battery=true', 'system_network=true',
    'clipboard_enabled=false', 'files_enabled=true', 'zoom=100') + $extra
  [IO.File]::WriteAllText($env:ISLAND_SETTINGS_PATH, ($lines -join "`n") + "`n")
}
function Start-Island {
  $script:p = Start-Process $exe -WindowStyle Hidden -PassThru
  for ($i = 0; $i -lt 50; $i++) { $script:h = [ThroughChecks]::Own('DynamicIsland.Native.Prototype', $p.Id); if ($h -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 100 }
  if ($h -eq [IntPtr]::Zero) { throw 'Prototype HWND missing' }
  Start-Sleep -Milliseconds 1000
}
function Stop-Island { [ThroughChecks]::Send($h, 0x111, 2); if (-not $p.WaitForExit(5000)) { throw 'Normal shutdown timed out' } }
function Size-Is([double]$w, [double]$ht) {
  $r = [ThroughChecks]::Bounds($h)
  [math]::Abs(($r.Right - $r.Left) - $w * $scale) -le 1 -and [math]::Abs(($r.Bottom - $r.Top) - $ht * $scale) -le 1
}
function Transparent { ([ThroughChecks]::GetWindowLongPtr($h, -20).ToInt64() -band 0x20) -ne 0 }
# What Windows itself would give a click at the pointer.
function Hit { [ThroughChecks]::WindowFromPoint($cursor) -eq $h }

$p = $null
try {
  WriteSettings @()
  Start-Island
  $r = [ThroughChecks]::Bounds($h)
  if (-not ($cursor.X -ge $r.Left -and $cursor.X -lt $r.Right -and $cursor.Y -ge $r.Top -and $cursor.Y -lt $r.Bottom)) {
    throw 'The pointer is too close to a screen edge: move it towards the middle and run again'
  }
  Check 'Closed island carries the click-through style' (Transparent)
  Check 'A click at the pointer goes to the window behind' (-not (Hit))
  [ThroughChecks]::Nudge(); Start-Sleep -Milliseconds 400
  Check 'It does not open at once' (Size-Is 172 32)
  Start-Sleep -Milliseconds 1300
  Check 'A resting pointer opens it' (Size-Is 384 168)
  Check 'The open island takes clicks' ((Hit) -and -not (Transparent))
  [ThroughChecks]::Send($h, 0x111, 1); Start-Sleep -Milliseconds 800
  Check 'Closing restores the click-through' ((Size-Is 172 32) -and (Transparent) -and -not (Hit))
  [ThroughChecks]::Nudge(); Start-Sleep -Milliseconds 1700
  Check 'Under the pointer it stays closed until the pointer leaves' (Size-Is 172 32)
  Stop-Island

  WriteSettings @('click_through=false')
  Start-Island
  Check 'With the setting off the closed island takes clicks' ((Hit) -and -not (Transparent))
  Stop-Island

  $after = New-Object ThroughChecks+Point
  [void][ThroughChecks]::GetCursorPos([ref]$after)
  Check 'The pointer was not moved' ($after.X -eq $cursor.X -and $after.Y -eq $cursor.Y) "$($cursor.X),$($cursor.Y) -> $($after.X),$($after.Y)"
  Check 'No project process remains' (-not (Get-Process | Where-Object { $_.Path -like "$root\*" }))
}
finally {
  if ($p -and -not $p.HasExited) {
    $owned = [ThroughChecks]::Own('DynamicIsland.Native.Prototype', $p.Id)
    if ($owned -ne [IntPtr]::Zero) { [ThroughChecks]::Send($owned, 0x10); if (-not $p.WaitForExit(5000)) { Write-Warning 'Normal shutdown timed out' } }
  }
  @{Checks = $checks; Sha256 = (Get-FileHash $exe).Hash; Note = 'One zero-movement mouse report injected; no click, pointer not moved.' } |
    ConvertTo-Json -Depth 5 | Set-Content (Join-Path $dir 'report.json')
  Write-Output "Evidence: $dir"
}
if (@($checks | Where-Object { -not $_.Passed }).Count) { exit 1 }
