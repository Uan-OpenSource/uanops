@echo off
rem Installs the packages of the demo projects, and puts the projects back as they were. Usage: setup.cmd [project]...
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0setup.ps1" %*
exit /b %ERRORLEVEL%
