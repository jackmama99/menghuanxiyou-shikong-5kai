@echo off
setlocal
set "GOAL=%~1"
if "%GOAL%"=="" set "GOAL=按当前日程完成单人任务"
set "READER=%~dp0Reader\_internal"
set "AI=%~dp0ai_adapter_example.py"
"%~dp0Wuji30-RustAI.exe" --run-five-ai "%GOAL%" --reader "%READER%" --ai-command "%AI%"
set "RC=%errorlevel%"
pause
exit /b %RC%
