!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren-companion.exe'
  Pop $0
  Sleep 500
  ; Replace the companion under its earlier name. Its pairing data stays and is moved on first start.
  ; It may have been installed somewhere else.
  ReadRegStr $1 SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWren Companion" "InstallLocation"
  StrCpy $2 $1 1
  StrCmp $2 '"' 0 +2
  StrCpy $1 $1 -1 1
  StrCmp $1 "" 0 +2
  StrCpy $1 "$LOCALAPPDATA\SpliceWren Companion"
  IfFileExists "$1\uninstall.exe" 0 no_old_app
  ExecWait '"$1\uninstall.exe" /S _?=$1' $3
  StrCmp $3 "0" 0 no_old_app
  Delete "$1\uninstall.exe"
  RMDir "$1"
  no_old_app:
  ; The earlier tray-only companion.
  Delete "$LOCALAPPDATA\Programs\SpliceWren Companion\splicewren-companion.exe"
  Delete "$LOCALAPPDATA\Programs\SpliceWren Companion\Uninstall.exe"
  RMDir "$LOCALAPPDATA\Programs\SpliceWren Companion"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Game reporting and the replay hotkey need it running.
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck Companion" '"$INSTDIR\clipdeck-companion.exe" --autostart'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck Companion"
!macroend
