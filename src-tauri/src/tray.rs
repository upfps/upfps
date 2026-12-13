//! Иконка в трее: левый клик — попап, правый — меню.

use tauri::{
    AppHandle, Emitter, Manager, Runtime, Wry,
    image::Image,
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_positioner::{Position, WindowExt};

use crate::i18n::tr;
use crate::{autostart, gamemode};

pub const MAIN: &str = "main";
pub const POPUP: &str = "tray";

/// Пункты меню: галочки обновляем, когда состояние меняется где-то ещё, а надписи — при смене языка.
pub struct TrayMenu {
    open: MenuItem<Wry>,
    game: CheckMenuItem<Wry>,
    autostart: CheckMenuItem<Wry>,
    quit: MenuItem<Wry>,
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(popup) = app.get_webview_window(POPUP) {
        let _ = popup.hide();
    }
    if let Some(win) = app.get_webview_window(MAIN) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

fn toggle_popup<R: Runtime>(app: &AppHandle<R>) {
    let Some(popup) = app.get_webview_window(POPUP) else {
        return;
    };
    if popup.is_visible().unwrap_or(false) {
        let _ = popup.hide();
        return;
    }
    // Над иконкой по центру; если места нет — под ней.
    let _ = popup.move_window_constrained(Position::TrayCenter);
    let _ = popup.show();
    let _ = popup.set_focus();
}

/// Галочки в меню — по настоящему состоянию; надписи и подсказка — на текущем языке.
pub fn sync_menu(app: &AppHandle) {
    let Some(menu) = app.try_state::<TrayMenu>() else {
        return;
    };
    let _ = menu.open.set_text(tr("Открыть UpFPS"));
    let _ = menu.game.set_text(tr("Игровой режим"));
    let _ = menu.autostart.set_text(tr("Запускать вместе с Windows"));
    let _ = menu.quit.set_text(tr("Выход"));
    if let Some(gm) = app.try_state::<gamemode::GameMode>() {
        let _ = menu.game.set_checked(gm.is_active());
    }
    let _ = menu.autostart.set_checked(autostart::cached(app));
    refresh_tooltip(app);
}

/// Иконка: логотип; жёлтая точка — мышь пора заряжать.
pub fn refresh_icon(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("upfps") else {
        return;
    };
    let mouse = app
        .try_state::<crate::devices::DevicesState>()
        .and_then(|d| d.mouse());
    let alert = mouse.is_some_and(|m| {
        !m.charging && m.battery.is_some_and(|b| b <= crate::devices::LOW_BATTERY)
    });
    let (rgba, size) = crate::trayicon::logo_icon(alert);
    let _ = tray.set_icon(Some(Image::new_owned(rgba, size, size)));
    refresh_tooltip(app);
}

/// Подсказка при наведении на иконку: заряд мыши и пинг.
pub fn refresh_tooltip(app: &AppHandle) {
    let Some(tray) = app.tray_by_id("upfps") else {
        return;
    };
    let mut parts = vec!["UpFPS".to_string()];
    if let Some(m) = app
        .try_state::<crate::devices::DevicesState>()
        .and_then(|d| d.mouse())
        && let Some(b) = m.battery
    {
        parts.push(if m.charging {
            crate::trf!("мышь {b}%, заряжается", b)
        } else if m.asleep {
            crate::trf!("мышь {b}%, не на связи", b)
        } else {
            crate::trf!("мышь {b}%", b)
        });
    }
    if let Some(best) = app
        .try_state::<crate::ping::PingState>()
        .and_then(|p| p.best())
        && let Some(ms) = best.ms
    {
        parts.push(crate::trf!(
            "пинг {ms} мс ({region})",
            ms,
            region = tr(best.name)
        ));
    }
    let _ = tray.set_tooltip(Some(parts.join(" · ")));
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", tr("Открыть UpFPS"), true, None::<&str>)?;
    let game = CheckMenuItem::with_id(app, "game", tr("Игровой режим"), true, false, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        "autostart",
        tr("Запускать вместе с Windows"),
        true,
        false,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", tr("Выход"), true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &sep1, &game, &autostart, &sep2, &quit])?;

    let mut builder = TrayIconBuilder::with_id("upfps")
        .tooltip("UpFPS")
        .menu(&menu)
        .show_menu_on_left_click(false)
        // Обработчики меню работают в главном потоке: долгие действия уводим в отдельный.
        .on_menu_event(|app, event| {
            let app = app.clone();
            match event.id.as_ref() {
                "open" => show_main(&app),
                "game" => {
                    std::thread::spawn(move || {
                        let _ = gamemode::toggle(&app);
                        sync_menu(&app);
                    });
                }
                "autostart" => {
                    std::thread::spawn(move || {
                        let _ = autostart::set(&app, !autostart::cached(&app));
                        let _ = app.emit("autostart", autostart::cached(&app));
                    });
                }
                "quit" => {
                    // Перед выходом возвращаем всё как было: после UpFPS ничего не остаётся изменённым.
                    std::thread::spawn(move || {
                        let _ = gamemode::disable(&app, true);
                        app.exit(0);
                    });
                }
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_popup(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(TrayMenu {
        open,
        game,
        autostart,
        quit,
    });
    sync_menu(app);
    Ok(())
}
