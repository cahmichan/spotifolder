@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\app.ps1" -Offline
if errorlevel 1 pause
