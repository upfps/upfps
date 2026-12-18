!include nsDialogs.nsh
!include LogicLib.nsh

; Свойства файла установщика: шаблон Tauri пишет название, версию и авторские права, но не «Компанию».
VIAddVersionKey "CompanyName" "UpFPS"

; nsExec возвращает на стеке строку с кодом, "error" или "timeout".
Var UpFPSResult
Var UpFPSNotice

!macro UpFPSNoticeText RU ES EN
  ${If} $LANGUAGE = 1049
    StrCpy $UpFPSNotice "${RU}"
  ${ElseIf} $LANGUAGE = 1034
  ${OrIf} $LANGUAGE = 3082
    StrCpy $UpFPSNotice "${ES}"
  ${Else}
    StrCpy $UpFPSNotice "${EN}"
  ${EndIf}
!macroend

; После установки: задача Планировщика «UpFPS Launch», через которую ярлык запускает UpFPS
; с правами администратора без окна UAC. Разрешение на это дано сейчас — установщик уже
; работает с правами администратора. Задачу создаёт сама программа (`--register-launch`).
; Язык, выбранный в установщике ($LANGUAGE — LANGID), становится языком программы;
; при обновлении язык не трогаем — его могли сменить в самой программе.
!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode = 1
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --register-launch'
  ${Else}
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --register-launch --lang=$LANGUAGE'
  ${EndIf}
  Pop $UpFPSResult
  ${If} $UpFPSResult != "0"
    !insertmacro UpFPSNoticeText "Не удалось создать задачу запуска. При запуске Windows может запросить права администратора." "No se pudo crear la tarea de inicio. Windows podría solicitar permisos de administrador al abrir UpFPS." "The launch task could not be created. Windows may ask for administrator permission when you open UpFPS."
    DetailPrint "$UpFPSNotice ($UpFPSResult)"
    ${If} $UpdateMode <> 1
    ${AndIf} $PassiveMode <> 1
      MessageBox MB_OK|MB_ICONEXCLAMATION "$UpFPSNotice ($UpFPSResult)" /SD IDOK
    ${EndIf}
  ${EndIf}
!macroend

