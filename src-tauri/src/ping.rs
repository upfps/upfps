//! Пинг до игровых серверов: обычный ICMP-запрос (как `ping` в командной строке)
//! до ретрансляторов Valve, через которые идут CS2 и Dota 2.
//! Прав администратора не нужно, в игру ничего не встраивается.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;

use crate::i18n::{tk, tr};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};

const TICK: Duration = Duration::from_secs(5);
const TIMEOUT_MS: u32 = 1000;
/// Сколько последних замеров помнить: показываем медиану, чтобы цифра не прыгала.
const HISTORY: usize = 6;

struct Region {
    id: &'static str,
    name: &'static str,
    /// Несколько адресов: если какой-то перестанет отвечать, пингуем следующий.
    hosts: &'static [[u8; 4]],
}

/// Ближайшие к России и СНГ регионы Valve. Адреса — из официального списка ретрансляторов
/// (api.steampowered.com, ISteamApps/GetSDRConfig, appid 730), декабрь 2026.
const REGIONS: &[Region] = &[
    Region {
        id: "sto",
        name: tk("Стокгольм"),
        hosts: &[
            [162, 254, 198, 41],
            [155, 133, 252, 37],
            [162, 254, 198, 42],
            [155, 133, 252, 38],
        ],
    },
    Region {
        id: "waw",
        name: tk("Варшава"),
        hosts: &[
            [155, 133, 230, 100],
            [155, 133, 230, 101],
            [155, 133, 230, 102],
        ],
    },
    Region {
        id: "fra",
        name: tk("Франкфурт"),
        hosts: &[
            [155, 133, 226, 68],
            [155, 133, 226, 70],
            [155, 133, 226, 72],
        ],
    },
    Region {
        id: "vie",
        name: tk("Вена"),
        hosts: &[[146, 66, 155, 66], [146, 66, 155, 67], [146, 66, 155, 68]],
    },
    Region {
        id: "ams",
        name: tk("Амстердам"),
        hosts: &[
            [155, 133, 248, 36],
            [155, 133, 248, 37],
            [155, 133, 248, 40],
        ],
    },
];

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RegionPing {
    pub id: &'static str,
    pub name: &'static str,
    /// Медиана последних ответов, мс. `None` — сервер не ответил ни разу.
    pub ms: Option<u32>,
    /// Потери пакетов за последние замеры, %.
    pub loss: u8,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct PingStatus {
    pub regions: Vec<RegionPing>,
    /// Регион с самым низким пингом — его и показываем в трее.
    pub best: Option<RegionPing>,
}

impl PingStatus {
    /// Названия регионов хранятся по-русски (это ключи словаря) и переводятся при выдаче:
    /// так после смены языка они сразу на новом.
    fn localized(mut self) -> Self {
        for r in self.regions.iter_mut().chain(self.best.iter_mut()) {
            r.name = tr(r.name);
        }
        self
    }
}

#[derive(Default)]
pub struct PingState {
    status: Mutex<PingStatus>,
}

impl PingState {
    pub fn best(&self) -> Option<RegionPing> {
        self.status.lock().ok()?.best.clone()
    }
}

/// Один эхо-запрос. Возвращает время ответа в мс.
fn echo(ip: [u8; 4], timeout_ms: u32) -> Option<u32> {
    struct Icmp(windows_sys::Win32::Foundation::HANDLE);
    impl Drop for Icmp {
        fn drop(&mut self) {
            unsafe { IcmpCloseHandle(self.0) };
        }
    }

    let data = *b"UpFPS ping";
    // Буфер выровнен под структуру ответа: ответ + данные + место под ICMP-ошибку.
    let mut buf = [0u64; 16];
    const _: () = assert!(size_of::<ICMP_ECHO_REPLY>() + 10 + 8 <= 16 * 8);
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let h = Icmp(h);
        // Адрес в сетевом порядке байт: a.b.c.d лежат в памяти как есть.
        let addr = u32::from_ne_bytes(ip);
        let n = IcmpSendEcho(
            h.0,
            addr,
            data.as_ptr().cast(),
            data.len() as u16,
            std::ptr::null(),
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            timeout_ms,
        );
        if n == 0 {
            return None;
        }
        let reply = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
        // 0 — IP_SUCCESS; остальное — «узел недоступен», «превышен TTL» и т. п.
        (reply.Status == 0).then_some(reply.RoundTripTime)
    }
}

fn median(samples: &VecDeque<Option<u32>>) -> Option<u32> {
    let mut ok: Vec<u32> = samples.iter().flatten().copied().collect();
    if ok.is_empty() {
        return None;
    }
    ok.sort_unstable();
    Some(ok[ok.len() / 2])
}

fn summarize(history: &[VecDeque<Option<u32>>]) -> PingStatus {
    let regions: Vec<RegionPing> = REGIONS
        .iter()
        .zip(history)
        .map(|(r, h)| {
            let lost = h.iter().filter(|s| s.is_none()).count();
            RegionPing {
                id: r.id,
                name: r.name,
                ms: median(h),
                loss: if h.is_empty() {
                    0
                } else {
                    (lost * 100 / h.len()) as u8
                },
            }
        })
        .collect();
    let best = regions
        .iter()
        .filter(|r| r.ms.is_some())
        .min_by_key(|r| r.ms)
        .cloned();
    PingStatus { regions, best }
}

/// Фоновый замер раз в 5 секунд: все регионы параллельно, по одному пакету.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut history: Vec<VecDeque<Option<u32>>> = vec![VecDeque::new(); REGIONS.len()];
        // С какого адреса региона начинать: при потере переходим к следующему.
        let mut cursor = vec![0usize; REGIONS.len()];
        loop {
            let results: Vec<Option<u32>> = std::thread::scope(|s| {
                let handles: Vec<_> = REGIONS
                    .iter()
                    .zip(&cursor)
                    .map(|(r, &c)| s.spawn(move || echo(r.hosts[c % r.hosts.len()], TIMEOUT_MS)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().ok().flatten())
                    .collect()
            });
            for (i, res) in results.into_iter().enumerate() {
                if res.is_none() {
                    cursor[i] += 1;
                }
                let h = &mut history[i];
                h.push_back(res);
                if h.len() > HISTORY {
                    h.pop_front();
                }
            }
            let status = summarize(&history);
            if let Some(state) = app.try_state::<PingState>() {
                *state.status.lock().unwrap() = status.clone();
            }
            let _ = app.emit("ping", &status.localized());
            crate::tray::refresh_tooltip(&app);
            std::thread::sleep(TICK);
        }
    });
}

#[tauri::command]
pub fn ping_status(state: tauri::State<'_, PingState>) -> PingStatus {
    state
        .status
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
        .localized()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_ignores_losses() {
        let h: VecDeque<Option<u32>> = [Some(40), None, Some(30), Some(90), None].into();
        assert_eq!(median(&h), Some(40));
        assert_eq!(median(&VecDeque::from([None, None])), None);
    }

    #[test]
    fn best_region_is_lowest_reachable() {
        let mut history = vec![VecDeque::new(); REGIONS.len()];
        history[0].push_back(Some(55));
        history[1].push_back(None);
        history[2].push_back(Some(34));
        let s = summarize(&history);
        assert_eq!(s.best.as_ref().map(|b| b.id), Some("fra"));
        assert_eq!(s.regions[1].loss, 100);
        assert_eq!(s.regions[3].ms, None);
    }

    /// Живой пинг (нужна сеть): `cargo test live_echo -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_echo() {
        for r in REGIONS {
            eprintln!("{} {:?}", r.name, echo(r.hosts[0], TIMEOUT_MS));
        }
    }
}
