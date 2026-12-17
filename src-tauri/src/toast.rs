//! Уведомления Windows (справа внизу). Только предупреждения о том, что может навредить игроку,
//! и итог действия, которое игрок сам отложил (настройки игры применятся после её закрытия):
//! никакой рекламы и напоминаний «зайди в программу».

use tauri::AppHandle;

pub fn show(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}

/// Итог отложенного действия из интерфейса: «Настройки CS2 применены» после выхода из игры.
#[tauri::command]
pub fn toast_notify(app: AppHandle, title: String, body: String) {
    show(&app, &title, &body);
}
