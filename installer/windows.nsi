; K캡처 윈도우 설치 파일. make_installer.sh가 VERSION, STAGE, OUTPUT, ICON을 넘겨 만든다.
; 관리자 권한 없이 지금 사용자에게만 설치한다.
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!define NAME "K캡처"
!define PUBLISHER "아이티해결단(이혁)"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\KCapture"
!define WEBVIEW "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${NAME}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\KCapture"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1042 "ProductName" "${NAME}"
VIAddVersionKey /LANG=1042 "FileDescription" "${NAME} 설치 파일"
VIAddVersionKey /LANG=1042 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1042 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=1042 "LegalCopyright" "© 2026 ${PUBLISHER}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TEXT "K캡처 ${VERSION}을 내 계정에 설치합니다.$\r$\n$\r$\n화면 캡처, 스크롤 캡처, 영상 녹화를 인터넷 없이 할 수 있습니다."
!define MUI_FINISHPAGE_RUN "$INSTDIR\KCapture.exe"
!define MUI_FINISHPAGE_RUN_TEXT "K캡처 실행"
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\K캡처 사용 안내.html"
!define MUI_FINISHPAGE_SHOWREADME_TEXT "사용 안내 보기"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Korean"

; 실행 중이면 파일을 바꿀 수 없다. 녹화 중일 수 있어 강제로 끄지 않고 사용자에게 맡긴다.
!macro WAIT_UNTIL_CLOSED
  ${Do}
    ${IfNot} ${FileExists} "$INSTDIR\KCapture.exe"
      ${ExitDo}
    ${EndIf}
    ClearErrors
    FileOpen $0 "$INSTDIR\KCapture.exe" a
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "K캡처가 실행 중입니다. 작업 표시줄의 K캡처 아이콘에서 종료한 뒤 다시 시도하세요." /SD IDCANCEL IDRETRY +2
    Abort
  ${Loop}
!macroend

Function .onInit
  ; Windows 10 1903(빌드 18362)부터 화면 수집 기능이 있다.
  SetRegView 64
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  ${If} $0 < 18362
    MessageBox MB_ICONSTOP "K캡처는 Windows 10 버전 1903 이상에서 쓸 수 있습니다." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "Install"
  !insertmacro WAIT_UNTIL_CLOSED
  SetOutPath "$INSTDIR"
  File "${STAGE}\KCapture.exe"
  File "${STAGE}\WebView2Loader.dll"
  File "${STAGE}\ffmpeg.exe"
  File "${STAGE}\K캡처 사용 안내.html"
  File /r "${STAGE}\licenses"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\KCapture.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\KCapture.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" ${SIZE_KB}
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; 화면을 그리는 부품(WebView2)은 Windows 11과 대부분의 Windows 10에 이미 있다.
  SetRegView 32
  ReadRegStr $0 HKLM "SOFTWARE\${WEBVIEW}" "pv"
  SetRegView 64
  ReadRegStr $1 HKCU "Software\${WEBVIEW}" "pv"
  ${If} "$0$1" == ""
    MessageBox MB_ICONEXCLAMATION "화면을 그리는 부품(Microsoft Edge WebView2 런타임)이 없습니다. Microsoft에서 받아 설치해야 K캡처가 실행됩니다." /SD IDOK
  ${EndIf}
SectionEnd

Section "Uninstall"
  !insertmacro WAIT_UNTIL_CLOSED
  ; 설정과 저장한 캡처 파일은 남긴다.
  Delete "$INSTDIR\KCapture.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\ffmpeg.exe"
  Delete "$INSTDIR\K캡처 사용 안내.html"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
