# ==============================================================================
# DUDE Windows Utilities - Automated Universal Installer & Updater
# Repository: https://github.com/DUDE069/application
# Usage:
#   powershell -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex"
#   Or locally: .\install.ps1 [-App "all"|"activity-notch"|"quick-notes"|"keyboard-sound-effects"] [-Force]
# ==============================================================================

[CmdletBinding()]
param(
    [string]$App = "all",
    [switch]$EnableStartup = $false,
    [switch]$Silent = $false,
    [switch]$Force = $false,
    [switch]$CheckOnly = $false,
    [switch]$SkipShortcuts = $false,
    [switch]$RemoteOnly = $false,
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
$CatalogUrl = "https://raw.githubusercontent.com/DUDE069/application/main/distribution/apps.json?t=$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds())"
$LocalCatalogPath = if ($PSScriptRoot) { Join-Path $PSScriptRoot "distribution\apps.json" } else { "" }

# Step 1: Load Catalog Configuration
Write-Host " [*] Fetching application catalog..." -ForegroundColor Gray
$Catalog = $null

if ($LocalCatalogPath -and (Test-Path $LocalCatalogPath)) {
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
        $wc = New-Object Net.WebClient
        $wc.Headers.Add("Cache-Control", "no-cache")
        $json = $wc.DownloadString($CatalogUrl)
        $Catalog = $json | ConvertFrom-Json
        Write-Host " [+] Loaded latest catalog from GitHub repository." -ForegroundColor Green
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

# Determine which apps to install/update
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

# Load installed version state
$VersionsFile = Join-Path $DefaultInstallRoot "installed_versions.json"
$InstalledVersions = @{}
if (Test-Path $VersionsFile) {
    try {
        $loaded = Get-Content $VersionsFile -Raw | ConvertFrom-Json
        foreach ($p in $loaded.PSObject.Properties) {
            $InstalledVersions[$p.Name] = $p.Value
        }
    } catch {}
}

if ($CheckOnly) {
    Write-Host " [*] Checking installed versions against GitHub catalog..." -ForegroundColor Cyan
    foreach ($item in $Targets) {
        $curVer = if ($InstalledVersions.ContainsKey($item.id)) { $InstalledVersions[$item.id] } else { "Not tracked" }
        $AppInstallDir = Join-Path $DefaultInstallRoot $item.id
        $TargetExePath = Join-Path $AppInstallDir $item.executable
        if (-not (Test-Path $TargetExePath)) { $curVer = "Not installed" }
        $status = if ($curVer -eq $item.version) { "Up to date (v$($item.version))" } else { "Update available: $curVer -> v$($item.version)" }
        Write-Host "  - $($item.name): $status" -ForegroundColor White
    }
    return
}

Write-Host " [*] Target Installation Directory: $DefaultInstallRoot" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $DefaultInstallRoot | Out-Null
if (-not $SkipShortcuts) {
    New-Item -ItemType Directory -Force -Path $DesktopFolder | Out-Null
    New-Item -ItemType Directory -Force -Path $StartMenuFolder | Out-Null
}

# Save local copy of catalog for offline management / updater
$Catalog | ConvertTo-Json -Depth 10 | Set-Content (Join-Path $DefaultInstallRoot "apps.json") -Encoding UTF8

# WScript Shell for creating .lnk shortcuts
$WshShell = New-Object -ComObject WScript.Shell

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

function Stop-RunningApp {
    param([string]$ExecutableName)
    $procName = [System.IO.Path]::GetFileNameWithoutExtension($ExecutableName)
    $running = Get-Process -Name $procName -ErrorAction SilentlyContinue
    if ($running) {
        Write-Host " [*] Stopping running instance of $procName before updating..." -ForegroundColor Yellow
        $running | ForEach-Object {
            try {
                if (-not $_.CloseMainWindow()) {
                    $_.Kill()
                } else {
                    if (-not $_.WaitForExit(1500)) { $_.Kill() }
                }
            } catch {
                try { $_.Kill() } catch {}
            }
        }
        Start-Sleep -Milliseconds 350
        return $true
    }
    return $false
}

function Expand-PackagePreservingConfig {
    param(
        [string]$ZipPath,
        [string]$DestinationDir
    )
    $preserved = @{}
    $preserveRelativePaths = @(
        "config\audio-settings.json",
        "config\key-mappings.json"
    )
    foreach ($rel in $preserveRelativePaths) {
        $full = Join-Path $DestinationDir $rel
        if (Test-Path $full) {
            $preserved[$rel] = [System.IO.File]::ReadAllBytes($full)
        }
    }

    Expand-Archive -Path $ZipPath -DestinationPath $DestinationDir -Force

    foreach ($rel in $preserved.Keys) {
        $full = Join-Path $DestinationDir $rel
        $parent = Split-Path $full -Parent
        if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
        [System.IO.File]::WriteAllBytes($full, $preserved[$rel])
    }
}

# Step 2: Install or Update Target Applications
foreach ($item in $Targets) {
    $AppInstallDir = Join-Path $DefaultInstallRoot $item.id
    New-Item -ItemType Directory -Force -Path $AppInstallDir | Out-Null
    $TargetExePath = Join-Path $AppInstallDir $item.executable

    $currentVer = if ($InstalledVersions.ContainsKey($item.id)) { $InstalledVersions[$item.id] } else { $null }
    $alreadyExists = Test-Path $TargetExePath

    Write-Host "`n------------------------------------------------------------" -ForegroundColor DarkGray
    if ($alreadyExists -and $currentVer -eq $item.version -and -not $Force) {
        Write-Host " [OK] $($item.name) is already up to date (v$($item.version))." -ForegroundColor Green
        continue
    } elseif ($alreadyExists) {
        $fromVer = if ($currentVer) { "v$currentVer" } else { "installed version" }
        Write-Host " Updating: $($item.name) ($fromVer -> v$($item.version))" -ForegroundColor Yellow
    } else {
        Write-Host " Installing: $($item.name) (v$($item.version))" -ForegroundColor Yellow
    }
    Write-Host " Category:   $($item.category)" -ForegroundColor Gray
    Write-Host " Details:    $($item.tagline)" -ForegroundColor Gray

    $wasRunning = Stop-RunningApp -ExecutableName $item.executable

    # Check for local developer workspace sources first (Owner support unless -RemoteOnly)
    $LocalFound = $false
    if (-not $RemoteOnly) {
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
            $candidateDir = "D:\KEY-SOUNDEFFECT\dist\KeyboardSoundStudio"
            $candidateZipVersioned = "D:\KEY-SOUNDEFFECT\dist\KeyboardSoundStudio-v$($item.version)-windows-x64.zip"
            if (Test-Path $candidateZipVersioned) {
                Write-Host " [Owner Mode] Extracting local package from $candidateZipVersioned..." -ForegroundColor Magenta
                Expand-PackagePreservingConfig -ZipPath $candidateZipVersioned -DestinationDir $AppInstallDir
                $LocalFound = $true
            } elseif (Test-Path (Join-Path $candidateDir $item.executable)) {
                Write-Host " [Owner Mode] Syncing local package from $candidateDir..." -ForegroundColor Magenta
                $tempOwnerZip = Join-Path $env:TEMP "$($item.id)-owner.zip"
                Compress-Archive -Path "$candidateDir\*" -DestinationPath $tempOwnerZip -Force
                Expand-PackagePreservingConfig -ZipPath $tempOwnerZip -DestinationDir $AppInstallDir
                Remove-Item $tempOwnerZip -Force -ErrorAction SilentlyContinue
                $LocalFound = $true
            }
        }
    }

    # If not on owner machine, download from GitHub Release
    if (-not $LocalFound -or -not (Test-Path $TargetExePath)) {
        if ($item.download_url) {
            Write-Host " [*] Downloading release package from: $($item.download_url)..." -ForegroundColor Cyan
            $tempZip = Join-Path $env:TEMP "$($item.id)-v$($item.version)-pkg.zip"
            try {
                [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
                Invoke-WebRequest -Uri $item.download_url -OutFile $tempZip -UseBasicParsing

                # Verify SHA-256 checksum if specified in catalog
                if ($item.sha256) {
                    $actualHash = (Get-FileHash $tempZip -Algorithm SHA256).Hash
                    if ($actualHash -ne $item.sha256) {
                        Remove-Item $tempZip -Force -ErrorAction SilentlyContinue
                        throw "SHA-256 verification failed! Expected $($item.sha256), got $actualHash"
                    }
                    Write-Host " [+] Verified SHA-256 package integrity." -ForegroundColor Green
                }

                Expand-PackagePreservingConfig -ZipPath $tempZip -DestinationDir $AppInstallDir
                Remove-Item $tempZip -Force -ErrorAction SilentlyContinue
                Write-Host " [+] Extracted release files (user settings preserved)." -ForegroundColor Green
            } catch {
                Write-Warning "Could not download/verify remote asset ($($_.Exception.Message))."
                if (-not (Test-Path $TargetExePath)) {
                    $placeholderBat = Join-Path $AppInstallDir "launch.bat"
                    "@echo off`necho Launching $($item.name)...`npause" | Set-Content $placeholderBat
                    Write-Host " [!] Release package pending on GitHub Releases. Created local starter stub." -ForegroundColor Yellow
                }
            }
        }
    }

    if (Test-Path $TargetExePath) {
        $InstalledVersions[$item.id] = $item.version
    }

    $ResolvedExe = if (Test-Path $TargetExePath) { $TargetExePath } else { Join-Path $AppInstallDir "launch.bat" }
    if (-not $SkipShortcuts) {
        # Create Desktop Shortcut
        $DesktopShortcut = Join-Path $DesktopFolder "$($item.name).lnk"
        New-AppShortcut -ShortcutPath $DesktopShortcut -TargetPath $ResolvedExe -WorkingDir $AppInstallDir -Description $item.tagline

        # Create Start Menu Shortcut
        $StartMenuShortcut = Join-Path $StartMenuFolder "$($item.name).lnk"
        New-AppShortcut -ShortcutPath $StartMenuShortcut -TargetPath $ResolvedExe -WorkingDir $AppInstallDir -Description $item.tagline

        Write-Host " [+] Shortcuts created in Desktop 'DUDE Applications' and Start Menu." -ForegroundColor Green
    }

    # Optional: Configure Startup if requested
    if ($EnableStartup -and $item.supports_startup) {
        $RegKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
        Set-ItemProperty -Path $RegKey -Name $item.startup_key -Value "`"$ResolvedExe`""
        Write-Host " [+] Configured automatic sign-in startup." -ForegroundColor Green
    }

    # Relaunch if it was running before the update
    if ($wasRunning -and (Test-Path $TargetExePath)) {
        Write-Host " [*] Relaunching updated $($item.name)..." -ForegroundColor Cyan
        Start-Process -FilePath $TargetExePath -WorkingDirectory $AppInstallDir
    }
}

# Persist installed versions map
$InstalledVersions | ConvertTo-Json -Depth 5 | Set-Content $VersionsFile -Encoding UTF8

# Step 3: Create Suite Hub Launcher & Maintenance Utilities
if (-not $SkipShortcuts) {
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
powershell -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/DUDE069/application/main/install.ps1 | iex"
pause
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

# Create an Uninstall shortcut on Start Menu
$UninstallBat = Join-Path $StartMenuFolder "Uninstall DUDE Utilities.bat"
"@echo off`npowershell -ExecutionPolicy Bypass -File `"$UninstallPs1`"" | Set-Content $UninstallBat
}

Write-Host "`n ============================================================" -ForegroundColor Green
Write-Host "                INSTALLATION / UPDATE COMPLETED!            " -ForegroundColor Green
Write-Host " ============================================================" -ForegroundColor Green
Write-Host "  * Desktop Folder:       $DesktopFolder" -ForegroundColor White
Write-Host "  * Start Menu Folder:    $StartMenuFolder" -ForegroundColor White
Write-Host "  * Binaries Location:    $DefaultInstallRoot" -ForegroundColor White
Write-Host "`n You can launch your applications immediately from the Desktop folder!" -ForegroundColor Cyan
Write-Host ""
