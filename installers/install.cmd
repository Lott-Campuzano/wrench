@echo off
setlocal
powershell.exe -NoLogo -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
set "WRENCH_EXIT=%ERRORLEVEL%"
if not "%WRENCH_EXIT%"=="0" (
  echo [wrench-installer] La instalacion fallo. Codigo: %WRENCH_EXIT%
  exit /b %WRENCH_EXIT%
)
exit /b 0