; Страница «Датчик температуры процессора» перед окном «Готово»: галочка (по умолчанию снята) ставит
; драйвер PawnIO. Показываем, только если UpFPS умеет читать этот процессор и драйвера ещё нет
; (спрашиваем саму программу: `--pawnio-check`, код 0 — показать). При обновлении и тихой установке
; страницы нет. Поставили — метка installed-by-upfps: программа и деинсталлятор считают драйвер своим.
; LangString здесь не объявить (хуки подключаются раньше языков), поэтому тексты — по $LANGUAGE.
!macro NSIS_HOOK_PREFINISHPAGE
  Var UpFPSPawnBox
  Var UpFPSPawnLabel
  Page custom UpFPSPawnPage UpFPSPawnLeave

  Function UpFPSPawnTexts
    ${If} $LANGUAGE = 1049
      StrCpy $R1 "Датчик температуры процессора"
      StrCpy $R2 "Необязательно: можно поставить и потом, в разделе «Мониторинг»."
      StrCpy $R3 "Без драйвера Windows не показывает температуру процессора — AIDA64, HWiNFO и CPU-Z для этого тоже ставят свой драйвер.$\r$\n$\r$\nUpFPS использует PawnIO — открытый драйвер, на который перешли LibreHardwareMonitor и FanControl. UpFPS только читает датчик температуры.$\r$\n$\r$\nУдалить драйвер можно в «Мониторинге» или вместе с UpFPS."
      StrCpy $R4 "Установить драйвер датчиков PawnIO"
      StrCpy $R5 "Устанавливаю драйвер…"
      StrCpy $R6 "Не удалось установить PawnIO (код $1). Драйвер можно поставить позже в разделе «Мониторинг»."
    ${ElseIf} $LANGUAGE = 1034
    ${OrIf} $LANGUAGE = 3082
      StrCpy $R1 "Sensor de temperatura del procesador"
      StrCpy $R2 "Opcional: también puedes instalarlo después en Monitoreo."
      StrCpy $R3 "Sin un controlador, Windows no muestra la temperatura del procesador; AIDA64, HWiNFO y CPU-Z también instalan el suyo para esto.$\r$\n$\r$\nUpFPS usa PawnIO, un controlador de código abierto al que se pasaron LibreHardwareMonitor y FanControl. UpFPS solo lee el sensor de temperatura.$\r$\n$\r$\nPuedes desinstalar el controlador en Monitoreo o junto con UpFPS."
      StrCpy $R4 "Instalar el controlador de sensores PawnIO"
      StrCpy $R5 "Instalando el controlador…"
      StrCpy $R6 "No se pudo instalar PawnIO (código $1). Puedes instalar el controlador más tarde en Monitoreo."
    ${Else}
      StrCpy $R1 "CPU temperature sensor"
      StrCpy $R2 "Optional: you can also install it later in Monitoring."
      StrCpy $R3 "Windows doesn't show the CPU temperature without a driver — AIDA64, HWiNFO and CPU-Z install their own driver for this too.$\r$\n$\r$\nUpFPS uses PawnIO, an open-source driver that LibreHardwareMonitor and FanControl switched to. UpFPS only reads the temperature sensor.$\r$\n$\r$\nYou can remove the driver in Monitoring or together with UpFPS."
      StrCpy $R4 "Install the PawnIO sensor driver"
      StrCpy $R5 "Installing the driver…"
      StrCpy $R6 "Couldn't install PawnIO (code $1). You can install the driver later in Monitoring."
    ${EndIf}
  FunctionEnd

  Function UpFPSPawnPage
    ${If} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      Abort
    ${EndIf}
    IfSilent 0 +2
      Abort
    ${IfNot} ${FileExists} "$INSTDIR\pawnio\PawnIO_setup.exe"
      Abort
    ${EndIf}
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --pawnio-check'
    Pop $0
    ${If} $0 != "0"
      Abort
    ${EndIf}
    Call UpFPSPawnTexts
    !insertmacro MUI_HEADER_TEXT "$R1" "$R2"
    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
      Abort
    ${EndIf}
    ${NSD_CreateLabel} 0 0 100% 96u "$R3"
    Pop $UpFPSPawnLabel
    ${NSD_CreateCheckbox} 0 104u 100% 12u "$R4"
    Pop $UpFPSPawnBox
    nsDialogs::Show
  FunctionEnd

  Function UpFPSPawnLeave
    ${NSD_GetState} $UpFPSPawnBox $0
    ${If} $0 = ${BST_CHECKED}
      ; Пока страница была открыта, драйвер мог установить другой продукт.
      nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --pawnio-check'
      Pop $UpFPSResult
      ${If} $UpFPSResult != "0"
        !insertmacro UpFPSNoticeText "Установка PawnIO пропущена. Проверьте состояние драйвера в разделе «Мониторинг»." "Se omitió la instalación de PawnIO. Comprueba el controlador en Monitoreo." "PawnIO installation was skipped. Check the driver in Monitoring."
        MessageBox MB_OK|MB_ICONINFORMATION "$UpFPSNotice" /SD IDOK
        Return
      ${EndIf}
      Call UpFPSPawnTexts
      ${NSD_SetText} $UpFPSPawnLabel "$R5"
      EnableWindow $UpFPSPawnBox 0
      GetDlgItem $2 $HWNDPARENT 1
      EnableWindow $2 0
      ClearErrors
      ExecWait '"$INSTDIR\pawnio\PawnIO_setup.exe" -install -silent' $1
      ${If} ${Errors}
        StrCpy $1 "error"
        ClearErrors
      ${EndIf}
      ${If} $1 == "0"
      ${OrIf} $1 == "3010"
        FileOpen $2 "$INSTDIR\pawnio\installed-by-upfps" w
        ${If} ${Errors}
          ClearErrors
          !insertmacro UpFPSNoticeText "PawnIO установлен, но UpFPS не смогла сохранить отметку для удаления драйвера." "PawnIO se instaló, pero UpFPS no pudo guardar la marca de desinstalación." "PawnIO was installed but UpFPS could not save the driver ownership marker."
          MessageBox MB_OK|MB_ICONEXCLAMATION "$UpFPSNotice" /SD IDOK
        ${Else}
          FileClose $2
        ${EndIf}
        ${If} $1 == "3010"
          !insertmacro UpFPSNoticeText "Чтобы завершить установку PawnIO, перезагрузите Windows." "Reinicia Windows para finalizar la instalación de PawnIO." "Restart Windows to finish installing PawnIO."
          MessageBox MB_OK|MB_ICONINFORMATION "$UpFPSNotice" /SD IDOK
        ${EndIf}
      ${Else}
        Call UpFPSPawnTexts
        MessageBox MB_OK|MB_ICONEXCLAMATION "$R6" /SD IDOK
      ${EndIf}
      GetDlgItem $2 $HWNDPARENT 1
      EnableWindow $2 1
    ${EndIf}
  FunctionEnd
