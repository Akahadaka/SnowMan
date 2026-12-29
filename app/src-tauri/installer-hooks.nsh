; The game from Epic can start SnowMan, see src/game_starter.rs. Only SnowMan knows the folders of the games, so
; it takes its files out itself, while its program still exists. Not when the setup makes room for a new version:
; for how to tell, see below.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} $EXEDIR != $INSTDIR
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-starters'
  ${EndIf}
!macroend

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
