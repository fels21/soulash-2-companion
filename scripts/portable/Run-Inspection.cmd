@echo off
setlocal
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Run-Inspection.ps1" %*
if errorlevel 1 (
  echo.
  echo La inspeccion ha terminado con error.
  pause
  exit /b 1
)
echo.
pause
