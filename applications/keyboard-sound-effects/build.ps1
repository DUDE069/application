Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host " Building KeyboardSoundStudio Release for Windows 11     " -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

# 1. Compile Optimized Binary
Write-Host "`n[1/4] Compiling optimized release binary with Cargo (opt-level=3, LTO)..." -ForegroundColor Yellow
cargo build --release --bin keyboard-sound-studio
if ($LASTEXITCODE -ne 0) {
    Write-Host "Build failed!" -ForegroundColor Red
    exit 1
}

# 2. Package Binary
Write-Host "`n[2/4] Packaging executable and directory structure..." -ForegroundColor Yellow
New-Item -ItemType Directory -Force -Path "dist\KeyboardSoundStudio" | Out-Null
New-Item -ItemType Directory -Force -Path "dist\KeyboardSoundStudio\logs" | Out-Null

Copy-Item "target\release\keyboard-sound-studio.exe" -Destination "dist\KeyboardSoundStudio\KeyboardSoundStudio.exe" -Force
Copy-Item "target\release\keyboard-sound-studio.exe" -Destination "KeyboardSoundStudio.exe" -Force
Copy-Item -Recurse -Force "assets" -Destination "dist\KeyboardSoundStudio\"
Copy-Item -Recurse -Force "soundpacks" -Destination "dist\KeyboardSoundStudio\"
Copy-Item -Recurse -Force "config" -Destination "dist\KeyboardSoundStudio\"

# 3. Create ZIP archive
Write-Host "`n[3/4] Creating portable ZIP release package..." -ForegroundColor Yellow
$zipPath = "dist\KeyboardSoundStudio-v1.0.0-windows-x64.zip"
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path "dist\KeyboardSoundStudio\*" -DestinationPath $zipPath

Write-Host "`n[4/4] Build & Packaging Complete!" -ForegroundColor Green
Write-Host "Executable: dist\KeyboardSoundStudio\KeyboardSoundStudio.exe" -ForegroundColor Green
Write-Host "Portable ZIP: $zipPath" -ForegroundColor Green
