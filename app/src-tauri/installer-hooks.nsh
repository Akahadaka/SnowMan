; SnowMan can be set to start with Windows, see src/unattended.rs. An update keeps that.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SnowMan"
  ${EndIf}
!macroend
