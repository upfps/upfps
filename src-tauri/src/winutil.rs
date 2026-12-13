//! Небольшие обёртки над WinAPI.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    TerminateProcess, WaitForSingleObject,
};

/// Дескриптор, который закрывается сам.
pub struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Запущена ли программа с правами администратора.
pub fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = OwnedHandle(token);
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elevation as *mut _ as *mut core::ffi::c_void,
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

/// Администратор с урезанным токеном (обычный запуск при включённом UAC): задача Планировщика
/// с наивысшими правами даст ему полные права. У обычного пользователя — нет.
pub fn is_limited_admin() -> bool {
    use windows_sys::Win32::Security::{TOKEN_ELEVATION_TYPE, TokenElevationType};
    const TOKEN_ELEVATION_TYPE_LIMITED: TOKEN_ELEVATION_TYPE = 3;
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = OwnedHandle(token);
        let mut kind: TOKEN_ELEVATION_TYPE = 0;
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token.0,
            TokenElevationType,
            &mut kind as *mut _ as *mut core::ffi::c_void,
            size_of::<TOKEN_ELEVATION_TYPE>() as u32,
            &mut len,
        );
        ok != 0 && kind == TOKEN_ELEVATION_TYPE_LIMITED
    }
}

pub enum KillOutcome {
    /// Завершён; дескриптор нужен, чтобы дождаться исчезновения процесса.
    Killed(OwnedHandle),
    /// Процесс уже завершился (например, вместе с родителем).
    Gone,
    AccessDenied,
    Failed,
}

/// Завершает процесс по PID (как «Снять задачу» в диспетчере задач).
pub fn terminate(pid: u32) -> KillOutcome {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return match GetLastError() {
                ERROR_ACCESS_DENIED => KillOutcome::AccessDenied,
                _ => KillOutcome::Gone,
            };
        }
        let h = OwnedHandle(h);
        if TerminateProcess(h.0, 1) != 0 {
            KillOutcome::Killed(h)
        } else if GetLastError() == ERROR_ACCESS_DENIED {
            KillOutcome::AccessDenied
        } else {
            KillOutcome::Failed
        }
    }
}

/// Ждёт завершения процессов, но не дольше `budget` на всех вместе.
pub fn wait_exit(handles: &[OwnedHandle], budget: Duration) {
    let deadline = Instant::now() + budget;
    for h in handles {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        unsafe { WaitForSingleObject(h.0, left.as_millis() as u32) };
    }
}

/// ID приложения из Microsoft Store (например, `AppleInc.iCloud_nzyj5cx40ttqa!iCloudDrive`).
/// Такие программы запускаются только через оболочку: `explorer.exe shell:AppsFolder\<ID>`.
pub fn app_user_model_id(pid: u32) -> Option<String> {
    use windows_sys::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let h = OwnedHandle(h);
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        if GetApplicationUserModelId(h.0, &mut len, buf.as_mut_ptr()) != 0 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end])).filter(|s| !s.is_empty())
    }
}

/// Склеивает аргументы в строку по правилам Windows (CommandLineToArgvW).
pub fn join_args(args: &[String]) -> String {
    let mut out = String::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        quote_arg(arg, &mut out);
    }
    out
}

fn quote_arg(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut slashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn system_root() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())
}

/// Консольным программам (cmd) не показывать окно; на оконные программы не влияет.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Ключ процесса, чьё окно сейчас активно: имя exe без расширения, в нижнем регистре
/// (как `processes::process_key`).
pub fn foreground_key() -> Option<String> {
    use windows_sys::Win32::System::Threading::{
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let h = OwnedHandle(h);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = path.rsplit('\\').next().unwrap_or(&path).to_lowercase();
        Some(
            name.strip_suffix(".exe")
                .map(str::to_string)
                .unwrap_or(name),
        )
    }
}

/// Короткий системный звук: в игре слышно, что замер начался или закончился.
pub fn beep(done: bool) {
    use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_OK};
    unsafe { MessageBeep(if done { MB_ICONASTERISK } else { MB_OK }) };
}

/// Счётчик высокого разрешения (те же единицы, что TimeInQPC у PresentMon) и его частота.
pub fn qpc_now() -> i64 {
    let mut v = 0i64;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceCounter(&mut v) };
    v
}

pub fn qpc_freq() -> i64 {
    let mut v = 0i64;
    unsafe { windows_sys::Win32::System::Performance::QueryPerformanceFrequency(&mut v) };
    v.max(1)
}

