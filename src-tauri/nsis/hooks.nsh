; Adds a page to the setup wizard when games come with it. See src/share.rs for the format:
; the file ends with 400 UTF-16 characters of game names and then this mark.
!define GAMES_MARK "MELII-LAUNCHER-GAMES"
!define GAMES_MARK_LENGTH 20
!define GAMES_NAMES_OFFSET 820

; The language question always comes first, also for updates, and lists every language even if
; Windows runs in another one. The choice goes on to the launcher.
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_ALLLANGUAGES
!define MUI_LANGDLL_WINDOWTITLE "Melii Launcher"
!define MUI_LANGDLL_INFO "Language  ·  Sprache  ·  Langue  ·  Język  ·  言語"

Var TextGames
Var TextComesWith
Var TextIncluded
Var TextAdd
Var TextAdding
Var TextFailed
Var GamesInside
Var GamesNames
Var GamesWanted
Var GamesCheckbox
Var OldFolder
Var OldAutostart
Var OldDesktop

; Tauri has no hook for extra pages, so the page follows the folder page through its macro.
!macroundef MUI_PAGE_DIRECTORY
!macro MUI_PAGE_DIRECTORY
  !insertmacro MUI_PAGE_INIT
  !insertmacro MUI_PAGEDECLARATION_DIRECTORY
  Page custom PageGames PageGamesLeave
  !insertmacro GAMES_FUNCTIONS
!macroend

!macro GAMES_FUNCTIONS
  Function LoadTexts
    StrCpy $TextGames "Games"
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextGames "Spiele"
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextGames "Jeux"
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextGames "Gry"
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextGames "ゲーム"
    ${EndIf}
    StrCpy $TextComesWith "This setup comes with games."
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextComesWith "Dieses Setup bringt Spiele mit."
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextComesWith "Cette installation contient des jeux."
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextComesWith "Ten instalator zawiera gry."
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextComesWith "このセットアップにはゲームが入っています。"
    ${EndIf}
    StrCpy $TextIncluded "Included:"
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextIncluded "Enthalten:"
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextIncluded "Inclus :"
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextIncluded "Zawiera:"
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextIncluded "収録:"
    ${EndIf}
    StrCpy $TextAdd "&Add the games to my library"
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextAdd "Spiele zu meiner Bibliothek &hinzufügen"
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextAdd "&Ajouter les jeux à ma bibliothèque"
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextAdd "&Dodaj gry do mojej biblioteki"
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextAdd "ゲームをライブラリに追加する(&A)"
    ${EndIf}
    StrCpy $TextAdding "Adding games"
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextAdding "Spiele werden hinzugefügt"
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextAdding "Ajout des jeux"
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextAdding "Dodawanie gier"
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextAdding "ゲームを追加しています"
    ${EndIf}
    StrCpy $TextFailed "The launcher is installed, but its games couldn't be added. Run this setup again to retry."
    ${If} $LANGUAGE = 0
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $TextFailed "Der Launcher ist installiert, aber die Spiele konnten nicht hinzugefügt werden. Führe das Setup noch einmal aus."
    ${ElseIf} $LANGUAGE = 1036
      StrCpy $TextFailed "Le launcher est installé, mais ses jeux n'ont pas pu être ajoutés. Relance cette installation pour réessayer."
    ${ElseIf} $LANGUAGE = 1045
      StrCpy $TextFailed "Launcher jest zainstalowany, ale nie udało się dodać gier. Uruchom instalator ponownie."
    ${ElseIf} $LANGUAGE = 1041
      StrCpy $TextFailed "ランチャーはインストールされましたが、ゲームを追加できませんでした。もう一度セットアップを実行してください。"
    ${EndIf}
  FunctionEnd

  Function FindGames
    ${If} $GamesInside != ""
      Return
    ${EndIf}
    StrCpy $GamesInside 0
    StrCpy $GamesWanted 1
    Push $0
    Push $1
    ClearErrors
    FileOpen $0 "$EXEPATH" r
    ${IfNot} ${Errors}
      FileSeek $0 -${GAMES_MARK_LENGTH} END
      FileRead $0 $1 ${GAMES_MARK_LENGTH}
      ${If} $1 == "${GAMES_MARK}"
        StrCpy $GamesInside 1
        FileSeek $0 -${GAMES_NAMES_OFFSET} END
        FileReadUTF16LE $0 $GamesNames 400
        ; The names are padded with spaces
        StrCpy $1 $GamesNames 1 -1
        ${While} $1 == " "
          StrCpy $GamesNames $GamesNames -1
          StrCpy $1 $GamesNames 1 -1
        ${EndWhile}
      ${EndIf}
      FileClose $0
    ${EndIf}
    ClearErrors
    Pop $1
    Pop $0
  FunctionEnd

  Function PageGames
    Call LoadTexts
    Call FindGames
    ${If} $GamesInside != 1
    ${OrIf} $PassiveMode = 1
      Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$TextGames" "$TextComesWith"
    nsDialogs::Create 1018
    Pop $0
    ${NSD_CreateLabel} 0 0 100% 12u "$TextIncluded"
    Pop $0
    ${NSD_CreateLabel} 0 14u 100% 64u "$GamesNames"
    Pop $0
    ${NSD_AddStyle} $0 ${SS_NOPREFIX}
    SendMessage $0 ${WM_SETTEXT} 0 "STR:$GamesNames"
    ${NSD_CreateCheckbox} 0 86u 100% 12u "$TextAdd"
    Pop $GamesCheckbox
    ${NSD_SetState} $GamesCheckbox $GamesWanted
    nsDialogs::Show
  FunctionEnd

  Function PageGamesLeave
    ${NSD_GetState} $GamesCheckbox $GamesWanted
  FunctionEnd
