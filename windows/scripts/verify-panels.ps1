# Files page, settings window, timer banner and zoom on the Release build.
# Messages go only to windows of the started process: no physical input, no clipboard access,
# no global setting. It opens the island on the desktop and shows one timer notification.
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$exe = Join-Path $root 'target/release/dynamic-island.exe'
if (Get-Process | Where-Object { $_.Path -like "$root\*" }) { throw 'Project process already active' }
Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PanelChecks {
 [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
 [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
 [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr h, uint flags);
 [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
 [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
 [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr h);
 public static IntPtr Own(string c, int pid) { var h = FindWindow(c, null); uint p; GetWindowThreadProcessId(h, out p); return p == pid ? h : IntPtr.Zero; }
 public static Rect Bounds(IntPtr h) { Rect r; if (!GetWindowRect(h, out r)) throw new Exception("Bounds"); return r; }
 public static void Send(IntPtr h, uint m, int w = 0, int l = 0) { if (h == IntPtr.Zero || !PostMessage(h, m, new IntPtr(w), new IntPtr(l))) throw new Exception("Invalid owned HWND"); }
}
'@
[void][PanelChecks]::SetThreadDpiAwarenessContext([IntPtr](-4))
$dir = Join-Path $root ('artifacts/p7-p9/bench-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
[void](New-Item -ItemType Directory -Force -Path (Join-Path $dir 'originaux'))
$env:ISLAND_SETTINGS_PATH = Join-Path $dir 'settings.ini'
$env:ISLAND_SHORTCUTS_PATH = Join-Path $dir 'shortcuts.ini'
$env:ISLAND_SHELF_PATH = Join-Path $dir 'files.ini'
$env:ISLAND_DIAGNOSTICS_PATH = Join-Path $dir 'diagnostics.txt'
$checks = [Collections.Generic.List[object]]::new()
function Check($name, $valid, $detail = '') { $checks.Add([pscustomobject]@{Test = $name; Passed = [bool]$valid; Detail = $detail }); Write-Output "$name : $valid $detail" }
function Command([int]$id) { [PanelChecks]::Send($h, 0x111, $id); Start-Sleep -Milliseconds 500 }
# Windows Hello protection is off unless a check asks for it: this script never opens the
# Windows dialog, so a protected page is only reached without a "Page ..." command.
function WriteSettings([string]$page, [int]$minutes, [int]$zoom, [switch]$Protected) {
  $lines = 'version=7', 'monitor=', 'x=500000', 'y=180000', 'hotkey=none', 'concentration_hotkey=none',
    'media_enabled=false', "active_page=$page", 'timer_enabled=true', 'timer_mode=timer', "timer_minutes=$minutes",
    'work_minutes=25', 'short_minutes=5', 'long_minutes=15', 'launcher_enabled=true', 'system_enabled=true',
    'system_cpu=true', 'system_memory=true', 'system_battery=true', 'system_network=true',
    'clipboard_enabled=false', 'files_enabled=true', "zoom=$zoom"
  if (-not $Protected) { $lines += 'protect_private=false' }
  [IO.File]::WriteAllText($env:ISLAND_SETTINGS_PATH, ($lines -join "`n") + "`n")
}
function Start-Island {
  $script:p = Start-Process $exe -WindowStyle Hidden -PassThru
  for ($i = 0; $i -lt 50; $i++) { $script:h = [PanelChecks]::Own('DynamicIsland.Native.Prototype', $p.Id); if ($h -ne [IntPtr]::Zero) { break }; Start-Sleep -Milliseconds 100 }
  if ($h -eq [IntPtr]::Zero) { throw 'Prototype HWND missing' }
  Start-Sleep -Milliseconds 800
}
function Stop-Island { Command 2; if (-not $p.WaitForExit(5000)) { throw 'Normal shutdown timed out' } }
function Size-Is([double]$width, [double]$height) {
  $r = [PanelChecks]::Bounds($h); $scale = [PanelChecks]::GetDpiForWindow($h) / 96.0
  [math]::Abs(($r.Right - $r.Left) - $width * $scale) -le 1 -and [math]::Abs(($r.Bottom - $r.Top) - $height * $scale) -le 1
}
function Click([double]$x, [double]$y) {
  $scale = [PanelChecks]::GetDpiForWindow($h) / 96.0
  $point = ([int][math]::Round($y * $scale) -shl 16) -bor [int][math]::Round($x * $scale)
  [PanelChecks]::Send($h, 0x201, 1, $point); [PanelChecks]::Send($h, 0x202, 0, $point); Start-Sleep -Milliseconds 600
}
# A mouse click delivered to one control of our own settings window.
function Press([int]$id) {
  $control = [PanelChecks]::GetDlgItem($settings, $id)
  [PanelChecks]::Send($control, 0x201, 1, 0x00050005); [PanelChecks]::Send($control, 0x202, 0, 0x00050005); Start-Sleep -Milliseconds 700
}
function Save-Window([string]$name) {
  $r = [PanelChecks]::Bounds($settings)
  $bitmap = New-Object Drawing.Bitmap ($r.Right - $r.Left), ($r.Bottom - $r.Top)
  $graphics = [Drawing.Graphics]::FromImage($bitmap); $dc = $graphics.GetHdc()
  [void][PanelChecks]::PrintWindow($settings, $dc, 2)
  $graphics.ReleaseHdc($dc); $graphics.Dispose()
  $bitmap.Save((Join-Path $dir $name), [Drawing.Imaging.ImageFormat]::Png); $bitmap.Dispose()
}
function Saved([string]$pattern) { (Get-Content $env:ISLAND_SETTINGS_PATH -Raw) -match $pattern }
function Resources { $p.Refresh(); [pscustomobject]@{Gdi = [PanelChecks]::GetGuiResources($p.Handle, 0); User = [PanelChecks]::GetGuiResources($p.Handle, 1) } }
function IdleCpu([int]$seconds) { $p.Refresh(); $before = $p.TotalProcessorTime.TotalSeconds; Start-Sleep -Seconds $seconds; $p.Refresh(); [math]::Round($p.TotalProcessorTime.TotalSeconds - $before, 4) }
$p = $null
try {
  $first = Join-Path $dir 'originaux\rapport.txt'; $second = Join-Path $dir 'originaux\notes.md'
  Set-Content $first 'original 1'; Set-Content $second 'original 2'
  [IO.File]::WriteAllText($env:ISLAND_SHELF_PATH, "version=1`n1|$first`n2|$second`n")

  WriteSettings 'files' 25 100 -Protected
  Start-Island
  Command 1; Start-Sleep -Seconds 1
  Check 'Protected files page opens' (Size-Is 384 168)
  Click 340 78
  $list = Get-Content $env:ISLAND_SHELF_PATH -Raw
  Check 'A locked page has no file control' ($list -match 'rapport' -and $list -match 'notes')
  Stop-Island

  WriteSettings 'files' 25 100
  Start-Island
  Command 23; Start-Sleep -Seconds 1
  Check 'Files page opens at the reference size' (Size-Is 384 168)
  $cpu = IdleCpu 10
  Check 'Open files page stays idle' ($cpu -le 0.2) "$cpu s in 10 s"
  Click 340 78
  $list = Get-Content $env:ISLAND_SHELF_PATH -Raw
  Check 'Removing a reference updates the saved list' ($list -notmatch 'rapport' -and $list -match 'notes')
  Check 'The originals are untouched' ((Get-Content $first -Raw) -match 'original 1' -and (Get-Content $second -Raw) -match 'original 2')
  Command 1; Command 1
  $before = Resources
  for ($i = 0; $i -lt 20; $i++) { Command 1; Command 1 }
  $after = Resources
  Check 'GDI stable after twenty cycles on the files page' ($before.Gdi -eq $after.Gdi) "$($before.Gdi)/$($before.User) -> $($after.Gdi)/$($after.User)"

  # The first opening fills per-process Windows caches: measure from the second one.
  Command 20; Start-Sleep -Seconds 1
  $warm = [PanelChecks]::Own('DynamicIsland.Settings', $p.Id)
  if ($warm -ne [IntPtr]::Zero) { [PanelChecks]::Send($warm, 0x10); Start-Sleep -Milliseconds 700 }
  $before = Resources
  Command 20; Start-Sleep -Seconds 1
  $settings = [PanelChecks]::Own('DynamicIsland.Settings', $p.Id)
  Check 'Settings window opens' ($settings -ne [IntPtr]::Zero -and [PanelChecks]::IsWindowVisible($settings))
  if ($settings -ne [IntPtr]::Zero) {
    Save-Window 'settings.png'
    Press 432   # sidebar: Modules
    Press 313   # switch: System
    Check 'A switch applies at once' (Saved 'system_enabled=false')
    Save-Window 'settings-modules.png'
    Press 313
    Check 'The same switch turns it back on' (Saved 'system_enabled=true')
    Press 431   # sidebar: Appearance
    Press 402   # segment: 115 %
    Check 'A segment applies at once' (Saved 'zoom=115')
    Save-Window 'settings-appearance.png'
    Press 401
    Check 'The window stays open while applying' ([PanelChecks]::IsWindowVisible($settings))
    [PanelChecks]::Send($settings, 0x10); Start-Sleep -Milliseconds 700
    Check 'Settings window closes' ([PanelChecks]::Own('DynamicIsland.Settings', $p.Id) -eq [IntPtr]::Zero)
  }
  $after = Resources
  Check 'Settings window releases its objects' ($after.Gdi -le $before.Gdi + 2 -and $after.User -le $before.User + 2) "$($before.Gdi)/$($before.User) -> $($after.Gdi)/$($after.User)"

  Command 24
  Check 'Disabling files keeps the saved list' ((Get-Content $env:ISLAND_SHELF_PATH -Raw) -match 'notes')
  Check 'Disabled files page is left' ((Get-Content $env:ISLAND_SETTINGS_PATH -Raw) -match 'files_enabled=false')
  Command 24
  Stop-Island

  WriteSettings 'timer' 1 100
  Start-Island
  Command 14; Start-Sleep -Seconds 1
  Click 86 137
  Command 1; Start-Sleep -Seconds 1
  Check 'Compact before the deadline' (Size-Is 172 32)
  Start-Sleep -Seconds 55
  $banner = $false
  for ($i = 0; $i -lt 40 -and -not $banner; $i++) { Start-Sleep -Milliseconds 250; $banner = Size-Is 300 32 }
  Check 'Timer end widens the compact island' $banner
  if ($banner) {
    Click 150 16
    Start-Sleep -Milliseconds 600
    Check 'A click on the banner opens the timer page' (Size-Is 384 168)
    Command 1; Start-Sleep -Seconds 1
    Check 'The dismissed banner does not come back' (Size-Is 172 32)
  }
  $cpu = IdleCpu 10
  Check 'Compact stays idle after the alert' ($cpu -le 0.1) "$cpu s in 10 s"
  Stop-Island

  WriteSettings 'home' 25 100
  Start-Island
  Command 11; Start-Sleep -Seconds 1
  Click 157 20
  Check 'A tab of the bar opens its page' (Saved 'active_page=system')
  # One notch each way; the clipboard is off, so the wheel passes over it.
  [PanelChecks]::Send($h, 0x20A, (-120 -shl 16), 0); Start-Sleep -Milliseconds 600
  Check 'The wheel moves to the next tab' (Saved 'active_page=files')
  [PanelChecks]::Send($h, 0x20A, (120 -shl 16), 0); Start-Sleep -Milliseconds 600
  Check 'The wheel moves back without turning anything on' ((Saved 'active_page=system') -and (Saved 'clipboard_enabled=false'))
  Click 33 20
  Check 'The house tab shows the home page' (Saved 'active_page=home')
  Stop-Island

  WriteSettings 'home' 25 130
  Start-Island
  Check 'Zoom 130 % enlarges the compact island' (Size-Is (172 * 1.3) (32 * 1.3))
  Command 11; Start-Sleep -Seconds 1
  Check 'Zoom 130 % enlarges the panel' (Size-Is (384 * 1.3) (168 * 1.3))
  Stop-Island
  Check 'No project process remains' (-not (Get-Process | Where-Object { $_.Path -like "$root\*" }))
}
finally {
  if ($p -and -not $p.HasExited) {
    $owned = [PanelChecks]::Own('DynamicIsland.Native.Prototype', $p.Id)
    if ($owned -ne [IntPtr]::Zero) { [PanelChecks]::Send($owned, 0x10); if (-not $p.WaitForExit(5000)) { Write-Warning 'Normal shutdown timed out' } }
  }
  @{Checks = $checks; Sha256 = (Get-FileHash $exe).Hash; Note = 'Own HWND messages only; no physical-input certification.' } |
    ConvertTo-Json -Depth 5 | Set-Content (Join-Path $dir 'report.json')
  Write-Output "Evidence: $dir"
}
if (@($checks | Where-Object { -not $_.Passed }).Count) { exit 1 }
