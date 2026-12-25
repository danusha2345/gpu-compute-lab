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

if "%GCL_NO_RUSTC%"=="" (
  set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
  rustc --cfg gcl_hardware --edition=2024 --crate-type=lib -C opt-level=2 -C panic=abort -C no-redzone=yes -C jump-tables=no --emit=obj "%DIR%..\..\kernel\policy.rs" -o "%DIR%gcl_policy.obj" || exit /b 1
)

set "SHIM_FLAGS="
if "%1"=="pair" set "SHIM_FLAGS=/DGCL_VA_PARTITIONS=2"
if "%1"=="stub" set "SHIM_FLAGS=/DGCL_STUB_CALLBACKS"

pushd "%DIR%" || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /DKMDF_VERSION_MAJOR=1 /DKMDF_VERSION_MINOR=33 %SHIM_FLAGS% ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I"%KMDF_INC%" /I. ^
  driver.c policy_shim.c gcl_hw.c || exit /b 1
cl.exe /nologo /c /kernel /W3 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 /D__KERNEL__ ^
  /DKMDF_VERSION_MAJOR=1 /DKMDF_VERSION_MINOR=33 ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I"%KMDF_INC%" ^
  /I. /Igpu_unlock /Igpu_unlock\win_shim ^
  gcl_gpu_unlock.c gpu_unlock\falcon.c gpu_unlock\firmware_610.c gpu_unlock\gfw_eval.c ^
  gpu_unlock\layout_610.c gpu_unlock\payload.c gpu_unlock\prep_610.c ^
  gpu_unlock\recipes.c gpu_unlock\unlock_610.c gpu_unlock\vbios_610.c || exit /b 1
popd

link.exe /nologo /DRIVER /SUBSYSTEM:NATIVE /ENTRY:FxDriverEntry /NODEFAULTLIB ^
  /INTEGRITYCHECK /MACHINE:X64 /OPT:REF /OPT:ICF ^
  /LIBPATH:"%WDK_LIB%\km\x64" /LIBPATH:"%KMDF_LIB%" ^
  "%DIR%driver.obj" "%DIR%policy_shim.obj" "%DIR%gcl_hw.obj" "%DIR%gcl_policy.obj" ^
  "%DIR%gcl_gpu_unlock.obj" "%DIR%falcon.obj" "%DIR%firmware_610.obj" "%DIR%gfw_eval.obj" ^
  "%DIR%layout_610.obj" "%DIR%payload.obj" "%DIR%prep_610.obj" "%DIR%recipes.obj" ^
  "%DIR%unlock_610.obj" "%DIR%vbios_610.obj" ^
  ntoskrnl.lib hal.lib wmilib.lib wdfldr.lib wdfdriverentry.lib BufferOverflowFastFailK.lib ^
  /OUT:"%DIR%gcl_kmdf.sys" || exit /b 1

"%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_kmdf.sys" || exit /b 1
"%INF2CAT%" /driver:"%DIR%." /os:10_VB_X64 >nul || exit /b 1
"%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_kmdf.cat" || exit /b 1

pushd "%DIR%" || exit /b 1
cl.exe /nologo /W4 /O2 /I. test_kmdf.c /Fe:test_kmdf.exe setupapi.lib || exit /b 1
cl.exe /nologo /W4 /O2 bind_pci.c /Fe:bind_pci.exe newdev.lib setupapi.lib || exit /b 1
popd
echo BUILD_OK
