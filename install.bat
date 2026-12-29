@echo off
setlocal
echo ============================================
echo  EcoLLM Installer (Antigravity Token Saver)
echo ============================================
echo.

powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0scripts\install.ps1" %*
set "EC=%ERRORLEVEL%"

echo.
if not "%EC%"=="0" (
    echo [ERROR] Installation failed with exit code %EC%.
    pause
    exit /b %EC%
)

echo Installation finished successfully.
pause
exit /b 0
