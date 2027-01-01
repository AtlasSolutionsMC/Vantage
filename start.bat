@echo off
setlocal
pushd "%~dp0" || exit /b 1
set "server="
if exist ".\vantage.exe" (
    set "server=vantage.exe"
) else (
    for %%F in (vantage-*-b*.exe vantage-*-n*.exe) do (
        if defined server (
            goto multiple
        )
        set "server=%%F"
    )
)
if not defined server if exist ".\pumpkin.exe" set "server=pumpkin.exe"
if not defined server (
    echo Place a Vantage executable beside start.bat. 1>&2
    popd
    exit /b 1
)
".\%server%" %*
set "server_exit=%errorlevel%"
popd
exit /b %server_exit%

:multiple
echo Multiple Vantage builds found. Rename the desired binary to vantage.exe. 1>&2
popd
exit /b 1
