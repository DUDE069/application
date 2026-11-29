# ==============================================================================
# DUDE Windows Utilities - Automated Universal Installer
# Repository: https://github.com/DUDE069/application
# Usage:
#   powershell -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex"
#   Or locally: .\install.ps1 [-App "all"|"activity-notch"|"quick-notes"|"keyboard-sound-effects"]
# ==============================================================================

[CmdletBinding()]
param(
    [string]$App = "all",
    [switch]$EnableStartup = $false,
    [switch]$Silent = $false,
    [string]$CustomInstallDir = ""
)

$ErrorActionPreference = "Stop"

function Write-BrandHeader {
    Write-Host ""
    Write-Host " ============================================================" -ForegroundColor Cyan
    Write-Host "       DUDE Windows Utilities - Software Distribution        " -ForegroundColor Yellow
    Write-Host "       Lightweight * Standalone * High Performance           " -ForegroundColor White
    Write-Host " ============================================================" -ForegroundColor Cyan
    Write-Host ""
}

Write-BrandHeader

# Define installation paths (Per-User, Zero Admin Required)
$DefaultInstallRoot = if ($CustomInstallDir) { $CustomInstallDir } else {
    Join-Path $env:LOCALAPPDATA "Programs\DUDE-Utilities"
}
$DesktopFolder = Join-Path ([Environment]::GetFolderPath("Desktop")) "DUDE Applications"
$StartMenuFolder = Join-Path ([Environment]::GetFolderPath("Programs")) "DUDE Utilities"
$CatalogUrl = "https://raw.githubusercontent.com/DUDE069/application/main/distribution/apps.json"
$LocalCatalogPath = Join-Path $PSScriptRoot "distribution\apps.json"

# Step 1: Load Catalog Configuration
Write-Host " [*] Fetching application catalog..." -ForegroundColor Gray
$Catalog = $null

if (Test-Path $LocalCatalogPath) {
    try {
        $Catalog = Get-Content $LocalCatalogPath -Raw | ConvertFrom-Json
        Write-Host " [+] Loaded catalog from local repository." -ForegroundColor Green
    } catch {
        Write-Warning "Could not parse local catalog: $_"
    }
}

if (-not $Catalog) {
    try {
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        $json = (New-Object Net.WebClient).DownloadString($CatalogUrl)
        $Catalog = $json | ConvertFrom-Json
        Write-Host " [+] Loaded catalog from GitHub repository." -ForegroundColor Green
    } catch {
        Write-Error "Failed to download app catalog from GitHub. Please check your internet connection."
        return
    }
}

# Filter for published apps only
$PublishedApps = $Catalog.apps | Where-Object { $_.published -eq $true }

if (-not $PublishedApps -or $PublishedApps.Count -eq 0) {
    Write-Warning "No published applications found in the catalog."
    return
}

# Determine which apps to install
$Targets = @()
if ($App -eq "all") {
    $Targets = $PublishedApps
} else {
    $Target = $PublishedApps | Where-Object { $_.id -eq $App -or $_.name -like "*$App*" }
    if ($Target) {
        $Targets = @($Target)
    } else {
        Write-Host " Available applications:" -ForegroundColor Yellow
        foreach ($a in $PublishedApps) {
            Write-Host "  - [$($a.id)] $($a.name)" -ForegroundColor White
        }
        Write-Error "Application '$App' not found in published catalog."
        return
    }
}

Write-Host " [*] Target Installation Directory: $DefaultInstallRoot" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $DefaultInstallRoot | Out-Null
New-Item -ItemType Directory -Force -Path $DesktopFolder | Out-Null
New-Item -ItemType Directory -Force -Path $StartMenuFolder | Out-Null

# Save local copy of catalog for offline management / updater
$Catalog | ConvertTo-Json -Depth 10 | Set-Content (Join-Path $DefaultInstallRoot "apps.json") -Encoding UTF8

# WScript Shell for creating .lnk shortcuts
$WshShell = New-Object -ComObject WScript.Shell

# Helper function to create shortcuts
function New-AppShortcut {
    param(
        [string]$ShortcutPath,
        [string]$TargetPath,
        [string]$WorkingDir,
        [string]$Description,
        [string]$IconLocation = ""
    )
    $sc = $WshShell.CreateShortcut($ShortcutPath)
    $sc.TargetPath = $TargetPath
    $sc.WorkingDirectory = $WorkingDir
    $sc.Description = $Description
    if ($IconLocation -and (Test-Path $IconLocation)) {
        $sc.IconLocation = $IconLocation
    }
    $sc.Save()
}

