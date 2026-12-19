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
