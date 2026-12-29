@echo off
setlocal
rem x64 VS Developer Command Prompt. Argument is the extracted FFmpeg 8.1 LGPL shared SDK.
set "sdk=%~1"
if "%sdk%"=="" set "sdk=C:\Temp\cx49\ffmpeg-n8.1-latest-win64-lgpl-shared-8.1"
if not exist "%sdk%\lib\avcodec.lib" exit /b 2
where cl >nul 2>&1 || call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
if not exist gcl_av mkdir gcl_av
cl /nologo /O2 /LD /I"%sdk%\include" gcl_avdecode.c /Fe:gcl_av\gcl_avdecode.dll /link /LIBPATH:"%sdk%\lib" avcodec.lib avutil.lib || exit /b 1
for %%F in (avcodec-62.dll avutil-60.dll swresample-6.dll) do (
    copy /Y "%sdk%\bin\%%F" gcl_av\ >nul || exit /b 1
)
if exist "%sdk%\LICENSE.txt" copy /Y "%sdk%\LICENSE.txt" gcl_av\ >nul
echo BUILD_AVDECODE_OK
exit /b 0
