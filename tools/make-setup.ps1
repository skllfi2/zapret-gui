# Builds the self-extracting Windows installer (setup.exe) via `rune bundle --format win-setup`.
#
# The payload is the staged exe directory: the GUI binary plus everything build.rs
# copies next to it (bin/, lua/, lists/, utils/, general*.bat strategies, version.txt),
# so the installed app is self-contained under %LOCALAPPDATA%\Programs\Zapret GUI.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File tools\make-setup.ps1            # release build
#   powershell -ExecutionPolicy Bypass -File tools\make-setup.ps1 -Debug     # package target\debug
#   powershell -ExecutionPolicy Bypass -File tools\make-setup.ps1 -DryRun    # resolve plan only

param(
    [switch]$Debug,
    [switch]$DryRun,
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$profileDir = if ($Debug) { "debug" } else { "release" }
# Общий target-dir ф्लीта (mydev\.cargo\config.toml -> .shared-target) или
# локальный target\ (зависит от того, где лежит кэш сборки).
$candidateDirs = @(
    (Join-Path $root "target\$profileDir"),
    (Join-Path $root "..\rune\.shared-target\$profileDir")
)
$staged = $null
foreach ($cand in $candidateDirs) {
    if (Test-Path (Join-Path $cand "zapret-gui.exe")) {
        $staged = $cand
        break
    }
}
if (-not $staged) {
    if (-not $NoBuild) {
        Write-Host "Building $profileDir profile..."
        cargo build $(if ($Debug) { "" } else { "--release" })
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        foreach ($cand in $candidateDirs) {
            if (Test-Path (Join-Path $cand "zapret-gui.exe")) { $staged = $cand; break }
        }
    }
    if (-not $staged) {
        Write-Host "error: zapret-gui.exe not found under any of $($candidateDirs -join ', ')"
        exit 1
    }
}
$exe = Join-Path $staged "zapret-gui.exe"

# Static identity comes from Cargo.toml [package.metadata.rune.bundle]; the
# runtime resources are passed per file/directory relative to the staged root.
$bundleArgs = @(
    "bundle",
    "--manifest-path", "Cargo.toml",
    "--bin-path", $exe,
    "--format", "win-setup",
    "--icon", (Join-Path $root "assets\zapret-gui.ico")
)
if ($DryRun) { $bundleArgs += "--dry-run" }

foreach ($dir in @("bin", "lua", "lists", "utils")) {
    $path = Join-Path $staged $dir
    if (Test-Path $path) {
        $bundleArgs += @("--resource", "$path`:$dir")
    }
}

# Strategy scripts and the tracked zapret version sit at the staged root.
Get-ChildItem (Join-Path $staged "*.bat") -ErrorAction SilentlyContinue | ForEach-Object {
    $bundleArgs += @("--resource", "$($_.FullName):$($_.Name)")
}
$versionFile = Join-Path $staged "version.txt"
if (Test-Path $versionFile) {
    $bundleArgs += @("--resource", "$versionFile`:version.txt")
}

Write-Host "Running: rune $($bundleArgs -join ' ')"
rune @bundleArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# `rune bundle` writes to the workspace-level target\bundle (profile-independent),
# and the asset is named <stem>-windows-<arch>-setup.exe.
$setup = Get-ChildItem (Join-Path $root "target\bundle") -Filter "*setup*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
if ($setup) {
    $sizeMb = [math]::Round($setup.Length / 1MB, 1)
    Write-Host ""
    Write-Host "Installer: $($setup.FullName) ($sizeMb MB)"
}
