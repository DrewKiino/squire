@echo off
setlocal
set "bin_folder=%~dp0"

if exist "%bin_folder%squire-local.exe" (
  "%bin_folder%squire-local.exe" %*
  exit /b
)

set "version="
for /f "usebackq tokens=2 delims=:, " %%v in (`findstr /c:"\"version\":" "%bin_folder%..\.claude-plugin\plugin.json"`) do set "version=%%~v"
set "program=%bin_folder%squire-%version%.exe"
if exist "%program%" goto run

set "name=squire-x86_64-pc-windows-msvc.exe"
set "release=https://github.com/DrewKiino/squire/releases/download/v%version%"
set "staging=%bin_folder%download.%RANDOM%%RANDOM%"
mkdir "%staging%" || goto failed
"%SystemRoot%\System32\curl.exe" -fsSL "%release%/%name%" -o "%staging%\squire.exe" || goto failed
"%SystemRoot%\System32\curl.exe" -fsSL "%release%/%name%.sha256" -o "%staging%\squire.sha256" || goto failed
set "expected="
for /f "usebackq" %%h in ("%staging%\squire.sha256") do set "expected=%%h"
if not defined expected goto failed
"%SystemRoot%\System32\certutil.exe" -hashfile "%staging%\squire.exe" SHA256 | "%SystemRoot%\System32\findstr.exe" /i /x "%expected%" >nul || goto failed
move /y "%staging%\squire.exe" "%program%" >nul
rmdir /s /q "%staging%"
if not exist "%program%" goto failed

:run
"%program%" %*
exit /b

:failed
if exist "%staging%" rmdir /s /q "%staging%"
if exist "%program%" goto run
echo squire couldn't download version %version% from %release%. Check your connection and start a new session. 1>&2
exit /b 1
