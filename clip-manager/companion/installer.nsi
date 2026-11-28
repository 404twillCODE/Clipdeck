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
Page custom StartupPage StartupLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\splicewren-companion.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch SpliceWren Companion"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopShortcut
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
Var StartupCheckbox
Var EnableStartup
Function .onInit
 StrCpy $EnableStartup 1
FunctionEnd

Function StartupPage
 !insertmacro MUI_HEADER_TEXT "Startup" "Choose when the companion runs."
 nsDialogs::Create 1018
 Pop $0
 ${NSD_CreateCheckbox} 0 12u 100% 14u "Start with Windows"
 Pop $StartupCheckbox
 ${NSD_Check} $StartupCheckbox
 nsDialogs::Show
FunctionEnd

Function StartupLeave
 ${NSD_GetState} $StartupCheckbox $EnableStartup
FunctionEnd

Function DesktopShortcut
 CreateShortcut "$DESKTOP\SpliceWren Companion.lnk" "$INSTDIR\splicewren-companion.exe"
FunctionEnd

Section
 ; A running copy would keep the old file locked.
 nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren-companion.exe'
 Pop $0
 Sleep 500
 SetOutPath "$INSTDIR"
 File "..\target\release\splicewren-companion.exe"
 ${If} $EnableStartup == 1
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion" '"$INSTDIR\splicewren-companion.exe" --autostart'
 ${Else}
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
 ${EndIf}
 WriteUninstaller "$INSTDIR\Uninstall.exe"
 CreateShortcut "$SMPROGRAMS\SpliceWren Companion.lnk" "$INSTDIR\splicewren-companion.exe"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion" "DisplayName" "SpliceWren Companion"
 WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
 nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren-companion.exe'
 Pop $0
 Sleep 500
 DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
 Delete "$DESKTOP\SpliceWren Companion.lnk"
 Delete "$SMPROGRAMS\SpliceWren Companion.lnk"
 IfSilent keep_data
 MessageBox MB_YESNO|MB_DEFBUTTON1 "Keep your companion pairing data?" IDYES keep_data
 Delete "$LOCALAPPDATA\dev.404twill.splicewren.companion\instance.lock"
 Delete "$LOCALAPPDATA\dev.404twill.splicewren.companion\trusted.peer"
 Delete "$LOCALAPPDATA\dev.404twill.splicewren.companion\identity.key"
 Delete "$LOCALAPPDATA\dev.404twill.splicewren.companion\streaming-pc.txt"
 RMDir "$LOCALAPPDATA\dev.404twill.splicewren.companion"
 keep_data:
 Delete "$INSTDIR\splicewren-companion.exe"
 Delete "$INSTDIR\Uninstall.exe"
 RMDir "$INSTDIR"
 DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion"
SectionEnd
