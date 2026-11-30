!macro NSIS_HOOK_PREINSTALL
  ; Replace the app under its earlier name. Its data folder is kept and moved on first start.
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im splicewren.exe'
  Pop $0
  Sleep 500
  ; Read this before the old uninstaller removes it.
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
  StrCmp $0 "" +2
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  ; It may have been installed somewhere else.
  ReadRegStr $1 SHCTX "Software\Microsoft\Windows\CurrentVersion\Uninstall\SpliceWren" "InstallLocation"
  StrCpy $2 $1 1
  StrCmp $2 '"' 0 +2
  StrCpy $1 $1 -1 1
  StrCmp $1 "" 0 +2
  StrCpy $1 "$PROGRAMFILES64\SpliceWren"
  IfFileExists "$1\uninstall.exe" 0 no_old_app
  ExecWait '"$1\uninstall.exe" /S _?=$1' $3
  ; Keep the uninstaller if it failed, so the old app can still be removed.
  StrCmp $3 "0" 0 no_old_app
  Delete "$1\uninstall.exe"
  RMDir "$1"
  no_old_app:
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="Clipdeck private companion"'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="Clipdeck private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=TCP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="Clipdeck private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=UDP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  IfSilent done
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Start Clipdeck when you sign in to Windows?" IDNO done
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="Clipdeck private companion"'
  Pop $0
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clipdeck"
!macroend
