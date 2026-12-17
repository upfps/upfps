//! VPN FANTOMAS: ссылка-ключ из бота → подписка (готовые конфиги xray) → подключение.
//!
//! Два режима:
//! - «Только программы» — xray слушает HTTP/SOCKS на 127.0.0.1, Windows получает системный прокси.
//!   Через VPN идут браузеры и программы, которые слушаются настроек Windows; игры — напрямую.
//! - «Весь компьютер» — TUN (wintun): через VPN идёт всё. Игры, античиты и Steam по желанию — мимо VPN
//!   (правило xray `process`), чтобы не рос пинг.
//!
//! Подписка — JSON-массив готовых конфигов xray, адреса серверов — только из неё. Каждое изменение откатывается: исходные настройки прокси
//! пишутся в `vpn-session.json` до изменения и возвращаются при отключении, выходе из UpFPS или после сбоя
//! (при следующем запуске).

use std::fs::File;
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

use crate::gamemode::GameMode;
use crate::i18n::tr;
use crate::winutil;

/// Подписку обновляем раз в 4 часа: список серверов меняется.
const REFRESH_EVERY: Duration = Duration::from_secs(4 * 3600);
/// С этих портов ищем свободные для локального прокси.
const PORT_FROM: u16 = 10870;
const DIRECT_TAG: &str = "upfps-direct";
/// Адрес для проверки, что через VPN есть интернет (отвечает пустым 204).
const CHECK_URL: &str = "https://www.gstatic.com/generate_204";
/// Заглушка панели вместо серверов, когда устройств больше, чем разрешает тариф (текст сервера).
const DEVICE_LIMIT: &str = "лимит устройств"; // i18n: нет

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn user_agent() -> String {
    format!("UpFPS/{}", env!("CARGO_PKG_VERSION"))
}

// ---------- HTTP (WinHTTP: TLS и сертификаты — от Windows) ----------

/// Ещё пользуется `leaderboard` (отправка замера в рейтинг по кнопке).
pub(crate) mod http {
    use crate::i18n::tr;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    pub struct Resp {
        pub status: u32,
        pub headers: String,
        pub body: Vec<u8>,
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: дескриптор получен от WinHTTP и закрывается один раз.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn fail(step: &str) -> String {
        // SAFETY: просто читаем код последней ошибки потока.
        let code = unsafe { GetLastError() };
        match code {
            12002 => tr("сервер не ответил вовремя").into(),
            12007 => tr("адрес сервера не найден — проверь интернет").into(),
            12029 | 12030 => tr("не удалось подключиться к серверу").into(),
            12175 | 12038 | 12045 => tr("не удалось установить защищённое соединение").into(),
            _ => crate::trf!("ошибка сети ({step}: {code})", step, code),
        }
    }

    /// `proxy` — `127.0.0.1:порт`, чтобы сходить через наш же VPN; иначе напрямую, мимо системного прокси.
    pub fn get(
        url: &str,
        ua: &str,
        headers: &[(&str, String)],
        proxy: Option<&str>,
        timeout_ms: i32,
    ) -> Result<Resp, String> {
        request("GET", url, ua, headers, &[], proxy, timeout_ms)
    }

    /// `body` уходит как есть (заголовок Content-Type задаёт вызывающий).
    pub fn request(
        method: &str,
        url: &str,
        ua: &str,
        headers: &[(&str, String)],
        body: &[u8],
        proxy: Option<&str>,
        timeout_ms: i32,
    ) -> Result<Resp, String> {
        let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(tr("ссылка должна начинаться с https://").into());
        };
        let (hostport, path) = match rest.find(['/', '?']) {
            Some(i) if rest[i..].starts_with('?') => (&rest[..i], format!("/{}", &rest[i..])),
            Some(i) => (&rest[..i], rest[i..].to_string()),
            None => (rest, "/".to_string()),
        };
        let (host, port) = match hostport.rsplit_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse().unwrap_or(443)),
            _ => (hostport, if secure { 443 } else { 80 }),
        };
        if host.is_empty() {
            return Err(tr("в ссылке нет адреса сервера").into());
        }
        let ua_w = w(ua);
        let host_w = w(host);
        let verb = w(method);
        let path_w = w(&path);
        let extra: String = headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}\r\n"))
            .collect();
        let extra_w = w(&extra);
        // SAFETY: все строки живут до конца функции, дескрипторы закрывает `H`.
        unsafe {
            let session = match proxy {
                Some(p) => {
                    let pw = w(p);
                    let bypass = w("<local>");
                    H(WinHttpOpen(
                        ua_w.as_ptr(),
                        WINHTTP_ACCESS_TYPE_NAMED_PROXY,
                        pw.as_ptr(),
                        bypass.as_ptr(),
                        0,
                    ))
                }
                None => H(WinHttpOpen(
                    ua_w.as_ptr(),
                    WINHTTP_ACCESS_TYPE_NO_PROXY,
                    null(),
                    null(),
                    0,
                )),
            };
            if session.0.is_null() {
                return Err(fail("open"));
            }
            WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
            let conn = H(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
            if conn.0.is_null() {
                return Err(fail("connect"));
            }
            let flags = if secure { WINHTTP_FLAG_SECURE } else { 0 };
            let req = H(WinHttpOpenRequest(
                conn.0,
                verb.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                flags,
            ));
            if req.0.is_null() {
                return Err(fail("request"));
            }
            let hdr = if extra.is_empty() {
                null()
            } else {
                extra_w.as_ptr()
            };
            let (data, size) = if body.is_empty() {
                (null(), 0)
            } else {
                (body.as_ptr().cast(), body.len() as u32)
            };
            if WinHttpSendRequest(req.0, hdr, u32::MAX, data, size, size, 0) == 0 {
                return Err(fail("send"));
            }
            if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
                return Err(fail("receive"));
            }
            let mut status: u32 = 0;
            let mut len: u32 = 4;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut len,
                null_mut(),
            );
            let mut size: u32 = 0;
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                null(),
                null_mut(),
                &mut size,
                null_mut(),
            );
            let mut buf = vec![0u16; size as usize / 2 + 1];
            let headers = if size > 0
                && WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_RAW_HEADERS_CRLF,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut size,
                    null_mut(),
                ) != 0
            {
                String::from_utf16_lossy(&buf[..size as usize / 2])
            } else {
                String::new()
            };
            let mut body = Vec::new();
            loop {
                let mut avail: u32 = 0;
                if WinHttpQueryDataAvailable(req.0, &mut avail) == 0 {
                    return Err(fail("read"));
                }
                if avail == 0 {
                    break;
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read: u32 = 0;
                if WinHttpReadData(req.0, chunk.as_mut_ptr().cast(), avail, &mut read) == 0 {
                    return Err(fail("read"));
                }
                chunk.truncate(read as usize);
                body.extend_from_slice(&chunk);
                if body.len() > 16 << 20 {
                    return Err(tr("слишком большой ответ сервера").into());
                }
            }
            Ok(Resp {
                status,
                headers,
                body,
            })
        }
    }
}

