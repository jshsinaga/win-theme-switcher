# Builds the release exe and the per-user installer, then writes checksums.
#
#   pwsh -NoProfile -File scripts\package.ps1              # check + lean x64 release build + installer
#   pwsh -NoProfile -File scripts\package.ps1 -SkipCheck   # skip scripts\check.ps1
#
# Requires Inno Setup 6 (ISCC.exe). It is looked up in $env:INNO_SETUP_ISCC, then on PATH, then in
# the default install locations. Install it with: winget install JRSoftware.InnoSetup
#
# Signing is optional. Set CODESIGN_PFX (path to a .pfx file) and CODESIGN_PFX_PASSWORD (empty
# string if none); signtool.exe must be on PATH or in the Windows SDK. Optionally set
# CODESIGN_TIMESTAMP_URL (default: http://timestamp.digicert.com). Without CODESIGN_PFX both the
# exe and the setup are left unsigned.
#
# Output:
#   target\dist\ThemeSwitcher-Setup-<version>.exe
#   target\dist\SHA256SUMS.txt

param([switch]$SkipCheck)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$triple = "x86_64-pc-windows-msvc"
Set-Location $root

function Fail([string]$Message) {
    Write-Host "package: $Message" -ForegroundColor Red
    exit 1
}

function Find-Iscc {
    $candidates = @()
    if ($env:INNO_SETUP_ISCC) { $candidates += $env:INNO_SETUP_ISCC }
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { $candidates += $cmd.Source }
    $candidates += @(
        (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"),
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")
    )
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) { return $candidate }
    }
    Fail "Inno Setup 6 (ISCC.exe) not found. Install it with 'winget install JRSoftware.InnoSetup' or set INNO_SETUP_ISCC to its path."
}

function Find-SignTool {
    $cmd = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
    if (Test-Path -LiteralPath $kits) {
        $found = Get-ChildItem -LiteralPath $kits -Directory |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName "x64\signtool.exe" } |
            Where-Object { Test-Path -LiteralPath $_ } |
            Select-Object -First 1
        if ($found) { return $found }
    }
    return $null
}

function Invoke-Sign([string]$File) {
    if (-not $env:CODESIGN_PFX) { return }
    if (-not (Test-Path -LiteralPath $env:CODESIGN_PFX)) {
        Fail "CODESIGN_PFX points to a missing file: $($env:CODESIGN_PFX)"
    }
    $signtool = Find-SignTool
    if (-not $signtool) {
        Fail "CODESIGN_PFX is set but signtool.exe was not found (install the Windows SDK signing tools)."
    }
    $timestamp = if ($env:CODESIGN_TIMESTAMP_URL) { $env:CODESIGN_TIMESTAMP_URL } else { "http://timestamp.digicert.com" }
    $signArgs = @("sign", "/fd", "SHA256", "/f", $env:CODESIGN_PFX)
    if ($env:CODESIGN_PFX_PASSWORD) { $signArgs += @("/p", $env:CODESIGN_PFX_PASSWORD) }
    $signArgs += @("/tr", $timestamp, "/td", "SHA256", $File)
    Write-Host "==> sign $(Split-Path -Leaf $File)" -ForegroundColor Cyan
    & $signtool @signArgs
    if ($LASTEXITCODE -ne 0) { Fail "signtool failed for $File (exit $LASTEXITCODE)" }
}

$cargo = Get-Content -LiteralPath "Cargo.toml" -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    Fail "could not read the package version from Cargo.toml"
}
$version = $Matches[1]

if (-not $SkipCheck) {
    Write-Host "==> scripts\check.ps1" -ForegroundColor Cyan
    & pwsh -NoProfile -File scripts\check.ps1
    if ($LASTEXITCODE -ne 0) { Fail "scripts\check.ps1 failed (exit $LASTEXITCODE)" }
}

Write-Host "==> cargo build --release --target $triple --locked" -ForegroundColor Cyan
& cargo build --release --target $triple --locked
if ($LASTEXITCODE -ne 0) { Fail "cargo build failed (exit $LASTEXITCODE)" }
$exe = Join-Path $root "target\$triple\release\win-theme-switcher.exe"
if (-not (Test-Path -LiteralPath $exe)) { Fail "missing $exe" }
Invoke-Sign $exe

$iscc = Find-Iscc
$dist = Join-Path $root "target\dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Get-ChildItem -LiteralPath $dist -Filter "ThemeSwitcher-Setup-*.exe" -ErrorAction SilentlyContinue |
    Remove-Item -Force

Write-Host "==> Inno Setup ($(Split-Path -Leaf $iscc))" -ForegroundColor Cyan
$sourceDir = Join-Path $root "target\$triple\release"
& $iscc "/DAppVersion=$version" "/DSourceDir=$sourceDir" "/O$dist" "installer\ThemeSwitcher.iss"
if ($LASTEXITCODE -ne 0) { Fail "ISCC failed (exit $LASTEXITCODE)" }

$setup = Join-Path $dist "ThemeSwitcher-Setup-$version.exe"
if (-not (Test-Path -LiteralPath $setup)) { Fail "missing $setup" }
Invoke-Sign $setup

$hash = (Get-FileHash -LiteralPath $setup -Algorithm SHA256).Hash.ToLowerInvariant()
$setupName = Split-Path -Leaf $setup
Set-Content -LiteralPath (Join-Path $dist "SHA256SUMS.txt") -Value "$hash  $setupName" -Encoding ascii

$exeSize = (Get-Item -LiteralPath $exe).Length / 1MB
$setupSize = (Get-Item -LiteralPath $setup).Length / 1MB
Write-Host ""
Write-Host "Theme Switcher $version packaged" -ForegroundColor Green
Write-Host ("  exe   {0}  ({1:N2} MB)" -f $exe, $exeSize)
Write-Host ("  setup {0}  ({1:N2} MB)" -f $setup, $setupSize)
Write-Host ("  sha256 {0}  {1}" -f $hash, $setupName)
if (-not $env:CODESIGN_PFX) {
    Write-Host "  signing skipped (set CODESIGN_PFX and CODESIGN_PFX_PASSWORD to sign)" -ForegroundColor Yellow
}
