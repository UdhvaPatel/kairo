; Kairo setup pages (new_feature.md §5, ADR-0021), included by installer/installer.nsi right
; after the reinstall page:
;
;   1. Activate Kairo: paste a licence key, or leave the box empty to install without one
;      (the app then offers the 7-day trial, ADR-0028). A pasted key is checked on this computer
;      by Kairo's own executable (extracted to the installer's temp folder), using the app's
;      signature check.
;   2. Choose features: every feature with a checkbox. Features outside the plan are disabled
;      and say "<Plan> plan required"; engines (downloads) can be unticked to save disk.
;   3. After the files are copied: Kairo activates itself with the key and downloads the
;      chosen engines (hash-checked, through its allowlisted gateway, logged in the ledger).
;
; Passive and silent runs (updates) skip all of this: the licence is already in place.

!include nsDialogs.nsh
!include LogicLib.nsh

!define KAIRO_INI "$PLUGINSDIR\kairo-plan.ini"
!define KAIRO_KEYFILE "$PLUGINSDIR\kairo-key.txt"
!define KAIRO_HELPER "$PLUGINSDIR\kairo-setup.exe"

Var KairoHelperReady
Var KairoKey          ; text in the key box (kept when going Back)
Var KairoKeyBox
Var KairoKeyStatus
Var KairoKeyOk        ; 1: a valid key, or an activation already on this computer
Var KairoHaveKeyFile  ; 1: ${KAIRO_KEYFILE} holds a checked new key
Var KairoExisting     ; 1: this computer already has an active licence
Var KairoCheckFailed  ; 1: the key couldn't be checked here (helper blocked); checked at the end
Var KairoEngines      ; engines to download, e.g. "meaning,ranking"
Var KairoCbMeaning
Var KairoCbRanking
Var KairoCbLocal
Var KairoWantMeaning
Var KairoWantRanking
Var KairoWantLocal
Var KairoOldMeaning   ; 1: the licence already on this computer includes the engine
Var KairoOldRanking
Var KairoOldLocal

Page custom KairoKeyPage KairoKeyLeave
Page custom KairoFeaturesPage KairoFeaturesLeave

; Kairo's executable answers --setup-* without opening a window (src/setup.rs).
Function KairoHelper
  ${If} $KairoHelperReady != 1
    InitPluginsDir
    File "/oname=${KAIRO_HELPER}" "${MAINBINARYSRCPATH}"
    StrCpy $KairoHelperReady 1
  ${EndIf}
FunctionEnd

; Every helper run starts from a fresh INI, and a failed run reads as "no result".
Function KairoReadExisting
  Delete "${KAIRO_INI}"
  nsExec::ExecToStack '"${KAIRO_HELPER}" --setup-status "${KAIRO_INI}"'
  Pop $0
  Pop $1
  StrCpy $1 ""
  ${If} $0 == 0
    ReadINIStr $1 "${KAIRO_INI}" license state
  ${EndIf}
  ${If} $1 == "active"
    StrCpy $KairoExisting 1
    StrCpy $KairoKeyOk 1
    ReadINIStr $KairoOldMeaning "${KAIRO_INI}" features meaning
    ReadINIStr $KairoOldRanking "${KAIRO_INI}" features ranking
    ReadINIStr $KairoOldLocal "${KAIRO_INI}" features local_ai
  ${Else}
    StrCpy $KairoExisting 0
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- 1. licence key

Function KairoKeyPage
  Call SkipIfPassive
  Call KairoHelper
  ${If} $KairoExisting == ""
    Call KairoReadExisting
  ${EndIf}
  !insertmacro MUI_HEADER_TEXT "Activate Kairo" "A licence key is optional. Without one, Kairo offers a free 7-day trial."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${NSD_CreateLabel} 0 0 100% 20u "Paste your licence key, if you have one. It is checked on this computer; when Kairo starts, it reports once that the key is in use (never anything from your files)."
  Pop $0
  ; A wrapping multi-line box (NSD_CreateMLText scrolls sideways instead).
  nsDialogs::CreateControl EDIT ${DEFAULT_STYLES}|${WS_TABSTOP}|${ES_MULTILINE}|${ES_AUTOVSCROLL}|${WS_VSCROLL} ${__NSD_MLText_EXSTYLE} 0 24u 100% 56u "$KairoKey"
  Pop $KairoKeyBox
  ${NSD_CreateButton} 0 86u 64u 15u "Check key"
  Pop $0
  ${NSD_OnClick} $0 KairoCheckClicked
  ${NSD_CreateLabel} 72u 87u -72u 40u ""
  Pop $KairoKeyStatus
  ${If} $KairoHaveKeyFile == 1
    ReadINIStr $0 "${KAIRO_INI}" license summary
    ${NSD_SetText} $KairoKeyStatus "Valid: $0"
  ${ElseIf} $KairoExisting == 1
    ReadINIStr $0 "${KAIRO_INI}" license summary
    ${NSD_SetText} $KairoKeyStatus "Already activated on this computer: $0. Paste a new key only to change your plan."
  ${Else}
    ${NSD_SetText} $KairoKeyStatus "No key? Leave the box empty and click Next."
  ${EndIf}
  ${NSD_SetFocus} $KairoKeyBox
  nsDialogs::Show
