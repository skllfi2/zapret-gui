#!/usr/bin/env pwsh
# scripts/make-manifest.ps1 - Generate the zapret-gui self-update manifest (latest.json).
#
# Reads from the release artifacts directory:
#   - zapret-gui.exe               (bare binary, target windows-x86_64)
#   - zapret-gui-windows-x86_64-setup.exe  (installer, target windows-x64-setup)
# Computes SHA-256 and size, writes latest.json (rune-update schema: 1).
#
# The manifest is published as a GitHub release asset
# (releases/latest/download/latest.json - zero rate limit), from where
# GitHubReleasesFeed::latest_download("skllfi2", "zapret-gui") fetches it.
#
# Output: <OutputDir>/latest.json
#
# PowerShell 5.1 note: this file is pure ASCII (safe for PS 5.1 / CP1251).
# No non-ASCII characters, no em-dashes, no curly quotes.

param(
    [string]$Configuration = "Release",
    [string]$Version = "",
    [string]$OutputDir = "dist",
    [string]$ReleaseNotes = "",
    [int]$Sequence = 0
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
$RootDir = Resolve-Path (Join-Path $ScriptDir "..")
$DistDir = Resolve-Path $OutputDir

# Version from Cargo.toml when not provided.
if ([string]::IsNullOrEmpty($Version)) {
    $cargoContent = Get-Content -Raw (Join-Path $RootDir "Cargo.toml")
    $match = [regex]::Match($cargoContent, '(?m)^version\s*=\s*"([^"]+)"')
    if ($match.Success) {
        $Version = $match.Groups[1].Value
    }
}

# Sequence: explicit arg > GITHUB_RUN_NUMBER (CI) > 0 fallback.
if ($Sequence -le 0) {
    $envRaw = $env:GITHUB_RUN_NUMBER
    if (-not [string]::IsNullOrEmpty($envRaw)) {
        $envSeq = [int]::Parse($envRaw)
        if ($envSeq -gt 0) { $Sequence = $envSeq }
    }
}

$exeName   = "zapret-gui.exe"
$setupName = "zapret-gui-windows-x86_64-setup.exe"
$exePath   = Join-Path $DistDir $exeName
$setupPath = Join-Path $DistDir $setupName

if (-not (Test-Path $exePath)) {
    throw "Bare executable not found: $exePath (build the release first)"
}
if (-not (Test-Path $setupPath)) {
    throw "Setup installer not found: $setupPath (build it first via make-setup.ps1)"
}

function Get-Sha256Hex($path) {
    (Get-FileHash -Path $path -Algorithm SHA256).Hash.ToLower()
}

function Get-Size($path) {
    (Get-Item $path).Length
}

$exeSha = Get-Sha256Hex $exePath
$setupSha = Get-Sha256Hex $setupPath
$exeSize = Get-Size $exePath
$setupSize = Get-Size $setupPath

$baseUrl = "https://github.com/skllfi2/zapret-gui/releases/download/v$Version"

$manifest = @{
    schema = 1
    app = "zapret-gui"
    artifact = "zapret-gui"
    channel = "stable"
    sequence = $Sequence
    release = @{
        version = $Version
        notes = $ReleaseNotes
        targets = @{
            "windows-x86_64" = @{
                url = "$baseUrl/$exeName"
                size = $exeSize
                sha256 = $exeSha
            }
            "windows-x64-setup" = @{
                url = "$baseUrl/$setupName"
                size = $setupSize
                sha256 = $setupSha
            }
        }
    }
}

$json = $manifest | ConvertTo-Json -Depth 5
# Pure ASCII output: escape everything above U+007F (safe for PS 5.1 / CP1251).
$ascii = [System.Text.RegularExpressions.Regex]::Replace($json, '[^\x00-\x7F]', {
    param($m)
    $c = [char]$m.Groups[0].Value
    '\u{0:X4}' -f [int]$c
})

$outPath = Join-Path $DistDir "latest.json"
[System.IO.File]::WriteAllText($outPath, $ascii, (New-Object System.Text.UTF8Encoding $false))

Write-Host "Wrote $outPath (sequence=$Sequence, version=$Version)" -ForegroundColor Green
Write-Host "  $exeName   : $exeSize bytes, sha256=$exeSha"
Write-Host "  $setupName : $setupSize bytes, sha256=$setupSha"
