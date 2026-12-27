@echo off
setlocal
set "LILTMD_DATA_DIR=%~dp0target\local-preview"
set "default_file="
if "%~1"=="" set default_file="%~dp0README.md"
cargo run --locked --manifest-path "%~dp0Cargo.toml" -p liltmd-app -- %default_file% %*
set "result=%errorlevel%"
if not "%result%"=="0" pause
exit /b %result%
