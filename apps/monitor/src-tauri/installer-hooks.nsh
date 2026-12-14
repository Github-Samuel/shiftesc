; Run by the uninstaller before it deletes anything.
; ShiftEsc may have registered itself to start with Windows and to open in place of
; Task Manager. Both point at the exe that is about to be removed, so it undoes them first.
; If Task Manager could not be given back, the uninstall stops: going on would leave
; Ctrl+Shift+Esc opening a file that no longer exists.
!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\shiftesc.exe" --unhook' $0
  ${If} $0 != 0
    MessageBox MB_ICONSTOP "ShiftEsc is still set to open in place of Task Manager, and that could not be undone. Open ShiftEsc as administrator, switch off 'Open instead of Task Manager' in Settings, then uninstall again."
    Abort
  ${EndIf}
!macroend
