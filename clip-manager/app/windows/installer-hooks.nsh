!macro NSIS_HOOK_POSTINSTALL
  IfSilent done
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Start SpliceWren when you sign in to Windows?" IDNO done
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren" '"$INSTDIR\${MAINBINARYNAME}.exe" --autostart'
  done:
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SpliceWren"
!macroend