!macroend

; Удаление UpFPS убирает её задачи из Планировщика. При обновлении (/UPDATE) ничего не трогаем:
; новая версия встаёт в ту же папку, задачи и драйвер остаются.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ; --unregister возвращает 0, если обе задачи удалены или уже отсутствуют.
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister'
    Pop $UpFPSResult
    ${If} $UpFPSResult != "0"
      DetailPrint "UpFPS --unregister ($UpFPSResult)"
      nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "UpFPS" /F'
      Pop $UpFPSResult
      DetailPrint "UpFPS ($UpFPSResult)"
      nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /TN "UpFPS Launch" /F'
      Pop $UpFPSResult
      DetailPrint "UpFPS Launch ($UpFPSResult)"
    ${EndIf}
    ; Драйвер датчиков PawnIO, если его ставила UpFPS (метка из pawnio.rs). Спрашиваем:
    ; им могут пользоваться и другие программы. При тихом удалении — не трогаем.
    ; LangString здесь не объявить (хуки подключаются раньше языков), поэтому текст — по $LANGUAGE.
    ${If} ${FileExists} "$INSTDIR\pawnio\installed-by-upfps"
      ${If} $LANGUAGE = 1049
        StrCpy $R9 "UpFPS ставила драйвер датчиков процессора PawnIO. Удалить и его?$\n$\nЕсли им пользуются другие программы (LibreHardwareMonitor, FanControl), выберите «Нет»."
      ${ElseIf} $LANGUAGE = 1034
      ${OrIf} $LANGUAGE = 3082
        StrCpy $R9 "UpFPS instaló el controlador de sensores del procesador PawnIO. ¿Desinstalarlo también?$\n$\nSi lo usan otros programas (LibreHardwareMonitor, FanControl), elija «No»."
      ${Else}
        StrCpy $R9 "UpFPS installed the PawnIO CPU sensor driver. Remove it as well?$\n$\nIf other programs use it (LibreHardwareMonitor, FanControl), choose No."
      ${EndIf}
      ${If} $PassiveMode <> 1
      ${AndIfNot} ${Silent}
      ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$R9" /SD IDNO IDYES`
        ClearErrors
        ExecWait '"$INSTDIR\pawnio\PawnIO_setup.exe" -uninstall -silent' $UpFPSResult
        ${If} ${Errors}
          StrCpy $UpFPSResult "error"
          ClearErrors
        ${EndIf}
        ${If} $UpFPSResult == "3010"
          !insertmacro UpFPSNoticeText "Чтобы завершить удаление PawnIO, перезагрузите Windows." "Reinicia Windows para completar la desinstalación de PawnIO." "Restart Windows to finish removing PawnIO."
          MessageBox MB_OK|MB_ICONINFORMATION "$UpFPSNotice" /SD IDOK
        ${ElseIf} $UpFPSResult != "0"
          !insertmacro UpFPSNoticeText "Не удалось удалить PawnIO. Закройте программы мониторинга и удалите драйвер отдельно." "No se pudo desinstalar PawnIO. Cierra las aplicaciones de monitoreo y desinstala el controlador por separado." "PawnIO could not be removed. Close monitoring applications and uninstall the driver separately."
          MessageBox MB_OK|MB_ICONEXCLAMATION "$UpFPSNotice ($UpFPSResult)" /SD IDOK
        ${EndIf}
      ${EndIf}
      ; Отметка принадлежит этой копии приложения. Не передаём её будущей установке.
      Delete "$INSTDIR\pawnio\installed-by-upfps"
    ${EndIf}
  ${EndIf}
!macroend
