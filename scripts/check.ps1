# Runs the project's verification gates: formatting, lints, unit tests and optional live tests.
#
#   pwsh -NoProfile -File scripts/check.ps1         # fmt + clippy + cargo test (offline, no side effects)
#   pwsh -NoProfile -File scripts/check.ps1 -Live   # also runs the ignored real-Windows round-trips
#
# The -Live step briefly switches the signed-in user's theme and adds/removes the app's HKCU Run
# entry, restoring both before it returns.
#
# `--features dev` adds Rune's headless tooling (snapshots, accessibility tree, `headless_runtime`).
# Release builds leave that feature off; see scripts\package.ps1.

param([switch]$Live)

$ErrorActionPreference = "Stop"

function Invoke-Gate {
    param([string]$Name, [scriptblock]$Command)
    Write-Host "==> $Name" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAILED: $Name (exit $LASTEXITCODE)" -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

Invoke-Gate "rustfmt" { cargo fmt --check }
Invoke-Gate "clippy" { cargo clippy --all-targets --features dev -- -D warnings }
Invoke-Gate "tests" { cargo test --features dev }

if ($Live) {
    Invoke-Gate "live Windows round-trips" {
        cargo test --features dev --test windows_integration -- --ignored --test-threads=1 --nocapture
    }
}

Write-Host "all checks passed" -ForegroundColor Green
