; Keep the optional MailBackupService consistent across upgrades and uninstall.
; The service is created by the GUI on demand, so all commands are best-effort:
; a fresh install has no service and that is not an error.

!macro NSIS_HOOK_PREINSTALL
  DetailPrint "Stopping MailBackup service..."
  nsExec::ExecToLog 'net.exe stop MailBackupService'
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Starting MailBackup service..."
  nsExec::ExecToLog 'net.exe start MailBackupService'
  Pop $0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Stopping MailBackup service..."
  nsExec::ExecToLog 'net.exe stop MailBackupService'
  Pop $0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DetailPrint "Removing MailBackup service..."
  nsExec::ExecToLog 'sc.exe delete MailBackupService'
  Pop $0
!macroend
