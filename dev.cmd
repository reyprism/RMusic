@echo off
setlocal
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%APPDATA%\fnm\aliases\default;%PATH%"
where cargo >nul 2>&1 || goto :missing
where npm.cmd >nul 2>&1 || goto :missing
for %%D in (esbuild sharp react react-dom mobx mobx-react-lite lucide-react) do if not exist "node_modules\%%D\package.json" (
  call npm.cmd ci --no-audit --no-fund
  if errorlevel 1 goto :fail
)
call npm.cmd run ui
if errorlevel 1 goto :fail
cargo run --locked -- --full
if errorlevel 1 goto :fail
exit /b 0
:missing
echo Please install Node.js LTS and Rust MSVC. See README.md.
:fail
pause
exit /b 1
