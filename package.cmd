@echo off
rem Builds Kitesurf, then its installer into dist\. Needs Rust and Inno Setup 6.7 or later.
setlocal
cd /d "%~dp0"
cargo build --release --locked || exit /b 1

rem The version in Cargo.toml, as cargo itself reads it: "path+file:///...#kitesurf@0.1.0" or "...#0.1.0".
for /f "tokens=2 delims=#" %%v in ('cargo pkgid --locked') do set "VERSION=%%v"
set "VERSION=%VERSION:kitesurf@=%"

set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" set "ISCC=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not exist "%ISCC%" (
    echo Inno Setup 6 wasn't found. Get it from https://jrsoftware.org/isdl.php
    exit /b 1
)

for %%d in ("%ISCC%") do set "INNO=%%~dpd"
powershell -NoProfile -ExecutionPolicy Bypass -File installer\blackout.ps1 "%INNO%." target\blackout.vsf || exit /b 1
"%ISCC%" /Q "/DAppVersion=%VERSION%" "installer\Kitesurf.iss" || exit /b 1
echo dist\KitesurfSetup-%VERSION%.exe
