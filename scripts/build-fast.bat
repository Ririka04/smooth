@echo off
setlocal
cd /d "%~dp0.."

if exist "%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;%PATH%"
)

echo [Smooth] Building fast profile...
cargo build --profile fast
if errorlevel 1 (
    echo.
    echo [Smooth] Build failed! Make sure smooth.exe is closed if Access Denied.
    pause
    exit /b 1
)

echo.
echo [Smooth] Done: %CD%\target\fast\smooth.exe
if "%~1"=="" pause
