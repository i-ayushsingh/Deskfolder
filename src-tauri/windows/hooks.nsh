; DeskFolder — Minimal NSIS lifecycle hooks
; Gracefully stops any running DeskFolder instance (including tray-hidden
; background runtime) before install/upgrade/uninstall. On full uninstall
; (never during upgrade), runs ownership-verified desktop & taskbar shortcut
; cleanup BEFORE app data is removed, and notifies the user if Windows
; prevents programmatic removal of a pinned taskbar folder shortcut.

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    Sleep 350
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --quit'
    Sleep 350
    ${If} $UpdateMode <> 1
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --cleanup-uninstall' $0
      ${If} $0 = 42
      ${AndIf} $PassiveMode <> 1
        MessageBox MB_ICONINFORMATION|MB_OK "DeskFolder removed its generated desktop folder shortcuts.$\r$\n$\r$\nWindows does not allow uninstallers to automatically unpin some taskbar items. Please right-click any remaining DeskFolder folder icon on your taskbar and choose 'Unpin from taskbar'."
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
!macroend
