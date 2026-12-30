# Builds a GitHub release of Zapret GUI with BOTH self-update assets:
#   - zapret-gui.exe            (the bare binary — dev-build rename-swap self-update)
#   - zapret-gui-*-setup.exe    (the self-extracting installer — owned-install self-update
#                                and fresh installs; rune bundle win-setup)
#
# Requires: cargo, the `rune` CLI (rune bundle), and `gh` (authenticated for skllfi2/zapret-gui).
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File tools\make-release.ps1                 # tag v<cargo version>
#   powershell -ExecutionPolicy Bypass -File tools\make-release.ps1 -Tag v0.2.0     # explicit tag
#   powershell -ExecutionPolicy Bypass -File tools\make-release.ps1 -Notes "changelog..."
#   powershell -ExecutionPolicy Bypass -File tools\make-release.ps1 -NotesFile notes.md

param(
    [string]$Tag = "",
    [string]$Title = "",
    [string]$Notes = "",
    [string]$NotesFile = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# --- Version / tag defaults from Cargo.toml ---
$cargo = Get-Content (Join-Path $root "Cargo.toml") -Raw
$version = "0.0.0"
if ($cargo -match '(?m)^version\s*=\s*"([^"]+)"') { $version = $matches[1] }
if (-not $Tag) { $Tag = "v$version" }
if (-not $Title) { $Title = "Zapret GUI $Tag" }
if (-not $Notes -and $NotesFile) {
    # Read the notes from a separate file with EXPLICIT UTF-8: Windows PowerShell
    # 5.1 decodes BOM-less .ps1 sources as ANSI, so Cyrillic in a here-string
    # inside the script turns into mojibake — v0.2.0 shipped broken release
    # notes that way. A UTF-8 file read with -Encoding UTF8 round-trips.
    if (-not (Test-Path $NotesFile)) { Write-Host "error: NotesFile not found: $NotesFile"; exit 1 }
    $Notes = Get-Content -Raw -Encoding UTF8 $NotesFile
}
if (-not $Notes) { $Notes = "Zapret GUI $Tag" }

Write-Host "==> Release $Tag (version $version)"

# --- 1. Release build (bare exe) ---
Write-Host "==> cargo build --release"
cargo build --release
if ($LASTEXITCODE -ne 0) { Write-Host "error: cargo build --release failed"; exit $LASTEXITCODE }
# Get-Item (not a bare path string): downstream uses $exe.Name/.Length/.FullName,
# which a [string] from Join-Path does not have — that silently dropped the bare
# exe asset from `gh release create` (it received $null).
$exePath = Join-Path $root "target\release\zapret-gui.exe"
if (-not (Test-Path $exePath)) { Write-Host "error: $exePath not found after build"; exit 1 }
$exe = Get-Item $exePath

# --- 2. Installer (setup.exe) via the existing bundler ---
Write-Host "==> rune bundle (win-setup)"
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root "tools\make-setup.ps1") -NoBuild
if ($LASTEXITCODE -ne 0) { Write-Host "error: make-setup.ps1 failed"; exit $LASTEXITCODE }
# `rune bundle` writes to the workspace-level target\bundle (profile-independent),
# not target\<profile>\bundle.
$setup = Get-ChildItem (Join-Path $root "target\bundle") -Filter "*setup*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $setup) { Write-Host "error: setup.exe not found in target\bundle"; exit 1 }

Write-Host ("==> assets: {0} ({1:N1} MB), {2} ({3:N1} MB)" -f $exe.Name, ($exe.Length/1MB), $setup.Name, ($setup.Length/1MB))

# --- 3. Create the GitHub release with both assets ---
Write-Host "==> gh release create $Tag"
gh release create $Tag $exe.FullName $setup.FullName --title $Title --notes $Notes
if ($LASTEXITCODE -ne 0) {
    Write-Host "error: gh release create failed (does $Tag already exist? is gh authenticated?)"
    exit $LASTEXITCODE
}

Write-Host ""
Write-Host "Release $Tag published:"
gh release view $Tag --json url -q .url
