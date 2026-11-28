!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="SpliceWren private companion"'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="SpliceWren private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=TCP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall add rule name="SpliceWren private companion" dir=in action=allow program="$INSTDIR\${MAINBINARYNAME}.exe" protocol=UDP localport=39741 remoteip=LocalSubnet profile=private'
  Pop $0
  IfSilent done
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Start SpliceWren when you sign in to Windows?" IDNO done
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  nsExec::ExecToLog '"$SYSDIR\netsh.exe" advfirewall firewall delete rule name="SpliceWren private companion"'
  Pop $0
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
!macroend
