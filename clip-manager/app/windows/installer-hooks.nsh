; Removes one earlier app. FOLDER_VALUE is its uninstall key, DEFAULT its usual folder.
; The uninstaller runs silently and leaves saved data, which the new app picks up.
!macro REMOVE_EARLIER ROOT KEY DEFAULT
  ReadRegStr $1 ${ROOT} "Software\Microsoft\Windows\CurrentVersion\Uninstall\${KEY}" "InstallLocation"
  StrCpy $2 $1 1
  StrCmp $2 '"' 0 +2
  StrCpy $1 $1 -1 1
  StrCmp $1 "" 0 +2
  StrCpy $1 "${DEFAULT}"
  IfFileExists "$1\uninstall.exe" 0 +5
  ExecWait '"$1\uninstall.exe" /S _?=$1' $3
  ; Keep the uninstaller if it failed, so the old app can still be removed.
  StrCmp $3 "0" 0 +3
  Delete "$1\uninstall.exe"
  RMDir "$1"
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Earlier names, and the separate companion app, are all replaced by this one.
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren.exe'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren-companion.exe'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im clipdeck-companion.exe'
  Pop $0
  Sleep 500
  ; Read these before the old uninstallers remove them.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
  StrCmp $0 "" 0 keep_starting
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
  StrCmp $0 "" 0 keep_starting
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck Companion"
  StrCmp $0 "" startup_done
  keep_starting:
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  startup_done:
  !insertmacro REMOVE_EARLIER SHCTX "SpliceWren" "$PROGRAMFILES64\SpliceWren"
  ; The companions were installed for one user, so their folders are that user's.
  SetShellVarContext current
  !insertmacro REMOVE_EARLIER HKCU "SpliceWren Companion" "$LOCALAPPDATA\SpliceWren Companion"
  !insertmacro REMOVE_EARLIER HKCU "Clipdeck Companion" "$LOCALAPPDATA\Clipdeck Companion"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren Companion"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck Companion"
  SetShellVarContext all
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="Clipdeck private companion"'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="Clipdeck private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=TCP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="Clipdeck private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=UDP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  IfSilent done
  ; Updating must not stop to ask questions.
  StrCmp $UpdateMode 1 done
  ; Already starting with Windows, such as when updating: do not ask again.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck"
  StrCmp $0 "" 0 done
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Start Clipdeck when you sign in to Windows?" IDNO done
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="Clipdeck private companion"'
  Pop $0
  ; An update uninstalls first; it must not forget that the app starts with Windows.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck"
  ${EndIf}
!macroend
