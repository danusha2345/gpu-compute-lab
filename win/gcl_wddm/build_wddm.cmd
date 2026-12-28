@echo off
setlocal
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1

set "DIR=%~dp0"
set "WDK_VER=10.0.28000.0"
set "WDK_INC=C:\Program Files (x86)\Windows Kits\10\Include\%WDK_VER%"
set "WDK_LIB=C:\Program Files (x86)\Windows Kits\10\Lib\%WDK_VER%"
set "SIGNTOOL=C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe"
set "INF2CAT=C:\Program Files (x86)\Windows Kits\10\bin\%WDK_VER%\x86\Inf2Cat.exe"

if "%GCL_NO_RUSTC%"=="" (
  set "PATH=C:\Users\Danik\.cargo\bin;%PATH%"
  rustc --cfg gcl_hardware --edition=2024 --crate-type=lib -C opt-level=2 -C panic=abort -C no-redzone=yes -C jump-tables=no --emit=obj "%DIR%..\..\kernel\policy.rs" -o "%DIR%gcl_policy.obj" || exit /b 1
)

pushd "%DIR%" || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /DDXGKDDI_INTERFACE_VERSION=0x4002 ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I. ^
  gcl_wddm.c || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /DDXGKDDI_INTERFACE_VERSION=0x4002 /DGCL_WDDM_HOST ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I. /I"..\gcl_kmdf" ^
  gcl_wddm_hw_bridge.c || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /DGCL_WDDM_HOST ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I"..\gcl_kmdf" ^
  /Fo"%DIR%gcl_wddm_hw.obj" "..\gcl_kmdf\gcl_hw.c" || exit /b 1
cl.exe /nologo /c /kernel /W4 /WX- /Oi /Zp8 /GS /Zi /O2 ^
  /D_WIN64 /D_AMD64_ /DAMD64 /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 ^
  /I"%WDK_INC%\km" /I"%WDK_INC%\km\crt" /I"%WDK_INC%\shared" /I"..\gcl_kmdf" ^
  /Fo"%DIR%gcl_wddm_policy_shim.obj" "..\gcl_kmdf\policy_shim.c" || exit /b 1
popd

link.exe /nologo /DRIVER /SUBSYSTEM:NATIVE /ENTRY:GsDriverEntry /NODEFAULTLIB ^
  /INTEGRITYCHECK /MACHINE:X64 /OPT:REF /OPT:ICF ^
  /LIBPATH:"%WDK_LIB%\km\x64" ^
  "%DIR%gcl_wddm.obj" "%DIR%gcl_wddm_hw_bridge.obj" "%DIR%gcl_wddm_hw.obj" "%DIR%gcl_wddm_policy_shim.obj" "%DIR%gcl_policy.obj" ^
  displib.lib ntoskrnl.lib hal.lib BufferOverflowFastFailK.lib ^
  /OUT:"%DIR%gcl_wddm.sys" || exit /b 1

"%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_wddm.sys" || exit /b 1
if exist "%DIR%..\gcl_gl\gcl_gl_icd.dll" (
  copy /y "%DIR%..\gcl_gl\gcl_gl_icd.dll" "%DIR%gcl_gl_icd.dll" >nul || exit /b 1
)
if not exist "%DIR%gcl_gl_icd.dll" (
  echo ERROR: gcl_gl_icd.dll missing for gcl_wddm.inf packaging!
  exit /b 1
)
if exist "%INF2CAT%" (
  "%INF2CAT%" /driver:"%DIR%." /os:10_VB_X64 >nul || exit /b 1
  "%SIGNTOOL%" sign /q /fd SHA256 /sm /s My /n GCL6TestCert "%DIR%gcl_wddm.cat" || exit /b 1
)

powershell -NoProfile -Command "$s1=(Get-AuthenticodeSignature '%DIR%gcl_wddm.sys').Status; $s2=(Get-AuthenticodeSignature '%DIR%gcl_wddm.cat').Status; Write-Host ('SIGN_VERIFY: sys=' + $s1 + ' cat=' + $s2); if ($s1 -ne 'Valid' -or $s2 -ne 'Valid') { exit 1 }" || exit /b 1

pushd "%DIR%" || exit /b 1
cl.exe /nologo /W4 /WX /O2 test_wddm_escape.c /Fe:test_wddm_escape.exe || (popd & exit /b 1)
"%DIR%test_wddm_escape.exe"
set "TEST_RC=%ERRORLEVEL%"
popd
if not "%TEST_RC%"=="0" exit /b %TEST_RC%

echo BUILD_WDDM_OK