FunctionEnd

Function KairoCheckClicked
  Pop $0
  Call KairoVerify
FunctionEnd

; Check the key in the box and update the status line. $KairoKeyOk: 1 = there is a licence to
; set up (a checked key, or one already on this computer).
Function KairoVerify
  ${NSD_GetText} $KairoKeyBox $KairoKey
  StrCpy $KairoHaveKeyFile 0
  StrCpy $KairoCheckFailed 0
  ${If} $KairoKey == ""
    ${If} $KairoExisting == 1
      Call KairoReadExisting
      ReadINIStr $0 "${KAIRO_INI}" license summary
      ${NSD_SetText} $KairoKeyStatus "Already activated on this computer: $0."
    ${Else}
      StrCpy $KairoKeyOk 0
      ${NSD_SetText} $KairoKeyStatus "No key? Leave the box empty and click Next."
    ${EndIf}
    Return
  ${EndIf}
  ${NSD_SetText} $KairoKeyStatus "Checking..."
  FileOpen $0 "${KAIRO_KEYFILE}" w
  FileWrite $0 $KairoKey
  FileClose $0
  Delete "${KAIRO_INI}"
  nsExec::ExecToStack '"${KAIRO_HELPER}" --setup-verify "${KAIRO_KEYFILE}" "${KAIRO_INI}"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    ; The checker couldn't run here (e.g. blocked by security software in the temp
    ; folder). Don't block setup: Kairo checks the key itself when setup finishes.
    StrCpy $KairoCheckFailed 1
    StrCpy $KairoKeyOk 1
    StrCpy $KairoHaveKeyFile 1
    ${NSD_SetText} $KairoKeyStatus "Kairo couldn't check the key here. You can continue: it is checked when setup finishes, or you can enter it when Kairo opens."
    Return
  ${EndIf}
  ReadINIStr $0 "${KAIRO_INI}" license state
  ${If} $0 == "active"
    StrCpy $KairoKeyOk 1
    StrCpy $KairoHaveKeyFile 1
    ReadINIStr $1 "${KAIRO_INI}" license summary
    ${NSD_SetText} $KairoKeyStatus "Valid: $1"
  ${Else}
    StrCpy $KairoKeyOk 0
    Delete "${KAIRO_KEYFILE}"
    ReadINIStr $1 "${KAIRO_INI}" license message
    ${If} $1 == ""
      StrCpy $1 "This key couldn't be checked. Copy it again from your email."
    ${EndIf}
    ${NSD_SetText} $KairoKeyStatus "$1 Or clear the box to continue without a key."
  ${EndIf}
FunctionEnd

; An empty box installs without a key; a key that was typed must check out.
Function KairoKeyLeave
  Call KairoVerify
  ${If} $KairoKey != ""
  ${AndIf} $KairoKeyOk != 1
    Abort
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- 2. features

; One row: checkbox (ticked when the plan includes it) and the text beside it.
; ENGINE = 1: a download the user may untick; 0: always on when included.
!macro KAIRO_ROW ID TEXT Y ENGINE CB WANT OLD
  ReadINIStr $0 "${KAIRO_INI}" features ${ID}
  ReadINIStr $2 "${KAIRO_INI}" note ${ID}
  ${NSD_CreateCheckbox} 8u ${Y} 62% 11u "${TEXT}"
  Pop $1
  ${NSD_CreateLabel} 66% ${Y} 34% 11u "$2"
  Pop $3
  !if "${CB}" != ""
    StrCpy ${CB} $1
  !endif
  !if ${ENGINE} == 1
    ; First visit: on a new install, everything. On a reinstall, what is installed, plus
    ; whatever a new key adds to the plan already on this computer.
    ${If} ${WANT} == ""
      ${If} $KairoExisting == 1
        ReadINIStr ${WANT} "${KAIRO_INI}" installed ${ID}
        ${If} ${WANT} != 1
        ${AndIf} ${OLD} != 1
          StrCpy ${WANT} 1
        ${EndIf}
      ${Else}
        StrCpy ${WANT} 1
      ${EndIf}
    ${EndIf}
  !endif
  ${If} $0 == 1
    !if ${ENGINE} == 1
      ${If} ${WANT} == 1
        ${NSD_Check} $1
      ${EndIf}
    !else
      ${NSD_Check} $1
      EnableWindow $1 0
    !endif
  ${Else}
    EnableWindow $1 0
  ${EndIf}
