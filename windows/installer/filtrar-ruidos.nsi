; Instalador do Filtrar ruídos para Windows (NSIS 3, Unicode).
; Compilado por tools/package-windows.sh: makensis -DVERSION=x.y.z -DDIST=<dist> -DOUT=<setup.exe>
Unicode true
!include "MUI2.nsh"

!define APP      "Filtrar ruídos"
!define EXE      "filtrar-ruidos.exe"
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
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Baixar o VB-CABLE (cabo virtual gratuito, necessário)"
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

Section "Filtrar ruídos" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  File "${DIST}\${EXE}"
  File "${DIST}\LICENSE.txt"
  SetOutPath "$INSTDIR\ladspa"
  File "${DIST}\ladspa\*.dll"
  SetOutPath "$INSTDIR\models"
  File "${DIST}\models\*.gguf"
  SetOutPath "$INSTDIR"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"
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
  Delete "$SMPROGRAMS\${APP}.lnk"
  RMDir /r "$INSTDIR\ladspa"
  RMDir /r "$INSTDIR\models"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${KEY}"
SectionEnd
