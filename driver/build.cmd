@echo off
setlocal
cd /d "%~dp0"
if not exist ..\target\deps\c\Include exit /b 2
if not defined VSCMD_VER call "%ProgramFiles(x86)%\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
if errorlevel 1 exit /b 1
set K=..\target\deps\c
set I=%K%\Include\10.0.26100.0
rustc --edition 2024 --crate-type lib --emit=obj -Cpanic=abort -O lease.rs -o ..\target\lease.obj || exit /b 1
cl /nologo /std:c++17 /EHsc /MT /O2 /Zi /Fd..\target\compile.pdb /guard:cf /sdl /D_AMD64_ /DAMD64 /DUNICODE /D_UNICODE /DUMDF_VERSION_MAJOR=2 /DUMDF_VERSION_MINOR=25 /DUMDF_USING_NTSTATUS /DIDDCX_VERSION_MAJOR=1 /DIDDCX_VERSION_MINOR=2 /I%K%\Include\wdf\umdf\2.25 /I%I%\um\iddcx\1.2 /I%I%\shared /I%I%\um /Fo..\target\Driver.obj /LD Driver.cpp ..\target\lease.obj /link /DEBUG:FULL /PDB:..\target\LiteDisplay.pdb /PDBALTPATH:LiteDisplay.pdb /INCREMENTAL:NO /OPT:REF /OPT:ICF /DYNAMICBASE /NXCOMPAT /HIGHENTROPYVA /guard:cf /out:..\target\LiteDisplay.dll %K%\Lib\wdf\umdf\x64\2.25\WdfDriverStubUm.lib %K%\Lib\10.0.26100.0\um\x64\iddcx\1.2\iddcxstub.lib /implib:..\target\LiteDisplay.lib wtsapi32.lib advapi32.lib ole32.lib ntdll.lib onecoreuap.lib avrt.lib dxgi.lib d3d11.lib
exit /b %errorlevel%

