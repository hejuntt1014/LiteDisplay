@echo off
setlocal
cd /d "%~dp0"
echo LiteDisplay - MCP and Skill
echo 1. Codex
echo 2. Claude Code
echo 3. Cursor
echo 4. Hermes
choice /c 1234Q /m "Choose a client or Q to quit"
if errorlevel 5 exit /b 0
if errorlevel 4 (set "CLIENT=Hermes") else if errorlevel 3 (set "CLIENT=Cursor") else if errorlevel 2 (set "CLIENT=Claude") else (set "CLIENT=Codex")
choice /c IDSRQ /m "Install, Demo, Skill only, Remove, Quit"
if errorlevel 5 exit /b 0
if errorlevel 4 (set "ACTION=-Action Remove") else if errorlevel 3 (set "ACTION=-SkillOnly") else if errorlevel 2 (set "ACTION=-Demo") else (set "ACTION=-Action Install")
powershell.exe -NoProfile -File "%~dp0connect.ps1" -Client "%CLIENT%" %ACTION%
set RC=%errorlevel%
pause
exit /b %RC%
