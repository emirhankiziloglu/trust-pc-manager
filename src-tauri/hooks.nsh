; Remove what the app set up for itself (scheduled task, start with Windows, active profile).
; Not during an update: the settings must survive it.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\trust-pc-manager.exe" --cleanup'
  ${EndIf}
!macroend
