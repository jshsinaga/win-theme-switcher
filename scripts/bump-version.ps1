# Bumps the package version in Cargo.toml and Cargo.lock and prints the new version (stdout).
#
#   pwsh -NoProfile -File scripts\bump-version.ps1 -Bump patch   # x.y.z -> x.y.(z+1)
#   pwsh -NoProfile -File scripts\bump-version.ps1 -Bump minor   # x.y.z -> x.(y+1).0
#   pwsh -NoProfile -File scripts\bump-version.ps1 -Bump major   # x.y.z -> (x+1).0.0
#   pwsh -NoProfile -File scripts\bump-version.ps1 -Bump none    # unchanged; prints current version
#
# Used by .github/workflows/release.yml on pushes to main (default: patch) and by manual runs.

param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("patch", "minor", "major", "none")]
    [string]$Bump
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$cargoPath = Join-Path $root "Cargo.toml"
$lockPath = Join-Path $root "Cargo.lock"
$utf8 = New-Object System.Text.UTF8Encoding($false)

$cargo = [IO.File]::ReadAllText($cargoPath)
$cargoPattern = [regex]'(?m)^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"'
$match = $cargoPattern.Match($cargo)
if (-not $match.Success) {
    [Console]::Error.WriteLine("bump-version: could not read an x.y.z version from Cargo.toml")
    exit 1
}
$oldVersion = "$($match.Groups[1].Value).$($match.Groups[2].Value).$($match.Groups[3].Value)"
$major = [int]$match.Groups[1].Value
$minor = [int]$match.Groups[2].Value
$patch = [int]$match.Groups[3].Value

switch ($Bump) {
    "major" { $major += 1; $minor = 0; $patch = 0 }
    "minor" { $minor += 1; $patch = 0 }
    "patch" { $patch += 1 }
}

$newVersion = "$major.$minor.$patch"
if ($Bump -ne "none") {
    $firstVersion = [regex]'(?m)^(version\s*=\s*")[^"]+(")'
    $cargoNew = $firstVersion.Replace($cargo, {
            param($m) $m.Groups[1].Value + $newVersion + $m.Groups[2].Value
        }, 1)

    $lock = [IO.File]::ReadAllText($lockPath)
    $lockPattern = [regex]'(?ms)(name = "win-theme-switcher"\r?\nversion = ")[^"]+(")'
    if (-not $lockPattern.IsMatch($lock)) {
        [Console]::Error.WriteLine("bump-version: win-theme-switcher entry not found in Cargo.lock")
        exit 1
    }
    $lockNew = $lockPattern.Replace($lock, {
            param($m) $m.Groups[1].Value + $newVersion + $m.Groups[2].Value
        }, 1)

    [IO.File]::WriteAllText($cargoPath, $cargoNew, $utf8)
    [IO.File]::WriteAllText($lockPath, $lockNew, $utf8)
    [Console]::Error.WriteLine("bump-version: $oldVersion -> $newVersion")
}

# stdout carries only the new version, so callers can capture it.
Write-Output $newVersion
