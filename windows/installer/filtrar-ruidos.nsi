; Instalador do Filtrar ruídos para Windows (NSIS 3, Unicode).
; Compilado por tools/package-windows.sh: makensis -DVERSION=x.y.z -DDIST=<dist> -DOUT=<setup.exe>
Unicode true
!include "MUI2.nsh"

!define APP      "Filtrar ruídos"
!define EXE      "filtrar-ruidos.exe"
!define APO      "filtrar_ruidos_apo.dll"
!define DATA     "FiltrarRuidos"
!define KEY      "Software\Microsoft\Windows\CurrentVersion\Uninstall\FiltrarRuidosBigLinux"
!define VBCABLE  "https://vb-audio.com/Cable/"

Name "${APP} ${VERSION}"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\Filtrar ruidos"
InstallDirRegKey HKLM "${KEY}" "InstallLocation"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-or-later — BigLinux e colaboradores"
VIAddVersionKey "FileDescription" "Redução de ruído do microfone (DFN3, DPDFNet) do BigLinux para Windows"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_SHOWREADME "${VBCABLE}"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Baixar o VB-CABLE (opcional: só se o filtro direto no microfone não funcionar)"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${DIST}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Spanish"

; The Windows audio service. An installed filter (APO) is loaded by it, which
; locks its DLLs: stop it while files are replaced, then start it again.
!macro AudioService ACTION
  nsExec::ExecToLog '"$SYSDIR\net.exe" ${ACTION} audiosrv /y'
  Pop $0
!macroend

Section "Filtrar ruídos" SecMain
  SectionIn RO
  ; The app lives in the notification area: close it so its files can be replaced.
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /F /IM ${EXE}'
  Pop $0
  ; v0.1.0 put the shortcut in the installing user's menu.
  Delete "$SMPROGRAMS\${APP}.lnk"
  SetShellVarContext all
  IfFileExists "$INSTDIR\${APO}" 0 fresh
    !insertmacro AudioService stop
  fresh:
  SetOutPath "$INSTDIR"
  File "${DIST}\${EXE}"
  File "${DIST}\${APO}"
  File "${DIST}\LICENSE.txt"
  SetOutPath "$INSTDIR\ladspa"
  File "${DIST}\ladspa\*.dll"
  SetOutPath "$INSTDIR\models"
  File /r "${DIST}\models\*"
  SetOutPath "$INSTDIR"
  ; Settings in, status out: the app (the user) and the filter inside the
  ; audio service (LOCAL SERVICE) both write here.
  CreateDirectory "$APPDATA\${DATA}"
  nsExec::ExecToLog 'icacls "$APPDATA\${DATA}" /grant *S-1-5-32-545:(OI)(CI)M /grant *S-1-5-19:(OI)(CI)M'
  Pop $0
  ExecWait '"$INSTDIR\${EXE}" --apo-register' $0
  !insertmacro AudioService start
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
  ; Starts hidden in the notification area at every login, as the original does.
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "FiltrarRuidos" '"$INSTDIR\${EXE}" --tray'
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKLM "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${KEY}" "Publisher" "BigLinux (porte Windows)"
  WriteRegStr HKLM "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKLM "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKLM "${KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /F /IM ${EXE}'
  Pop $0
  SetShellVarContext all
  ; Every microphone gets its own effects back, then the filter is unregistered.
  ExecWait '"$INSTDIR\${EXE}" --apo-disable-all' $0
  ExecWait '"$INSTDIR\${EXE}" --apo-unregister' $0
  !insertmacro AudioService stop
  Delete "$SMPROGRAMS\${APP}.lnk"
  RMDir /r "$INSTDIR\ladspa"
  RMDir /r "$INSTDIR\models"
  Delete "$INSTDIR\${EXE}"
  Delete /REBOOTOK "$INSTDIR\${APO}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${KEY}"
  DeleteRegValue HKLM "Software\Microsoft\Windows\CurrentVersion\Run" "FiltrarRuidos"
  RMDir /r "$APPDATA\${DATA}"
  !insertmacro AudioService start
SectionEnd
