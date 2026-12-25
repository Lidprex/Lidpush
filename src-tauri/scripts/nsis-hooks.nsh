!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\Directory\shell\LidPush.Scan"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\LidPush.Scan"
  DeleteRegKey HKCU "Software\Classes\*\shell\LidPush.Scan"
!macroend
