@echo off
setlocal
cd /d "%~dp0" || exit /b 1
if not defined CARGO_TARGET_DIR set "CARGO_TARGET_DIR=%CD%\target"
set "app=%CARGO_TARGET_DIR%\debug\cartoon-lipsync.exe"
if /i "%~1"=="--build" goto build
if exist "%app%" goto launch

:build
cargo build --locked
if errorlevel 1 exit /b 1
if not exist "%app%" exit /b 1
if /i "%~1"=="--build" shift

:launch
if "%~1"=="" (
    "%app%" gui
) else (
    "%app%" gui "%~1"
)
exit /b %errorlevel%
