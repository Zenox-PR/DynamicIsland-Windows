# Builds the downloadable files into dist/: installer, portable ZIP and SHA-256 list.
# Local only: nothing is published. Needs Inno Setup 6 (https://jrsoftware.org).
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
Set-Location $repo
# The public repository keeps the licence and the site one level above the Rust workspace.
$top = if (Test-Path LICENSE) { $repo } else { Split-Path $repo -Parent }
$site = Join-Path $top 'site\public'
$version = [regex]::Match((Get-Content Cargo.toml -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
if (-not $version) { throw 'Version not found in Cargo.toml' }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$triple = 'x86_64-pc-windows-msvc'

# Static C runtime (nothing to install on the other PC), no local paths in the program.
$saved = $env:CARGO_ENCODED_RUSTFLAGS, $env:CARGO_TARGET_DIR
try {
    # When several prefixes match, rustc applies the last one: broadest first.
    $sysroot = rustc --print sysroot
    $env:CARGO_ENCODED_RUSTFLAGS = @('-C', 'target-feature=+crt-static',
        "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$sysroot=rust",
        "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$repo=.") -join [char]0x1f
    $env:CARGO_TARGET_DIR = Join-Path $repo 'target\dist'
    cargo build --release --locked --offline --target $triple -p island-app
    if ($LASTEXITCODE) { throw 'cargo build failed' }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS, $env:CARGO_TARGET_DIR = $saved
}
$exe = Join-Path $repo "target\dist\$triple\release\dynamic-island.exe"

# Refuse to package a program that needs a runtime or names this PC's user.
$bytes = [IO.File]::ReadAllBytes($exe)
$texts = [Text.Encoding]::GetEncoding(28591).GetString($bytes),
    [Text.Encoding]::Unicode.GetString($bytes)
foreach ($forbidden in 'VCRUNTIME', 'api-ms-win-crt', $env:USERPROFILE, "Users\$env:USERNAME") {
    foreach ($text in $texts) {
        if ($text.IndexOf($forbidden, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "The program still contains '$forbidden'"
        }
    }
}

$stage = Join-Path $repo 'target\dist\package\DynamicIsland'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item $exe $stage
Copy-Item installer\LISEZ-MOI.txt $stage
Copy-Item (Join-Path $top 'LICENSE') (Join-Path $stage 'LICENSE.txt')
Copy-Item (Join-Path $top 'NOTICE') (Join-Path $stage 'NOTICE.txt')

# Licences of the code that ends up inside the program.
$crates = cargo tree --offline --locked -p island-app -e 'normal,no-proc-macro' --target $triple `
    --prefix none --format '{p}|{l}'
if ($LASTEXITCODE) { throw 'cargo tree failed' }
$crates = $crates | Where-Object { $_ -notmatch '\((\w:|/)' } |
    ForEach-Object { $_ -replace ' \(\*\)$' } | Sort-Object -Unique
$listed = @()
$licences = [ordered]@{}
foreach ($line in $crates) {
    $name, $licence = $line -split '\|'
    $folder = $name -replace ' v', '-'
    $source = Get-ChildItem (Join-Path $cargoHome 'registry\src') -Directory |
        ForEach-Object { Join-Path $_.FullName $folder } | Where-Object { Test-Path $_ } |
        Select-Object -First 1
    if (-not $source) { throw "Sources of $name not found" }
    $files = @(Get-ChildItem $source -File | Where-Object { $_.Name -match '^(license|notice|copying)' })
    if (-not $files) { throw "No licence file for $name" }
    foreach ($file in $files) {
        $text = [IO.File]::ReadAllText($file.FullName)
        if (-not $licences.Contains($text)) { $licences[$text] = @() }
        $licences[$text] += $name
    }
    $listed += "- $name ($licence)"
}
$notices = @('Third-party code included in dynamic-island.exe', '', 'Rust crates:') + $listed +
    @('', 'The Rust standard library (MIT OR Apache-2.0): see LICENCES-RUST.html.')
foreach ($text in $licences.Keys) {
    $notices += '', ('=' * 72), ('Applies to: ' + ($licences[$text] -join ', ')), ('=' * 72), $text
}
Set-Content (Join-Path $stage 'LICENCES-TIERCES.txt') $notices -Encoding UTF8
Copy-Item (Join-Path (rustc --print sysroot) 'share\doc\rust\COPYRIGHT-library.html') `
    (Join-Path $stage 'LICENCES-RUST.html')

$dist = Join-Path $repo 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$zip = Join-Path $dist "DynamicIsland-$version-windows-x64.zip"
Compress-Archive -Path $stage -DestinationPath $zip -Force
$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) not found' }
& $iscc /Qp "/DAppVersion=$version" "/DSourceDir=$stage" "/DOutputDir=$dist" installer\dynamic-island.iss
if ($LASTEXITCODE) { throw 'ISCC failed' }
$setup = Join-Path $dist "DynamicIsland-$version-installation.exe"

$sums = foreach ($file in $setup, $zip) {
    '{0}  {1}' -f (Get-FileHash $file -Algorithm SHA256).Hash.ToLower(), (Split-Path $file -Leaf)
}
Set-Content (Join-Path $dist 'SHA256SUMS.txt') $sums -Encoding ascii
# The presentation site offers the same files.
if (Test-Path $site) {
    $downloads = Join-Path $site 'downloads'
    New-Item -ItemType Directory -Force $downloads | Out-Null
    Copy-Item $setup, $zip, (Join-Path $dist 'SHA256SUMS.txt') $downloads
}
Get-ChildItem $dist | Select-Object Name, Length
$sums
