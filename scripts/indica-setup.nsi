; Indica per-user Windows installer (NSIS 3.x / MUI2)
; Built from the VODKA setup layout with Indica branding and private-build wording.
; Build with scripts\build-indica-installer.ps1, or:
;   makensis /DVERSION=0.1.0 /DPAYLOAD=<staged-Indica-dir> /DICON=<Indica.ico> ^
;     /DOUTFILE=<Indica-Setup.exe> /DUNINSTALL_FILES=<uninstall-files.nsh> scripts\indica-setup.nsi
;
; Installs into %LOCALAPPDATA%\Indica (no admin / UAC required). The release ships
; indica-portable.txt, so launcher settings, saves, data and cache stay in that folder.

Unicode True

!include "MUI2.nsh"

!ifndef VERSION
  !error "VERSION must be defined (/DVERSION=0.1.0)"
!endif
!ifndef PAYLOAD
  !error "PAYLOAD must be defined (/DPAYLOAD=path)"
!endif
!ifndef ICON
  !error "ICON must be defined (/DICON=Indica.ico)"
!endif
!ifndef OUTFILE
  !error "OUTFILE must be defined (/DOUTFILE=Indica-Setup.exe)"
!endif
!ifndef UNINSTALL_FILES
  !error "UNINSTALL_FILES must be defined (/DUNINSTALL_FILES=uninstall-files.nsh)"
!endif

!define APP_NAME "Indica"
!define PUBLISHER "Poetic Insanity"
!define APP_KEY "Software\Indica"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${APP_NAME}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUnInstDetails show
BrandingText "${APP_NAME} v${VERSION} - Purple Haze Edition - Private Build"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install ${APP_NAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This wizard installs ${APP_NAME} - Purple Haze Edition and its launcher into your user folder (no administrator rights needed).$\r$\n$\r$\nThis is a private build for Poetic Insanity and authorized friends only. After installation, launch ${APP_NAME} from your Desktop or Start Menu shortcut to set up your game folder and start playing.$\r$\n$\r$\nYour saves and settings stay in the ${APP_NAME} folder."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Indica Launcher.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch ${APP_NAME}"
!define MUI_FINISHPAGE_NOAUTOCLOSE

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

Section "Install" SecInstall
  SetOutPath "$INSTDIR"

  ; Clean default release payload. Existing user data/cache/mods not in the payload are left alone.
  File /r "${PAYLOAD}\*.*"

  ; Save install dir for future installer runs (Indica's updater is disabled by design).
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"

  ; Write uninstaller and HKCU Add/Remove Programs metadata.
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  SectionGetSize ${SecInstall} $0

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Indica Launcher.exe,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  ; Start Menu keeps a plain launcher link; Desktop launches straight into the
  ; game with the Indica icon, matching the launcher's upgraded quick-play link.
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\Indica Launcher.exe" "" "$INSTDIR\Indica.ico" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\Indica Launcher.exe" "--play" "$INSTDIR\Indica.ico" 0 SW_SHOWNORMAL "" "Indica - Purple Haze - Poetic Insanity"
SectionEnd

Section "Uninstall"
  ; Remove shortcuts and Add/Remove Programs entry.
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  ; Remove only files and empty folders installed by Indica; user saves/settings/mods stay.
  !include "${UNINSTALL_FILES}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
