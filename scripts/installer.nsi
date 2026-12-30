Unicode true
RequestExecutionLevel user
ManifestDPIAware true
!include "MUI2.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\rey-sky.RMusic"
Name "RMusic"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\RMusic"
InstallDirRegKey HKCU "${ARP}" "InstallLocation"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "RMusic"
VIAddVersionKey "FileDescription" "RMusic Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "RMusic contributors · GPL-3.0-only"
!define MUI_ICON "..\assets\rmusic.ico"
!define MUI_UNICON "..\assets\rmusic.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\rmusic.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "--full"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString Need64 ${LANG_ENGLISH} "RMusic requires 64-bit Windows."
LangString Need64 ${LANG_SIMPCHINESE} "RMusic 需要 64 位 Windows。"
LangString Busy ${LANG_ENGLISH} "Quit RMusic from the system tray and try again."
LangString Busy ${LANG_SIMPCHINESE} "请从托盘退出 RMusic 后重试。"

!macro CheckPlayer
  System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\RMusic.Player.1") p.r0'
  ${If} $0 != 0
    System::Call 'kernel32::CloseHandle(p r0)'
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(Busy)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
!macroend

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(Need64)" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro CheckPlayer
FunctionEnd

Function un.onInit
  !insertmacro CheckPlayer
FunctionEnd

Section "RMusic"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\rmusic.exe"
  File "${PAYLOAD}\RMusic-Readme.txt"
  File "${PAYLOAD}\RMusic-License.txt"
  File "${PAYLOAD}\RMusic-Notices.txt"
  WriteUninstaller "$INSTDIR\Uninstall-RMusic.exe"
  CreateShortcut "$SMPROGRAMS\RMusic.lnk" "$INSTDIR\rmusic.exe" "--full"
  WriteRegStr HKCU "${ARP}" "DisplayName" "RMusic"
  WriteRegStr HKCU "${ARP}" "Publisher" "rey-sky"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\rmusic.exe"
  WriteRegStr HKCU "${ARP}" "URLInfoAbout" "https://github.com/rey-sky/RMusic"
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-RMusic.exe"'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\RMusic.lnk"
  Delete "$INSTDIR\rmusic.exe"
  Delete "$INSTDIR\rmusic.previous.exe"
  Delete "$INSTDIR\RMusic-Readme.txt"
  Delete "$INSTDIR\RMusic-License.txt"
  Delete "$INSTDIR\RMusic-Notices.txt"
  Delete "$INSTDIR\Uninstall-RMusic.exe"
  DeleteRegKey HKCU "${ARP}"
  RMDir "$INSTDIR"
SectionEnd