// ---------- системный прокси Windows (WinINet: так его видят браузеры и программы) ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConf {
    flags: u32,
    server: String,
    bypass: String,
    autoconfig: String,
}

mod sysproxy {
    use super::ProxyConf;
    use crate::i18n::tr;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Networking::WinInet::*;

    const OPT_PER_CONNECTION: u32 = 75;
    const OPT_SETTINGS_CHANGED: u32 = 39;
    const OPT_REFRESH: u32 = 37;
    const PER_CONN_FLAGS: u32 = 1;
    const PER_CONN_PROXY_SERVER: u32 = 2;
    const PER_CONN_PROXY_BYPASS: u32 = 3;
    const PER_CONN_AUTOCONFIG_URL: u32 = 4;
    pub const TYPE_DIRECT: u32 = 1;
    pub const TYPE_PROXY: u32 = 2;

    fn empty(option: u32) -> INTERNET_PER_CONN_OPTIONW {
        INTERNET_PER_CONN_OPTIONW {
            dwOption: option as _,
            Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: 0 },
        }
    }

    /// Текущие настройки прокси пользователя (подключение по сети, LAN).
    pub fn read() -> Result<ProxyConf, String> {
        let mut opts = [
            empty(PER_CONN_FLAGS),
            empty(PER_CONN_PROXY_SERVER),
            empty(PER_CONN_PROXY_BYPASS),
            empty(PER_CONN_AUTOCONFIG_URL),
        ];
        let mut list = INTERNET_PER_CONN_OPTION_LISTW {
            dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
            pszConnection: null_mut(),
            dwOptionCount: opts.len() as u32,
            dwOptionError: 0,
            pOptions: opts.as_mut_ptr(),
        };
        let mut size = list.dwSize;
        // SAFETY: список и массив опций живут до конца функции; строки, что вернула Windows, освобождаем GlobalFree.
        unsafe {
            if InternetQueryOptionW(
                null(),
                OPT_PER_CONNECTION,
                (&mut list as *mut INTERNET_PER_CONN_OPTION_LISTW).cast(),
                &mut size,
            ) == 0
            {
                return Err(tr("не удалось прочитать настройки прокси Windows").into());
            }
            let take = |o: &INTERNET_PER_CONN_OPTIONW| -> String {
                let p = o.Value.pszValue;
                if p.is_null() {
                    return String::new();
                }
                let len = (0..).take_while(|&i| *p.add(i) != 0).count();
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                GlobalFree(p.cast());
                s
            };
            Ok(ProxyConf {
                flags: opts[0].Value.dwValue,
                server: take(&opts[1]),
                bypass: take(&opts[2]),
                autoconfig: take(&opts[3]),
            })
        }
    }

    pub fn apply(c: &ProxyConf) -> Result<(), String> {
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let mut server = wide(&c.server);
        let mut bypass = wide(&c.bypass);
        let mut auto = wide(&c.autoconfig);
        let mut opts = [
            INTERNET_PER_CONN_OPTIONW {
                dwOption: PER_CONN_FLAGS as _,
                Value: INTERNET_PER_CONN_OPTIONW_0 { dwValue: c.flags },
            },
            INTERNET_PER_CONN_OPTIONW {
                dwOption: PER_CONN_PROXY_SERVER as _,
                Value: INTERNET_PER_CONN_OPTIONW_0 {
                    pszValue: server.as_mut_ptr(),
                },
            },
            INTERNET_PER_CONN_OPTIONW {
                dwOption: PER_CONN_PROXY_BYPASS as _,
                Value: INTERNET_PER_CONN_OPTIONW_0 {
                    pszValue: bypass.as_mut_ptr(),
                },
            },
            INTERNET_PER_CONN_OPTIONW {
                dwOption: PER_CONN_AUTOCONFIG_URL as _,
                Value: INTERNET_PER_CONN_OPTIONW_0 {
                    pszValue: auto.as_mut_ptr(),
                },
            },
        ];
        let list = INTERNET_PER_CONN_OPTION_LISTW {
            dwSize: size_of::<INTERNET_PER_CONN_OPTION_LISTW>() as u32,
            pszConnection: null_mut(),
            dwOptionCount: opts.len() as u32,
            dwOptionError: 0,
            pOptions: opts.as_mut_ptr(),
        };
        // SAFETY: строки и массив опций живут до конца вызова.
        unsafe {
            if InternetSetOptionW(
                null(),
                OPT_PER_CONNECTION,
                (&list as *const INTERNET_PER_CONN_OPTION_LISTW).cast(),
                list.dwSize,
            ) == 0
            {
                return Err(tr("не удалось поменять настройки прокси Windows").into());
            }
            // Сообщаем программам, что настройки поменялись.
            InternetSetOptionW(null(), OPT_SETTINGS_CHANGED, null(), 0);
            InternetSetOptionW(null(), OPT_REFRESH, null(), 0);
        }
        Ok(())
    }
}

/// Локальные адреса и сеть дома — всегда напрямую.
const BYPASS: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;\
172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;169.254.*;<local>";

fn our_proxy(http_port: u16) -> ProxyConf {
    ProxyConf {
        flags: sysproxy::TYPE_DIRECT | sysproxy::TYPE_PROXY,
        server: format!("127.0.0.1:{http_port}"),
        bypass: BYPASS.into(),
        autoconfig: String::new(),
    }
}

// ---------- устройство ----------

/// Стабильный номер этого ПК для лимита устройств: хэш MachineGuid Windows (сам GUID не отправляем).
fn hwid() -> String {
    let guid: String = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Cryptography")
        .and_then(|k| k.get_value("MachineGuid"))
        .unwrap_or_default();
    let seed = if guid.is_empty() {
        computer_name()
    } else {
        guid
    };
    Sha256::digest(format!("upfps-hwid:{seed}").as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn computer_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "ПК".into()) // i18n: нет (имя устройства для бота)
}

/// Под этим именем пользователь увидит устройство в боте (Меню → Мои устройства).
fn device_model() -> String {
    format!("UpFPS {}", computer_name())
}

fn os_version() -> String {
    let Ok(k) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
    else {
        return "10.0".into();
    };
    let major: u32 = k.get_value("CurrentMajorVersionNumber").unwrap_or(10);
    let minor: u32 = k.get_value("CurrentMinorVersionNumber").unwrap_or(0);
    let build: String = k.get_value("CurrentBuildNumber").unwrap_or_default();
    let ubr: u32 = k.get_value("UBR").unwrap_or(0);
    format!("{major}.{minor}.{build}.{ubr}")
}

// ---------- подписка ----------

#[derive(Serialize, Deserialize, Clone)]
struct Server {
    name: String,
    config: Value,
}

struct Fetched {
    servers: Vec<Server>,
    expire: Option<u64>,
}

/// Протоколы настоящих серверов (у заглушек «лимит исчерпан» их нет).
const PROXY_PROTOCOLS: &[&str] = &[
    "vless",
    "vmess",
    "trojan",
    "shadowsocks",
    "hysteria",
    "hysteria2",
    "wireguard",
    "socks",
    "http",
];

