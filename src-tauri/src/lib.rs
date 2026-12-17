mod autostart;
mod cs2;
mod devices;
mod drivers;
mod fps;
mod gamemode;
mod games;
mod gpustats;
mod gtarp;
mod hardware;
mod headset;
mod i18n;
mod leaderboard;
mod logitech;
mod minecraft;
mod pawnio;
mod ping;
mod processes;
mod rgb;
mod services;
mod system;
mod toast;
mod tray;
mod trayicon;
mod tweaks;
mod update;
mod vpn;
mod winsettings;
mod winutil;

use tauri::{Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Вопрос установщика «предлагать ли драйвер датчиков» — ответ кодом выхода, без окна.
    if let Some(code) = pawnio::cli_check() {
        std::process::exit(code);
    }
    i18n::init();
    // Без прав администратора — перезапуск с ними (через задачу Планировщика или окно UAC).
    if !autostart::startup() {
        return;
    }
    tauri::Builder::default()
        // Второй запуск не открывает вторую копию, а показывает уже запущенную.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_positioner::init())
        .manage(system::SystemState::new())
        .manage(autostart::AutostartState::default())
        .manage(ping::PingState::default())
        .setup(|app| {
            let handle = app.handle().clone();
            app.manage(gamemode::GameMode::load(&handle));
            app.manage(fps::FpsState::load(&handle));
            app.manage(tweaks::TweaksState::load(&handle));
            app.manage(drivers::DriversState::load(&handle));
            app.manage(devices::DevicesState::load(&handle));
            app.manage(rgb::RgbState::load(&handle));
            // VPN: если в прошлый раз UpFPS закрылась аварийно — сначала вернуть прокси Windows как было.
            app.manage(vpn::VpnState::load(&handle));
            // Окна — только теперь (в tauri.conf.json у них "create": false): страница сразу
            // вызывает команды, а им нужно состояние выше. Если окна создаёт сам Tauri, они
            // появляются до setup, и на новом профиле WebView (первый запуск после установки)
            // страница успевает спросить раньше — «state() called before manage()», падение.
            for cfg in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(&handle, &cfg)?.build()?;
            }
            tray::create(&handle)?;

            let h = handle.clone();
            std::thread::spawn(move || autostart::refresh(&h));
            gamemode::start_monitor(handle.clone());
            ping::start(handle.clone());
            devices::start(handle.clone());
            rgb::start(handle.clone());
            vpn::start(handle.clone());

            // Из автозапуска стартуем в трее, без окна.
            if !std::env::args().any(|a| a == autostart::AUTOSTART_ARG) {
                tray::show_main(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Крестик и Alt+F4 прячут главное окно в трей, программа продолжает работать.
            WindowEvent::CloseRequested { api, .. } if window.label() == tray::MAIN => {
                api.prevent_close();
                let _ = window.hide();
            }
            // Попап из трея закрывается, когда теряет фокус.
            WindowEvent::Focused(false) if window.label() == tray::POPUP => {
                let _ = window.hide();
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            i18n::get_lang,
            i18n::set_lang,
            update::update_check,
            update::update_install,
            system::system_snapshot,
            processes::list_processes,
            processes::kill_processes,
            gamemode::game_mode_status,
            gamemode::game_mode_set,
            gamemode::game_mode_configure,
            gamemode::game_add,
            gamemode::game_remove,
            gamemode::games_reset,
            autostart::get_autostart,
            autostart::set_autostart,
            ping::ping_status,
            devices::devices_status,
            devices::devices_rescan,
            devices::mouse_set,
            devices::mouse_revert,
            rgb::rgb_status,
            rgb::rgb_scan,
            rgb::rgb_apply,
            rgb::rgb_revert,
            rgb::rgb_asus_service,
            pawnio::sensors_status,
            pawnio::sensors_install,
            pawnio::sensors_uninstall,
            fps::fps_status,
            fps::fps_start,
            fps::fps_cancel,
            fps::fps_forget,
            fps::fps_pc,
            fps::fps_card_save,
            toast::toast_notify,
            fps::fps_card_copy,
            cs2::cs2_status,
            cs2::cs2_apply,
            cs2::cs2_revert,
            games::games_status,
            games::game_apply,
            games::game_revert,
            minecraft::minecraft_status,
            minecraft::minecraft_set_memory,
            minecraft::minecraft_revert_memory,
            minecraft::minecraft_gpu_set,
            minecraft::minecraft_gpu_revert,
            tweaks::tweaks_status,
            tweaks::tweak_set,
            tweaks::tweak_revert,
            drivers::drivers_status,
            drivers::drivers_scan,
            drivers::drivers_search,
            drivers::drivers_install,
            drivers::drivers_enable,
            drivers::drivers_hide,
            vpn::vpn_status,
            vpn::vpn_set_link,
            vpn::vpn_refresh,
            vpn::vpn_configure,
            vpn::vpn_connect,
            vpn::vpn_disconnect,
            vpn::vpn_forget,
            vpn::vpn_check,
            leaderboard::leaderboard_gpu,
            leaderboard::leaderboard_submit,
            show_main_window
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // Выход из UpFPS: VPN отключаем, прокси Windows возвращаем как было; OpenRGB закрываем.
            if let tauri::RunEvent::Exit = event {
                vpn::shutdown(app);
                rgb::shutdown(app);
            }
        });
}

/// Кнопка «Открыть UpFPS» в попапе трея.
#[tauri::command]
fn show_main_window(app: tauri::AppHandle) {
    tray::show_main(&app);
}
