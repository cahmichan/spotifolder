@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\playback.ps1" -Release
if errorlevel 1 pause
