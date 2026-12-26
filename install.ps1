<#
.SYNOPSIS
    Build, install, or uninstall Cibal on Windows (PowerShell).

.EXAMPLE
    .\install.ps1
    .\install.ps1 -Prefix "C:\Tools\Cibal" -AddPath
    .\install.ps1 -Prefix "D:\dev\cibal" -BinDir "D:\bin" -LibDir "D:\share\cibal"
    .\install.ps1 -Prefix "C:\Tools\Cibal" -Uninstall
#>

[CmdletBinding()]
param(
    [string]$Prefix = (Join-Path $env:LOCALAPPDATA "Cibal"),
    [string]$BinDir = "",
    [string]$LibDir = "",
    [switch]$AddPath,
    [switch]$Uninstall,
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($BinDir)) {
    $BinDir = Join-Path $Prefix "bin"
}
if ([string]::IsNullOrWhiteSpace($LibDir)) {
    $LibDir = Join-Path (Join-Path $Prefix "lib") "cibal"
}

$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
$Manifest = Join-Path $RepoRoot "transpiler\Cargo.toml"
$BinSrc = Join-Path $RepoRoot "transpiler\target\release\cibal.exe"
$BinLocalDir = Join-Path $RepoRoot "bin"
$BinLocal = Join-Path $BinLocalDir "cibal.exe"
$LibSrc = Join-Path $RepoRoot "lib"
$InstalledExe = Join-Path $BinDir "cibal.exe"

if ($Uninstall) {
    if (Test-Path $InstalledExe) {
        Remove-Item -Force $InstalledExe
    }
    if (Test-Path $LibDir) {
        Remove-Item -Recurse -Force $LibDir
    }
    Write-Host "Removed $InstalledExe and $LibDir"
    exit 0
}

if (-not $SkipBuild) {
    Write-Host "Building Cibal release binary..."
    & cargo build --release --manifest-path $Manifest
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
    New-Item -ItemType Directory -Force -Path $BinLocalDir | Out-Null
    Copy-Item -Force $BinSrc $BinLocal
    Write-Host "Built $BinLocal"
} elseif (-not (Test-Path $BinLocal)) {
    throw "Cannot use -SkipBuild because '$BinLocal' does not exist."
}

New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
Copy-Item -Force $BinLocal $InstalledExe

if (Test-Path $LibDir) {
    Remove-Item -Recurse -Force $LibDir
}
New-Item -ItemType Directory -Force -Path $LibDir | Out-Null
Copy-Item -Recurse -Force (Join-Path $LibSrc "*") $LibDir

Write-Host "Installed binary : $InstalledExe"
Write-Host "Installed stdlib : $LibDir"

if ($AddPath) {
    $CurrentPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($null -eq $CurrentPath) { $CurrentPath = "" }
    $Parts = $CurrentPath.Split(";", [System.StringSplitOptions]::RemoveEmptyEntries) | ForEach-Object { $_.TrimEnd("\") }
    $Target = $BinDir.TrimEnd("\")
    if ($Parts -contains $Target) {
        Write-Host "PATH already contains $BinDir"
    } else {
        $NewPath = if ([string]::IsNullOrWhiteSpace($CurrentPath)) { $BinDir } else { "$CurrentPath;$BinDir" }
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        Write-Host "Added $BinDir to User PATH (restart terminal to take effect)"
    }
} else {
    Write-Host ""
    Write-Host "To add cibal to User PATH automatically, re-run with:"
    Write-Host "  .\install.ps1 -Prefix `"$Prefix`" -AddPath"
}
