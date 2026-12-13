//! Автозапуск через Планировщик заданий: задача «UpFPS» при входе пользователя
//! с наивысшими правами — так программа стартует от администратора без окна UAC.

use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};

const TASK_NAME: &str = "UpFPS";
/// Задача без расписания: через неё ярлык запускает UpFPS с правами администратора без окна UAC.
/// Создаёт её установщик (он уже работает с правами администратора), удаляет деинсталлятор.
const LAUNCH_TASK: &str = "UpFPS Launch";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Аргумент, с которым Планировщик запускает программу: стартуем в трее, без окна.
pub const AUTOSTART_ARG: &str = "--autostart";
/// Установщик запускает `upfps.exe --register-launch`: создать задачу LAUNCH_TASK и выйти.
const REGISTER_ARG: &str = "--register-launch";

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("schtasks.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
}

pub fn is_enabled() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME])
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `logon` — задача автозапуска (при входе, в трее); иначе — задача запуска с ярлыка.
fn task_xml(exe: &str, user: &str, logon: bool) -> String {
    let exe = xml_escape(exe);
    let user = xml_escape(user);
    let (description, triggers, policy, args) = if logon {
        (
            "UpFPS: запуск в трее при входе в Windows", // i18n: нет
            format!(
                "\n  <Triggers>\n    <LogonTrigger>\n      <Enabled>true</Enabled>\n      <UserId>{user}</UserId>\n      <Delay>PT10S</Delay>\n    </LogonTrigger>\n  </Triggers>"
            ),
            "IgnoreNew",
            AUTOSTART_ARG,
        )
    } else {
        // Без расписания. Parallel: пока UpFPS открыта, задача числится запущенной, и с IgnoreNew
        // ярлык не показал бы окно; новая копия сама отдаёт управление уже открытой.
        (
            "UpFPS: запуск с ярлыка с правами администратора, разрешение дано при установке", // i18n: нет
            String::new(),
            "Parallel",
            "",
        )
    };
    let args = if args.is_empty() {
        String::new()
    } else {
        format!(
            "
      <Arguments>{args}</Arguments>"
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>{description}</Description>
  </RegistrationInfo>{triggers}
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>{policy}</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <RunOnlyIfIdle>false</RunOnlyIfIdle>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>{args}
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn current_user() -> Option<String> {
    match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) {
        (Ok(d), Ok(u)) => Some(format!("{d}\\{u}")),
        (_, Ok(u)) => Some(u),
        _ => None,
    }
}

/// Регистрирует задачу из XML. Планировщик ждёт файл в UTF-16 с BOM.
fn create_task(name: &str, xml: &str) -> std::io::Result<std::process::Output> {
    let mut bytes = vec![0xFF, 0xFE];
    for unit in xml.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    // Своё имя на каждый вызов: прошлый файл может ещё держать антивирус (так делает 360 Total Security).
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let path = std::env::temp_dir().join(format!(
        "{}-{}-{nanos}-task.xml",
        name.replace(' ', "-"),
        std::process::id()
    ));
    std::fs::write(&path, bytes)?;
    let out = schtasks(&[
        "/Create",
        "/TN",
        name,
        "/XML",
        &path.to_string_lossy(),
        "/F",
    ]);
    let _ = std::fs::remove_file(&path);
    out
}

pub fn enable() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = current_user().ok_or(crate::i18n::tr("не удалось определить пользователя"))?;
    let xml = task_xml(&exe.to_string_lossy(), &user, true);
    scheduler_result(create_task(TASK_NAME, &xml))
}

fn scheduler_result(out: std::io::Result<std::process::Output>) -> Result<(), String> {
    match out {
        Ok(o) if o.status.success() => Ok(()),
        Ok(_) => {
            Err(crate::i18n::tr("Планировщик заданий отказал: нужны права администратора.").into())
        }
        Err(e) => Err(crate::trf!(
            "Не удалось обратиться к Планировщику заданий ({e}).",
            e
        )),
    }
}

/// Задача для запуска с ярлыка без окна UAC (вызывает установщик, у него уже есть права).
fn register_launch() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let user = current_user().ok_or(crate::i18n::tr("не удалось определить пользователя"))?;
    let xml = task_xml(&exe.to_string_lossy(), &user, false);
    scheduler_result(create_task(LAUNCH_TASK, &xml))
}

/// Самое начало запуска, до Tauri. `false` — этот процесс должен сразу выйти:
/// UpFPS уже запускается заново, с правами администратора.
///
/// Без прав администратора не работает половина программы, поэтому при обычных правах
/// просим Планировщик запустить UpFPS через задачу (разрешение дано один раз при установке),
/// а если задачи нет — обычным окном UAC. Отказались — работаем с тем, что есть.
pub fn startup() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Установщик передаёт язык, выбранный при установке (LANGID NSIS).
    if let Some(id) = args
        .iter()
        .find_map(|a| a.strip_prefix("--lang="))
        .and_then(|v| v.parse::<u32>().ok())
    {
        crate::i18n::save(crate::i18n::Lang::from_langid(id));
    }
    if args.iter().any(|a| a == REGISTER_ARG) {
        std::process::exit(if register_launch().is_ok() { 0 } else { 1 });
    }
    // В отладке права обычные (tauri dev не умеет UAC); при автозапуске окна UAC быть не должно.
    if cfg!(debug_assertions)
        || crate::winutil::is_elevated()
        || args.iter().any(|a| a == AUTOSTART_ARG)
    {
        return true;
    }
    // Новая копия с правами сможет вывести своё окно на передний план.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX);
    }
    // Задача даёт полные права только администратору (у обычного пользователя «наивысшие права» —
    // те же обычные, и был бы запуск по кругу). Аргументы через задачу не передать — они и не
    // нужны: при обычном запуске их нет, а после обновления установщик передаёт прежние, пустые.
    if crate::winutil::is_limited_admin()
        && schtasks(&["/Run", "/TN", LAUNCH_TASK]).is_ok_and(|o| o.status.success())
    {
        return false;
    }
    // Согласились — дальше работает копия с правами; отказались — работаем с тем, что есть.
    !run_as_admin(&args)
}

