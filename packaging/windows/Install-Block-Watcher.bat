@echo off
rem EXPERIMENTAL. Not tested on a real Windows PC with Smart App Control turned on.
rem Creates a Windows scheduled task that opens the CursorPie guide when Windows logs a Code Integrity block
rem of cursorpie.exe. It starts only programs that ship with Windows (explorer.exe), so it cannot be blocked itself.
rem Usage: right-click, Run as administrator.  Argument "any": react to every enforced block, not only cursorpie.exe.
setlocal
title CursorPie - show the guide when Windows blocks it (experimental)
set "TASK=CursorPie\Blocked by Windows help"
set "LOG=Microsoft-Windows-CodeIntegrity/Operational"
set "SRC=%~dp0CursorPie-Windows-Help.html"
set "DEST=%LOCALAPPDATA%\CursorPie-Help"
set "QUERY=*[System[(EventID=3077)]] and *[EventData[Data[@Name='File Name'] and contains(.,'cursorpie.exe')]]"
if /i "%~1"=="any" set "QUERY=*[System[(EventID=3077)]]"

fltmc >nul 2>&1
if errorlevel 1 (
    echo This needs administrator rights: right-click the file and choose Run as administrator.
    pause
    exit /b 1
)

if not exist "%SRC%" (
    echo CursorPie-Windows-Help.html was not found next to this file.
    pause
    exit /b 1
)

rem Check the filter first: Windows answers with an error when it does not understand the query.
wevtutil qe "%LOG%" /q:"%QUERY%" /c:1 /f:text >nul 2>&1
if errorlevel 1 (
    echo Windows did not accept the event filter, so no task was created.
    echo Try again with the argument any: Install-Block-Watcher.bat any
    pause
    exit /b 1
)

mkdir "%DEST%" >nul 2>&1
copy /y "%SRC%" "%DEST%\" >nul

schtasks /create /tn "%TASK%" /sc onevent /ec "%LOG%" /mo "%QUERY%" /tr "explorer.exe \"%DEST%\CursorPie-Windows-Help.html\"" /ru "%USERNAME%" /it /f
if errorlevel 1 (
    echo The task could not be created.
    pause
    exit /b 1
)

echo.
echo Done. The task is named: %TASK%
echo Test the action:   schtasks /run /tn "%TASK%"
echo Remove it again:   Remove-Block-Watcher.bat
echo.
pause
endlocal
