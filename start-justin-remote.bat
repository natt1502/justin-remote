@echo off
title Justin Remote Rust (iPhone PWA Hub)
cd /d "%~dp0"
if exist "target\release\justin-remote.exe" (
    "target\release\justin-remote.exe"
) else (
    echo Chua co file release, dang build...
    cargo build --release --bin justin-remote
    "target\release\justin-remote.exe"
)
pause