fn has_proxy(cfg: &Value) -> bool {
    cfg.get("outbounds")
        .and_then(Value::as_array)
        .is_some_and(|o| {
            o.iter().any(|ob| {
                ob.get("protocol")
                    .and_then(Value::as_str)
                    .is_some_and(|p| PROXY_PROTOCOLS.contains(&p))
            })
        })
}

/// `subscription-userinfo: upload=0; download=1; total=0; expire=1767225600` → срок в мс.
fn parse_expire(headers: &str) -> Option<u64> {
    let line = headers
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("subscription-userinfo:"))?;
    let secs: u64 = line
        .split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim().to_ascii_lowercase().ends_with("expire"))?
        .1
        .trim()
        .parse()
        .ok()?;
    (secs > 0).then_some(secs * 1000)
}

fn parse_subscription(body: &[u8], headers: &str) -> Result<Fetched, String> {
    let v: Value = serde_json::from_slice(body)
        .map_err(|_| tr("Сервер прислал не настройки VPN. Проверь, что ссылка — из бота, или напиши в поддержку бота.").to_string())?;
    let list: Vec<Value> = match v {
        Value::Array(a) => a,
        obj @ Value::Object(_) => vec![obj],
        _ => Vec::new(),
    };
    let all: Vec<Server> = list
        .into_iter()
        .map(|c| {
            let name = c
                .get("remarks")
                .and_then(Value::as_str)
                // Имя хранится и сверяется при выборе — не переводим; экран переводит сам (t()).
                .unwrap_or("Сервер") // i18n: нет
                .trim()
                .to_string();
            Server { name, config: c }
        })
        .collect();
    if let Some(s) = all
        .iter()
        .find(|s| s.name.to_lowercase().contains(DEVICE_LIMIT))
    {
        return Err(crate::trf!(
            "{name} Освободи место: в боте «Меню → Мои устройства» удали ненужное устройство или смени тариф.",
            name = s.name
        ));
    }
    let servers: Vec<Server> = all
        .iter()
        .filter(|s| has_proxy(&s.config))
        .cloned()
        .collect();
    if servers.is_empty() {
        return Err(match all.first() {
            Some(s) => crate::trf!(
                "Сервер подписки сообщает: «{name}». Проверь подписку в боте.",
                name = s.name
            ),
            None => {
                tr("В подписке нет серверов. Возможно, она закончилась — продли в боте.").into()
            }
        });
    }
    Ok(Fetched {
        servers,
        expire: parse_expire(headers),
    })
}

fn fetch(link: &str, proxy: Option<&str>) -> Result<Fetched, String> {
    let headers = [
        ("x-hwid", hwid()),
        ("x-device-os", "Windows".to_string()),
        ("x-ver-os", os_version()),
        ("x-device-model", device_model()),
        ("Accept", "application/json".to_string()),
    ];
    let resp = http::get(link, &user_agent(), &headers, proxy, 20_000)
        .map_err(|e| crate::trf!("Подписка не загрузилась: {e}", e))?;
    match resp.status {
        200 => parse_subscription(&resp.body, &resp.headers),
        404 => Err(tr("Ключ не найден. Скопируй ссылку из бота заново.").into()),
        403 => Err(tr("Сервер отказал в доступе. Проверь подписку в боте.").into()),
        s => Err(crate::trf!(
            "Сервер подписки ответил ошибкой {s}. Попробуй позже.",
            s
        )),
    }
}

/// Ссылку берём как есть; приставку «добавить в приложение» (`…://add/https://…`) убираем.
fn clean_link(raw: &str) -> Result<String, String> {
    let mut s = raw
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '<' || c == '>')
        .to_string();
    for prefix in [
        "happ://add/",
        "v2raytun://import/",
        "karing://install-config?url=",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    if !s.starts_with("https://") || s.len() < 12 || s.contains(char::is_whitespace) {
        return Err(tr(
            "Это не похоже на ключ. Скопируй из бота ссылку целиком — она начинается с https://",
        )
        .into());
    }
    Ok(s)
}

/// `https://sub.example.com/AbCd…xyz1` → `sub.example.com/…xyz1` (ключ целиком на экран не выводим).
fn link_hint(link: &str) -> String {
    let rest = link.trim_start_matches("https://");
    let host = rest.split('/').next().unwrap_or(rest);
    let tail: String = rest
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{host}/…{tail}")
}

// ---------- конфиг xray ----------

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    /// Только программы: системный прокси.
    #[default]
    Proxy,
    /// Весь компьютер: TUN.
    Tun,
}

/// Игры и всё, что рядом с ними, — для режима «Весь компьютер» с «играми мимо VPN».
/// Xray сравнивает имена с учётом регистра, поэтому есть и точные имена exe, и ключи в нижнем регистре.
const GAME_EXES: &[&str] = &[
    "cs2",
    "dota2",
    "deadlock",
    "aces",
    "RustClient",
    "GTA5",
    "GTA5_Enhanced",
    "PlayGTAV",
    "VALORANT-Win64-Shipping",
    "FortniteClient-Win64-Shipping",
    "TslGame",
    "r5apex",
    "r5apex_dx12",
    "cod",
    "EscapeFromTarkov",
    "League of Legends",
    "Overwatch",
    "RainbowSix",
    "RainbowSix_Vulkan",
    "WorldOfTanks",
    "Stalker2-Win64-Shipping",
    "DeadByDaylight-Win64-Shipping",
    "Marvel-Win64-Shipping",
    "eldenring",
    "Cyberpunk2077",
    "helldivers2",
    "GenshinImpact",
    "Wow",
    "PathOfExile_x64",
    "LOSTARK",
    "RobloxPlayerBeta",
    // античиты: с VPN они иногда ругаются
    "vgc",
    "vgtray",
    "EasyAntiCheat",
    "EasyAntiCheat_EOS",
    "BEService",
    "BEService_x64",
    "FACEIT",
    "FaceitService",
    // лаунчеры: загрузки игр не должны тратить трафик VPN
    "steam",
    "steamwebhelper",
    "steamservice",
    "EpicGamesLauncher",
    "RiotClientServices",
    "Battle.net",
    "Agent",
    // лаунчеры RP-проектов GTA V (RMRP просит играть без VPN)
    "Majestic Launcher",
    "majestic-webengine",
    "RMRP",
];

/// Путь как в Windows (с настоящим регистром букв): xray сравнивает пути с учётом регистра.
fn real_dir(p: &Path) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?;
    let s = c
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/");
    Some(if s.ends_with('/') { s } else { format!("{s}/") })
}

