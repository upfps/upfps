//! Службы Windows: узнать состояние, остановить или запустить, поменять тип запуска (через SCM, без PowerShell).

use windows_sys::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT,
    SERVICE_CONTROL_STOP, SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_STATUS, SERVICE_STOPPED, StartServiceW,
};

use crate::i18n::{tk, tr};

pub const AUTO_START: u32 = 2;
pub const DISABLED: u32 = 4;

const SERVICE_CHANGE_CONFIG: u32 = 0x0002;
const SERVICE_START: u32 = 0x0010;
const SERVICE_STOP: u32 = 0x0020;

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: ручка из OpenSCManagerW/OpenServiceW, закрываем один раз.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// Only OpenServiceW can confirm absence. An SCM or access error is not absence.
fn try_open(name: &str, access: u32) -> Result<Option<Handle>, String> {
    let n = wide(name);
    // SAFETY: строки с нулём в конце; ручки закрывает Drop.
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            let e = std::io::Error::last_os_error();
            return Err(crate::trf!("нет доступа к службам Windows ({e})", e));
        }
        let scm = Handle(scm);
        let h = OpenServiceW(scm.0, n.as_ptr(), access);
        if h.is_null() {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_SERVICE_DOES_NOT_EXIST as i32) {
                return Ok(None);
            }
            return Err(if e.raw_os_error() == Some(5) {
                tr("нужны права администратора").into()
            } else {
                crate::trf!("служба {name}: {e}", name, e)
            });
        }
        Ok(Some(Handle(h)))
    }
}

fn open(name: &str, access: u32) -> Result<Handle, String> {
    try_open(name, access)?.ok_or_else(|| {
        let e = std::io::Error::from_raw_os_error(ERROR_SERVICE_DOES_NOT_EXIST as i32);
        crate::trf!("служба {name}: {e}", name, e)
    })
}

pub fn exists(name: &str) -> Result<bool, String> {
    Ok(try_open(name, SERVICE_QUERY_STATUS)?.is_some())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    pub running: bool,
    /// 2 — автоматически, 3 — вручную, 4 — отключена.
    pub start_type: u32,
}

/// Состояние службы. `None` также возможно при ошибке чтения. Для установки используйте `exists`.
pub fn query(name: &str) -> Option<State> {
    let h = open(name, SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG).ok()?;
    // SAFETY: буферы нужного размера живут до конца вызовов.
    unsafe {
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        if QueryServiceStatus(h.0, &mut st) == 0 {
            return None;
        }
        let mut buf = vec![0u64; 1024]; // 8 КБ: конфигурация со строками
        let mut need = 0u32;
        let cfg = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        if QueryServiceConfigW(h.0, cfg, (buf.len() * 8) as u32, &mut need) == 0 {
            return None;
        }
        Some(State {
            running: st.dwCurrentState != SERVICE_STOPPED,
            start_type: (*cfg).dwStartType,
        })
    }
}

/// Ставит тип запуска (`None` — не менять) и останавливает или запускает службу.
/// Ждёт до 10 с, пока она остановится или запустится.
pub fn set(name: &str, start_type: Option<u32>, run: bool) -> Result<(), String> {
    let h = open(
        name,
        SERVICE_CHANGE_CONFIG | SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS,
    )?;
    // Код ошибки берём до перевода: перевод не должен сбить последнюю ошибку Windows.
    let err = |what: &'static str| {
        let e = std::io::Error::last_os_error();
        format!("{}: {e}", tr(what))
    };
    // SAFETY: ручка открыта с нужными правами; необязательные параметры — нулевые указатели.
    unsafe {
        if let Some(start_type) = start_type
            && ChangeServiceConfigW(
                h.0,
                SERVICE_NO_CHANGE,
                start_type,
                SERVICE_NO_CHANGE,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
            ) == 0
        {
            return Err(err(tk("не удалось изменить запуск службы")));
        }
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        QueryServiceStatus(h.0, &mut st);
        if run && st.dwCurrentState == SERVICE_STOPPED {
            if StartServiceW(h.0, 0, std::ptr::null()) == 0 {
                return Err(err(tk("не удалось запустить службу")));
            }
        } else if !run
            && st.dwCurrentState != SERVICE_STOPPED
            && ControlService(h.0, SERVICE_CONTROL_STOP, &mut st) == 0
        {
            return Err(err(tk("не удалось остановить службу")));
        }
        let want = if run {
            SERVICE_RUNNING
        } else {
            SERVICE_STOPPED
        };
        for _ in 0..50 {
            QueryServiceStatus(h.0, &mut st);
            if st.dwCurrentState == want {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    Err(if run {
        tr("служба не запустилась за 10 с").into()
    } else {
        tr("служба не остановилась за 10 с").into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_needs_no_config_query() {
        assert_eq!(exists("EventLog"), Ok(true));
        assert_eq!(exists("UpFPS-нет-такой-службы"), Ok(false));
    }

    #[test]
    fn query_known_and_missing() {
        // Служба журнала событий есть всегда.
        assert!(query("EventLog").is_some_and(|s| s.running));
        assert!(query("UpFPS-нет-такой-службы").is_none());
    }
}