!macroend

!macro KAIRO_GROUP TEXT Y
  ${NSD_CreateLabel} 0 ${Y} 100% 10u "${TEXT}"
  Pop $0
  CreateFont $1 "Segoe UI" 9 700
  SendMessage $0 ${WM_SETFONT} $1 1
!macroend

Function KairoFeaturesPage
  Call SkipIfPassive
  ; No checked licence (or no way to check it): there is no plan to show.
  ${If} $KairoCheckFailed == 1
  ${OrIf} $KairoKeyOk != 1
    StrCpy $KairoEngines ""
    Abort
  ${EndIf}
  ReadINIStr $9 "${KAIRO_INI}" license plan_name
  !insertmacro MUI_HEADER_TEXT "Choose features" "Your $9 plan. Features outside it are shown, greyed out."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  !insertmacro KAIRO_GROUP "Search" 0
  !insertmacro KAIRO_ROW instant "Instant search" 10u 0 "" "" ""
  !insertmacro KAIRO_ROW meaning "Search by meaning" 21u 1 $KairoCbMeaning $KairoWantMeaning $KairoOldMeaning
  !insertmacro KAIRO_ROW viewer "Built-in viewer, passage highlighted" 32u 0 "" "" ""
  !insertmacro KAIRO_GROUP "Answers" 56u
  !insertmacro KAIRO_ROW ranking "Better answer ranking" 66u 1 $KairoCbRanking $KairoWantRanking $KairoOldRanking
  !insertmacro KAIRO_ROW ask_cloud "Ask, with your own Cloud AI key" 77u 0 "" "" ""
  !insertmacro KAIRO_ROW verify "Answers checked sentence by sentence" 88u 0 "" "" ""
  !insertmacro KAIRO_ROW local_ai "Answers written on this computer" 99u 1 $KairoCbLocal $KairoWantLocal $KairoOldLocal
  !insertmacro KAIRO_GROUP "Advanced" 112u
  !insertmacro KAIRO_ROW advanced "Workspaces, export and new features" 122u 0 "" "" ""
  nsDialogs::Show
FunctionEnd

; Remember the ticks (for Back) and list the engines to download.
!macro KAIRO_TAKE ID CB WANT
  ReadINIStr $0 "${KAIRO_INI}" features ${ID}
  ${NSD_GetState} ${CB} $1
  ${If} $1 == ${BST_CHECKED}
    StrCpy ${WANT} 1
    ${If} $0 == 1
      ${If} $KairoEngines == ""
        StrCpy $KairoEngines "${ID}"
      ${Else}
        StrCpy $KairoEngines "$KairoEngines,${ID}"
      ${EndIf}
    ${EndIf}
  ${Else}
    StrCpy ${WANT} 0
  ${EndIf}
!macroend

Function KairoFeaturesLeave
  ${If} $KairoCheckFailed == 1
    Return
  ${EndIf}
  StrCpy $KairoEngines ""
  !insertmacro KAIRO_TAKE meaning $KairoCbMeaning $KairoWantMeaning
  !insertmacro KAIRO_TAKE ranking $KairoCbRanking $KairoWantRanking
  !insertmacro KAIRO_TAKE local_ai $KairoCbLocal $KairoWantLocal
FunctionEnd

; ---------------------------------------------------------------- 3. after the files are copied

!macro NSIS_HOOK_POSTINSTALL
  ${If} $PassiveMode != 1
  ${AndIf} $KairoKeyOk == 1
    DetailPrint "Setting up your Kairo plan..."
    ${If} $KairoHaveKeyFile == 1
      StrCpy $R8 "${KAIRO_KEYFILE}"
    ${Else}
      StrCpy $R8 "-"
    ${EndIf}
    nsExec::ExecToLog '"$INSTDIR\${MAINBINARYNAME}.exe" --setup-apply "$R8" "$KairoEngines"'
    Pop $R9
    Delete "${KAIRO_KEYFILE}"
    ${If} $R9 != 0
      DetailPrint "Kairo will finish setting up when you open it."
    ${EndIf}
  ${EndIf}
!macroend

; ---------------------------------------------------------------- uninstall

; "Delete app data" (unticked on reinstalls and never during updates) also removes Kairo's
; own data folder (encrypted index, licence, ledger) and downloaded engines, which live under
; %LOCALAPPDATA%\Kairo, not where the template looks (README §15.3: complete deletion).
; A custom engines folder (KAIRO_MODELS) is the user's own and stays.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    RmDir /r "$LOCALAPPDATA\Kairo\data"
    RmDir /r "$LOCALAPPDATA\Kairo\models"
    RmDir "$LOCALAPPDATA\Kairo"
  ${EndIf}
!macroend