!macroend

; Up to version 0.9 this was called Game Launcher. That one goes, its games and settings stay:
; the launcher takes them over by itself, see src/moving.rs.
!macro NSIS_HOOK_PREINSTALL
  !searchreplace OLD_NAME "${PRODUCTNAME}" "Melii" "Game"
  !define OLD_KEY "${WINDOWSUNINSTKEY}\${OLD_NAME}"
  StrCpy $OldDesktop 0
  ReadRegStr $0 HKCU "${OLD_KEY}" "Publisher"
  ReadRegStr $OldFolder HKCU "${OLD_KEY}" "UninstallString"
  ${If} $0 == "gamelauncher"
  ${AndIf} $OldFolder != ""
    ; Take off the quotes
    StrCpy $OldFolder $OldFolder -1 1
    ${GetParent} $OldFolder $OldFolder
    !insertmacro CheckIfAppIsRunning "$OldFolder\game-launcher.exe" "${OLD_NAME}"
    ReadRegStr $OldAutostart HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${OLD_NAME}"
    ${If} ${FileExists} "$DESKTOP\${OLD_NAME}.lnk"
      StrCpy $OldDesktop 1
    ${EndIf}
    ClearErrors
    ExecWait '"$OldFolder\uninstall.exe" /S _?=$OldFolder' $0
    ${IfNot} ${Errors}
    ${AndIf} $0 = 0
      Delete "$OldFolder\uninstall.exe"
      RMDir "$OldFolder"
      DeleteRegKey HKCU "Software\gamelauncher\${OLD_NAME}"
      DeleteRegKey /ifempty HKCU "Software\gamelauncher"
      ${If} $OldAutostart != ""
        WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" '"$INSTDIR\${MAINBINARYNAME}.exe"'
      ${EndIf}
    ${EndIf}
    ClearErrors
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ${If} $OldDesktop = 1
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}
  Call LoadTexts
  Call FindGames
  StrCpy $1 ""
  ${If} $GamesInside = 1
  ${AndIf} $GamesWanted = 1
    StrCpy $1 "--with-games"
    DetailPrint "$TextAdding"
  ${EndIf}
  ClearErrors
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --installed-from "$EXEPATH" --language $LANGUAGE $1' $0
  ${If} ${Errors}
  ${OrIf} $0 <> 0
    ${If} $1 != ""
      MessageBox MB_OK|MB_ICONEXCLAMATION "$TextFailed" /SD IDOK
    ${EndIf}
  ${EndIf}
!macroend
