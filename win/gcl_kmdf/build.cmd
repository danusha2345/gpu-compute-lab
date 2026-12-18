@echo off
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul
set KIT=C:\Program Files (x86)\Windows Kits\10
set VER=10.0.28000.0
set KMDF=1.33
set D=E:\gpu-compute-lab\win\gcl_kmdf

cl.exe /nologo /c /W4 /WX- /Zi /kernel /D_AMD64_ /DAMD64 /D_WIN64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 /DKMDF_VERSION_MAJOR=1 /DKMDF_VERSION_MINOR=33 ^
  /I"%KIT%\Include\%VER%\km" /I"%KIT%\Include\%VER%\km\crt" /I"%KIT%\Include\%VER%\shared" /I"%KIT%\Include\wdf\kmdf\%KMDF%" /I"%D%" ^
  /Fo"%D%\driver.obj" "%D%\driver.c"
if errorlevel 1 exit /b 1

link.exe /nologo /DRIVER /SUBSYSTEM:NATIVE /ENTRY:FxDriverEntry /NODEFAULTLIB /INTEGRITYCHECK /MACHINE:X64 ^
  /LIBPATH:"%KIT%\Lib\%VER%\km\x64" /LIBPATH:"%KIT%\Lib\wdf\kmdf\x64\%KMDF%" ^
  ntoskrnl.lib hal.lib wmilib.lib wdfldr.lib wdfdriverentry.lib BufferOverflowFastFailK.lib ^
  /OUT:"%D%\gcl_kmdf.sys" "%D%\driver.obj"
if errorlevel 1 exit /b 1

cl.exe /nologo /W4 /O2 /I"%D%" "%D%\test_kmdf.c" /Fe:"%D%\test_kmdf.exe"
if errorlevel 1 exit /b 1