/// Перезапуск себя с запросом прав (окно UAC). `false` — отказались или не вышло.
fn run_as_admin(args: &[String]) -> bool {
    use windows_sys::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(&crate::winutil::join_args(args));
    let dir = exe.parent().map(|d| wide(&d.to_string_lossy()));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    info.nShow = SW_SHOWNORMAL;
    unsafe { ShellExecuteExW(&mut info) != 0 }
}

pub fn disable() -> Result<(), String> {
    if !is_enabled() {
        return Ok(());
    }
    scheduler_result(schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]))
}

/// Последнее известное состояние: для галочки в меню трея, без запуска schtasks каждый раз.
#[derive(Default)]
pub struct AutostartState(AtomicBool);

pub fn cached(app: &AppHandle) -> bool {
    app.try_state::<AutostartState>()
        .is_some_and(|s| s.0.load(Ordering::Relaxed))
}

/// Перечитывает состояние из Планировщика (вызывать вне главного потока).
pub fn refresh(app: &AppHandle) -> bool {
    let on = is_enabled();
    if let Some(s) = app.try_state::<AutostartState>() {
        s.0.store(on, Ordering::Relaxed);
    }
    crate::tray::sync_menu(app);
    on
}

/// Включает или выключает автозапуск и обновляет галочку в трее.
pub fn set(app: &AppHandle, enabled: bool) -> Result<bool, String> {
    let res = if enabled { enable() } else { disable() };
    let on = refresh(app);
    res.map(|_| on)
}

#[tauri::command]
pub async fn get_autostart(app: AppHandle) -> bool {
    tauri::async_runtime::spawn_blocking(move || refresh(&app))
        .await
        .unwrap_or(false)
}

#[tauri::command]
pub async fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || set(&app, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_escapes_path_and_user() {
        let xml = task_xml(r"C:\A&B\upfps.exe", r"PC\user<1>", true);
        assert!(xml.contains(r#""C:\A&amp;B\upfps.exe""#));
        assert!(xml.contains(r"PC\user&lt;1&gt;"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("--autostart"));
        assert!(xml.contains("<LogonTrigger>") && xml.contains("IgnoreNew"));
    }

    #[test]
    fn launch_task_has_no_trigger() {
        let xml = task_xml(r"C:\Program Files\UpFPS\upfps.exe", r"PC\user", false);
        assert!(!xml.contains("Trigger"));
        assert!(xml.contains("<MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>"));
        assert!(!xml.contains("<Arguments>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
    }

    /// Без прав администратора задачу с наивысшими правами не создать,
    /// поэтому проверяем тот же XML с обычными правами.
    #[test]
    #[ignore = "создаёт и сразу удаляет задачу UpFPS-test в Планировщике"]
    fn scheduler_accepts_xml() {
        let exe = std::env::current_exe().unwrap();
        let xml = task_xml(&exe.to_string_lossy(), &current_user().unwrap(), true)
            .replace("HighestAvailable", "LeastPrivilege");
        let out = create_task("UpFPS-test", &xml).unwrap();
        let query = schtasks(&["/Query", "/TN", "UpFPS-test", "/XML"]).unwrap();
        let _ = schtasks(&["/Delete", "/TN", "UpFPS-test", "/F"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let back = String::from_utf8_lossy(&query.stdout);
        assert!(
            back.contains("--autostart") && back.contains("LogonTrigger"),
            "{back}"
        );
    }

    /// Отдельно от прошлого теста: 360 Total Security после первого обращения к Планировщику
    /// на время запрещает запуск schtasks («Отказано в доступе»).
    #[test]
    #[ignore = "создаёт и сразу удаляет задачу UpFPS-test в Планировщике"]
    fn scheduler_accepts_launch_xml() {
        let exe = std::env::current_exe().unwrap();
        // Задача запуска с ярлыка: без расписания, запускается по /Run.
        let xml = task_xml(&exe.to_string_lossy(), &current_user().unwrap(), false)
            .replace("HighestAvailable", "LeastPrivilege");
        let out = create_task("UpFPS-test", &xml).unwrap();
        let query = schtasks(&["/Query", "/TN", "UpFPS-test", "/XML"]).unwrap();
        let _ = schtasks(&["/Delete", "/TN", "UpFPS-test", "/F"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let back = String::from_utf8_lossy(&query.stdout);
        assert!(
            !back.contains("Trigger") && back.contains("Parallel"),
            "{back}"
        );
    }
}
