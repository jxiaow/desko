; Probe the destination itself. A tray process or another program can keep the
; file locked even when the generic installer process check misses it.
!macro DeskoProbeWrite filename result
  StrCpy ${result} 0
  ${If} ${FileExists} "$INSTDIR\${filename}"
    System::Call 'kernel32::CreateFileW(w "$INSTDIR\${filename}", i 0x40000000, i 7, p 0, i 3, i 0x80, p 0) p.r0'
    ${If} $0 P= -1
      StrCpy ${result} 1
    ${Else}
      System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
  ${EndIf}
!macroend

!macro DeskoWaitForWritableFiles
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
desko_check_files:
  StrCpy $1 0
  StrCpy $4 0
  ${Do}
    !insertmacro DeskoProbeWrite "${MAINBINARYNAME}.exe" $2
    !insertmacro DeskoProbeWrite "desko-fileshare.exe" $3
    ${If} $3 = 0
      !insertmacro DeskoProbeWrite "desko-netguard.exe" $3
    ${EndIf}
    ${If} $2 = 0
    ${AndIf} $3 = 0
      Goto desko_files_ready
    ${EndIf}

    ${If} $2 = 1
    ${AndIf} $4 = 0
      DetailPrint "Waiting for Desko to save and exit..."
      System::Call 'kernel32::OpenEventW(i 2, i 0, w "Local\${BUNDLEID}.installer-quit") p.r0'
      ${If} $0 P<> 0
        System::Call 'kernel32::SetEvent(p r0)'
        System::Call 'kernel32::CloseHandle(p r0)'
      ${EndIf}
      StrCpy $4 1
    ${EndIf}
    Sleep 250
    IntOp $1 $1 + 1
  ${LoopUntil} $1 >= 40

  IfSilent desko_files_busy
  ${If} $PassiveMode = 1
    Goto desko_files_busy
  ${EndIf}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Desko files are still in use.$\r$\n$\r$\nSave any unsaved work and choose Exit from the Desko tray menu, then click Retry. If Desko is already closed, wait a moment and retry." IDRETRY desko_check_files

desko_files_busy:
  DetailPrint "Desko files are in use. Exit Desko from the tray and run setup again."
  SetErrorLevel 2
  Abort

desko_files_ready:
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DeskoWaitForWritableFiles
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DeskoWaitForWritableFiles
!macroend
