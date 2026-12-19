<#
.SYNOPSIS
    Installs claude-wt-restore: reopens Claude Code sessions in Windows Terminal after the window was closed.

.DESCRIPTION
    Downloads the release binaries from GitHub (or takes them from -FromDir), checks their SHA-256 against
    SHA256SUMS.txt and runs "claude-wt-restore.exe install", which:
      * copies the binaries to %LOCALAPPDATA%\claude-wt-restore\bin
      * adds hooks to settings.json of every Claude Code config folder it finds (existing hooks are kept)
      * adds a marked block to the PowerShell profiles (Windows PowerShell 5.1 and PowerShell 7)
    Every changed file is backed up first. Running it again is safe (nothing changes twice).

    One-liner:
      irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1 | iex
    With options:
      & ([scriptblock]::Create((irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1))) -AtLogon

.PARAMETER Version
    Release tag to install, for example v1.0.0. Default: the latest release.
.PARAMETER FromDir
    Install from local files (claude-wt-restore.exe, claude-wt-restore-logon.exe, SHA256SUMS.txt) instead of downloading.
.PARAMETER ConfigDir
    Extra Claude Code config folders (CLAUDE_CONFIG_DIR values). ~/.claude, $env:CLAUDE_CONFIG_DIR and ~/.claude* folders are found automatically.
.PARAMETER AtLogon
    Also restore sessions automatically after signing in to Windows.
.PARAMETER Bash
    Also add the block to ~/.bashrc (Git Bash in Windows Terminal).
.PARAMETER NoProfile
    Do not touch PowerShell profiles (restore manually with claude-wt-restore restore).
.PARAMETER SkipHashCheck
    Only with -FromDir and a locally built exe that has no SHA256SUMS.txt.
#>
[CmdletBinding()]
param(
    [string]$Version = 'latest',
    [string]$FromDir = '',
    [string[]]$ConfigDir = @(),
    [switch]$AtLogon,
    [switch]$Bash,
    [switch]$NoProfile,
    [switch]$SkipHashCheck
)

$ErrorActionPreference = 'Stop'
$Repo = 'RomanKern89/claude-wt-restore'
$Files = @('claude-wt-restore.exe', 'claude-wt-restore-logon.exe')

# An MSI installation is updated with a newer MSI, not with this script (two copies would fight over the hooks).
$msiDir = (Get-ItemProperty -Path 'HKCU:\Software\claude-wt-restore' -Name InstallDir -ErrorAction SilentlyContinue).InstallDir
if ($msiDir) {
    throw "claude-wt-restore is installed with the MSI package ($msiDir). Update it with a newer claude-wt-restore-x64.msi, or remove it in Settings > Apps first."
}

function Get-Sums([string]$Path) {
    $map = @{}
    foreach ($line in (Get-Content -LiteralPath $Path)) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(\S+)\s*$') { $map[$Matches[2]] = $Matches[1].ToLowerInvariant() }
    }
    return $map
}

$work = Join-Path ([IO.Path]::GetTempPath()) ('cwr-install-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    if ($FromDir) {
        foreach ($f in $Files + @('SHA256SUMS.txt')) {
            $src = Join-Path $FromDir $f
            if (Test-Path -LiteralPath $src) { Copy-Item -LiteralPath $src -Destination $work }
        }
    }
    else {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072  # TLS 1.2
        if ($Version -eq 'latest') { $base = "https://github.com/$Repo/releases/latest/download" }
        else { $base = "https://github.com/$Repo/releases/download/$Version" }
        foreach ($f in $Files + @('SHA256SUMS.txt')) {
            Write-Host "Downloading $f ..."
            Invoke-WebRequest -UseBasicParsing -Uri "$base/$f" -OutFile (Join-Path $work $f)
        }
    }

    $exe = Join-Path $work 'claude-wt-restore.exe'
    if (-not (Test-Path -LiteralPath $exe)) { throw "claude-wt-restore.exe not found" }

    $sumsFile = Join-Path $work 'SHA256SUMS.txt'
    if (Test-Path -LiteralPath $sumsFile) {
        $sums = Get-Sums $sumsFile
        foreach ($f in $Files) {
            $p = Join-Path $work $f
            if (-not (Test-Path -LiteralPath $p)) { continue }
            $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash.ToLowerInvariant()
            if (-not $sums.ContainsKey($f)) { throw "$f is not listed in SHA256SUMS.txt" }
            if ($sums[$f] -ne $actual) { throw "SHA-256 mismatch for $f (expected $($sums[$f]), got $actual). Nothing was installed." }
            Write-Host "SHA-256 OK  $f"
        }
    }
    elseif (-not $SkipHashCheck) {
        throw "SHA256SUMS.txt not found; refusing to install unverified binaries (use -SkipHashCheck for a local build)"
    }

    $installArgs = @('install')
    foreach ($d in $ConfigDir) { $installArgs += @('--config-dir', $d) }
    if ($AtLogon) { $installArgs += '--at-logon' }
    if ($Bash) { $installArgs += '--bash' }
    if ($NoProfile) { $installArgs += '--no-profile' }
    & $exe @installArgs
    if ($LASTEXITCODE -ne 0) { throw "install finished with exit code $LASTEXITCODE" }

    $installed = Join-Path $env:LOCALAPPDATA 'claude-wt-restore\bin\claude-wt-restore.exe'
    & $installed doctor
}
finally {
    Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
}
