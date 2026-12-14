<#
.SYNOPSIS
    Removes Omaspec's user-level Windows integration (Start Menu, PATH, file
    associations, and optionally installed binaries/settings).

.PARAMETER PurgeSettings
    Also remove %LOCALAPPDATA%\omaspec (saved session, themes, and settings).
#>
[CmdletBinding()]
param(
    [switch]$PurgeSettings
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Omaspec"
$ScriptDir = (Resolve-Path (Split-Path -Parent $MyInvocation.MyCommand.Path)).Path

# 1. Remove Start Menu shortcut.
$shortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Omaspec.lnk"
if (Test-Path $shortcutPath) {
    Remove-Item -Force $shortcutPath
    Write-Host "Removed Start Menu shortcut."
}

# 2. Remove per-user file associations.
$classes = "HKCU:\Software\Classes"
$progId = "Omaspec.Diagram"
foreach ($ext in @(".puml", ".plantuml", ".wsd", ".mmd", ".mermaid")) {
    $extKey = Join-Path $classes $ext
    if (Test-Path $extKey) {
        $cur = (Get-ItemProperty -Path $extKey -Name "(Default)" -ErrorAction SilentlyContinue)."(Default)"
        if ($cur -eq $progId) {
            Remove-ItemProperty -Path $extKey -Name "(Default)" -ErrorAction SilentlyContinue
        }
        $openWithKey = Join-Path $extKey "OpenWithProgids"
        if (Test-Path $openWithKey) {
            Remove-ItemProperty -Path $openWithKey -Name $progId -ErrorAction SilentlyContinue
        }
    }
}
foreach ($key in @(
    (Join-Path $classes $progId),
    (Join-Path $classes "Applications\omaspec.exe")
)) {
    if (Test-Path $key) {
        Remove-Item -Recurse -Force $key
    }
}
Write-Host "Removed per-user file associations."

# 3. Remove from User PATH.
$curPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($curPath) {
    $filtered = $curPath -split ";" | Where-Object {
        $_ -ne "" -and
        $_.TrimEnd("\") -ine $InstallDir.TrimEnd("\") -and
        $_.TrimEnd("\") -ine $ScriptDir.TrimEnd("\")
    }
    [Environment]::SetEnvironmentVariable("Path", ($filtered -join ";"), "User")
    Write-Host "Cleaned User PATH."
}

# 4. Remove installed binaries in %LOCALAPPDATA%\Programs\Omaspec (if not running from there).
if ((Test-Path $InstallDir) -and ($InstallDir.TrimEnd("\") -ine $ScriptDir.TrimEnd("\"))) {
    Remove-Item -Recurse -Force $InstallDir
    Write-Host "Removed $InstallDir."
} elseif (Test-Path $InstallDir) {
    Write-Host "Note: delete $InstallDir manually after this script exits."
}

if ($PurgeSettings) {
    $stateDir = Join-Path $env:LOCALAPPDATA "omaspec"
    if (Test-Path $stateDir) {
        Remove-Item -Recurse -Force $stateDir
        Write-Host "Removed settings directory $stateDir."
    }
}

Write-Host "Omaspec uninstalled."