# Step 2: Install Target Applications
foreach ($item in $Targets) {
    Write-Host "`n------------------------------------------------------------" -ForegroundColor DarkGray
    Write-Host " Installing: $($item.name) (v$($item.version))" -ForegroundColor Yellow
    Write-Host " Category:   $($item.category)" -ForegroundColor Gray
    Write-Host " Details:    $($item.tagline)" -ForegroundColor Gray

    $AppInstallDir = Join-Path $DefaultInstallRoot $item.id
    New-Item -ItemType Directory -Force -Path $AppInstallDir | Out-Null
    $TargetExePath = Join-Path $AppInstallDir $item.executable

    # Check for local developer workspace sources first (Owner support!)
    $LocalFound = $false
    $CandidateLocalSources = @(
        "D:\dynamic island",
        "D:\INSANE-NOTES",
        "D:\KEY-SOUNDEFFECT",
        "C:\Users\ariya\.gemini\antigravity\scratch\INSANE"
    )

    if ($item.id -eq "activity-notch") {
        $candidateExe = "D:\dynamic island\INSANE-Notch.exe"
        if (Test-Path $candidateExe) {
            Write-Host " [Owner Mode] Copying local verified binary from $candidateExe..." -ForegroundColor Magenta
            Copy-Item $candidateExe $TargetExePath -Force
            $LocalFound = $true
        }
    } elseif ($item.id -eq "quick-notes") {
        $candidateExe = "D:\INSANE-NOTES\INSANE-NOTES.exe"
        if (Test-Path $candidateExe) {
            Write-Host " [Owner Mode] Copying local verified binary from $candidateExe..." -ForegroundColor Magenta
            Copy-Item $candidateExe $TargetExePath -Force
            $LocalFound = $true
        }
    } elseif ($item.id -eq "keyboard-sound-effects") {
        $candidateZip = "D:\KEY-SOUNDEFFECT\dist\KeyboardSoundStudio-v1.0.0-windows-x64.zip"
        if (Test-Path $candidateZip) {
            Write-Host " [Owner Mode] Extracting local package from $candidateZip..." -ForegroundColor Magenta
            Expand-Archive -Path $candidateZip -DestinationPath $AppInstallDir -Force
            $LocalFound = $true
        }
    }

    # If not on owner machine, download from GitHub Release
    if (-not $LocalFound -or -not (Test-Path $TargetExePath)) {
        if ($item.download_url) {
            Write-Host " [*] Downloading release package from: $($item.download_url)..." -ForegroundColor Cyan
            $tempZip = Join-Path $env:TEMP "$($item.id)-pkg.zip"
            try {
                Invoke-WebRequest -Uri $item.download_url -OutFile $tempZip -UseBasicParsing
                Expand-Archive -Path $tempZip -DestinationPath $AppInstallDir -Force
                Remove-Item $tempZip -Force -ErrorAction SilentlyContinue
                Write-Host " [+] Extracted release files." -ForegroundColor Green
            } catch {
                Write-Warning "Could not download remote asset ($($_.Exception.Message))."
                if (-not (Test-Path $TargetExePath)) {
                    # Create a starter launcher placeholder with instruction
                    $placeholderBat = Join-Path $AppInstallDir "launch.bat"
                    "@echo off`necho Launching $($item.name)...`npause" | Set-Content $placeholderBat
                    Write-Host " [!] Release package pending on GitHub Releases. Created local starter stub." -ForegroundColor Yellow
                }
            }
        }
    }

    # Create Desktop Shortcut
    $DesktopShortcut = Join-Path $DesktopFolder "$($item.name).lnk"
    $ResolvedExe = if (Test-Path $TargetExePath) { $TargetExePath } else { Join-Path $AppInstallDir "launch.bat" }
    New-AppShortcut -ShortcutPath $DesktopShortcut -TargetPath $ResolvedExe -WorkingDir $AppInstallDir -Description $item.tagline

    # Create Start Menu Shortcut
    $StartMenuShortcut = Join-Path $StartMenuFolder "$($item.name).lnk"
    New-AppShortcut -ShortcutPath $StartMenuShortcut -TargetPath $ResolvedExe -WorkingDir $AppInstallDir -Description $item.tagline

    Write-Host " [+] Shortcuts created in Desktop 'DUDE Applications' and Start Menu." -ForegroundColor Green

    # Optional: Configure Startup if requested
    if ($EnableStartup -and $item.supports_startup) {
        $RegKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        Set-ItemProperty -Path $RegKey -Name $item.startup_key -Value "`"$ResolvedExe`""
        Write-Host " [+] Configured automatic sign-in startup." -ForegroundColor Green
    }
}

# Step 3: Create Suite Hub Launcher & Maintenance Utilities
$HubBat = Join-Path $DesktopFolder "Open DUDE Applications Hub.bat"
$HubScript = @"
@echo off
title DUDE Applications Hub
cls
echo ============================================================
echo           DUDE Windows Utilities - Quick Launcher           
echo ============================================================
echo.
echo  [1] Activity Notch (Dynamic Island)
echo  [2] Quick Notes (INSANE-NOTES)
echo  [3] Keyboard Sound Studio
echo  [4] Check for Updates
echo  [5] Open Applications Folder
echo  [6] Exit
echo.
set /p opt="Select an application to launch [1-6]: "
if "%opt%"=="1" start "" "$DefaultInstallRoot\activity-notch\INSANE-Notch.exe"
if "%opt%"=="2" start "" "$DefaultInstallRoot\quick-notes\INSANE-NOTES.exe"
if "%opt%"=="3" (
    if exist "$DefaultInstallRoot\keyboard-sound-effects\KeyboardSoundStudio.exe" (
        start "" "$DefaultInstallRoot\keyboard-sound-effects\KeyboardSoundStudio.exe"
    ) else (
        explorer "$DefaultInstallRoot\keyboard-sound-effects"
    )
)
if "%opt%"=="4" powershell -ExecutionPolicy Bypass -File "$DefaultInstallRoot\update.ps1"
if "%opt%"=="5" explorer "$DefaultInstallRoot"
if "%opt%"=="6" exit
exit
"@
$HubScript | Set-Content $HubBat -Encoding ASCII

# Create Start Menu entry for Hub
New-AppShortcut -ShortcutPath (Join-Path $StartMenuFolder "DUDE Applications Hub.lnk") -TargetPath $HubBat -WorkingDir $DesktopFolder -Description "Launch your installed DUDE Utilities"

# Create Update script
$UpdatePs1 = Join-Path $DefaultInstallRoot "update.ps1"
$UpdateScript = @"
Write-Host 'Checking for DUDE Utilities updates from GitHub...' -ForegroundColor Cyan
powershell -ExecutionPolicy Bypass -Command `"irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex`"
"@
$UpdateScript | Set-Content $UpdatePs1 -Encoding UTF8

# Create Uninstall script
$UninstallPs1 = Join-Path $DefaultInstallRoot "uninstall.ps1"
$UninstallScript = @"
Write-Host 'Uninstalling DUDE Windows Utilities...' -ForegroundColor Yellow
`$Root = '$DefaultInstallRoot'
`$Desktop = '$DesktopFolder'
`$StartMenu = '$StartMenuFolder'

# Remove Startup Registry entries
`$CatalogPath = Join-Path `$Root 'apps.json'
if (Test-Path `$CatalogPath) {
    `$cat = Get-Content `$CatalogPath -Raw | ConvertFrom-Json
    foreach (`$app in `$cat.apps) {
        if (`$app.startup_key) {
            Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name `$app.startup_key -ErrorAction SilentlyContinue
        }
    }
}

Remove-Item -Recurse -Force `$Desktop -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force `$StartMenu -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force `$Root -ErrorAction SilentlyContinue

Write-Host 'DUDE Utilities have been cleanly uninstalled.' -ForegroundColor Green
pause
"@
$UninstallScript | Set-Content $UninstallPs1 -Encoding UTF8

# Create an Uninstall shortcut on Desktop and Start Menu
$UninstallBat = Join-Path $StartMenuFolder "Uninstall DUDE Utilities.bat"
"@echo off`npowershell -ExecutionPolicy Bypass -File `"$UninstallPs1`"" | Set-Content $UninstallBat

Write-Host "`n ============================================================" -ForegroundColor Green
Write-Host "                INSTALLATION COMPLETED!                     " -ForegroundColor Green
Write-Host " ============================================================" -ForegroundColor Green
Write-Host "  * Desktop Folder:       $DesktopFolder" -ForegroundColor White
Write-Host "  * Start Menu Folder:    $StartMenuFolder" -ForegroundColor White
Write-Host "  * Binaries Location:    $DefaultInstallRoot" -ForegroundColor White
Write-Host "`n You can launch your applications immediately from the Desktop folder!" -ForegroundColor Cyan
Write-Host ""
