<#
.SYNOPSIS
    Removes claude-wt-restore: hooks from Claude Code settings, profile blocks, the sign-in entry and the binaries.

.DESCRIPTION
    Runs a temporary copy of the installed exe with "uninstall", so the install folder can be deleted.
    Session records stay in %LOCALAPPDATA%\claude-wt-restore unless -Purge is given.
    Backups of every file changed by install/uninstall stay next to those files (*.cwr-backup-*).

    irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/uninstall.ps1 | iex

.PARAMETER Purge
    Also delete session records, config and log.
#>
[CmdletBinding()]
param([switch]$Purge)

$ErrorActionPreference = 'Stop'

# Installed with the MSI package: remove the product with Windows Installer (that also undoes the integration).
$msiDir = (Get-ItemProperty -Path 'HKCU:\Software\claude-wt-restore' -Name InstallDir -ErrorAction SilentlyContinue).InstallDir
if ($msiDir) {
    $wi = New-Object -ComObject WindowsInstaller.Installer
    $codes = @($wi.ProductsEx('', '', 7) | Where-Object { $_.InstallProperty('ProductName') -eq 'claude-wt-restore' } | ForEach-Object { $_.ProductCode() })
    if ($codes.Count -eq 0) { throw "MSI installation found in $msiDir, but its product code is not registered" }
    $exe = Join-Path $msiDir 'claude-wt-restore.exe'
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('cwr-uninstall-' + [Guid]::NewGuid().ToString('N') + '.exe')
    if ($Purge -and (Test-Path -LiteralPath $exe)) { Copy-Item -LiteralPath $exe -Destination $tmp }
    foreach ($c in $codes) {
        $p = Start-Process -FilePath msiexec.exe -ArgumentList @('/x', $c, '/qn') -Wait -PassThru
        if ($p.ExitCode -ne 0) { throw "msiexec /x $c finished with exit code $($p.ExitCode)" }
    }
    if ($Purge -and (Test-Path -LiteralPath $tmp)) { & $tmp uninstall --purge; Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue }
    Write-Host 'claude-wt-restore (MSI) removed.'
    return
}
$installed = Join-Path $env:LOCALAPPDATA 'claude-wt-restore\bin\claude-wt-restore.exe'
if (-not (Test-Path -LiteralPath $installed)) {
    Write-Host "claude-wt-restore is not installed ($installed not found)."
    return
}
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('cwr-uninstall-' + [Guid]::NewGuid().ToString('N') + '.exe')
Copy-Item -LiteralPath $installed -Destination $tmp
try {
    $a = @('uninstall')
    if ($Purge) { $a += '--purge' }
    & $tmp @a
    if ($LASTEXITCODE -ne 0) { throw "uninstall finished with exit code $LASTEXITCODE" }
}
finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
}
