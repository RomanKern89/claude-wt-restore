<#
.SYNOPSIS
    Builds the release binaries and writes dist\ with SHA256SUMS.txt (run from the repository root).
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo test --release
    if ($LASTEXITCODE -ne 0) { throw "tests failed" }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "build failed" }
    $dist = Join-Path $root 'dist'
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    $files = @('claude-wt-restore.exe', 'claude-wt-restore-logon.exe')
    foreach ($f in $files) { Copy-Item -Force (Join-Path $root "target\release\$f") $dist }
    Copy-Item -Force (Join-Path $root 'scripts\install.ps1') $dist
    Copy-Item -Force (Join-Path $root 'scripts\uninstall.ps1') $dist
    $lines = foreach ($f in $files + @('install.ps1', 'uninstall.ps1')) {
        $h = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $dist $f)).Hash.ToLowerInvariant()
        "$h  $f"
    }
    [IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"))
    Get-Content (Join-Path $dist 'SHA256SUMS.txt')
}
finally {
    Pop-Location
}
