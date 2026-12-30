Unicode true
RequestExecutionLevel user
ManifestDPIAware true
!include "MUI2.nsh"
!include "Util.nsh"
!include "x64.nsh"
!define PUBLISHER "reyprism"
!define PROJECT_URL "https://github.com/reyprism/RMusic"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\reyprism.RMusic"
!define LEGACY_ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\reyprism.RMusic"
Name "RMusic"
BrandingText "RMusic ${VERSION} · Windows x64"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\RMusic"
InstallDirRegKey HKCU "${ARP}" "InstallLocation"
SetCompressor /SOLID lzma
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

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
!macro SetupInfo LANG DESCRIPTION
  VIAddVersionKey /LANG=${LANG} "ProductName" "RMusic"
  VIAddVersionKey /LANG=${LANG} "CompanyName" "${PUBLISHER}"
  VIAddVersionKey /LANG=${LANG} "FileDescription" "${DESCRIPTION}"
  VIAddVersionKey /LANG=${LANG} "InternalName" "RMusic Setup"
  VIAddVersionKey /LANG=${LANG} "OriginalFilename" "RMusic-v${VERSION}-windows-x64-setup.exe"
  VIAddVersionKey /LANG=${LANG} "FileVersion" "${VERSION}"
  VIAddVersionKey /LANG=${LANG} "ProductVersion" "${VERSION}"
  VIAddVersionKey /LANG=${LANG} "LegalCopyright" "Copyright RMusic contributors · GPL-3.0-only"
!macroend
!insertmacro SetupInfo ${LANG_ENGLISH} "RMusic Setup (Windows x64)"
!insertmacro SetupInfo ${LANG_SIMPCHINESE} "RMusic 音乐播放器安装程序 (Windows x64)"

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
  SetShellVarContext current
  ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
  ${If} $0 == ""
    ${If} $INSTDIR == "$LOCALAPPDATA\Programs\RMusic"
      ReadRegStr $0 HKCU "${LEGACY_ARP}" "InstallLocation"
      ${If} $0 != ""
        StrCpy $INSTDIR $0
      ${EndIf}
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro CheckPlayer
FunctionEnd

Section "RMusic" SEC_RMUSIC
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\rmusic.exe"
  File "${PAYLOAD}\RMusic-Readme.txt"
  File "${PAYLOAD}\RMusic-License.txt"
  File "${PAYLOAD}\RMusic-Notices.txt"
  WriteUninstaller "$INSTDIR\Uninstall-RMusic.exe"
  CreateShortcut "$SMPROGRAMS\RMusic.lnk" "$INSTDIR\rmusic.exe" "--full"
  WriteRegStr HKCU "${ARP}" "DisplayName" "RMusic"
  WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ARP}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\rmusic.exe"
  WriteRegStr HKCU "${ARP}" "URLInfoAbout" "${PROJECT_URL}"
  WriteRegStr HKCU "${ARP}" "URLUpdateInfo" "${PROJECT_URL}/releases/latest"
  WriteRegStr HKCU "${ARP}" "HelpLink" "${PROJECT_URL}/issues"
  ${MakeARPInstallDate} $0
  WriteRegStr HKCU "${ARP}" "InstallDate" "$0"
  SectionGetSize ${SEC_RMUSIC} $0
  WriteRegDWORD HKCU "${ARP}" "EstimatedSize" $0
  WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-RMusic.exe"'
  WriteRegDWORD HKCU "${ARP}" "NoModify" 1
  WriteRegDWORD HKCU "${ARP}" "NoRepair" 1
  DeleteRegKey HKCU "${LEGACY_ARP}"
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
  DeleteRegKey HKCU "${LEGACY_ARP}"
  RMDir "$INSTDIR"
SectionEnd
