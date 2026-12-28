Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef DIST
  !define DIST "."
!endif
!ifndef STAGE
  !define STAGE "stage"
!endif
!ifndef ICON
  !define ICON "..\..\..\src-tauri\icons\icon.ico"
!endif
!ifndef OUTFILE
  !define OUTFILE "duckling-gpui_${VERSION}_x64-setup.exe"
!endif

Name "Duckling GPUI"
OutFile "${OUTFILE}"
InstallDir "$PROGRAMFILES64\Duckling GPUI"
InstallDirRegKey HKLM "Software\Duckling GPUI" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetRegView 64
FunctionEnd

Section "Install"
  SetOutPath "$INSTDIR"
  File "${STAGE}\duckling-gpui.exe"
  File /nonfatal "${STAGE}\duckdb.dll"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Duckling GPUI"
  CreateShortCut "$SMPROGRAMS\Duckling GPUI\Duckling GPUI.lnk" "$INSTDIR\duckling-gpui.exe"
  CreateShortCut "$SMPROGRAMS\Duckling GPUI\Uninstall.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortCut "$DESKTOP\Duckling GPUI.lnk" "$INSTDIR\duckling-gpui.exe"

  WriteRegStr HKLM "Software\Duckling GPUI" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "DisplayName" "Duckling GPUI"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "UninstallString" "$INSTDIR\Uninstall.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "DisplayIcon" "$INSTDIR\duckling-gpui.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "Publisher" "Duckling"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "DisplayVersion" "${VERSION}"
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI" "NoRepair" 1

  WriteRegStr HKLM "Software\Classes\.duckdb" "" "DucklingGPUI.duckdb"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.duckdb" "" "DuckDB Database"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.duckdb\DefaultIcon" "" "$INSTDIR\duckling-gpui.exe,0"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.duckdb\shell\open\command" "" '"$INSTDIR\duckling-gpui.exe" "%1"'

  WriteRegStr HKLM "Software\Classes\.parquet" "" "DucklingGPUI.parquet"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.parquet" "" "Parquet File"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.parquet\DefaultIcon" "" "$INSTDIR\duckling-gpui.exe,0"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.parquet\shell\open\command" "" '"$INSTDIR\duckling-gpui.exe" "%1"'

  WriteRegStr HKLM "Software\Classes\.csv" "" "DucklingGPUI.csv"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.csv" "" "CSV File"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.csv\DefaultIcon" "" "$INSTDIR\duckling-gpui.exe,0"
  WriteRegStr HKLM "Software\Classes\DucklingGPUI.csv\shell\open\command" "" '"$INSTDIR\duckling-gpui.exe" "%1"'
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\duckling-gpui.exe"
  Delete "$INSTDIR\duckdb.dll"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\Duckling GPUI\Duckling GPUI.lnk"
  Delete "$SMPROGRAMS\Duckling GPUI\Uninstall.lnk"
  RMDir "$SMPROGRAMS\Duckling GPUI"
  Delete "$DESKTOP\Duckling GPUI.lnk"

  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\DucklingGPUI"
  DeleteRegKey HKLM "Software\Duckling GPUI"
  DeleteRegKey HKLM "Software\Classes\DucklingGPUI.duckdb"
  DeleteRegKey HKLM "Software\Classes\DucklingGPUI.parquet"
  DeleteRegKey HKLM "Software\Classes\DucklingGPUI.csv"
  DeleteRegKey HKLM "Software\Classes\.duckdb"
  DeleteRegKey HKLM "Software\Classes\.parquet"
  DeleteRegKey HKLM "Software\Classes\.csv"
SectionEnd