fn direct_processes(app: &AppHandle) -> Vec<String> {
    let mut v: Vec<String> = GAME_EXES.iter().map(|s| s.to_string()).collect();
    if let Some(gm) = app.try_state::<GameMode>() {
        v.extend(gm.list_keys());
    }
    let mut dirs: Vec<PathBuf> = crate::games::steam_libraries()
        .into_iter()
        .map(|l| l.join("steamapps").join("common"))
        .collect();
    dirs.extend(
        [
            r"C:\Program Files\Epic Games",
            r"C:\Riot Games",
            r"C:\Program Files\Riot Vanguard",
            r"C:\Program Files (x86)\Steam",
        ]
        .iter()
        .map(PathBuf::from),
    );
    // FiveM: в имени процесса игры номер сборки — правило по папке. Majestic и RMRP — их папки.
    if let Some(l) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        dirs.push(l.join("FiveM").join("FiveM.app"));
        for d in [
            "MajesticLauncher",
            "MajesticLauncherGLOBAL",
            "MajesticLauncherEU",
            "RMRP",
            "RMRP-Game",
            "rmrp-launcher",
        ] {
            dirs.push(l.join(d));
        }
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        dirs.push(
            PathBuf::from(a)
                .join("majestic-launcher")
                .join("Multiplayer"),
        );
    }
    dirs.push(PathBuf::from(r"C:\RMRP"));
    v.extend(dirs.iter().filter_map(|d| real_dir(d)));
    v.sort();
    v.dedup();
    v
}

const PRIVATE_NETS: &[&str] = &[
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "100.64.0.0/10",
    "224.0.0.0/4",
    "255.255.255.255/32",
    "fc00::/7",
    "fe80::/10",
    "::1/128",
];

/// Конфиг сервера из подписки + наши входы и правила. `direct` — программы мимо VPN (только для TUN).
fn build_config(
    server: &Value,
    mode: Mode,
    http_port: u16,
    socks_port: u16,
    direct: &[String],
) -> Value {
    let mut c = server.clone();
    let Some(obj) = c.as_object_mut() else {
        return c;
    };
    obj.remove("remarks");
    // Журнал адресов («кто куда ходил») не ведём вовсе: только предупреждения и ошибки движка.
    obj.insert(
        "log".into(),
        json!({ "loglevel": "warning", "access": "none", "dnsLog": false }),
    );
    let sniffing =
        json!({ "enabled": true, "destOverride": ["http", "tls", "quic"], "routeOnly": true });
    let inbounds = match mode {
        Mode::Proxy => json!([
            { "tag": "upfps-http", "listen": "127.0.0.1", "port": http_port, "protocol": "http", "sniffing": sniffing },
            { "tag": "upfps-socks", "listen": "127.0.0.1", "port": socks_port, "protocol": "socks",
              "settings": { "udp": true }, "sniffing": sniffing },
        ]),
        Mode::Tun => json!([{
            "tag": "upfps-tun",
            "protocol": "tun",
            "settings": {
                "name": "UpFPS",
                "mtu": 1500,
                "gateway": ["172.19.0.1/30", "fdfe:dcba:9876::1/126"],
                "dns": ["1.1.1.1"],
                "autoSystemRoutingTable": ["0.0.0.0/0", "::/0"],
                "autoOutboundsInterface": "auto",
                "autoSystemWfpBlockLeak": ["dns", "misconfigtun"]
            },
            "sniffing": sniffing
        }]),
    };
    obj.insert("inbounds".into(), inbounds);

    let outbounds = obj.entry("outbounds").or_insert_with(|| json!([]));
    if let Some(list) = outbounds.as_array_mut() {
        list.retain(|o| o.get("tag").and_then(Value::as_str) != Some(DIRECT_TAG));
        list.push(json!({ "tag": DIRECT_TAG, "protocol": "freedom" }));
    }

    let mut ours = vec![json!({ "type": "field", "ip": PRIVATE_NETS, "outboundTag": DIRECT_TAG })];
    if mode == Mode::Tun {
        // Сам xray — напрямую (защита от петли), и игры, если попросили.
        ours.push(
            json!({ "type": "field", "process": ["self/", "xray/"], "outboundTag": DIRECT_TAG }),
        );
        if !direct.is_empty() {
            ours.push(json!({ "type": "field", "process": direct, "outboundTag": DIRECT_TAG }));
        }
    }
    let routing = obj.entry("routing").or_insert_with(|| json!({}));
    if !routing.is_object() {
        *routing = json!({});
    }
    let rules = routing
        .as_object_mut()
        .map(|r| r.entry("rules").or_insert_with(|| json!([])));
    if let Some(Value::Array(rules)) = rules {
        rules.splice(0..0, ours);
    }
    c
}

/// Два свободных порта для локального прокси.
fn free_ports() -> Option<(u16, u16)> {
    let mut found = Vec::new();
    for p in PORT_FROM..PORT_FROM + 60 {
        if TcpListener::bind(("127.0.0.1", p)).is_ok() {
            found.push(p);
            if found.len() == 2 {
                return Some((found[0], found[1]));
            }
        }
    }
    None
}

fn xray_exe() -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join("xray.exe");
    p.exists().then_some(p)
}

// ---------- состояние ----------

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    link: Option<String>,
    mode: Mode,
    games_direct: bool,
    /// Выбранный сервер; `None` — первый в подписке («⚡ Автовыбор»).
    server: Option<String>,
    fetched_at: u64,
    expire: Option<u64>,
    servers: Vec<Server>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            link: None,
            mode: Mode::Proxy,
            games_direct: true,
            server: None,
            fetched_at: 0,
            expire: None,
            servers: Vec::new(),
        }
    }
}

/// Что вернуть при отключении: пишется до изменения настроек Windows.
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Session {
    proxy: Option<ProxyConf>,
    pid: u32,
}

#[derive(Serialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Off,
    Connecting,
    On,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    ok: bool,
    ms: u32,
    at: u64,
    error: Option<String>,
}

struct Inner {
    saved: Saved,
    child: Option<Child>,
    phase: Phase,
    connected_at: u64,
    /// Режим и сервер, с которыми подключились (настройки могли поменять после).
    active: Option<(Mode, String)>,
    http_port: u16,
    check: Option<Check>,
    error: Option<String>,
    fetching: bool,
}

pub struct VpnState {
    dir: PathBuf,
    inner: Mutex<Inner>,
    /// Подключение и отключение — по одному.
    op: Mutex<()>,
}

impl VpnState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        let saved: Saved = std::fs::read_to_string(dir.join("vpn.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let st = Self {
            dir,
            inner: Mutex::new(Inner {
                saved,
                child: None,
                phase: Phase::Off,
                connected_at: 0,
                active: None,
                http_port: 0,
                check: None,
                error: None,
                fetching: false,
            }),
            op: Mutex::new(()),
        };
        st.recover();
        st
    }

    fn save(&self, saved: &Saved) {
        let _ = std::fs::create_dir_all(&self.dir);
        let path = self.dir.join("vpn.json");
        let tmp = path.with_extension("json.tmp");
        if let Ok(text) = serde_json::to_string_pretty(saved)
            && std::fs::write(&tmp, text).is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    fn session_path(&self) -> PathBuf {
        self.dir.join("vpn-session.json")
    }

    fn write_session(&self, s: &Session) -> Result<(), String> {
        let _ = std::fs::create_dir_all(&self.dir);
        std::fs::write(
            self.session_path(),
            serde_json::to_string_pretty(s).unwrap_or_default(),
        )
        .map_err(|e| crate::trf!("не удалось сохранить настройки для отката: {e}", e))
    }

    /// После сбоя или выключения ПК: вернуть прокси как было и закрыть оставшийся xray.
    fn recover(&self) {
        let Some(s) = std::fs::read_to_string(self.session_path())
            .ok()
            .and_then(|t| serde_json::from_str::<Session>(&t).ok())
        else {
            return;
        };
        if let Some(p) = &s.proxy {
            let _ = sysproxy::apply(p);
        }
        kill_stray_xray(s.pid);
        let _ = std::fs::remove_file(self.session_path());
        let _ = std::fs::remove_file(self.dir.join("xray-config.json"));
    }
}

