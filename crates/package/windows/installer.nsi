; The installer of the app for Windows. `veyvox-package windows` builds it with NSIS.
;
; It has the identity of the installers that electron-builder made up to 1.19.0-beta-2, and
; takes the same arguments, so those installations update to this one by themselves:
;   /S             without windows
;   --updated      an update: asks nothing and leaves shortcuts as they are
;   --force-run    starts the app when it is done, also without windows
;   /currentuser   for this person
;   /allusers      for everybody, which needs an administrator
;   /D=folder      where to. The last one, and without quotes
;
; What belongs to a person (their registry, their pins) is changed by the process that this
; person started. Installing for everybody happens in a second one with the rights for it
; (`--elevated`), because that one can run as somebody else.
;
; With SANDBOX set to a folder, everything that this would change is changed there instead.
; That is for tests, see `src/windows.rs`.

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
ManifestDPIAware true
ManifestSupportedOS all
RequestExecutionLevel user

!include LogicLib.nsh
!include FileFunc.nsh
!include WinMessages.nsh
!include x64.nsh
!include nsDialogs.nsh
!include MUI2.nsh
!include Win\COM.nsh
!include Win\Propkey.nsh

!define NAME "Veyvox"
!define APP_ID "io.github.bernardokcosta.veyvox"
!define PROGRAM "Veyvox.exe"
!define ENGINE "veyvox-call.exe"
!define UNINSTALLER "Uninstall Veyvox.exe"
; The app up to 1.18.
!define OLD_NAME "Backspace Fork"
!define OLD_PROGRAM "Backspace Fork.exe"
!define OLD_UNINSTALLER "Uninstall Backspace Fork.exe"

; Windows knows the installed app by this value. electron-builder derived it from the id
; that the app had up to 1.18. Never change it: an update would be a second app.
!define GUID "c4818aeb-6375-597e-82db-de155b352418"
!define INSTALL_KEY "Software\${GUID}"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${GUID}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define CLASSES_KEY "Software\Classes"

; Everything outside of $INSTDIR that this touches.
!ifdef SANDBOX
  !define DESKTOP_LINKS "${SANDBOX}\links\$mode\desktop"
  !define MENU_LINKS "${SANDBOX}\links\$mode\menu"
  !define PINNED_LINKS "${SANDBOX}\links\pinned"
  !define PROGRAMS_OF_PERSON "${SANDBOX}\programs\user"
  !define PROGRAMS_OF_ALL "${SANDBOX}\programs\all"
  !define MUTEX "${GUID}-sandbox"
  !define CHROMIUM "${SANDBOX}\cache\Veyvox\cache\engine"
!else
  !define DESKTOP_LINKS "$DESKTOP"
  !define MENU_LINKS "$SMPROGRAMS"
  !define PINNED_LINKS "$QUICKLAUNCH\User Pinned\TaskBar"
  !define PROGRAMS_OF_PERSON "$LOCALAPPDATA\Programs"
  !define PROGRAMS_OF_ALL "$PROGRAMFILES64"
  !define MUTEX "${GUID}"
  !define CHROMIUM "$R0\Veyvox\cache\engine"
!endif

; New files wait here until the old ones are gone, so a full disk breaks nothing.
!define INCOMING "$INSTDIR\veyvox-incoming"
; How often something that is still held is removed again, and the milliseconds in between.
!define TRIES 10
!define TRY_AGAIN_AFTER 100

; How often to look whether the app has ended, a quarter of a second apart. An app that
; starts its own update still has to close its window.
!define PATIENCE 20

; What the process with more rights says to the one that waits for it.
!define DONE_AND_START 10
!define ERROR_CANCELLED 1223

Name "${NAME}"
OutFile "${OUT}"
BrandingText "${NAME} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
VIProductVersion "${VERSION_NUMBERS}"
VIAddVersionKey /LANG=0 "ProductName" "${NAME}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "${NAME}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" "AGPL-3.0-only"

Var mode            ; "user" or "all"
Var isModeGiven     ; by an argument
Var isFolderGiven
Var isUpdate        ; --updated
Var isForcedRun     ; --force-run
Var isElevated      ; --elevated: the one with more rights
Var keepsLinks      ; --keep-shortcuts, as uninstallers are told by installers before this
Var oldFolder       ; what this replaces, or empty
Var oldProgram      ; its program
Var radioForAll
Var isBroken        ; a file did not get to its place

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_CUSTOMFUNCTION_ABORT nothingHappened

