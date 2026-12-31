@echo off
setlocal
pushd "%~dp0" || exit /b 1
if not exist ".\pumpkin.exe" (
    echo Place the Vantage binary beside start.bat as pumpkin.exe. 1>&2
    popd
    exit /b 1
)
".\pumpkin.exe" %*
set "server_exit=%errorlevel%"
popd
exit /b %server_exit%