/// Закрывает xray от прошлого запуска — только если это наш xray.exe.
fn kill_stray_xray(pid: u32) {
    let Some(ours) = xray_exe() else { return };
    let Ok(mut sys) = sysinfo::System::new() else {
        return;
    };
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::OnlyIfNotSet),
    );
    for (p, proc_) in sys.processes() {
        let same = proc_.exe().is_some_and(|e| {
            e.to_string_lossy()
                .eq_ignore_ascii_case(&ours.to_string_lossy())
        });
        if same
            || (p.as_u32() == pid
                && proc_
                    .name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case("xray.exe"))
        {
            let _ = winutil::terminate(p.as_u32());
        }
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit("vpn", status(app));
}

fn log_tail(dir: &Path) -> String {
    let mut text = String::new();
    if let Ok(mut f) = File::open(dir.join("xray.log")) {
        let _ = f.read_to_string(&mut text);
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join(" · ")
}

// ---------- подключение ----------

fn check_now(mode: Mode, http_port: u16) -> Check {
    let started = Instant::now();
    let proxy = (mode == Mode::Proxy).then(|| format!("127.0.0.1:{http_port}"));
    let res = http::get(CHECK_URL, &user_agent(), &[], proxy.as_deref(), 10_000);
    let ms = started.elapsed().as_millis() as u32;
    match res {
        Ok(r) if r.status == 204 || r.status == 200 => Check {
            ok: true,
            ms,
            at: now_ms(),
            error: None,
        },
        Ok(r) => Check {
            ok: false,
            ms,
            at: now_ms(),
            error: Some(crate::trf!("ответ {status}", status = r.status)),
        },
        Err(e) => Check {
            ok: false,
            ms,
            at: now_ms(),
            error: Some(e),
        },
    }
}

fn stop_child(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Отключает и возвращает всё как было. Вызывать под `op`.
fn disconnect_locked(app: &AppHandle) {
    let st = app.state::<VpnState>();
    let child = {
        let mut i = st.inner.lock().unwrap();
        i.phase = Phase::Off;
        i.active = None;
        i.check = None;
        i.child.take()
    };
    if let Some(mut c) = child {
        stop_child(&mut c);
    }
    st.recover();
}

/// Подключает; при ошибке всё возвращается как было. Вызывать под `op`.
fn connect_locked(app: &AppHandle) -> Result<(), String> {
    let res = connect_try(app);
    if res.is_err() {
        disconnect_locked(app);
    }
    res
}

fn connect_try(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<VpnState>();
    disconnect_locked(app);
    let exe = xray_exe().ok_or(tr(
        "Не найден движок VPN (xray.exe рядом с программой) — переустанови UpFPS",
    ))?;

    // Серверы: из кэша, а если его нет — загрузить.
    let need_fetch = st.inner.lock().unwrap().saved.servers.is_empty();
    if need_fetch {
        refresh_inner(app, None)?;
    }
    let (server, mode, games_direct) = {
        let i = st.inner.lock().unwrap();
        let s = &i.saved;
        let server = s
            .server
            .as_ref()
            .and_then(|name| s.servers.iter().find(|x| &x.name == name))
            .or_else(|| s.servers.first())
            .cloned()
            .ok_or(tr("В подписке нет серверов"))?;
        (server, s.mode, s.games_direct)
    };
    if mode == Mode::Tun && !winutil::is_elevated() {
        return Err(tr("Режиму «Весь компьютер» нужны права администратора — запусти UpFPS от имени администратора").into());
    }
    let (http_port, socks_port) =
        free_ports().ok_or(tr("Не нашёл свободный порт для VPN на этом ПК"))?;
    let direct = if mode == Mode::Tun && games_direct {
        direct_processes(app)
    } else {
        Vec::new()
    };
    let config = build_config(&server.config, mode, http_port, socks_port, &direct);

    let _ = std::fs::create_dir_all(&st.dir);
    let cfg_path = st.dir.join("xray-config.json");
    std::fs::write(
        &cfg_path,
        serde_json::to_string_pretty(&config).unwrap_or_default(),
    )
    .map_err(|e| crate::trf!("не удалось записать настройки VPN: {e}", e))?;
    let log = File::create(st.dir.join("xray.log"))
        .map_err(|e| crate::trf!("не удалось создать журнал VPN: {e}", e))?;
    let assets = app
        .path()
        .resource_dir()
        .map(|d| d.join("xray"))
        .unwrap_or_default();
    {
        let mut i = st.inner.lock().unwrap();
        i.phase = Phase::Connecting;
        i.error = None;
    }
    emit(app);

    let mut child = Command::new(&exe)
        .args(["run", "-c"])
        .arg(&cfg_path)
        .env("XRAY_LOCATION_ASSET", &assets)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .creation_flags(winutil::CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(
            log.try_clone()
                .map(Stdio::from)
                .unwrap_or_else(|_| Stdio::null()),
        )
        .stderr(Stdio::from(log))
        .spawn()
        .map_err(|e| crate::trf!("не удалось запустить движок VPN: {e}", e))?;
    let pid = child.id();
    // Отметка для отката ещё до любых изменений: если UpFPS упадёт, при запуске закроем xray.
    st.write_session(&Session { proxy: None, pid })?;

    // Ждём, пока xray поднимется.
    let deadline = Instant::now() + Duration::from_secs(if mode == Mode::Tun { 10 } else { 6 });
    let addr: SocketAddr = ([127, 0, 0, 1], http_port).into();
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let tail = log_tail(&st.dir);
            let _ = std::fs::remove_file(&cfg_path);
            st.recover();
            return Err(crate::trf!(
                "Движок VPN остановился (код {code}). {details}",
                code = status.code().unwrap_or(-1),
                details = if tail.is_empty() {
                    tr("Подробностей нет.").to_string()
                } else {
                    tail
                }
            ));
        }
        let ready = match mode {
            Mode::Proxy => TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok(),
            Mode::Tun => std::fs::read_to_string(st.dir.join("xray.log"))
                .is_ok_and(|t| t.contains(" started")),
        };
        if ready {
            break;
        }
        // TUN: строки «started» нет, но движок жив — значит, работает.
        if mode == Mode::Tun && Instant::now() > deadline {
            break;
        }
        if Instant::now() > deadline {
            stop_child(&mut child);
            st.recover();
            let tail = log_tail(&st.dir);
            return Err(crate::trf!(
                "Движок VPN не запустился вовремя. {tail}",
                tail
            ));
        }
        thread::sleep(Duration::from_millis(250));
    }
    // Конфиг с ключами сервера больше не нужен на диске: xray его уже прочитал.
    let _ = std::fs::remove_file(&cfg_path);

    if mode == Mode::Proxy {
        let original = match sysproxy::read() {
            Ok(p) => p,
            Err(e) => {
                stop_child(&mut child);
                st.recover();
                return Err(e);
            }
        };
        st.write_session(&Session {
            proxy: Some(original),
            pid,
        })?;
        if let Err(e) = sysproxy::apply(&our_proxy(http_port)) {
            stop_child(&mut child);
            st.recover();
            return Err(e);
        }
    }

    {
        let mut i = st.inner.lock().unwrap();
        i.child = Some(child);
        i.phase = Phase::On;
        i.connected_at = now_ms();
        i.active = Some((mode, server.name.clone()));
        i.http_port = http_port;
        i.check = None;
    }
    emit(app);
    let check = check_now(mode, http_port);
    st.inner.lock().unwrap().check = Some(check);
    Ok(())
}

/// Загружает подписку и сохраняет серверы. `proxy` — сходить через уже работающий VPN.
fn refresh_inner(app: &AppHandle, proxy: Option<String>) -> Result<(), String> {
    let st = app.state::<VpnState>();
    let link = {
        let mut i = st.inner.lock().unwrap();
        if i.fetching {
            return Err(tr("Подписка уже загружается").into());
        }
        i.fetching = true;
        i.saved.link.clone()
    };
    emit(app);
    let res = match link {
        None => Err(tr("Сначала вставь ключ из бота").to_string()),
        // Напрямую; если не вышло, а VPN включён — через него (если напрямую сервер подписки недоступен).
        Some(l) => fetch(&l, None).or_else(|e| match &proxy {
            Some(p) => fetch(&l, Some(p)),
            None => Err(e),
        }),
    };
    let mut i = st.inner.lock().unwrap();
    i.fetching = false;
    match res {
        Ok(f) => {
            i.saved.servers = f.servers;
            i.saved.expire = f.expire;
            i.saved.fetched_at = now_ms();
            if let Some(name) = &i.saved.server
                && !i.saved.servers.iter().any(|s| &s.name == name)
            {
                i.saved.server = None; // сервер убрали из подписки — вернёмся к автовыбору
            }
            st.save(&i.saved);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// Фоновая работа: следим, что xray жив, и раз в 4 часа обновляем подписку.
pub fn start(app: AppHandle) {
    thread::spawn(move || {
        let mut last_refresh_try = Instant::now() - REFRESH_EVERY;
        loop {
            thread::sleep(Duration::from_secs(5));
            let st = app.state::<VpnState>();
            // xray упал — возвращаем прокси, говорим об этом.
            let died = {
                let mut i = st.inner.lock().unwrap();
                match i.child.as_mut().map(|c| c.try_wait()) {
                    Some(Ok(Some(status))) => {
                        i.child = None;
                        Some(status.code().unwrap_or(-1))
                    }
                    _ => None,
                }
            };
            if let Some(code) = died {
                let _op = st.op.lock().unwrap();
                let tail = log_tail(&st.dir);
                disconnect_locked(&app);
                st.inner.lock().unwrap().error = Some(crate::trf!(
                    "VPN отключился: движок остановился (код {code}). {tail}",
                    code,
                    tail
                ));
                emit(&app);
            }
            let (due, proxy) = {
                let i = st.inner.lock().unwrap();
                let age = now_ms().saturating_sub(i.saved.fetched_at);
                let proxy = (i.phase == Phase::On
                    && i.active.as_ref().is_some_and(|(m, _)| *m == Mode::Proxy))
                .then(|| format!("127.0.0.1:{}", i.http_port));
                (
                    i.saved.link.is_some() && age > REFRESH_EVERY.as_millis() as u64,
                    proxy,
                )
            };
            // После неудачи пробуем не чаще раза в 15 минут.
            if due && last_refresh_try.elapsed() > Duration::from_secs(15 * 60) {
                last_refresh_try = Instant::now();
                if refresh_inner(&app, proxy).is_ok() {
                    emit(&app);
                }
            }
        }
    });
}

/// Выход из UpFPS: отключаем VPN и возвращаем прокси.
pub fn shutdown(app: &AppHandle) {
    if let Some(st) = app.try_state::<VpnState>() {
        let _op = st.op.lock().unwrap();
        disconnect_locked(app);
    }
}

// ---------- для интерфейса ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct VpnStatus {
    link_set: bool,
    link_hint: Option<String>,
    servers: Vec<String>,
    /// Выбранный сервер; `None` — автовыбор (первый в подписке).
    server: Option<String>,
    mode: Mode,
    games_direct: bool,
    phase: Phase,
    /// Режим и сервер, с которыми подключены сейчас.
    active_mode: Option<Mode>,
    active_server: Option<String>,
    connected_at: u64,
    check: Option<Check>,
    error: Option<String>,
    fetching: bool,
    fetched_at: u64,
    expire: Option<u64>,
    device_name: String,
    engine_found: bool,
    is_admin: bool,
}

pub fn status(app: &AppHandle) -> VpnStatus {
    let st = app.state::<VpnState>();
    let i = st.inner.lock().unwrap();
    let s = &i.saved;
    VpnStatus {
        link_set: s.link.is_some(),
        link_hint: s.link.as_deref().map(link_hint),
        servers: s.servers.iter().map(|x| x.name.clone()).collect(),
        server: s.server.clone(),
        mode: s.mode,
        games_direct: s.games_direct,
        phase: i.phase,
        active_mode: i.active.as_ref().map(|(m, _)| *m),
        active_server: i.active.as_ref().map(|(_, n)| n.clone()),
        connected_at: i.connected_at,
        check: i.check.clone(),
        error: i.error.clone(),
        fetching: i.fetching,
        fetched_at: s.fetched_at,
        expire: s.expire,
        device_name: device_model(),
        engine_found: xray_exe().is_some(),
        is_admin: winutil::is_elevated(),
    }
}

async fn blocking<F>(app: AppHandle, f: F) -> Result<VpnStatus, String>
where
    F: FnOnce(&AppHandle) -> Result<(), String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let res = f(&app);
        if let Err(e) = &res {
            app.state::<VpnState>().inner.lock().unwrap().error = Some(e.clone());
        }
        emit(&app);
        res.map(|_| status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn vpn_status(app: AppHandle) -> VpnStatus {
    status(&app)
}

#[tauri::command]
pub async fn vpn_set_link(app: AppHandle, link: String) -> Result<VpnStatus, String> {
    let link = clean_link(&link)?;
    blocking(app, move |app| {
        let st = app.state::<VpnState>();
        {
            let mut i = st.inner.lock().unwrap();
            i.error = None;
            i.saved.link = Some(link);
            i.saved.servers.clear();
            i.saved.server = None;
            i.saved.fetched_at = 0;
            st.save(&i.saved);
        }
        refresh_inner(app, None)
    })
    .await
}

#[tauri::command]
pub async fn vpn_refresh(app: AppHandle) -> Result<VpnStatus, String> {
    blocking(app, |app| {
        let st = app.state::<VpnState>();
        let proxy = {
            let mut i = st.inner.lock().unwrap();
            i.error = None;
            (i.phase == Phase::On && i.active.as_ref().is_some_and(|(m, _)| *m == Mode::Proxy))
                .then(|| format!("127.0.0.1:{}", i.http_port))
        };
        refresh_inner(app, proxy)
    })
    .await
}

/// Режим, игры мимо VPN и сервер. Если VPN включён — переподключаемся с новыми настройками.
#[tauri::command]
pub async fn vpn_configure(
    app: AppHandle,
    mode: Mode,
    games_direct: bool,
    server: Option<String>,
) -> Result<VpnStatus, String> {
    blocking(app, move |app| {
        let st = app.state::<VpnState>();
        let _op = st.op.lock().unwrap();
        let reconnect = {
            let mut i = st.inner.lock().unwrap();
            i.error = None;
            let changed = i.saved.mode != mode
                || i.saved.games_direct != games_direct
                || i.saved.server != server;
            i.saved.mode = mode;
            i.saved.games_direct = games_direct;
            i.saved.server = server;
            st.save(&i.saved);
            changed && i.phase == Phase::On
        };
        if reconnect {
            connect_locked(app)
        } else {
            Ok(())
        }
    })
    .await
}

#[tauri::command]
pub async fn vpn_connect(app: AppHandle) -> Result<VpnStatus, String> {
    blocking(app, |app| {
        let st = app.state::<VpnState>();
        let _op = st.op.lock().unwrap();
        st.inner.lock().unwrap().error = None;
        connect_locked(app)
    })
    .await
}

#[tauri::command]
pub async fn vpn_disconnect(app: AppHandle) -> Result<VpnStatus, String> {
    blocking(app, |app| {
        let st = app.state::<VpnState>();
        let _op = st.op.lock().unwrap();
        st.inner.lock().unwrap().error = None;
        disconnect_locked(app);
        Ok(())
    })
    .await
}

/// «Удалить ключ»: отключиться и забыть ключ и серверы.
#[tauri::command]
pub async fn vpn_forget(app: AppHandle) -> Result<VpnStatus, String> {
    blocking(app, |app| {
        let st = app.state::<VpnState>();
        let _op = st.op.lock().unwrap();
        disconnect_locked(app);
        let mut i = st.inner.lock().unwrap();
        let mode = i.saved.mode;
        let games_direct = i.saved.games_direct;
        i.saved = Saved {
            mode,
            games_direct,
            ..Saved::default()
        };
        i.error = None;
        st.save(&i.saved);
        Ok(())
    })
    .await
}

/// Проверить ещё раз, что через VPN есть интернет.
#[tauri::command]
pub async fn vpn_check(app: AppHandle) -> Result<VpnStatus, String> {
    blocking(app, |app| {
        let st = app.state::<VpnState>();
        let (mode, port) = {
            let i = st.inner.lock().unwrap();
            match (&i.active, i.phase) {
                (Some((m, _)), Phase::On) => (*m, i.http_port),
                _ => return Err(tr("VPN выключен").into()),
            }
        };
        let c = check_now(mode, port);
        st.inner.lock().unwrap().check = Some(c);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_server() -> Value {
        json!({
            "remarks": "⚡ Автовыбор",
            "log": { "loglevel": "none" },
            "inbounds": [{ "tag": "socks", "port": 10808, "listen": "127.0.0.1", "protocol": "socks" }],
            "outbounds": [
                { "tag": "auto-1", "protocol": "vless", "settings": {} },
                { "tag": "direct", "protocol": "freedom" },
                { "tag": "block", "protocol": "blackhole" }
            ],
            "routing": { "balancers": [{ "tag": "auto", "selector": ["auto-"] }],
                         "rules": [{ "type": "field", "network": "tcp,udp", "balancerTag": "auto" }] },
            "observatory": { "subjectSelector": ["auto-"] }
        })
    }

    #[test]
    fn subscription_is_parsed_and_stubs_are_explained() {
        let body = serde_json::to_vec(&json!([
            sample_server(),
            { "remarks": "🇩🇪 Германия | REALITY", "outbounds": [{ "protocol": "vless" }] }
        ]))
        .unwrap();
        let f = parse_subscription(&body, "HTTP/1.1 200 OK\r\nsubscription-userinfo: upload=0; download=5; total=0; expire=1767225600\r\n").unwrap();
        assert_eq!(f.servers.len(), 2);
        assert_eq!(f.servers[0].name, "⚡ Автовыбор");
        assert_eq!(f.expire, Some(1_767_225_600_000));

        let limit = serde_json::to_vec(&json!([{ "remarks": "Лимит устройств исчерпан (2 из 2)", "outbounds": [{ "protocol": "freedom" }] }])).unwrap();
        let e = parse_subscription(&limit, "").err().unwrap();
        assert!(e.contains("Лимит устройств") && e.contains("Мои устройства"));

        let stub = serde_json::to_vec(&json!([{ "remarks": "Приложение не поддерживается", "outbounds": [{ "protocol": "freedom" }] }])).unwrap();
        assert!(
            parse_subscription(&stub, "")
                .err()
                .unwrap()
                .contains("не поддерживается")
        );
        assert!(parse_subscription(b"dmxlc3M6Ly8=", "").is_err());
    }

    #[test]
    fn proxy_config_replaces_inbounds_and_keeps_balancer() {
        let c = build_config(&sample_server(), Mode::Proxy, 10870, 10871, &[]);
        assert!(c.get("remarks").is_none());
        assert_eq!(c["log"]["access"], "none");
        let inb = c["inbounds"].as_array().unwrap();
        assert_eq!(inb.len(), 2);
        assert_eq!(inb[0]["protocol"], "http");
        assert_eq!(inb[0]["port"], 10870);
        assert_eq!(inb[0]["listen"], "127.0.0.1");
        let rules = c["routing"]["rules"].as_array().unwrap();
        // Наше правило «локальная сеть — напрямую» первым, правило подписки с балансировщиком — на месте.
        assert_eq!(rules[0]["outboundTag"], DIRECT_TAG);
        assert_eq!(rules.last().unwrap()["balancerTag"], "auto");
        assert!(c["observatory"].is_object());
        let outs = c["outbounds"].as_array().unwrap();
        assert_eq!(outs.iter().filter(|o| o["tag"] == DIRECT_TAG).count(), 1);
        // Повторная сборка не плодит наш выход.
        let again = build_config(&c, Mode::Proxy, 10870, 10871, &[]);
        assert_eq!(
            again["outbounds"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|o| o["tag"] == DIRECT_TAG)
                .count(),
            1
        );
    }

    #[test]
    fn tun_config_sends_games_direct() {
        let direct = vec![
            "cs2".to_string(),
            "D:/SteamLibrary/steamapps/common/".to_string(),
        ];
        let c = build_config(&sample_server(), Mode::Tun, 0, 0, &direct);
        let inb = &c["inbounds"][0];
        assert_eq!(inb["protocol"], "tun");
        assert_eq!(inb["settings"]["autoSystemRoutingTable"][0], "0.0.0.0/0");
        let rules = c["routing"]["rules"].as_array().unwrap();
        assert_eq!(rules[1]["process"][0], "self/");
        assert_eq!(rules[2]["process"][1], "D:/SteamLibrary/steamapps/common/");
        assert_eq!(rules[2]["outboundTag"], DIRECT_TAG);
        // Без «игр мимо VPN» — только защита от петли.
        let c = build_config(&sample_server(), Mode::Tun, 0, 0, &[]);
        assert_eq!(c["routing"]["rules"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn links_are_cleaned_and_masked() {
        assert_eq!(
            clean_link("  https://sub.example.com/AbCdEf123 \n").unwrap(),
            "https://sub.example.com/AbCdEf123"
        );
        assert_eq!(
            clean_link("happ://add/https://sub.example.com/xyz12345").unwrap(),
            "https://sub.example.com/xyz12345"
        );
        assert!(clean_link("vless://uuid@host:443").is_err());
        assert!(clean_link("привет").is_err());
        assert_eq!(
            link_hint("https://sub.example.com/AbCdEf123"),
            "sub.example.com/…f123"
        );
    }

    #[test]
    fn hwid_is_stable_and_not_the_raw_guid() {
        let a = hwid();
        assert_eq!(a, hwid());
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    #[ignore = "ходит в сеть: проверяет WinHTTP и запрос подписки по ссылке из UPFPS_SUB (ничего не меняет)"]
    fn live_fetch() {
        let r = http::get(CHECK_URL, &user_agent(), &[], None, 10_000).unwrap();
        println!("проверка: {}", r.status);
        println!(
            "ОС: {} · устройство: {} · hwid: {}",
            os_version(),
            device_model(),
            hwid()
        );
        if let Ok(link) = std::env::var("UPFPS_SUB") {
            let f = fetch(&link, None).unwrap();
            for s in &f.servers {
                println!("{}", s.name);
            }
            println!("до: {:?}", f.expire);
        }
    }

    /// Похож на настоящий конфиг подписки: балансировщик, наблюдатель, правила geoip/geosite.
    fn realistic_server() -> Value {
        let vless = |tag: &str| {
            json!({
                "tag": tag, "protocol": "vless",
                "settings": { "vnext": [{ "address": "example.com", "port": 443,
                    "users": [{ "id": "11111111-2222-3333-4444-555555555555", "encryption": "none", "flow": "xtls-rprx-vision" }] }] },
                "streamSettings": { "network": "tcp", "security": "reality",
                    "realitySettings": { "serverName": "example.com", "fingerprint": "chrome",
                        "publicKey": "Xr5hOcRSdBzOkyNyEtaZYTTlq1SVNNRZB8F0MpqY3Q4", "shortId": "ab12" } }
            })
        };
        json!({
            "remarks": "⚡ Автовыбор",
            "dns": { "servers": ["1.1.1.1", "8.8.8.8"] },
            "inbounds": [{ "tag": "socks", "port": 10808, "listen": "127.0.0.1", "protocol": "socks", "settings": { "udp": true } }],
            "outbounds": [vless("auto-a"), vless("auto-b"), { "tag": "direct", "protocol": "freedom" }, { "tag": "block", "protocol": "blackhole" }],
            "observatory": { "subjectSelector": ["auto-"], "probeUrl": "https://www.gstatic.com/generate_204", "probeInterval": "1m" },
            "routing": {
                "domainStrategy": "IPIfNonMatch",
                "balancers": [{ "tag": "auto", "selector": ["auto-"], "strategy": { "type": "leastPing" } }],
                "rules": [
                    { "type": "field", "ip": ["geoip:private"], "outboundTag": "direct" },
                    { "type": "field", "domain": ["geosite:category-ads-all"], "outboundTag": "block" },
                    { "type": "field", "network": "tcp,udp", "balancerTag": "auto" }
                ]
            }
        })
    }

    #[test]
    #[ignore = "запускает xray из binaries/ с ключом -test: проверяет, что движок принимает наши конфиги"]
    fn xray_accepts_configs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let exe = root.join("xray-x86_64-pc-windows-msvc.exe");
        let dir = std::env::temp_dir().join("upfps-xray-test");
        std::fs::create_dir_all(&dir).unwrap();
        let direct = vec![
            "cs2".to_string(),
            "RustClient".to_string(),
            "C:/Program Files (x86)/Steam/".to_string(),
        ];
        for (name, mode) in [("proxy", Mode::Proxy), ("tun", Mode::Tun)] {
            let c = build_config(&realistic_server(), mode, 10870, 10871, &direct);
            let path = dir.join(format!("{name}.json"));
            std::fs::write(&path, serde_json::to_string_pretty(&c).unwrap()).unwrap();
            let out = Command::new(&exe)
                .args(["run", "-test", "-c"])
                .arg(&path)
                .env("XRAY_LOCATION_ASSET", root.join("xray"))
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr);
            println!("--- {name}: {}\n{text}", out.status);
            assert!(out.status.success(), "{name}: {text}");
        }
    }

    #[test]
    #[ignore = "запускает xray с выходом «напрямую» на 127.0.0.1 и ходит через него в сеть (настройки Windows не трогает)"]
    fn live_local_proxy() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let exe = root.join("xray-x86_64-pc-windows-msvc.exe");
        let dir = std::env::temp_dir().join("upfps-xray-test");
        std::fs::create_dir_all(&dir).unwrap();
        let (http_port, socks_port) = free_ports().unwrap();
        let server =
            json!({ "remarks": "тест", "outbounds": [{ "tag": "out", "protocol": "freedom" }] });
        let c = build_config(&server, Mode::Proxy, http_port, socks_port, &[]);
        let cfg = dir.join("live.json");
        std::fs::write(&cfg, serde_json::to_string_pretty(&c).unwrap()).unwrap();
        let log = File::create(dir.join("xray.log")).unwrap();
        let mut child = Command::new(&exe)
            .args(["run", "-c"])
            .arg(&cfg)
            .env("XRAY_LOCATION_ASSET", root.join("xray"))
            .creation_flags(winutil::CREATE_NO_WINDOW)
            .stdout(Stdio::from(log.try_clone().unwrap()))
            .stderr(Stdio::from(log))
            .spawn()
            .unwrap();
        let addr: SocketAddr = ([127, 0, 0, 1], http_port).into();
        let started = Instant::now();
        while TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err()
            && started.elapsed() < Duration::from_secs(6)
        {
            thread::sleep(Duration::from_millis(100));
        }
        println!("порт открылся за {} мс", started.elapsed().as_millis());
        let check = check_now(Mode::Proxy, http_port);
        stop_child(&mut child);
        println!(
            "проверка через прокси: ok={} {} мс {:?}",
            check.ok, check.ms, check.error
        );
        println!(
            "журнал: {}",
            std::fs::read_to_string(dir.join("xray.log")).unwrap_or_default()
        );
        assert!(check.ok);
    }

    #[test]
    #[ignore = "читает настройки прокси Windows (ничего не меняет)"]
    fn live_read_proxy() {
        println!("{:?}", sysproxy::read().unwrap());
    }
}