Page custom choosePerson choosePersonLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE skipIfUpdate
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_CUSTOMFUNCTION_PRE nameFolder
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE skipIfUpdate
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION startApp
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!include languages.nsh
; What the package has in it, written by `src/windows.rs`.
!include "${FILES}"

; ---------------------------------------------------------------- for both programs

!macro readArgument NAME VARIABLE
  ClearErrors
  ${GetOptions} $R0 "${NAME}" $R1
  ${IfNot} ${Errors}
    StrCpy ${VARIABLE} "1"
  ${EndIf}
!macroend

!macro useSandbox
  !ifdef SANDBOX
    ; From here on this process has a registry of its own, in a file.
    CreateDirectory "${SANDBOX}"
    System::Call 'advapi32::RegLoadAppKeyW(w "${SANDBOX}\registry.dat", *p .r0, i 0xF003F, i 0, i 0) i .r1'
    ${If} $1 <> 0
      SetErrorLevel 90
      Quit
    ${EndIf}
    System::Call 'advapi32::RegCreateKeyW(p r0, w "HKCU", *p .r2)'
    System::Call 'advapi32::RegCreateKeyW(p r0, w "HKLM", *p .r3)'
    System::Call 'advapi32::RegOverridePredefKey(p 0x80000001, p r2) i .r1'
    System::Call 'advapi32::RegOverridePredefKey(p 0x80000002, p r3) i .r4'
    IntOp $1 $1 | $4
    ${If} $1 <> 0
      SetErrorLevel 90
      Quit
    ${EndIf}
    ; What every computer has must be out of reach now. If not, stop before the first change.
    ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders" "Desktop"
    ReadRegStr $2 HKLM "Software\Microsoft\Windows NT\CurrentVersion" "ProductName"
    ${If} "$1$2" != ""
      SetErrorLevel 90
      Quit
    ${EndIf}
    ClearErrors
  !endif
!macroend

!macro common UN
  ; Sets $R0 to 1 if this may change what is there for everybody.
  Function ${UN}mayChangeAll
    !ifdef SANDBOX
      StrCpy $R0 1
    !else
      System::Call 'shell32::IsUserAnAdmin() i .R0'
    !endif
  FunctionEnd

  ; Runs this program again with the rights of an administrator and the arguments in $R9.
  ; $R0 becomes its result, or an error of Windows if nobody allowed it.
  Function ${UN}runElevated
    HideWindow
    System::Call '*(i 60, i 0x40, p $HWNDPARENT, w "runas", w "$EXEPATH", w R9, w "$TEMP", i 1, p 0, p 0, p 0, p 0, i 0, p 0, p 0) p .R1'
    System::Call 'shell32::ShellExecuteExW(p R1) i .R2 ?e'
    Pop $R0
    ${If} $R2 <> 0
      System::Call '*$R1(i, i, p, p, p, p, p, i, p, p, p, p, i, p, p .R3)'
      System::Call 'kernel32::WaitForSingleObject(p R3, i -1)'
      System::Call 'kernel32::GetExitCodeProcess(p R3, *i .R0)'
      System::Call 'kernel32::CloseHandle(p R3)'
    ${ElseIf} $R0 = 0
      StrCpy $R0 ${ERROR_CANCELLED}
    ${EndIf}
    System::Free $R1
  FunctionEnd

  ; Counts the programs of the app that run from the folder $R8 into $R0, and ends them if
  ; $R9 is 1. Others with the same name are not ours to end.
  Function ${UN}countRunning
    StrCpy $R0 0
    ${If} $R8 == ""
      Return
    ${EndIf}
    StrLen $R1 "$R8\"
    System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .R2'
    System::Call '*(i 556, i, i, p, i, i, i, i, i, &w260) p .R3'
    System::Call 'kernel32::Process32FirstW(p R2, p R3) i .R4'
    ${While} $R4 <> 0
      System::Call '*$R3(i, i, i .R5, p, i, i, i, i, i, &w260 .R6)'
      ${If} $R6 == "${PROGRAM}"
      ${OrIf} $R6 == "${ENGINE}"
      ${OrIf} $R6 == "${OLD_PROGRAM}"
        ; To end it, wait for it and see where it is. Without the first two it still counts.
        System::Call 'kernel32::OpenProcess(i 0x101001, i 0, i R5) p .R6'
        ${If} $R6 P= 0
          System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i R5) p .R6'
        ${EndIf}
        ${If} $R6 P<> 0
          System::Call 'kernel32::QueryFullProcessImageNameW(p R6, i 0, w .R7, *i ${NSIS_MAX_STRLEN}) i .R5'
          StrCpy $R7 $R7 $R1
          ${If} $R5 <> 0
          ${AndIf} $R7 == "$R8\"
            IntOp $R0 $R0 + 1
            ${If} $R9 = 1
              System::Call 'kernel32::TerminateProcess(p R6, i 1)'
              System::Call 'kernel32::WaitForSingleObject(p R6, i 3000)'
            ${EndIf}
          ${EndIf}
          System::Call 'kernel32::CloseHandle(p R6)'
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::Process32NextW(p R2, p R3) i .R4'
    ${EndWhile}
    System::Free $R3
    System::Call 'kernel32::CloseHandle(p R2)'
  FunctionEnd

  ; Ends the app if it runs from the folder $R8. Asks first, unless this is an update.
  Function ${UN}closeApp
    StrCpy $R9 0
    Call ${UN}countRunning
    ${If} $R0 = 0
      Return
    ${EndIf}

    ${If} $isUpdate = 1
      ; It is on its way out: it started this.
      StrCpy $9 0
      ${While} $9 < ${PATIENCE}
        Sleep 250
        Call ${UN}countRunning
        ${If} $R0 = 0
          Return
        ${EndIf}
        IntOp $9 $9 + 1
      ${EndWhile}
    ${Else}
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(isRunning)" /SD IDOK IDOK +3
      SetErrorLevel 1
      Quit
    ${EndIf}

    ${Do}
      StrCpy $R9 1
      Call ${UN}countRunning
      StrCpy $R9 0
      Call ${UN}countRunning
      ${If} $R0 = 0
        Return
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(cannotBeClosed)" /SD IDCANCEL IDRETRY +3
      SetErrorLevel 1
      Quit
    ${Loop}
  FunctionEnd

  ; Removes the file $R8. A scanner for viruses may hold one for a moment. One that something
  ; still holds after that gets out of the way, and goes when the computer starts again.
  Function ${UN}removeFile
    ${IfNot} ${FileExists} "$R8"
      Return
    ${EndIf}
    SetFileAttributes "$R8" NORMAL
    Push $0
    ${For} $0 1 ${TRIES}
      Delete "$R8"
      ${IfNot} ${FileExists} "$R8"
        ${Break}
      ${EndIf}
      Sleep ${TRY_AGAIN_AFTER}
    ${Next}
    Pop $0
    ${If} ${FileExists} "$R8"
      Delete "$R8.old"
      Rename "$R8" "$R8.old"
      !ifndef SANDBOX
        Delete /REBOOTOK "$R8.old"
      !endif
    ${EndIf}
    ClearErrors
  FunctionEnd

  ; Removes the folder $R8 if nothing is left in it. A file that was just removed can still be
  ; there for a moment.
  Function ${UN}removeFolder
    Push $0
    ${For} $0 1 ${TRIES}
      RMDir "$R8"
      ${IfNot} ${FileExists} "$R8\*.*"
        ${Break}
      ${EndIf}
      Sleep ${TRY_AGAIN_AFTER}
    ${Next}
    Pop $0
    ClearErrors
  FunctionEnd

  ; Puts what the app has registered for this person right, after the program $oldProgram
  ; became $R8, or nothing if that is empty. Commands for other programs stay.
  Function ${UN}moveCommands
    ${If} $oldProgram == ""
      Return
    ${EndIf}
    !insertmacro moveCommand "${RUN_KEY}" "${NAME}"
    !insertmacro moveCommand "${RUN_KEY}" "${OLD_NAME}"
    !insertmacro moveCommand "${CLASSES_KEY}\veyvox\shell\open\command" ""
    !insertmacro moveCommand "${CLASSES_KEY}\backspace\shell\open\command" ""
  FunctionEnd

  Function ${UN}tellDesktop
    !ifndef SANDBOX
      System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
    !endif
  FunctionEnd
!macroend

; Changes the program at the start of a command and keeps what follows it.
!macro moveCommand KEY VALUE
  ReadRegStr $R0 HKCU "${KEY}" "${VALUE}"
  StrLen $R1 '"$oldProgram"'
  StrCpy $R2 $R0 $R1
  ${If} $R2 == '"$oldProgram"'
    ${If} $R8 == ""
      DeleteRegValue HKCU "${KEY}" "${VALUE}"
    ${Else}
      StrCpy $R2 $R0 "" $R1
      WriteRegStr HKCU "${KEY}" "${VALUE}" '"$R8"$R2'
    ${EndIf}
  ${EndIf}
!macroend

!insertmacro common ""
!insertmacro common "un."

!macro remove FILE
  StrCpy $R8 "${FILE}"
  !ifdef __UNINSTALL__
    Call un.removeFile
  !else
    Call removeFile
  !endif
!macroend

; ---------------------------------------------------------------- the installer

Function .onInit
  SetRegView 64
  !insertmacro useSandbox

  !if ${ARCH} == "arm64"
    ${IfNot} ${IsNativeARM64}
  !else
    ${IfNot} ${RunningX64}
  !endif
    MessageBox MB_OK|MB_ICONSTOP "$(otherProcessor)" /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}

  StrCpy $isUpdate 0
  StrCpy $isForcedRun 0
  StrCpy $isElevated 0
  StrCpy $isModeGiven 0
  StrCpy $isFolderGiven 0
  ${GetParameters} $R0
  !insertmacro readArgument "--updated" $isUpdate
  !insertmacro readArgument "--force-run" $isForcedRun
  !insertmacro readArgument "--elevated" $isElevated
  ${If} $INSTDIR != ""
    StrCpy $isFolderGiven 1
  ${EndIf}

  ; Only one at a time. The one with more rights belongs to the one that waits for it.
  ${If} $isElevated = 0
    System::Call 'kernel32::CreateMutexW(p 0, i 0, w "${MUTEX}") p .r0 ?e'
    Pop $R1
    ${If} $R1 = 183
      SetErrorLevel 1
      Quit
    ${EndIf}
  ${EndIf}

  ; For whom: as it is installed, unless somebody says otherwise.
  StrCpy $mode "user"
  ReadRegStr $R1 HKCU "${INSTALL_KEY}" "InstallLocation"
  ReadRegStr $R2 HKLM "${INSTALL_KEY}" "InstallLocation"
  ${If} $R1 == ""
  ${AndIf} $R2 != ""
    StrCpy $mode "all"
  ${EndIf}
  StrCpy $R2 0
  !insertmacro readArgument "/allusers" $R2
  ${If} $R2 = 1
    StrCpy $mode "all"
    StrCpy $isModeGiven 1
  ${EndIf}
  StrCpy $R2 0
  !insertmacro readArgument "/currentuser" $R2
  ${If} $R2 = 1
    StrCpy $mode "user"
    StrCpy $isModeGiven 1
  ${EndIf}
  Call useMode

  ; With pages, the one about people does this.
  ${If} ${Silent}
  ${OrIf} $isUpdate = 1
  ${OrIf} $isModeGiven = 1
    Call elevateIfNeeded
    ${If} $R0 <> 0
      SetErrorLevel $R0
      ; The app closed itself for this update. Nobody should have to look for it.
      ${If} $isForcedRun = 1
        Call startApp
      ${EndIf}
      Quit
    ${EndIf}
  ${EndIf}
FunctionEnd

; Decides everything that depends on $mode.
Function useMode
  ${If} $mode == "all"
    SetShellVarContext all
    ReadRegStr $oldFolder HKLM "${INSTALL_KEY}" "InstallLocation"
  ${Else}
    SetShellVarContext current
    ReadRegStr $oldFolder HKCU "${INSTALL_KEY}" "InstallLocation"
  ${EndIf}

  ${If} $isFolderGiven = 0
    ${If} $oldFolder != ""
      StrCpy $INSTDIR $oldFolder
    ${ElseIf} $mode == "all"
      StrCpy $INSTDIR "${PROGRAMS_OF_ALL}\${NAME}"
    ${Else}
      StrCpy $INSTDIR "${PROGRAMS_OF_PERSON}\${NAME}"
    ${EndIf}
  ${EndIf}
  Call renameFolder
FunctionEnd

; "...\Backspace Fork" becomes "...\Veyvox". Any other folder was chosen by somebody and
; stays, and so does one whose new name is taken by something else.
Function renameFolder
  StrLen $R0 "\${OLD_NAME}"
  StrCpy $R1 "$INSTDIR" "" -$R0
  ${If} $R1 == "\${OLD_NAME}"
    StrCpy $R1 "$INSTDIR" -$R0
    ${IfNot} ${FileExists} "$R1\${NAME}\*.*"
    ${OrIf} ${FileExists} "$R1\${NAME}\${PROGRAM}"
      StrCpy $INSTDIR "$R1\${NAME}"
    ${EndIf}
  ${EndIf}
FunctionEnd

; Does the whole work in a process with more rights, if it needs those, and ends this one
; then. Comes back with 0 in $R0 if this process can do it, or with an error.
Function elevateIfNeeded
  StrCpy $R0 0
  ${If} $mode != "all"
    Return
  ${EndIf}
  Call mayChangeAll
  ${If} $R0 <> 0
    StrCpy $R0 0
    Return
  ${EndIf}
  ${If} $isElevated = 1
    ; It did not get them. Asking again would never end.
    StrCpy $R0 5
    Return
  ${EndIf}

  StrCpy $R9 "/allusers --elevated"
  ${If} ${Silent}
    StrCpy $R9 "$R9 /S"
  ${EndIf}
  ${If} $isUpdate = 1
    StrCpy $R9 "$R9 --updated"
  ${EndIf}
  ${If} $isFolderGiven = 1
    StrCpy $R9 "$R9 /D=$INSTDIR"
  ${EndIf}
  ReadRegStr $oldFolder HKLM "${INSTALL_KEY}" "InstallLocation"
  Call findOldProgram
  Call runElevated

  ${If} $R0 <> 0
  ${AndIf} $R0 <> ${DONE_AND_START}
    Return
  ${EndIf}
  StrCpy $8 $R0
  ReadRegStr $INSTDIR HKLM "${INSTALL_KEY}" "InstallLocation"
  Call changeForPerson
  Call removeOwnOfPerson
  ${If} $8 = ${DONE_AND_START}
  ${OrIf} $isForcedRun = 1
    Call startApp
  ${EndIf}
  SetErrorLevel 0
  Quit
FunctionEnd

; The program in $oldFolder.
Function findOldProgram
  StrCpy $oldProgram ""
  ${If} ${FileExists} "$oldFolder\${OLD_PROGRAM}"
    StrCpy $oldProgram "$oldFolder\${OLD_PROGRAM}"
  ${ElseIf} ${FileExists} "$oldFolder\${PROGRAM}"
    StrCpy $oldProgram "$oldFolder\${PROGRAM}"
  ${EndIf}
FunctionEnd

Function skipIfUpdate
  ${If} $isUpdate = 1
    Abort
  ${EndIf}
FunctionEnd

Function nothingHappened
  SetErrorLevel 1
FunctionEnd

Function choosePerson
  ${If} $isModeGiven = 1
  ${OrIf} $isUpdate = 1
    Abort
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "$(chooseOptions)" "$(whoIsItFor)"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateRadioButton} 0 20u 100% 12u "$(onlyForMe)"
  Pop $1
  ${NSD_CreateRadioButton} 0 40u 100% 12u "$(forEverybody)"
  Pop $radioForAll
  ${If} $mode == "all"
    ${NSD_Check} $radioForAll
    ${NSD_SetFocus} $radioForAll
  ${Else}
    ${NSD_Check} $1
    ${NSD_SetFocus} $1
  ${EndIf}
  nsDialogs::Show
FunctionEnd

Function choosePersonLeave
  ${NSD_GetState} $radioForAll $R0
  ${If} $R0 = ${BST_CHECKED}
    StrCpy $mode "all"
  ${Else}
    StrCpy $mode "user"
  ${EndIf}
  Call useMode
  Call elevateIfNeeded
  ${If} $R0 <> 0
    ; Somebody said no to Windows. They can choose again.
    ShowWindow $HWNDPARENT ${SW_SHOW}
    BringToFront
    Abort
  ${EndIf}
FunctionEnd

; A folder of its own, whatever somebody chose. $INSTDIR is not final before this page.
Function nameFolder
  ${GetFileName} "$INSTDIR" $R0
  ${If} $R0 != "${NAME}"
  ${AndIf} $INSTDIR != $oldFolder
  ${AndIf} $isUpdate = 0
    StrCpy $INSTDIR "$INSTDIR\${NAME}"
  ${EndIf}
FunctionEnd

; Starts the app as the person who sits here.
Function startApp
  !ifdef SANDBOX
    FileOpen $R0 "${SANDBOX}\started.txt" w
    FileWrite $R0 "$INSTDIR\${PROGRAM}"
    FileClose $R0
  !else
    ${If} $isElevated = 1
      ; The process that waits for this one does it.
      SetErrorLevel ${DONE_AND_START}
      Return
    ${EndIf}
    ${IfNot} ${FileExists} "$INSTDIR\${PROGRAM}"
      Return
    ${EndIf}
    Call mayChangeAll
    ${If} $R0 <> 0
      ; Somebody started this as an administrator. The desktop runs as the person.
      Exec '"$WINDIR\explorer.exe" "$INSTDIR\${PROGRAM}"'
    ${Else}
      SetOutPath "$INSTDIR"
      Exec '"$INSTDIR\${PROGRAM}"'
    ${EndIf}
  !endif
FunctionEnd

; What belongs to the person: pins in the taskbar, the start with Windows, and links.
Function changeForPerson
  ${If} $oldProgram == ""
  ${OrIf} $oldProgram == "$INSTDIR\${PROGRAM}"
    Return
  ${EndIf}
  StrCpy $R8 "$INSTDIR\${PROGRAM}"
  Call moveCommands
  SetShellVarContext current
  StrCpy $R9 "${PINNED_LINKS}\${NAME}.lnk"
  Call renewLink
  StrCpy $R9 "${PINNED_LINKS}\${OLD_NAME}.lnk"
  Call renewLink
  ${If} $mode == "all"
    SetShellVarContext all
  ${EndIf}
  Call tellDesktop
FunctionEnd

; Whoever installs it for everybody does not need the one they had for themselves.
Function removeOwnOfPerson
  ReadRegStr $R1 HKCU "${INSTALL_KEY}" "InstallLocation"
  ${If} $R1 == ""
  ${OrIf} $R1 == $INSTDIR
    Return
  ${EndIf}
  StrCpy $R2 "$R1\${UNINSTALLER}"
  ${IfNot} ${FileExists} "$R2"
    StrCpy $R2 "$R1\${OLD_UNINSTALLER}"
  ${EndIf}
  ${If} ${FileExists} "$R2"
    ; With the folder it waits, but cannot remove itself.
    ExecWait '"$R2" /S /currentuser _?=$R1'
    !insertmacro remove "$R2"
    StrCpy $R8 $R1
    Call removeFolder
  ${EndIf}
FunctionEnd

; Points the shortcut $R9 to the app if it is there. It keeps its place on the desktop.
Function renewLink
  ${If} ${FileExists} "$R9"
    Call writeLink
  ${EndIf}
FunctionEnd

; Writes the shortcut $R9. Windows puts windows and notices together with it by the id.
Function writeLink
  ; Where the app starts in.
  SetOutPath "$INSTDIR"
  CreateShortCut "$R9" "$INSTDIR\${PROGRAM}" "" "$INSTDIR\${PROGRAM}" 0
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}", .r1)'
    ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}", .r2)'
    ${If} $1 P<> 0
    ${AndIf} $2 P<> 0
      ${IPersistFile::Load} $1 '("$R9", ${STGM_READWRITE})'
      System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID}) p .r3'
      System::Call '*(&w64 "${APP_ID}") p .r4'
      System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR}, , p r4) p .r5'
      ${IPropertyStore::SetValue} $2 '($3, $5)'
      ${IPropertyStore::Commit} $2 ""
      ${IPersistFile::Save} $1 '("$R9", 1)'
      System::Free $3
      System::Free $4
      System::Free $5
    ${EndIf}
    !insertmacro ComHlpr_SafeRelease $2
    !insertmacro ComHlpr_SafeRelease $1
    ${IUnknown::Release} $0 ""
  ${EndIf}
FunctionEnd

; The shortcut in the folder $R7: a new one unless this is an update, where one that
; somebody removed stays away. $R6 is the name that it had.
Function installLink
  StrCpy $R9 "$R7\${NAME}.lnk"
  ${If} $R6 != "${NAME}"
  ${AndIf} ${FileExists} "$R7\$R6.lnk"
    Rename "$R7\$R6.lnk" "$R9"
    Delete "$R7\$R6.lnk"
  ${EndIf}
  ${If} $isUpdate = 1
    Call renewLink
  ${Else}
    !ifdef SANDBOX
      CreateDirectory "$R7"
    !endif
    Call writeLink
  ${EndIf}
FunctionEnd

; Removes the app that electron-builder installed from the folder $R7. The list is that of
; its installers: whatever else is in the folder belongs to somebody.
Function removeElectron
  ${If} ${FileExists} "$R7\resources\app.asar"
    RMDir /r "$R7\resources"
    RMDir /r "$R7\locales"
    !insertmacro remove "$R7\LICENSE.electron.txt"
    !insertmacro remove "$R7\LICENSES.chromium.html"
    !insertmacro remove "$R7\chrome_100_percent.pak"
    !insertmacro remove "$R7\chrome_200_percent.pak"
    !insertmacro remove "$R7\d3dcompiler_47.dll"
    !insertmacro remove "$R7\dxcompiler.dll"
    !insertmacro remove "$R7\dxil.dll"
    !insertmacro remove "$R7\electron_wer.dll"
    !insertmacro remove "$R7\ffmpeg.dll"
    !insertmacro remove "$R7\icudtl.dat"
    !insertmacro remove "$R7\libEGL.dll"
    !insertmacro remove "$R7\libGLESv2.dll"
    !insertmacro remove "$R7\resources.pak"
    !insertmacro remove "$R7\snapshot_blob.bin"
    !insertmacro remove "$R7\uninstallerIcon.ico"
    !insertmacro remove "$R7\v8_context_snapshot.bin"
    !insertmacro remove "$R7\vk_swiftshader.dll"
    !insertmacro remove "$R7\vk_swiftshader_icd.json"
    !insertmacro remove "$R7\vulkan-1.dll"
  ${EndIf}
  !insertmacro remove "$R7\${OLD_PROGRAM}"
  !insertmacro remove "$R7\${OLD_UNINSTALLER}"
FunctionEnd

; Moves the file $R8 from ${INCOMING} to its place. Something that looks at every new file,
; as scanners do, can hold it for a moment.
Function placeFile
  StrCpy $R1 0
  ${Do}
    ClearErrors
    Rename "${INCOMING}\$R8" "$INSTDIR\$R8"
    ${IfNot} ${Errors}
      Return
    ${EndIf}
    Sleep 250
    IntOp $R1 $R1 + 1
  ${LoopUntil} $R1 = ${PATIENCE}
  StrCpy $isBroken 1
FunctionEnd

Section
  SetAutoClose true
  Call findOldProgram

  ; First beside the old files: the disk can be full, or the folder not ours.
  ClearErrors
  RMDir /r "${INCOMING}"
  ClearErrors
  SetOutPath "${INCOMING}"
  !insertmacro extractFiles
  ${If} ${Errors}
    SetOutPath "$TEMP"
    RMDir /r "${INCOMING}"
    SetErrorLevel 1
    ; The old app still is as it was.
    ${If} $isForcedRun = 1
    ${AndIf} $oldProgram != ""
      Call startApp
    ${EndIf}
    Abort
  ${EndIf}
  SetOutPath "$TEMP"

  StrCpy $R8 $oldFolder
  Call closeApp
  ${If} $oldFolder != $INSTDIR
    StrCpy $R8 $INSTDIR
    Call closeApp
  ${EndIf}

  ${If} $oldFolder != ""
    StrCpy $R7 $oldFolder
    Call removeElectron
    ${If} $oldFolder != $INSTDIR
      !insertmacro removeFiles "$oldFolder"
      !insertmacro remove "$oldFolder\${UNINSTALLER}"
      StrCpy $R8 $oldFolder
      Call removeFolder
    ${EndIf}
  ${EndIf}
  !insertmacro removeFiles "$INSTDIR"
  !insertmacro remove "$INSTDIR\${UNINSTALLER}"
  StrCpy $isBroken 0
  !insertmacro placeFiles
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"
  SetOutPath "$TEMP"
  RMDir /r "${INCOMING}"

  ReadRegStr $R6 SHCTX "${INSTALL_KEY}" "ShortcutName"
  ${If} $R6 == ""
    StrCpy $R6 "${OLD_NAME}"
  ${EndIf}
  StrCpy $R7 "${MENU_LINKS}"
  Call installLink
  StrCpy $R7 "${DESKTOP_LINKS}"
  Call installLink

  WriteRegStr SHCTX "${INSTALL_KEY}" "InstallLocation" "$INSTDIR"
  ; Installers before this one ask for these two.
  WriteRegStr SHCTX "${INSTALL_KEY}" "KeepShortcuts" "true"
  WriteRegStr SHCTX "${INSTALL_KEY}" "ShortcutName" "${NAME}"
  ${If} $mode == "all"
    StrCpy $R1 "/allusers"
  ${Else}
    StrCpy $R1 "/currentuser"
  ${EndIf}
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayName" "${NAME} ${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${PROGRAM},0"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "URLInfoAbout" "${HOMEPAGE}"
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}" $R1'
  WriteRegStr SHCTX "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" $R1 /S'
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD SHCTX "${UNINSTALL_KEY}" "EstimatedSize" ${KILOBYTES}

  ${If} $isElevated = 0
    Call changeForPerson
    ${If} $mode == "all"
      Call removeOwnOfPerson
    ${EndIf}
  ${EndIf}
  Call tellDesktop

  ${If} $isBroken = 1
    ; It is registered all the same: installing it again puts it right.
    SetErrorLevel 1
    Abort
  ${EndIf}

  ; With windows, the last page offers it, but an update has no last page.
  ${If} $isForcedRun = 1
    Call startApp
  ${ElseIf} $isUpdate = 1
  ${AndIfNot} ${Silent}
    Call startApp
  ${EndIf}
SectionEnd

; ---------------------------------------------------------------- the uninstaller

Function un.onInit
  SetRegView 64
  !insertmacro useSandbox

  StrCpy $isUpdate 0
  StrCpy $isElevated 0
  StrCpy $keepsLinks 0
  ${GetParameters} $R0
  !insertmacro readArgument "--updated" $isUpdate
  !insertmacro readArgument "--elevated" $isElevated
  !insertmacro readArgument "--keep-shortcuts" $keepsLinks

  ; It belongs to the installation that it is a part of, whatever it is told.
  StrCpy $mode "user"
  ReadRegStr $R1 HKLM "${INSTALL_KEY}" "InstallLocation"
  ${If} $R1 == $INSTDIR
    StrCpy $mode "all"
    SetShellVarContext all
  ${EndIf}
  StrCpy $oldProgram "$INSTDIR\${PROGRAM}"
FunctionEnd

Section "Uninstall"
  SetAutoClose true
  Call un.mayChangeAll
  ${If} $mode == "all"
  ${AndIf} $R0 = 0
  ${AndIf} $isElevated = 0
    ; A question first: the other process shows nothing.
    StrCpy $R8 $INSTDIR
    Call un.closeApp
    StrCpy $R9 "/allusers --elevated /S"
    ${If} $keepsLinks = 1
      StrCpy $R9 "$R9 --keep-shortcuts"
    ${EndIf}
    ${If} $isUpdate = 1
      StrCpy $R9 "$R9 --updated"
    ${EndIf}
    StrCpy $R9 "$R9 _?=$INSTDIR"
    Call un.runElevated
    ${If} $R0 <> 0
      SetErrorLevel $R0
      Abort
    ${EndIf}
  ${Else}
    StrCpy $R8 $INSTDIR
    Call un.closeApp
    SetOutPath "$TEMP"
    !insertmacro removeFiles "$INSTDIR"
    ; Usually this is a copy that Windows made. If not, whoever runs it removes it.
    Delete "$INSTDIR\${UNINSTALLER}"
    StrCpy $R8 $INSTDIR
    Call un.removeFolder
    ${If} $keepsLinks = 0
      Delete "${DESKTOP_LINKS}\${NAME}.lnk"
      Delete "${MENU_LINKS}\${NAME}.lnk"
    ${EndIf}
    DeleteRegKey SHCTX "${UNINSTALL_KEY}"
    DeleteRegKey SHCTX "${INSTALL_KEY}"
  ${EndIf}

  ; An installer that runs this puts another version in its place.
  ${If} $isElevated = 0
  ${AndIf} $isUpdate = 0
    ReadRegStr $R0 HKCU "${RUN_KEY}" "${NAME}"
    StrCpy $R8 ""
    Call un.moveCommands
    ReadRegStr $R1 HKCU "${RUN_KEY}" "${NAME}"
    ${If} $R0 != $R1
      DeleteRegValue HKCU "${APPROVED_KEY}" "${NAME}"
    ${EndIf}
    ; Without a program the rest of a link means nothing. One for another program stays.
    ReadRegStr $R0 HKCU "${CLASSES_KEY}\veyvox\shell\open\command" ""
    ${If} $R0 == ""
      DeleteRegKey HKCU "${CLASSES_KEY}\veyvox"
    ${EndIf}
    ReadRegStr $R0 HKCU "${CLASSES_KEY}\backspace\shell\open\command" ""
    ${If} $R0 == ""
      DeleteRegKey HKCU "${CLASSES_KEY}\backspace"
    ${EndIf}
    DeleteRegKey HKCU "${CLASSES_KEY}\AppUserModelId\${APP_ID}"
    ; What the app loaded for games. It is large, and whoever installs the app again gets it
    ; again. Everything else of the person stays.
    ReadEnvStr $R0 LOCALAPPDATA
    ${If} $R0 != ""
      RMDir /r "${CHROMIUM}"
    ${EndIf}
  ${EndIf}
  Call un.tellDesktop
SectionEnd
