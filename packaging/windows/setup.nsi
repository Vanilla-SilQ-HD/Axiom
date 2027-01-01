; A per-user installer. The executable owns browser registration on Windows.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS all
SetCompressor /SOLID lzma
SetCompressorDictSize 32
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "LogicLib.nsh"
!define VERSION "${BASE}-beta.${BUILD}"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Silqo"
!define HOME_URL "https://github.com/Vanilla-SilQ-HD/Silqo"
!define SITE "https://vanilla-silq-hd.github.io/Silqo/"
!define MUI_ICON "${SRC}/assets/axiom.ico"
!define MUI_UNICON "${SRC}/assets/axiom.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\silqo.exe"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!define MUI_LANGDLL_ALLLANGUAGES
Name "Silqo Preview ${BUILD}"
OutFile "${OUT}/Silqo-setup-windows-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Silqo"
VIProductVersion "${BASE}.${BUILD}"
VIAddVersionKey "ProductName" "Silqo"
VIAddVersionKey "CompanyName" "Silqo"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Silqo Setup"
VIAddVersionKey "OriginalFilename" "Silqo-setup-windows-x64.exe"
VIAddVersionKey "LegalCopyright" "Silqo and Axiom contributors"
BrandingText "Silqo  /  Preview ${BUILD}"
ShowInstDetails show

!define MUI_WELCOMEPAGE_TEXT "$(Welcome)"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${SRC}/LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TEXT "$(ReadyInfo)"
!define MUI_FINISHPAGE_LINK "$(ReleaseInfo)"
!define MUI_FINISHPAGE_LINK_LOCATION "$(InfoURL)"
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(KeepData)"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString ReadyInfo ${LANG_ENGLISH} "Silqo Preview ${BUILD} is ready.$\r$\n$\r$\nPress Ctrl+Shift+P for Projects and Devices. To share articles, update Silqo on both devices and your server if you host one."
LangString ReadyInfo ${LANG_RUSSIAN} "Silqo Preview ${BUILD} установлен.$\r$\n$\r$\nНажмите Ctrl+Shift+P для доступа к проектам и устройствам. Для обмена статьями обновите Silqo на обоих устройствах и свой сервер, если он есть."
LangString ReleaseInfo ${LANG_ENGLISH} "Continue a project on another computer"
LangString ReleaseInfo ${LANG_RUSSIAN} "Как продолжить проект на другом компьютере"
LangString InfoURL ${LANG_ENGLISH} "${SITE}en/#continue"
LangString InfoURL ${LANG_RUSSIAN} "${SITE}#continue"
LangString Welcome ${LANG_ENGLISH} "Install Silqo for this Windows account. Close all Silqo windows first.$\r$\n$\r$\nProfiles and default browser preferences are preserved. Microsoft Edge WebView2 Runtime is required.$\r$\n$\r$\n$LOCALAPPDATA\Programs\Silqo"
LangString Welcome ${LANG_RUSSIAN} "Silqo установится для текущего пользователя Windows. Сначала закройте все окна Silqo.$\r$\n$\r$\nПрофили и выбор браузера по умолчанию сохранятся. Для работы нужен Microsoft Edge WebView2 Runtime.$\r$\n$\r$\n$LOCALAPPDATA\Programs\Silqo"
LangString DesktopLink ${LANG_ENGLISH} "Desktop shortcut"
LangString DesktopLink ${LANG_RUSSIAN} "Ярлык на рабочем столе"
LangString Browser ${LANG_ENGLISH} "Browser and Start menu shortcut"
LangString Browser ${LANG_RUSSIAN} "Браузер и ярлык в меню «Пуск»"
LangString Required ${LANG_ENGLISH} "Please use Windows 10 or later (x64)."
LangString Required ${LANG_RUSSIAN} "Требуется Windows 10 или новее (x64)."
LangString Failure ${LANG_ENGLISH} "Close all Silqo windows and retry. The installation did not complete."
LangString Failure ${LANG_RUSSIAN} "Закройте все окна Silqo и повторите попытку. Установка не завершена."
LangString Newer ${LANG_ENGLISH} "A newer version of Silqo is already installed."
LangString Newer ${LANG_RUSSIAN} "Уже установлена более новая версия Silqo."
LangString InUse ${LANG_ENGLISH} "Close all Silqo windows before removing the browser."
LangString InUse ${LANG_RUSSIAN} "Перед удалением браузера закройте все окна Silqo."
LangString KeepData ${LANG_ENGLISH} "Remove Silqo from this account? All profile data and downloaded files will be kept."
LangString KeepData ${LANG_RUSSIAN} "Убрать Silqo из этой учётной записи? Все данные профилей и загруженные файлы сохранятся."

