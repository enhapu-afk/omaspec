<#
.SYNOPSIS
    Installs Omaspec for the current Windows user (no administrator rights required).

.DESCRIPTION
    Copies Omaspec into %LOCALAPPDATA%\Programs\Omaspec (unless -InPlace is set),
    adds it to the user PATH, creates a Start Menu shortcut, and registers
    per-user file associations for .puml, .plantuml, .wsd, .mmd, and .mermaid.

.PARAMETER InPlace
    Register Omaspec directly from the folder containing this script instead of
    copying files to %LOCALAPPDATA%\Programs\Omaspec.

.PARAMETER NoAssociations
    Skip registering file associations (.puml, .mmd, ...).
#>
[CmdletBinding()]
param(
    [switch]$InPlace,
    [switch]$NoAssociations
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$SourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$SourceExe = Join-Path $SourceDir "omaspec.exe"
if (-not (Test-Path $SourceExe)) {
    throw "omaspec.exe not found next to this script ($SourceDir)."
}

if ($InPlace) {
    $InstallDir = (Resolve-Path $SourceDir).Path
} else {
    $InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Omaspec"
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    foreach ($name in @(
        "omaspec.exe",
        "omaspec.com",
        "LICENSE",
        "README.md",
        "README-WINDOWS.txt",
        "OFL.txt",
        "install-windows.ps1",
        "uninstall-windows.ps1"
    )) {
        $src = Join-Path $SourceDir $name
        if (Test-Path $src) {
            Copy-Item -Force -Path $src -Destination (Join-Path $InstallDir $name)
        }
    }
}

$ExePath = Join-Path $InstallDir "omaspec.exe"

# 1. Add to User PATH if not already present.
$curPath = [Environment]::GetEnvironmentVariable("Path", "User")
$parts = @()
if ($curPath) {
    $parts = $curPath -split ";" | Where-Object { $_ -ne "" }
}
$alreadyInPath = $parts | Where-Object { $_.TrimEnd("\") -ieq $InstallDir.TrimEnd("\") }
if (-not $alreadyInPath) {
    $newPath = ($parts + $InstallDir) -join ";"
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
    Write-Host "Added $InstallDir to User PATH."
} else {
    Write-Host "User PATH already contains $InstallDir."
}

# 2. Create Start Menu shortcut.
$startMenu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
New-Item -ItemType Directory -Force -Path $startMenu | Out-Null
$shortcutPath = Join-Path $startMenu "Omaspec.lnk"
$wsh = New-Object -ComObject WScript.Shell
$shortcut = $wsh.CreateShortcut($shortcutPath)
$shortcut.TargetPath = $ExePath
$shortcut.WorkingDirectory = $env:USERPROFILE
$shortcut.IconLocation = "$ExePath,0"
$shortcut.Description = "Omaspec - PlantUML and Mermaid editor"
$shortcut.Save()
Write-Host "Created Start Menu shortcut: $shortcutPath"

# 3. Register per-user file associations (HKCU\Software\Classes).
if (-not $NoAssociations) {
    $classes = "HKCU:\Software\Classes"
    $progId = "Omaspec.Diagram"
    $progKey = Join-Path $classes $progId
    New-Item -Path $progKey -Force | Out-Null
    Set-ItemProperty -Path $progKey -Name "(Default)" -Value "Omaspec Diagram"

    $iconKey = Join-Path $progKey "DefaultIcon"
    New-Item -Path $iconKey -Force | Out-Null
    Set-ItemProperty -Path $iconKey -Name "(Default)" -Value "`"$ExePath`",0"

    $cmdKey = Join-Path $progKey "shell\open\command"
    New-Item -Path $cmdKey -Force | Out-Null
    Set-ItemProperty -Path $cmdKey -Name "(Default)" -Value "`"$ExePath`" `"%1`""

    # Register in Applications so Windows "Open with" lists Omaspec cleanly.
    $appCmdKey = Join-Path $classes "Applications\omaspec.exe\shell\open\command"
    New-Item -Path $appCmdKey -Force | Out-Null
    Set-ItemProperty -Path $appCmdKey -Name "(Default)" -Value "`"$ExePath`" `"%1`""
    $appKey = Join-Path $classes "Applications\omaspec.exe"
    Set-ItemProperty -Path $appKey -Name "FriendlyAppName" -Value "Omaspec"

    foreach ($ext in @(".puml", ".plantuml", ".wsd", ".mmd", ".mermaid")) {
        $extKey = Join-Path $classes $ext
        New-Item -Path $extKey -Force | Out-Null
        Set-ItemProperty -Path $extKey -Name "(Default)" -Value $progId
        $openWithKey = Join-Path $extKey "OpenWithProgids"
        New-Item -Path $openWithKey -Force | Out-Null
        New-ItemProperty -Path $openWithKey -Name $progId -Value ([byte[]]@()) -PropertyType Binary -Force | Out-Null
    }
    Write-Host "Registered file associations for .puml, .plantuml, .wsd, .mmd, .mermaid."
}

Write-Host ""
Write-Host "Omaspec installed in $InstallDir."
Write-Host "Reopen Windows Terminal to use 'omaspec' from any folder."
