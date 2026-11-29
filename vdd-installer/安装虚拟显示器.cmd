@echo off
setlocal
chcp 65001 >nul
echo Installing MTT Virtual Display Driver...
echo A UAC prompt will appear. Please allow it.
powershell -NoProfile -ExecutionPolicy Bypass -Command "Start-Process -FilePath powershell.exe -Verb RunAs -Wait -ArgumentList @('-NoProfile','-ExecutionPolicy','Bypass','-File','%~dp0vdd-install.ps1')"
echo.
echo Finished. Log: %ProgramData%\MonitorBrightness\vdd-install.log
pause
