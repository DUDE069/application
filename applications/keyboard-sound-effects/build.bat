@echo off
echo ==========================================================
echo  Building KeyboardSoundStudio Release for Windows 11
echo ==========================================================
powershell -ExecutionPolicy Bypass -File "%~dp0build.ps1"
