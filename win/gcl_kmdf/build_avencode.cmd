@echo off
setlocal
rem x64 VS Developer Command Prompt. Use the same FFmpeg 8.1 SDK as build_avdecode.cmd.
set "sdk=%~f1"
if not exist "%sdk%\lib\avcodec.lib" exit /b 2
if not exist gcl_av mkdir gcl_av
cl /nologo /O2 /LD /Gd /I"%sdk%\include" gcl_avencode.c /Fe:gcl_av\gcl_avencode.dll /link /LIBPATH:"%sdk%\lib" avcodec.lib avutil.lib || exit /b 1
exit /b 0
