Unicode true
!include "MUI2.nsh"
Name "Clip Manager Companion"
OutFile "..\release\Clip-Manager-Companion-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Clip Manager Companion"
RequestExecutionLevel user
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Section
 SetOutPath "$INSTDIR"
 File "..\target\release\clip-companion.exe"
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\Clip Manager Companion.lnk" "$INSTDIR\clip-companion.exe"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClipManagerCompanion" "DisplayName" "Clip Manager Companion"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClipManagerCompanion" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
 Delete "$SMPROGRAMS\Clip Manager Companion.lnk"
 Delete "$INSTDIR\clip-companion.exe"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\ClipManagerCompanion"
SectionEnd