/// Запускает программу с правами обычного пользователя, даже если UpFPS запущена
/// от администратора.
pub fn spawn_unelevated(exe: &str, args: &[String], cwd: Option<&str>) -> Result<(), String> {
    spawn_raw(exe, &join_args(args), cwd)
}

/// Открывает приложение из Microsoft Store по его ID, как это делает сама Windows.
/// Создать процесс explorer.exe напрямую на этом ПК не дают («Отказано в доступе»),
/// поэтому через `cmd /c start`: он вызывает ShellExecute в обычном контексте пользователя.
pub fn open_store_app(aumid: &str) -> Result<(), String> {
    // ID вида `Издатель.Пакет_хеш!Приложение`. Пропускаем только безопасные символы,
    // чтобы в командную строку cmd не попало ничего лишнего.
    if aumid.is_empty()
        || !aumid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-!".contains(c))
    {
        return Err(crate::i18n::tr("недопустимый ID приложения").into());
    }
    let cmd = format!("{}\\System32\\cmd.exe", system_root());
    spawn_raw(
        &cmd,
        &format!("/c start \"\" \"shell:AppsFolder\\{aumid}\""),
        None,
    )
}

/// `raw_args` — уже собранная строка аргументов.
fn spawn_raw(exe: &str, raw_args: &str, cwd: Option<&str>) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    if !is_elevated() {
        let mut cmd = std::process::Command::new(exe);
        if !raw_args.is_empty() {
            cmd.raw_arg(raw_args);
        }
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        cmd.creation_flags(CREATE_NO_WINDOW);
        return cmd.spawn().map(|_| ()).map_err(|e| e.to_string());
    }

    // От администратора: берём токен Проводника — как у программ, запущенных с рабочего стола.

    use windows_sys::Win32::Security::{
        DuplicateTokenEx, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
        TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TokenPrimary,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessWithTokenW, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
        STARTUPINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

    unsafe {
        let shell = GetShellWindow();
        if shell.is_null() {
            return Err(crate::i18n::tr("Проводник не запущен").into());
        }
        let mut shell_pid = 0u32;
        GetWindowThreadProcessId(shell, &mut shell_pid);
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, shell_pid);
        if proc.is_null() {
            return Err(crate::i18n::tr("нет доступа к Проводнику").into());
        }
        let proc = OwnedHandle(proc);

        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(proc.0, TOKEN_DUPLICATE, &mut token) == 0 {
            return Err(crate::i18n::tr("нет доступа к токену Проводника").into());
        }
        let token = OwnedHandle(token);

        let mut primary: HANDLE = std::ptr::null_mut();
        let access = TOKEN_QUERY
            | TOKEN_DUPLICATE
            | TOKEN_ASSIGN_PRIMARY
            | TOKEN_ADJUST_DEFAULT
            | TOKEN_ADJUST_SESSIONID;
        if DuplicateTokenEx(
            token.0,
            access,
            std::ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        ) == 0
        {
            return Err(crate::i18n::tr("не удалось скопировать токен").into());
        }
        let primary = OwnedHandle(primary);

        // Путь к программе всегда в кавычках: в нём бывают пробелы.
        let mut cmdline = wide(&format!("\"{exe}\" {raw_args}"));
        let cwd_w = cwd.map(wide);
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

        let ok = CreateProcessWithTokenW(
            primary.0,
            0,
            std::ptr::null(),
            cmdline.as_mut_ptr(),
            CREATE_NO_WINDOW,
            std::ptr::null(),
            cwd_w.as_ref().map_or(std::ptr::null(), |w| w.as_ptr()),
            &si,
            &mut pi,
        );
        if ok == 0 {
            return Err(crate::trf!("ошибка запуска {code}", code = GetLastError()));
        }
        drop(OwnedHandle(pi.hThread));
        drop(OwnedHandle(pi.hProcess));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_app_id_is_checked() {
        assert!(open_store_app("bad\" & calc").is_err());
        assert!(open_store_app("").is_err());
    }

    #[test]
    fn cmdline_quoting() {
        let args = vec![
            "-autostart".to_string(),
            r"C:\Program Files\x".to_string(),
            "say \"hi\"".to_string(),
            "end\\".to_string(),
            "dir with space\\".to_string(),
            String::new(),
        ];
        assert_eq!(
            join_args(&args),
            r#"-autostart "C:\Program Files\x" "say \"hi\"" end\ "dir with space\\" """#
        );
    }
}
