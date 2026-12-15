@echo off
setlocal
cd /d "%~dp0"
if not exist "Core.exe" goto source
if not exist "Integration.exe" goto failed
set "fixture=%TEMP%\DiskPilot-checks-%RANDOM%-%RANDOM%"
mkdir "%fixture%" || goto failed
set "TEMP=%fixture%"
set "TMP=%fixture%"
Core.exe --test-threads=1 --nocapture || goto failed
Integration.exe --test-threads=1 --nocapture || goto failed
rmdir "%fixture%" || goto failed
goto ok
:source
cd /d "%~dp0..\src-tauri" || goto failed
cargo test --locked -p disk-core -- --test-threads=1 --nocapture || goto failed
:ok
echo DiskPilot checks passed. WSL and desktop UI are not covered.
if /i not "%~1"=="--ci" pause
exit /b 0
:failed
echo DiskPilot checks FAILED. See the error above.
if /i not "%~1"=="--ci" pause
exit /b 1
