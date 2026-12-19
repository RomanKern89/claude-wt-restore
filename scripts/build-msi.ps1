<#
.SYNOPSIS
    Builds dist\claude-wt-restore-x64.msi (per-user, no administrator rights) with WiX Toolset v5
    and rewrites dist\SHA256SUMS.txt. Run scripts\build-release.ps1 first.

.DESCRIPTION
    Needs the WiX .NET tool and two extensions (installed once):
        dotnet tool install --global wix --version 5.0.2
        wix extension add -g WixToolset.UI.wixext/5.0.2
        wix extension add -g WixToolset.Util.wixext/5.0.2
    The MSI version is taken from "claude-wt-restore.exe version", so it always equals the exe version.

.PARAMETER ExeDir
    Folder with claude-wt-restore.exe and claude-wt-restore-logon.exe (default: dist).

.PARAMETER OutDir
    Where the MSI goes (default: dist). SHA256SUMS.txt is rewritten there.
#>
param(
    [string]$ExeDir = '',
    [string]$OutDir = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $ExeDir) { $ExeDir = Join-Path $root 'dist' }
if (-not $OutDir) { $OutDir = Join-Path $root 'dist' }
$ExeDir = (Resolve-Path $ExeDir).Path
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path $OutDir).Path

$exe = Join-Path $ExeDir 'claude-wt-restore.exe'
if (-not (Test-Path $exe)) { throw "$exe not found - run scripts\build-release.ps1 first" }
if (-not (Get-Command wix -ErrorAction SilentlyContinue)) { throw 'wix not found: dotnet tool install --global wix --version 5.0.2' }

# version of the exe = version of the MSI
$verLine = (& $exe version) | Select-Object -First 1
if ($verLine -notmatch '(\d+\.\d+\.\d+)') { throw "cannot read the exe version from: $verLine" }
$version = $Matches[1]

# license dialog text (RTF) from LICENSE
$obj = Join-Path $root 'target\msi'
New-Item -ItemType Directory -Force -Path $obj | Out-Null
$lic = [IO.File]::ReadAllText((Join-Path $root 'LICENSE'))
$lic = $lic.Replace('\', '\\').Replace('{', '\{').Replace('}', '\}')
$body = (($lic -replace "`r", '') -split "`n") -join "\par`r`n"
$rtf = "{\rtf1\ansi\ansicpg1252\deff0{\fonttbl{\f0\fswiss Segoe UI;}}\fs18`r`n" + $body + "`r`n}"
$rtfPath = Join-Path $obj 'License.rtf'
[IO.File]::WriteAllText($rtfPath, $rtf, [Text.Encoding]::ASCII)

$msi = Join-Path $OutDir 'claude-wt-restore-x64.msi'
$wxs = Join-Path $root 'installer\claude-wt-restore.wxs'
& wix build $wxs -arch x64 -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext `
    -d "Version=$version" -d "ExeDir=$ExeDir" -d "LicenseRtf=$rtfPath" `
    -intermediatefolder $obj -o $msi
if ($LASTEXITCODE -ne 0) { throw "wix build failed ($LASTEXITCODE)" }
# ICE91 only notes that a per-user-only package installs into the user profile, which is the intent;
# ICE61 notes that a rebuild of the same version replaces the installed one (AllowSameVersionUpgrades), also intended
& wix msi validate -sice ICE91 -sice ICE61 $msi
if ($LASTEXITCODE -ne 0) { throw "MSI validation (ICE) failed ($LASTEXITCODE)" }
Remove-Item -Force -ErrorAction SilentlyContinue (Join-Path $OutDir 'claude-wt-restore-x64.wixpdb')
Write-Output "MSI $version -> $msi"

$names = @('claude-wt-restore.exe', 'claude-wt-restore-logon.exe', 'claude-wt-restore-x64.msi', 'install.ps1', 'uninstall.ps1')
$lines = foreach ($f in $names) {
    $p = Join-Path $OutDir $f
    if (Test-Path $p) {
        $h = (Get-FileHash -Algorithm SHA256 -LiteralPath $p).Hash.ToLowerInvariant()
        "$h  $f"
    }
}
[IO.File]::WriteAllText((Join-Path $OutDir 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"))
Get-Content (Join-Path $OutDir 'SHA256SUMS.txt')
