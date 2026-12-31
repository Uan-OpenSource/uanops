; The installer for Windows. tools/build-installer.sh gives it VERSION, FILES (a folder) and OUT.
; It installs for one person, so it never asks for administrator rights.
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

; Another name keeps a test beside a real installation.
!ifndef NAME
  !define NAME "UanOps"
!endif
; What an uninstall without questions answers when asked about the data. Only a test says IDYES.
!ifndef DATA
  !define DATA IDNO
!endif
!define TITLE "UanOps CE"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

!include MUI2.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include x64.nsh
!include WinVer.nsh
!include FileFunc.nsh

Name "${TITLE}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
BrandingText "${TITLE} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${TITLE}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Installs ${TITLE}"
VIAddVersionKey "CompanyName" "Uan Software"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 Uan Software. GNU AGPL version 3."

!define ICON "..\..\crates\uanops-app\assets\logo\uanops.ico"
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Install ${TITLE} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "UanOps starts and stops your Node.js projects, shows which packages are outdated or vulnerable, and updates them.$\r$\n$\r$\nThis installs it for you only. It needs no administrator rights, and it does not touch your projects.$\r$\n$\r$\nIf you have UanOps already, close it first. Your projects and settings stay.$\r$\n$\r$\nUanOps is free software under the GNU Affero General Public License, version 3. It comes without any warranty."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
Page custom needsPage
!define MUI_FINISHPAGE_TITLE "UanOps is installed"
!define MUI_FINISHPAGE_TEXT "You find it in the Start menu. Press F1 in UanOps for the manual."
!define MUI_FINISHPAGE_RUN "$INSTDIR\uanops.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open UanOps"
; The page has room for a second box, meant for a readme.
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Add a shortcut to the desktop"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION desktop
!define MUI_PAGE_CUSTOMFUNCTION_SHOW noWayBack
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes UanOps. Your projects stay as they are. Servers that are still running go on, so stop them in UanOps first."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "UanOps needs a 64-bit Windows." /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "UanOps needs Windows 10 or newer. It is tested on Windows 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; Windows does not let go of a program that runs. A silent installation stops instead of waiting for an answer.
; A virus scan can hold a new file for a moment too, so it only counts as open when it still is after 5 seconds.
!macro closed un
Function ${un}closed
  again:
  StrCpy $1 0
  look:
  ${If} ${FileExists} "$INSTDIR\uanops.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\uanops.exe" a
    ${If} ${Errors}
      IntOp $1 $1 + 1
      ${If} $1 < 20
        Sleep 250
        Goto look
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "UanOps is open. Close it, then choose Retry. Your servers keep running.$\r$\n$\r$\nIf it is not open, a coding assistant may be using it, or a scheduled scan is at work." /SD IDCANCEL IDRETRY again
      SetErrorLevel 3
      Quit
    ${EndIf}
    FileClose $0
  ${EndIf}
FunctionEnd
!macroend
!insertmacro closed ""
!insertmacro closed "un."

Section
  Call closed
  SetOutPath "$INSTDIR"
  ClearErrors
  File "${FILES}\uanops.exe"
  File "${FILES}\README.txt"
  File "${FILES}\INSTALL.txt"
  File "${FILES}\LICENSE.txt"
  File "${FILES}\THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "UanOps could not be written to $INSTDIR. Choose a folder of your own and try again." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\uanops.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${TITLE}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "Uan Software"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\uanops.exe"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/M=uanops.exe /S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  ; One large file and a few small steps leave the bar near its start. NSIS moves it once more after this step, so
  ; not the place but the end of the scale is changed: whatever it says then is all of it.
  FindWindow $0 "#32770" "" $HWNDPARENT
  GetDlgItem $0 $0 1004
  SendMessage $0 ${PBM_SETRANGE32} 0 1
  ; Here and not between two pages: there the window stood still with a Next that could be pressed.
  ${IfNot} ${Silent}
    Call look
  ${EndIf}
SectionEnd

; Going back from the last page would install it once more.
Function noWayBack
  GetDlgItem $0 $HWNDPARENT 3
  EnableWindow $0 0
FunctionEnd

Function desktop
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\uanops.exe"
FunctionEnd

; ---- What UanOps needs. The program that was just installed looks, so there is one list of places and rules.

Var NodeSays
Var GitSays
Var NodeGet
Var GitGet
Var Missing

!macro ask program label button
  nsExec::ExecToStack '"$INSTDIR\uanops.exe" check --has ${program}'
  Pop $0
  Pop $1
  ${If} $0 == 0
    ${If} ${label} != ""
      ${NSD_SetText} ${label} "Installed"
      EnableWindow ${button} 0
    ${EndIf}
  ${ElseIf} $0 == 1
    StrCpy $Missing 1
  ${EndIf}
!macroend

