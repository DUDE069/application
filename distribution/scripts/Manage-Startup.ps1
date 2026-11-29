<#
.SYNOPSIS
    Manages Windows sign-in startup for DUDE Utilities without requiring Administrator rights.
.DESCRIPTION
    Uses either HKCU:\Software\Microsoft\Windows\CurrentVersion\Run or user Startup folder shortcuts.
.EXAMPLE
    .\Manage-Startup.ps1 -AppId "quick-notes" -Action Enable
    .\Manage-Startup.ps1 -AppId "quick-notes" -Action Disable
    .\Manage-Startup.ps1 -AppId "quick-notes" -Action Status
#>

[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)]
    [string]$AppId,

    [Parameter(Mandatory=$true)]
    [ValidateSet("Enable", "Disable", "Status")]
    [string]$Action,

    [string]$CustomExePath = ""
)

$CatalogPath = Join-Path $PSScriptRoot "..\apps.json"
if (-not (Test-Path $CatalogPath)) {
    $CatalogPath = Join-Path $env:LOCALAPPDATA "Programs\DUDE-Utilities\apps.json"
}

if (-not (Test-Path $CatalogPath)) {
    Write-Error "apps.json catalog not found."
    return
}

$catalog = Get-Content $CatalogPath -Raw | ConvertFrom-Json
$app = $catalog.apps | Where-Object { $_.id -eq $AppId }

if (-not $app) {
    Write-Error "App '$AppId' not found in catalog."
    return
}

if (-not $app.supports_startup) {
    Write-Warning "App '$AppId' does not support automatic startup."
    return
}

$RegPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$KeyName = $app.startup_key
if (-not $KeyName) { $KeyName = "DUDE_$($app.id)" }

$InstalledExe = if ($CustomExePath) { $CustomExePath } else {
    Join-Path $env:LOCALAPPDATA "Programs\DUDE-Utilities\$($app.id)\$($app.executable)"
}

switch ($Action) {
    "Status" {
        $props = Get-ItemProperty -Path $RegPath -ErrorAction SilentlyContinue
        $val = if ($props -and $props.PSObject.Properties[$KeyName]) { $props.$KeyName } else { $null }
        if ($val) {
            Write-Host " [ENABLED] $($app.name) is registered to run at sign-in: $val" -ForegroundColor Green
            return $true
        } else {
            Write-Host " [DISABLED] $($app.name) is not registered for automatic startup." -ForegroundColor Yellow
            return $false
        }
    }
    "Enable" {
        if (-not (Test-Path $InstalledExe)) {
            Write-Warning "Executable not found at $InstalledExe. Registering path anyway."
        }
        Set-ItemProperty -Path $RegPath -Name $KeyName -Value "`"$InstalledExe`"" -Force
        Write-Host " [+] Successfully enabled sign-in startup for $($app.name)." -ForegroundColor Green
    }
    "Disable" {
        Remove-ItemProperty -Path $RegPath -Name $KeyName -ErrorAction SilentlyContinue
        Write-Host " [-] Successfully disabled sign-in startup for $($app.name)." -ForegroundColor Yellow
    }
}
