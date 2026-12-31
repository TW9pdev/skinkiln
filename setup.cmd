@echo off
rem Double-click this file once: it downloads what Skinkiln needs, next to the app.
if not exist "%~dp0setup.ps1" (
    echo Extract the whole zip first, then open setup.cmd from the extracted folder.
    pause
    exit /b 1
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup.ps1"
if errorlevel 1 (
    echo.
    echo Something went wrong: see the message above. You can run setup.cmd again, it continues where it stopped.
    pause
    exit /b 1
)
echo.
echo All done. You can now open skinkiln.exe.
pause
