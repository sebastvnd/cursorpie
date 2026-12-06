@echo off
rem Removes the scheduled task made by Install-Block-Watcher.bat and the copy of the guide it made.
setlocal
title CursorPie - remove the block watcher
set "TASK=CursorPie\Blocked by Windows help"
set "DEST=%LOCALAPPDATA%\CursorPie-Help"

fltmc >nul 2>&1
if errorlevel 1 (
    echo This needs administrator rights: right-click the file and choose Run as administrator.
    pause
    exit /b 1
)

schtasks /delete /tn "%TASK%" /f
if exist "%DEST%" rmdir /s /q "%DEST%"

echo.
echo Removed.
pause
endlocal
