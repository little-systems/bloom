; Bloom NSIS hooks (bundle.windows.nsis.installerHooks in tauri.conf.json).

; Launch-at-login is a per-user Task Scheduler task (src-tauri/src/autostart.rs).
; Remove it, and any legacy Run-key entry, on a real uninstall only: the updater
; runs the uninstaller with /UPDATE, and autostart must survive updates.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ReadEnvStr $R0 USERNAME
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "Bloom autostart ($R0)" /F'
    Pop $R1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "bloom"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "bloom"
  ${EndIf}
!macroend
