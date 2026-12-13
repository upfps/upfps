//! Уведомления Windows (справа внизу). Только предупреждения о том, что может навредить игроку:
//! никакой рекламы и напоминаний «зайди в программу».

use tauri::AppHandle;

pub fn show(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    let _ = app.notification().builder().title(title).body(body).show();
}
