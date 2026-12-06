@echo off
setlocal
title CursorPie - Windows blocked it?
set "PAGE=%~dp0CursorPie-Windows-Help.html"

echo.
echo  CursorPie - Windows blocked it?
echo  ================================
echo.
echo  Windows (Smart App Control) may stop new, unsigned programs.
echo  Two windows will open now:
echo    1. A page that explains the steps.
echo    2. Windows Security, App and browser control.
echo.
echo  Smart App Control cannot be turned on again once it is off.
echo  Read the page before you change it.
echo.

if exist "%PAGE%" (
    start "" "%PAGE%"
) else (
    echo  The help page was not found next to this file:
    echo  %PAGE%
    echo  Open https://sebastvnd.github.io/cursorpie/index.html?doc=docs/user/known-issues.md instead.
)
start "" "windowsdefender://appbrowser"

echo.
pause
endlocal
