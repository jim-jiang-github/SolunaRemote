Var SolunaUpgrade
Var SolunaPreviousDirectory

!macro SOLUNA_INSTALLER_UPGRADE_FUNCTIONS
  Function SolunaDetectUpgrade
    StrCpy $SolunaUpgrade 0
    Call FindWixInstall
    ${IfThen} $R6 != "" ${|} Return ${|}
    ReadRegStr $SolunaPreviousDirectory SHCTX "${MANUPRODUCTKEY}" ""
    ${If} $SolunaPreviousDirectory == ""
      ReadRegStr $SolunaPreviousDirectory SHCTX "${UNINSTKEY}" "InstallLocation"
      ${StrRep} $SolunaPreviousDirectory $SolunaPreviousDirectory '$\"' ""
    ${EndIf}
    ${If} $SolunaPreviousDirectory != ""
    ${AndIf} ${FileExists} "$SolunaPreviousDirectory\${MAINBINARYNAME}.exe"
      ReadRegStr $0 SHCTX "${UNINSTKEY}" "UninstallString"
      ${If} $0 != ""
        ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
        nsis_tauri_utils::SemverCompare "${VERSION}" $0
        Pop $0
        ; Keep the standard confirmation and downgrade policy for newer versions.
        ${If} $0 = 0
        ${OrIf} $0 = 1
          StrCpy $SolunaUpgrade 1
          StrCpy $INSTDIR $SolunaPreviousDirectory
        ${EndIf}
      ${EndIf}
    ${EndIf}
  FunctionEnd

  Function SolunaWelcomeShow
    ${If} $SolunaUpgrade = 1
      SendMessage $mui.WelcomePage.Title ${WM_SETTEXT} 0 "STR:Update ${PRODUCTNAME}"
      SendMessage $mui.WelcomePage.Text ${WM_SETTEXT} 0 "STR:An existing installation was found.$\r$\n$\r$\nClick Next to update or reinstall ${PRODUCTNAME} in:$\r$\n$SolunaPreviousDirectory$\r$\n$\r$\nYour settings and access configuration will be kept."
    ${EndIf}
  FunctionEnd

  Function SolunaSkipDirectory
    ${If} $SolunaUpgrade = 1
      StrCpy $INSTDIR $SolunaPreviousDirectory
      Abort
    ${EndIf}
    ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\resources\host\*.*"
  ${OrIf} ${FileExists} "$INSTDIR\resources\native\*.*"
  ${OrIf} ${FileExists} "$INSTDIR\resources\native\soluna-stream.exe"
    ${IfNot} ${FileExists} "$INSTDIR\resources\host-tools\installer-firewall.ps1"
      MessageBox MB_OK|MB_ICONSTOP "Please uninstall the previous standalone-engine version before installing this version."
      SetErrorLevel 1
      Abort
    ${EndIf}
    DetailPrint "Removing the previous standalone engine's LAN rules..."
    nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\resources\host-tools\installer-firewall.ps1" -InstallDirectory "$INSTDIR" -Uninstall'
    Pop $0
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONSTOP "Previous engine cleanup failed. Please uninstall the previous version before continuing."
      SetErrorLevel 1
      Abort
    ${EndIf}
    RMDir /r "$INSTDIR\resources\host"
    RMDir /r "$INSTDIR\resources\native"
    ${If} ${FileExists} "$INSTDIR\resources\host\sunshine.exe"
      MessageBox MB_OK|MB_ICONSTOP "The previous engine is still in use. Close SolunaRemote and run the installer again."
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Configuring SolunaRemote LAN firewall rules..."
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\resources\host-tools\installer-firewall.ps1" -InstallDirectory "$INSTDIR"'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "SolunaRemote firewall setup failed. LAN sharing is not configured. Please contact your IT administrator or run the installer again."
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\resources\host-tools\firewall-installed.json"
  RMDir "$INSTDIR\resources\host-tools"
  RMDir "$INSTDIR\resources"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DetailPrint "Removing this installation's SolunaRemote firewall rules..."
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\resources\host-tools\installer-firewall.ps1" -InstallDirectory "$INSTDIR" -Uninstall'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONSTOP "SolunaRemote firewall cleanup failed. No unrelated rules were removed. Please contact your IT administrator before uninstalling."
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend
