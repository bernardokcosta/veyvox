; Carries an installation from up to 1.18 over to the names used since 1.19.
; electron-builder includes this file by its name (build/installer.nsh).
;
; Up to 1.18 the program was "Backspace Fork.exe" in a folder "Backspace Fork".
; electron-builder decides by the NEW program name whether to keep shortcuts, and
; keeps shortcuts, pins and login entries as they are, so without this file they
; would be deleted or would point to a program that is gone.

!include LogicLib.nsh

!ifndef BUILD_UNINSTALLER
  !define OLD_APP_NAME "Backspace Fork"
  !define OLD_APP_EXE "Backspace Fork.exe"
  !define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
  !define PINNED_LINKS "$QUICKLAUNCH\User Pinned\TaskBar"

  ; Where the old program is, or empty when there is none.
  Var oldAppDir

  ; electron-builder leaves shortcuts alone during an update when the program it
  ; is about to install is already there. The real one overwrites this empty file.
  !macro markAsInstalled DIR
    ${if} ${isUpdated}
    ${andIfNot} ${FileExists} "${DIR}\${APP_EXECUTABLE_FILENAME}"
      CreateDirectory "${DIR}"
      FileOpen $R2 "${DIR}\${APP_EXECUTABLE_FILENAME}" w
      FileClose $R2
    ${endIf}
  !macroend

  ; Plugins cannot be used yet where this file is included, so the function waits
  ; for the place electron-builder has for custom declarations.
  !macro customHeader
    ; "...\Backspace Fork" becomes "...\Veyvox". Any other folder was chosen by
    ; somebody and stays.
    Function useNewInstallDir
      Push $R0
      Push $R1
      Push $R2

      ${if} ${FileExists} "$INSTDIR\${OLD_APP_EXE}"
        StrCpy $oldAppDir "$INSTDIR"
        !insertmacro markAsInstalled "$INSTDIR"

        StrLen $R0 "\${OLD_APP_NAME}"
        StrCpy $R1 "$INSTDIR" "" -$R0
        ${if} ${Silent}
        ${andIf} $installMode == "all"
          ; This update reads the old folder once more later on, so it stays there.
          StrCpy $R1 ""
        ${endIf}

        ${if} $R1 == "\${OLD_APP_NAME}"
          StrCpy $R1 "$INSTDIR" -$R0
          StrCpy $R1 "$R1\${PRODUCT_NAME}"

          ; Never take over a folder with something else in it: uninstalling
          ; removes the whole folder.
          ${ifNot} ${FileExists} "$R1\*.*"
          ${orIf} ${FileExists} "$R1\${APP_EXECUTABLE_FILENAME}"
            StrCpy $INSTDIR "$R1"
            !insertmacro markAsInstalled "$INSTDIR"
          ${endIf}
        ${endIf}
      ${endIf}

      ClearErrors
      Pop $R2
      Pop $R1
      Pop $R0
    FunctionEnd
  !macroend

  !macro customInit
    Call useNewInstallDir
  !macroend

  ; Choosing who to install for reads the old folder again, and electron-builder
  ; then adds "\Veyvox" to a folder without that name in it.
  !macro customPageAfterChangeDir
    !undef MUI_PAGE_CUSTOMFUNCTION_PRE
    !define MUI_PAGE_CUSTOMFUNCTION_PRE beforeInstallFiles

    Function beforeInstallFiles
      Call useNewInstallDir
      ${ifNot} ${isUpdated}
        Call instFilesPre
      ${endIf}
    FunctionEnd
  !macroend

  ; Rewritten in place, so a shortcut keeps its position and a pin stays pinned.
  !macro retargetLink LINK
    ${if} ${FileExists} "${LINK}"
      CreateShortCut "${LINK}" "$appExe" "" "$appExe" 0 "" "" "${APP_DESCRIPTION}"
      WinShell::SetLnkAUMI "${LINK}" "${APP_ID}"
    ${endIf}
  !macroend

  ; Replaces the old program in a command and keeps what follows it. A command
  ; for anything else stays as it is.
  !macro retargetCommand KEY NAME
    ReadRegStr $R0 HKCU "${KEY}" "${NAME}"
    StrLen $R1 '"$oldAppDir\${OLD_APP_EXE}"'
    StrCpy $R2 $R0 $R1
    ${if} $R2 == '"$oldAppDir\${OLD_APP_EXE}"'
      StrCpy $R2 $R0 "" $R1
      WriteRegStr HKCU "${KEY}" "${NAME}" '"$appExe"$R2'
    ${endIf}
  !macroend

  !macro customInstall
    ${if} $oldAppDir != ""
      !insertmacro retargetLink "$newStartMenuLink"
      !insertmacro retargetLink "$newDesktopLink"

      ; Pins belong to a person, also when the app is installed for everybody.
      SetShellVarContext current
      !insertmacro retargetLink "${PINNED_LINKS}\${PRODUCT_NAME}.lnk"
      !insertmacro retargetLink "${PINNED_LINKS}\${OLD_APP_NAME}.lnk"
      ${if} $installMode == "all"
        SetShellVarContext all
      ${endIf}

      ; An update installed while quitting does not start the app, so the next
      ; login has to work before the app had a chance to rename this entry.
      !insertmacro retargetCommand "${RUN_KEY}" "${OLD_APP_NAME}"
      !insertmacro retargetCommand "Software\Classes\veyvox\shell\open\command" ""
      !insertmacro retargetCommand "Software\Classes\backspace\shell\open\command" ""

      ClearErrors
      System::Call 'Shell32::SHChangeNotify(i 0x8000000, i 0, i 0, i 0)'
    ${endIf}
  !macroend
!endif