Function look
  StrCpy $Missing 0
  !insertmacro ask "node" $NodeSays $NodeGet
  !insertmacro ask "git" $GitSays $GitGet
FunctionEnd

Function getNode
  Pop $0
  ExecShell "open" "https://nodejs.org"
FunctionEnd
Function getGit
  Pop $0
  ExecShell "open" "https://git-scm.com"
FunctionEnd
Function lookAgain
  Pop $0
  Call look
FunctionEnd

Function needsPage
  ${If} $Missing == 0
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "What UanOps needs" "UanOps is installed. For projects in Windows it needs these programs too."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 28u "Are all your projects in WSL? Then you need nothing here: UanOps uses what is installed inside WSL. For projects in Windows, get what is missing now or later. UanOps also shows it under Settings."
  Pop $0
  ${NSD_CreateLabel} 0 37u 50u 10u "Node.js"
  Pop $0
  ${NSD_CreateLabel} 52u 37u 120u 10u "Not found in Windows"
  Pop $NodeSays
  ${NSD_CreateButton} 200u 34u 90u 14u "Get Node.js"
  Pop $NodeGet
  ${NSD_OnClick} $NodeGet getNode
  ${NSD_CreateLabel} 0 48u 190u 10u "Starts, scans and updates projects."
  Pop $0
  ${NSD_CreateLabel} 0 69u 50u 10u "Git"
  Pop $0
  ${NSD_CreateLabel} 52u 69u 120u 10u "Not found in Windows"
  Pop $GitSays
  ${NSD_CreateButton} 200u 66u 90u 14u "Get Git"
  Pop $GitGet
  ${NSD_OnClick} $GitGet getGit
  ${NSD_CreateLabel} 0 80u 190u 10u "Shows what changed, and lets you undo an update."
  Pop $0
  ${NSD_CreateButton} 0 108u 90u 14u "Check again"
  Pop $0
  ${NSD_OnClick} $0 lookAgain
  Call look
  nsDialogs::Show
FunctionEnd

; Windows can hold on to a program for a moment after it ended, for instance to look for viruses.
; When it cannot be deleted, all the rest stays, so that it can be uninstalled again from the list of apps.
Function un.program
  again:
  StrCpy $1 0
  ${Do}
    Delete "$INSTDIR\uanops.exe"
    ${IfNot} ${FileExists} "$INSTDIR\uanops.exe"
      Return
    ${EndIf}
    IntOp $1 $1 + 1
    ${If} $1 >= 40
      ${ExitDo}
    ${EndIf}
    Sleep 250
  ${Loop}
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "UanOps is not removed yet, because Windows does not let go of this file:$\r$\n$\r$\n$INSTDIR\uanops.exe$\r$\n$\r$\nAnother program may be using it. Choose Retry, or Cancel and uninstall it again later." /SD IDCANCEL IDRETRY again
  SetErrorLevel 4
  Quit
FunctionEnd

; Moves the data folder to the Recycle Bin. $0 is 0 when it did.
Function un.recycle
  ; The list of files ends with two zeros: the buffer is longer than any path and starts out empty.
  System::Call '*(&t${NSIS_MAX_STRLEN} "$APPDATA\${NAME}")p.r1'
  ; 3: delete. 0x4454: to the Recycle Bin, without its own questions and messages, but it asks when something would be deleted for good.
  System::Call '*(p $HWNDPARENT, i 3, p r1, p 0, &i2 0x4454, i 0, p 0, p 0)p.r2'
  System::Call 'shell32::SHFileOperationW(p r2)i.r0'
  System::Free $2
  System::Free $1
  ${If} $0 == 0
  ${AndIf} ${FileExists} "$APPDATA\${NAME}\*.*"
    StrCpy $0 1
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.closed
  ; Ends the hourly scans, if it is this copy that does them.
  nsExec::Exec '"$INSTDIR\uanops.exe" schedule leave'
  Pop $0
  ; By name: the folder may hold something of the person's own.
  Call un.program
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\INSTALL.txt"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${KEY}"
  ${If} ${FileExists} "$APPDATA\${NAME}\*.*"
    MessageBox MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION "Also remove your list of projects, your settings and the logs?$\r$\n$\r$\nEvery copy of UanOps on this computer uses them, also one you did not install, for instance in Downloads. Choose No if you go on using UanOps.$\r$\n$\r$\nWith Yes, this folder goes to the Recycle Bin: $APPDATA\${NAME}$\r$\nCopies of the list and settings stay in $APPDATA\${NAME}-backups. The projects themselves are not touched." /SD ${DATA} IDNO keep
    Call un.recycle
    ${If} $0 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "Your list and settings could not be moved to the Recycle Bin. Another copy of UanOps may be open.$\r$\n$\r$\nWhat is left is in $APPDATA\${NAME}." /SD IDOK
    ${EndIf}
    keep:
  ${EndIf}
SectionEnd
