//! Обновления UpFPS. Программа сама смотрит `latest.json` на upfps.com, а если сайт не ответил —
//! в последнем выпуске на GitHub (адреса по очереди — в tauri.conf.json),
//! а ставит новую версию только по кнопке. Установщик подписан ключом автора: файл с чужой
//! подписью модуль обновлений не примет.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    current: String,
    /// Что нового — текст из latest.json.
    notes: Option<String>,
}

fn updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    let h = app.clone();
    app.updater_builder()
        // Перед запуском установщика UpFPS закрывается сразу (std::process::exit), без обычного
        // выхода — поэтому сами возвращаем прокси Windows и закрываем OpenRGB, как при выходе.
        .on_before_exit(move || {
            crate::vpn::shutdown(&h);
            crate::rgb::shutdown(&h);
        })
        .build()
        .map_err(|e| e.to_string())
}

/// Есть ли новая версия. В отладочной сборке не проверяем.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    if cfg!(debug_assertions) {
        return Ok(None);
    }
    let update = updater(&app)?.check().await.map_err(|e| e.to_string())?;
    Ok(update.map(|u| UpdateInfo {
        version: u.version,
        current: u.current_version,
        notes: u.body.filter(|b| !b.trim().is_empty()),
    }))
}

/// Скачать и поставить. Установщик работает в окне с полосой прогресса, потом сам открывает UpFPS.
/// Игровой режим и настройки не теряются: откат хранится в файлах и переживает перезапуск.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    let update = updater(&app)?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or(crate::i18n::tr(
            "Новая версия уже не найдена — попробуй позже.",
        ))?;
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| crate::trf!("Не удалось скачать обновление: {e}", e))?;
    update
        .install(bytes)
        .map_err(|e| crate::trf!("Не удалось запустить установку: {e}", e))
}
