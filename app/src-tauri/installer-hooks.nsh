; SnowMan can be set to start with Windows, see src/unattended.rs. The setup of a new version runs the old
; uninstaller first, which removes the entry in the registry. SnowMan writes it again when it starts, for as
; long as its data holds the player's wish. So that has to go, but only when SnowMan is really uninstalled:
; the setup runs the uninstaller in its own folder, and Windows runs a copy of it in a temporary one.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "SnowMan"
    ${If} $EXEDIR != $INSTDIR
      SetShellVarContext current
      Delete "$APPDATA\${BUNDLEID}\start-with-windows"
    ${EndIf}
  ${EndIf}
!macroend
