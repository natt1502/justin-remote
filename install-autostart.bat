@echo off
setlocal
set "EXE=%~dp0target\release\justin-remote.exe"
set "STARTUP=%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup"
set "VBS=%STARTUP%\JustinRemoteRust.vbs"
if not exist "%EXE%" (
    echo Hay chay start-justin-remote.bat it nhat 1 lan de build file .exe truoc.
    pause
    exit /b 1
)
(
echo Set WshShell = CreateObject("WScript.Shell"^)
echo WshShell.Run """%EXE%""", 0, False
) > "%VBS%"
echo Da cai tu dong chay ngam cung Windows tai:
echo %VBS%
pause
