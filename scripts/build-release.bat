@echo off
setlocal
cd /d "%~dp0.."

if exist "%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin\cargo.exe" (
    set "PATH=%USERPROFILE%\.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin;%PATH%"
)

echo [Smooth] Building release profile (LTO, size-optimized)...
cargo build --release
if errorlevel 1 (
    echo.
    echo [Smooth] Release build failed! Make sure smooth.exe is closed if Access Denied.
    pause
    exit /b 1
)

echo.
echo [Smooth] Done: %CD%\target\release\smooth.exe
if "%~1"=="" pause
