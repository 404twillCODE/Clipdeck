Unicode true
!include "MUI2.nsh"
Name "SpliceWren Companion"
OutFile "..\release\SpliceWren-Companion-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\SpliceWren Companion"
RequestExecutionLevel user
!define MUI_ICON "..\app\icons\icon.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "..\app\icons\header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\app\icons\sidebar.bmp"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section
 SetOutPath "$INSTDIR"
 File "..\target\release\clip-companion.exe"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\SpliceWren Companion.lnk" "$INSTDIR\clip-companion.exe"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion" "DisplayName" "SpliceWren Companion"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
 Delete "$SMPROGRAMS\SpliceWren Companion.lnk"
 Delete "$INSTDIR\clip-companion.exe"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion"
SectionEnd
