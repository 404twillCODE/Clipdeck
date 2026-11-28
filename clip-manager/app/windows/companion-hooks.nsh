!macro NSIS_HOOK_PREINSTALL
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren-companion.exe'
  Pop $0
  Sleep 500
  ; Remove the earlier tray-only companion. Its pairing data stays and is reused.
  Delete "$LOCALAPPDATA\Programs\SpliceWren Companion\splicewren-companion.exe"
  Delete "$LOCALAPPDATA\Programs\SpliceWren Companion\Uninstall.exe"
  RMDir "$LOCALAPPDATA\Programs\SpliceWren Companion"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWrenCompanion"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Game reporting and the replay hotkey need it running.
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion" '"$INSTDIR\splicewren-companion.exe" --autostart'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
!macroend
