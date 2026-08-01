@echo off
cd /d "%~dp0"
start "代码书签服务" /b node server.js
timeout /t 1 /nobreak >nul
start "" http://127.0.0.1:4173/
