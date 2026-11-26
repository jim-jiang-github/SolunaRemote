@echo off
setlocal
echo [SolunaRemote] Starting Windows build...
echo [SolunaRemote] Default output: Windows installer with one-time LAN setup.
echo [SolunaRemote] Loading PowerShell; build progress will appear below.
cd /d "%~dp0"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\build-windows-local.ps1" %*
set "buildExitCode=%errorlevel%"
if not "%buildExitCode%"=="0" pause
exit /b %buildExitCode%
