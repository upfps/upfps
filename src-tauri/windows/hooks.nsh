; После установки: задача Планировщика «UpFPS Launch», через которую ярлык запускает UpFPS
; с правами администратора без окна UAC. Разрешение на это дано сейчас — установщик уже
; работает с правами администратора. Задачу создаёт сама программа (`--register-launch`).
!macro NSIS_HOOK_POSTINSTALL
  nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --register-launch'
!macroend

; Удаление UpFPS убирает её задачи из Планировщика. При обновлении (/UPDATE) ничего не трогаем:
; новая версия встаёт в ту же папку, задачи и драйвер остаются.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    nsExec::Exec 'schtasks.exe /Delete /TN "UpFPS" /F'
    nsExec::Exec 'schtasks.exe /Delete /TN "UpFPS Launch" /F'
    ; Драйвер датчиков PawnIO, если его ставила UpFPS (метка из pawnio.rs). Спрашиваем:
    ; им могут пользоваться и другие программы. При тихом удалении — не трогаем.
    ${If} ${FileExists} "$INSTDIR\pawnio\installed-by-upfps"
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "UpFPS ставила драйвер датчиков процессора PawnIO. Удалить и его?$\n$\nЕсли им пользуются другие программы (LibreHardwareMonitor, FanControl), выберите «Нет»." /SD IDNO IDYES`
        ExecWait '"$INSTDIR\pawnio\PawnIO_setup.exe" -uninstall -silent'
      ${EndIf}
      Delete "$INSTDIR\pawnio\installed-by-upfps"
    ${EndIf}
  ${EndIf}
!macroend