Function .onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\Silqo"
  ReadRegDWORD $0 HKCU "${UNKEY}" "Language"
  ${If} $0 == ${LANG_RUSSIAN}
  ${OrIf} $0 == ${LANG_ENGLISH}
    StrCpy $LANGUAGE $0
  ${EndIf}
  ${IfNot} ${Silent}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(Required)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  IfFileExists "$INSTDIR\silqo.exe" 0 done
  ClearErrors
  GetDLLVersion "$INSTDIR\silqo.exe" $0 $1
  IfErrors done
  IntCmpU $0 ${VHIGH} checkLow done newer
  checkLow:
  IntCmpU $1 ${VLOW} done done newer
  newer:
    MessageBox MB_OK|MB_ICONSTOP "$(Newer)" /SD IDOK
    SetErrorLevel 1
    Abort
  done:
FunctionEnd

Section "$(Browser)" SecBrowser
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on
  ClearErrors
  File "/oname=silqo.exe" "${PAYLOAD}"
  IfErrors failed
  ExecWait '"$INSTDIR\silqo.exe" --install' $0
  IfErrors failed
  StrCmp $0 0 +2
  Goto failed
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors failed
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "Silqo"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\silqo.exe,0"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Vanilla-SilQ-HD"
  WriteRegStr HKCU "${UNKEY}" "URLInfoAbout" "${SITE}"
  WriteRegStr HKCU "${UNKEY}" "HelpLink" "${HOME_URL}/issues"
  WriteRegStr HKCU "${UNKEY}" "URLUpdateInfo" "${HOME_URL}/releases"
  SectionGetSize 0 $1
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" "$1"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNKEY}" "Language" "$LANGUAGE"
  IfErrors failed
  Goto done
  failed:
    MessageBox MB_OK|MB_ICONSTOP "$(Failure)" /SD IDOK
    SetErrorLevel 1
    Abort
  done:
SectionEnd

Section /o "$(DesktopLink)" SecDesktop
  IfFileExists "$DESKTOP\Silqo.lnk" done
  CreateShortcut "$DESKTOP\Silqo.lnk" "$INSTDIR\silqo.exe"
  IfErrors done
  WriteRegDWORD HKCU "${UNKEY}" "DesktopLink" 1
  done:
SectionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  ReadRegDWORD $0 HKCU "${UNKEY}" "Language"
  IfErrors +2 0
  StrCpy $LANGUAGE $0
  StrCmp $INSTDIR "$LOCALAPPDATA\Programs\Silqo" +2
  Abort
FunctionEnd

Section "Uninstall"
  SetOutPath "$TEMP"
  IfFileExists "$INSTDIR\silqo.exe" 0 shortcuts
  ClearErrors
  FileOpen $0 "$INSTDIR\silqo.exe" a
  IfErrors busy
  FileClose $0
  ExecWait '"$INSTDIR\silqo.exe" --uninstall' $0
  IfErrors busy
  StrCmp $0 0 +2
  Goto busy
  Delete "$INSTDIR\silqo.exe"
  IfErrors busy
  shortcuts:
  ReadRegDWORD $0 HKCU "${UNKEY}" "DesktopLink"
  StrCmp $0 1 0 +2
  Delete "$DESKTOP\Silqo.lnk"
  DeleteRegKey HKCU "${UNKEY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Goto done
  busy:
    MessageBox MB_OK|MB_ICONSTOP "$(InUse)" /SD IDOK
    SetErrorLevel 1
    Abort
  done:
SectionEnd
