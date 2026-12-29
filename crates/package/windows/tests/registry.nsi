; Writes into, or lists, the registry in a file that an installer for tests uses. For the
; tests in `src/windows/sandbox.rs`.
;   registry.exe set HKCU|HKLM key name value
;   registry.exe get HKCU|HKLM key name       exit code 2 if it is not there
; The answer goes to answer.txt beside the registry.

Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "${OUT}"
Name "registry"

!include LogicLib.nsh

Var command
Var root
Var key
Var name
Var value

; What comes next in the input file, a line for each.
!macro next VARIABLE
  FileReadUTF16LE $9 ${VARIABLE}
  StrCpy ${VARIABLE} ${VARIABLE} -2
!macroend

Section
  SetRegView 64
  System::Call 'advapi32::RegLoadAppKeyW(w "${SANDBOX}\registry.dat", *p .r0, i 0xF003F, i 0, i 0) i .r1'
  ${If} $1 <> 0
    SetErrorLevel 90
    Abort
  ${EndIf}
  FileOpen $9 "${SANDBOX}\question.txt" r
  !insertmacro next $command
  !insertmacro next $root
  !insertmacro next $key
  !insertmacro next $name
  !insertmacro next $value
  FileClose $9

  System::Call 'advapi32::RegCreateKeyW(p r0, t "$root", *p .r2) i .r1'
  System::Call 'advapi32::RegOverridePredefKey(p 0x80000001, p r2) i .r3'
  IntOp $1 $1 | $3
  ${If} $1 <> 0
    SetErrorLevel 90
    Abort
  ${EndIf}
  ; What every computer has must be out of reach now. If not, stop before the first change.
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders" "Desktop"
  ${If} $1 != ""
    SetErrorLevel 90
    Abort
  ${EndIf}
  ClearErrors
  ClearErrors
  ${If} $command == "set"
    WriteRegStr HKCU "$key" "$name" "$value"
  ${Else}
    ReadRegStr $value HKCU "$key" "$name"
    ${If} ${Errors}
      SetErrorLevel 2
    ${Else}
      FileOpen $9 "${SANDBOX}\answer.txt" w
      FileWriteUTF16LE $9 "$value"
      FileClose $9
    ${EndIf}
  ${EndIf}
SectionEnd
