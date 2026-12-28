@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1

set "DIR=%~dp0"
set "WDK_VER=10.0.28000.0"
set "WDK_INC=C:\Program Files (x86)\Windows Kits\10\Include\%WDK_VER%"
set "WDK_LIB=C:\Program Files (x86)\Windows Kits\10\Lib\%WDK_VER%"
set "KMDF_INC=C:\Program Files (x86)\Windows Kits\10\Include\wdf\kmdf\1.33"
set "KMDF_LIB=C:\Program Files (x86)\Windows Kits\10\Lib\wdf\kmdf\x64\1.33"
set "SIGNTOOL=C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe"
set "INF2CAT=C:\Program Files (x86)\Windows Kits\10\bin\%WDK_VER%\x86\Inf2Cat.exe"

pushd "%DIR%" || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /DKMDF_VERSION_MAJOR=1 /DKMDF_VERSION_MINOR=33 ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I"%KMDF_INC%" /I. ^
  intel_kmd.c || exit /b 1
popd

link.exe /nologo /DRIVER /SUBSYSTEM:NATIVE /ENTRY:FxDriverEntry /NODEFAULTLIB ^
  /INTEGRITYCHECK /MACHINE:X64 /OPT:REF /OPT:ICF ^
  /LIBPATH:"%WDK_LIB%\km\x64" /LIBPATH:"%KMDF_LIB%" ^
  "%DIR%intel_kmd.obj" ^
  ntoskrnl.lib hal.lib wmilib.lib wdfldr.lib wdfdriverentry.lib BufferOverflowFastFailK.lib ^
  /OUT:"%DIR%gcl_intel_kmd.sys" || exit /b 1

"%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_intel_kmd.sys" || exit /b 1
"%INF2CAT%" /driver:"%DIR%." /os:10_VB_X64 >nul || exit /b 1
"%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_intel_kmd.cat" || exit /b 1

pushd "%DIR%" || exit /b 1
cl.exe /nologo /W4 /O2 /I. test_ze_loader.c /Fe:test_ze_loader.exe || exit /b 1
popd
echo BUILD_INTEL_KMD_OK
