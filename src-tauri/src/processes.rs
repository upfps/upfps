//! Модуль «Процессы»: список фоновых программ по категориям и их закрытие.
//! Списки перенесены из прототипа `UpFPS-handoff/prototype/FPS-Boost.ps1`.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
use tauri::AppHandle;

use crate::i18n::{tk, tr};
use crate::system::{logical_cpus, with_sys};
use crate::winutil::{self, KillOutcome};

// Имена — без .exe, в нижнем регистре.

/// Система, драйверы, античиты, антивирусы, сама UpFPS: не показываются и не закрываются никогда.
const PROTECTED: &[&str] = &[
    // Клиенты RP-серверов GTA V: процессы FiveM `fivem_*` (игра `fivem_b<сборка>_gtaprocess`, браузер — см. `is_protected`;
    // сам `fivem` — в списке игр игрового режима),
    // RAGE MP, лаунчеры GTA5RP, Majestic, RMRP и Rockstar. Закрыть их — обрушить игровую сессию: у Majestic
    // с лаунчером закрывается и игра (research/gta-rp.md, research/gta-rp-launchers.md).
    "ragemp_v",
    "ecef_process",
    "gta5rplauncher",
    "majestic launcher ru",
    "majestic launcher",
    "majestic-webengine",
    "rmrp",
    "rmrp launcher",
    "rockstarservice",
    // ядро и оболочка Windows
    "idle",
    "system",
    "registry",
    "secure system",
    "memory compression",
    "memcompression",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsaiso",
    "svchost",
    "fontdrvhost",
    "dwm",
    "explorer",
    "sihost",
    "taskhostw",
    "ctfmon",
    "conhost",
    "dllhost",
    "runtimebroker",
    "audiodg",
    "spoolsv",
    "wmiprvse",
    "wudfhost",
    "dashost",
    "sgrmbroker",
    "searchindexer",
    "searchhost",
    "searchapp",
    "searchprotocolhost",
    "searchfilterhost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "textinputhost",
    "lockapp",
    "applicationframehost",
    "systemsettings",
    "useroobebroker",
    "unsecapp",
    "smartscreen",
    "securityhealthservice",
    "securityhealthsystray",
    "msmpeng",
    "nissrv",
    "mpdefendercoreservice",
    "mpcmdrun",
    "powershell",
    "pwsh",
    "cmd",
    "windowsterminal",
    "openconsole",
    "taskmgr",
    "mmc",
    // установщики и обновление Windows: прерывать нельзя
    "msiexec",
    "trustedinstaller",
    "tiworker",
    "wuauclt",
    "usocoreworker",
    "musnotification",
    "musnotificationux",
    "mousocoreworker",
    "setuphost",
    "dismhost",
    // виртуальные машины и WSL
    "vmmem",
    "vmmemwsl",
    "vmcompute",
    "vmwp",
    // сама UpFPS и движок её окна (WebView2 нужен и другим программам)
    "upfps",
    "msedgewebview2",
    "xray",
    // драйверы видео и звука
    "nvdisplay.container",
    "atiesrxx",
    "atieclxx",
    "amdrsserv",
    "igfxem",
    "igfxcuiservice",
    "igfxext",
    "igfxtray",
    "rtkauduservice64",
    "rtkaudueservice64",
    "rthdvcpl",
    "ravbg64",
    "nahimicsvc64",
    "nahimicsvc32",
    // античиты: если их убить, игра вылетит или выдаст бан
    "vgc",
    "vgtray",
    "easyanticheat",
    "easyanticheat_eos",
    "beservice",
    "beservice_x64",
    "faceit",
    "faceitservice",
    "faceitclient",
    "gameguard",
    "xigncode",
    "esportal",
    "eaanticheat.gameservice",
    "eaanticheat.installer",
    "ace-base",
    "sguard64",
    // антивирусы
    "avp",
    "avpui",
    "ekrn",
    "egui",
    "avastsvc",
    "avastui",
    "avgsvc",
    "avgui",
    "mbamservice",
    "mbamtray",
    "dwservice",
    "dwengine",
    "spideragent",
    "bdagent",
    "vsserv",
    "mcshield",
    "nortonsecurity",
    "ccsvchst",
    "avguard",
    "avgnt",
    "mfemms",
    "mfevtps",
    "360tray",
    "360sd",
    "zhudongfangyu",
    "qhactivedefense",
    "qhsafetray",
    "qhwatchdog",
];

/// Фоновый мусор: отмечается сам (Stage 1).
const JUNK: &[(&str, &str)] = &[
    ("onedrive", tk("Синхронизация OneDrive")),
    ("filecoauth", "OneDrive"),
    ("teams", "Microsoft Teams"),
    ("ms-teams", "Microsoft Teams"),
    ("msteams", "Microsoft Teams"),
    ("msteamsupdate", tk("Апдейтер Teams")),
    ("skype", "Skype"),
    ("skypeapp", "Skype"),
    ("skypebridge", "Skype"),
    ("phoneexperiencehost", tk("Связь с телефоном")),
    ("yourphone", tk("Связь с телефоном")),
    ("widgets", tk("Виджеты Windows")),
    ("widgetservice", tk("Виджеты Windows")),
    ("cortana", "Cortana"),
    ("gamebar", "Xbox Game Bar"),
    ("gamebarftserver", "Xbox Game Bar"),
    ("gamebarpresencewriter", "Xbox Game Bar"),
    ("googledrivefs", tk("Google Диск")),
    ("dropbox", "Dropbox"),
    ("icloudservices", "iCloud"),
    ("iclouddrive", "iCloud"),
    ("icloudhome", "iCloud"),
    ("icloudphotos", tk("Фото iCloud")),
    ("yandexdisk2", tk("Яндекс Диск")),
    ("adobearm", tk("Апдейтер Adobe")),
    ("acrotray", "Adobe Acrobat"),
    ("adobecollabsync", "Adobe"),
    ("ccxprocess", "Adobe CC"),
    ("creative cloud", "Adobe CC"),
    ("adobeipcbroker", "Adobe"),
    ("coresync", "Adobe"),
    ("ccleaner", "CCleaner"),
    ("ccleaner64", "CCleaner"),
    ("microsoftedgeupdate", tk("Апдейтер Edge")),
    ("googleupdate", tk("Апдейтер Google")),
    ("jusched", tk("Апдейтер Java")),
    ("opera_autoupdate", tk("Апдейтер Opera")),
    ("ituneshelper", "iTunes"),
    ("lghub_updater", tk("Апдейтер Logitech")),
];

const BROWSERS: &[&str] = &[
    "chrome", "msedge", "firefox", "opera", "browser", "brave", "vivaldi",
];

const MESSENGERS: &[&str] = &[
    "discord",
    "discordptb",
    "discordcanary",
    "telegram",
    "whatsapp",
    "viber",
    "slack",
    "zoom",
    "signal",
    "element",
];

const OVERLAYS: &[&str] = &[
    "nvcontainer",
    "nvsphelper64",
    "nvidia share",
    "nvidia overlay",
    "nvidia app",
    "nvidia geforce experience",
    "overwolf",
    "overwolfbrowser",
    "medal",
    "radeonsoftware",
];

const PERIPHERALS: &[&str] = &[
    "lghub",
    "lghub_agent",
    "lghub_system_tray",
    "icue",
    "razer synapse 3",
    "razer synapse service",
    "razer synapse service process",
    "razercentralservice",
    "razer central",
    "steelseriesgg",
    "steelseriesengine",
    "signalrgb",
    "openrgb",
    "armourycrate.usersessionhelper",
    "wallpaper32",
    "wallpaper64",
    "lively",
];

const LAUNCHERS: &[&str] = &[
    "steam",
    "steamwebhelper",
    "steamservice",
    "epicgameslauncher",
    "epicwebhelper",
    "battle.net",
    "eadesktop",
    "eabackgroundservice",
    "upc",
    "ubisoftconnect",
    "uplaywebcore",
    "riotclientservices",
    "riotclientux",
    "riotclientuxrender",
    "galaxyclient",
    "xboxpcapp",
    "gamingservices",
    "gamingservicesnet",
    "socialclubhelper",
];

/// Подсвечивать как тяжёлый: CPU выше 5% или ОЗУ больше 800 МБ.
const HEAVY_CPU: f32 = 5.0;
const HEAVY_RAM: u64 = 800 * 1024 * 1024;

#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Category {
    Junk,
    Browser,
    Messenger,
    Overlay,
    Peripheral,
    Launcher,
    Other,
}

struct CategoryInfo {
    category: Category,
    /// 1 — отмечается в Stage 1, 2 — только в Stage 2, 0 — никогда сам.
    stage: u8,
    hint: &'static str,
}

fn categorize(key: &str) -> CategoryInfo {
    if let Some((_, hint)) = JUNK.iter().find(|(n, _)| *n == key) {
        return CategoryInfo {
            category: Category::Junk,
            stage: 1,
            hint,
        };
    }
    let (category, stage, hint) = if BROWSERS.contains(&key) {
        (
            Category::Browser,
            2,
            tk("Ест ОЗУ и CPU, закрой, если не нужен"),
        )
    } else if MESSENGERS.contains(&key) {
        (
            Category::Messenger,
            2,
            tk("Не закрывай, если сидишь в войсе"),
        )
    } else if OVERLAYS.contains(&key) {
        (
            Category::Overlay,
            2,
            tk("Оверлеи и фоновая запись режут FPS"),
        )
    } else if PERIPHERALS.contains(&key) {
        (
            Category::Peripheral,
            2,
            tk("Подсветка и макросы мыши перестанут работать"),
        )
    } else if LAUNCHERS.contains(&key) {
        (
            Category::Launcher,
            0,
            tk("Не закрывай, если игра запущена через него"),
        )
    } else {
        (Category::Other, 0, "")
    };
    CategoryInfo {
        category,
        stage,
        hint,
    }
}

fn is_protected(key: &str) -> bool {
    PROTECTED.contains(&key)
}

/// «Chrome.exe» → «chrome».
pub(crate) fn is_protected_key(key: &str) -> bool {
    is_protected(key)
}

/// Stage, на котором игровой режим закрывает программу (0 — никогда).
#[cfg(test)]
pub(crate) fn stage_of(key: &str) -> u8 {
    categorize(key).stage
}

pub(crate) fn process_key(p: &Process) -> String {
    let name = p.name().to_string_lossy().to_lowercase();
    name.strip_suffix(".exe")
        .map(str::to_string)
        .unwrap_or(name)
}

/// Понятное название программы — «Описание файла» из свойств exe («Google Chrome» вместо chrome).
/// Нет описания или оно бесполезное — имя файла без .exe. Описания кэшируются по пути к файлу.
pub(crate) fn friendly_name(p: &Process) -> String {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<std::path::PathBuf, Option<String>>>> = OnceLock::new();
    let fallback = display_name(p);
    let Some(path) = p.exe() else {
        return fallback;
    };
    let cache = CACHE.get_or_init(Default::default);
    let cached = cache.lock().ok().and_then(|c| c.get(path).cloned());
    let desc = match cached {
        Some(d) => d,
        None => {
            let d = file_description(path);
            if let Ok(mut c) = cache.lock() {
                c.insert(path.to_path_buf(), d.clone());
            }
            d
        }
    };
    match desc {
        Some(d) if !d.eq_ignore_ascii_case(&fallback) && !d.eq_ignore_ascii_case(&format!("{fallback}.exe")) => d,
        _ => fallback,
    }
}

/// «FileDescription» (а если оно длинное — «ProductName») из ресурса версии exe.
fn file_description(path: &std::path::Path) -> Option<String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};

    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(file.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(file.as_ptr(), 0, size, buf.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let block = buf.as_ptr().cast::<c_void>();
        let query = |sub: &str| -> Option<(*const c_void, u32)> {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let q = wide(sub);
            (VerQueryValueW(block, q.as_ptr(), &mut ptr, &mut len) != 0 && !ptr.is_null() && len > 0)
                .then_some((ptr as *const c_void, len))
        };
        // Языки ресурса; на всякий случай — самые частые: английский Unicode/1252 и нейтральный.
        let mut langs: Vec<(u16, u16)> = Vec::new();
        if let Some((ptr, len)) = query("\\VarFileInfo\\Translation") {
            let words = std::slice::from_raw_parts(ptr.cast::<u16>(), (len as usize / 4) * 2);
            langs.extend(words.chunks_exact(2).map(|w| (w[0], w[1])));
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        let text = |key: &str| -> Option<String> {
            langs.iter().find_map(|(l, c)| {
                let (ptr, len) = query(&format!("\\StringFileInfo\\{l:04x}{c:04x}\\{key}"))?;
                let chars = std::slice::from_raw_parts(ptr.cast::<u16>(), len as usize);
                let s = String::from_utf16_lossy(chars);
                // Длина бывает с запасом (у NVIDIA за строкой идёт следующая запись ресурса):
                // берём до первого нуля и первую строку, без управляющих символов.
                let s = s.split('\0').next().unwrap_or("").lines().next().unwrap_or("");
                let s: String = s.chars().filter(|c| !c.is_control()).collect();
                let s = s.trim();
                (!s.is_empty()).then(|| s.to_string())
            })
        };
        let desc = text("FileDescription");
        let product = text("ProductName");
        let short = |s: &String| s.chars().count() <= 40;
        match (desc, product) {
            (Some(d), _) if short(&d) => Some(d),
            (_, Some(p)) if short(&p) => Some(p),
            (Some(d), _) => Some(d.chars().take(39).collect::<String>() + "…"),
            _ => None,
        }
    }
}

fn display_name(p: &Process) -> String {
    let name = p.name().to_string_lossy().into_owned();
    match name.len().checked_sub(4) {
        Some(i)
            if name
                .get(i..)
                .is_some_and(|ext| ext.eq_ignore_ascii_case(".exe")) =>
        {
            name[..i].to_string()
        }
        _ => name,
    }
}

/// Показываем ли процесс в списке. Службы (сессия 0) — только если знаем, что это.
fn visible(pid: Pid, p: &Process, key: &str, category: Category, own: &HashSet<u32>) -> bool {
    let id = pid.as_u32();
    if id <= 4 || own.contains(&id) || key.is_empty() || is_protected(key) {
        return false;
    }
    !(is_service(p) && category == Category::Other)
}

/// Процесс в сессии 0 — служба Windows (или запущен службой).
fn is_service(p: &Process) -> bool {
    p.session_id().map(|s| s.as_u32() == 0).unwrap_or(true)
}

/// PID самой UpFPS, её родителя и её помощников (OpenRGB, VPN, замер FPS): их не трогаем никогда.
/// Иначе игровой режим закрыл бы, например, наш OpenRGB, а потом открыл его заново — уже с окном.
fn own_pids(procs: &HashMap<Pid, Process>) -> HashSet<u32> {
    let me = std::process::id();
    let mut set = HashSet::from([me]);
    if let Some(parent) = procs.get(&Pid::from_u32(me)).and_then(|p| p.parent()) {
        set.insert(parent.as_u32());
    }
    for (pid, p) in procs {
        if p.parent().is_some_and(|pp| pp.as_u32() == me) {
            set.insert(pid.as_u32());
        }
    }
    set
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessGroup {
    pub(crate) key: String,
    /// Понятное название («Google Chrome»), а если его нет — имя файла.
    pub(crate) name: String,
    /// Имя файла без .exe — мелко рядом с названием.
    exe: String,
    count: u32,
    pub(crate) ram_bytes: u64,
    /// Загрузка в процентах от всего процессора.
    cpu: f32,
    category: Category,
    pub(crate) stage: u8,
    hint: String,
    heavy: bool,
    /// Все процессы группы — службы. Игровой режим их не трогает: откатить закрытие
    /// службы запуском exe нельзя.
    pub(crate) service: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessList {
    pub(crate) groups: Vec<ProcessGroup>,
    is_admin: bool,
}

fn refresh_kind() -> ProcessRefreshKind {
    ProcessRefreshKind::nothing()
        .with_cpu()
        .with_memory()
        .with_exe(UpdateKind::OnlyIfNotSet)
}

pub(crate) fn scan(app: &AppHandle) -> Result<ProcessList, String> {
    // Если давно не обновляли, делаем два замера с паузой, иначе CPU будет нулевым.
    let fresh = with_sys(app, |inner| {
        let fresh = inner
            .procs_at
            .is_none_or(|t| t.elapsed() > Duration::from_secs(5));
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        fresh
    })?;
    if fresh {
        std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(400)));
    }

    with_sys(app, |inner| {
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        inner.procs_at = Some(std::time::Instant::now());

        let cores = logical_cpus(&inner.sys) as f32;
        let procs = inner.sys.processes();
        let own = own_pids(procs);
        let mut groups: HashMap<String, ProcessGroup> = HashMap::new();

        for (pid, p) in procs {
            let key = process_key(p);
            let info = categorize(&key);
            if !visible(*pid, p, &key, info.category, &own) {
                continue;
            }
            let g = groups.entry(key.clone()).or_insert_with(|| ProcessGroup {
                name: friendly_name(p),
                exe: display_name(p),
                key,
                count: 0,
                ram_bytes: 0,
                cpu: 0.0,
                category: info.category,
                stage: info.stage,
                hint: tr(info.hint).to_string(),
                heavy: false,
                service: true,
            });
            g.service &= is_service(p);
            g.count += 1;
            g.ram_bytes += p.memory();
            g.cpu += p.cpu_usage() / cores;
        }

        let mut groups: Vec<ProcessGroup> = groups
            .into_values()
            .map(|mut g| {
                g.heavy = g.cpu > HEAVY_CPU || g.ram_bytes > HEAVY_RAM;
                g
            })
            .collect();
        groups.sort_by_key(|g| std::cmp::Reverse(g.ram_bytes));

        ProcessList {
            groups,
            is_admin: winutil::is_elevated(),
        }
    })
}

#[tauri::command]
pub async fn list_processes(app: AppHandle) -> Result<ProcessList, String> {
    tauri::async_runtime::spawn_blocking(move || scan(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct KillResult {
    /// Сколько процессов завершено.
    killed: u32,
    /// Сколько не удалось завершить.
    failed: u32,
    pub(crate) freed_bytes: u64,
    pub(crate) closed_names: Vec<String>,
    pub(crate) failed_names: Vec<String>,
    /// Хотя бы одному процессу не хватило прав: нужен запуск от администратора.
    pub(crate) access_denied: bool,
}

/// Как была запущена закрытая программа: чтобы открыть её снова после игры.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ClosedApp {
    pub key: String,
    pub name: String,
    pub exe: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    /// ID приложения из Microsoft Store: такие запускаются через оболочку, а не по пути к exe.
    #[serde(default)]
    pub aumid: Option<String>,
}

/// Корневые процессы (их запустил не кто-то из закрываемых) с их командной строкой.
/// Дочерние процессы программа запустит сама: вкладки браузера, а также помощников
/// вроде iCloudDrive, которого запускает iCloudHome. Если открыть их ещё и самим,
/// получится второй экземпляр, а приложения из Store отвечают на это окном с ошибкой.
fn launch_info(
    procs: &HashMap<Pid, Process>,
    targets: &[(u32, String, String, u64)],
) -> Vec<ClosedApp> {
    let target_keys: HashSet<&str> = targets.iter().map(|t| t.1.as_str()).collect();
    let mut seen: HashSet<(String, Vec<String>)> = HashSet::new();
    let mut per_key: HashMap<&str, usize> = HashMap::new();
    let mut out = Vec::new();
    for (pid, key, name, _) in targets {
        let Some(p) = procs.get(&Pid::from_u32(*pid)) else {
            continue;
        };
        let started_by_target = p
            .parent()
            .and_then(|pp| procs.get(&pp))
            .is_some_and(|pp| target_keys.contains(process_key(pp).as_str()));
        if started_by_target {
            continue;
        }
        let Some(exe) = p.exe().map(|e| e.to_string_lossy().into_owned()) else {
            continue;
        };
        // Приложения из Microsoft Store по пути к exe не запустить — запомним их ID.
        if exe.to_lowercase().contains("\\windowsapps\\") {
            let Some(aumid) = winutil::app_user_model_id(*pid) else {
                continue;
            };
            if seen.insert((aumid.clone(), Vec::new())) {
                out.push(ClosedApp {
                    key: key.clone(),
                    name: name.clone(),
                    exe,
                    args: Vec::new(),
                    cwd: None,
                    aumid: Some(aumid),
                });
            }
            continue;
        }
        let args: Vec<String> = p
            .cmd()
            .iter()
            .skip(1)
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let count = per_key.entry(key.as_str()).or_default();
        if *count >= 3 || !seen.insert((exe.clone(), args.clone())) {
            continue;
        }
        *count += 1;
        let cwd = p
            .cwd()
            .map(|c| c.to_string_lossy().into_owned())
            .filter(|c| !c.is_empty())
            .or_else(|| {
                std::path::Path::new(&exe)
                    .parent()
                    .map(|d| d.to_string_lossy().into_owned())
            });
        out.push(ClosedApp {
            key: key.clone(),
            name: name.clone(),
            exe,
            args,
            cwd,
            aumid: None,
        });
    }
    out
}

fn kill(
    app: &AppHandle,
    keys: &[String],
    capture: bool,
) -> Result<(KillResult, Vec<ClosedApp>), String> {
    let wanted: HashSet<&str> = keys.iter().map(String::as_str).collect();

    // Список целей собираем заново: PID из интерфейса могли устареть.
    let (targets, apps) = with_sys(app, |inner| {
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        let procs = inner.sys.processes();
        let own = own_pids(procs);
        let targets: Vec<(u32, String, String, u64)> = procs
            .iter()
            .filter_map(|(pid, p)| {
                let key = process_key(p);
                if !wanted.contains(key.as_str()) {
                    return None;
                }
                let info = categorize(&key);
                // Повторная проверка защиты: даже минуя интерфейс, ничего системного не закрыть.
                if !visible(*pid, p, &key, info.category, &own) {
                    return None;
                }
                // Игровой режим служб не трогает: вернуть их запуском exe нельзя.
                if capture && is_service(p) {
                    return None;
                }
                Some((pid.as_u32(), key, friendly_name(p), p.memory()))
            })
            .collect();
        if !capture {
            return (targets, Vec::new());
        }
        let pids: Vec<Pid> = targets.iter().map(|t| Pid::from_u32(t.0)).collect();
        let kind = ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet)
            .with_exe(UpdateKind::OnlyIfNotSet);
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::Some(&pids), false, kind);
        let apps = launch_info(inner.sys.processes(), &targets);
        (targets, apps)
    })?;

    let mut result = KillResult::default();
    let mut closed: HashSet<String> = HashSet::new();
    let mut failed: HashSet<String> = HashSet::new();

    let mut handles = Vec::new();

    for (pid, key, name, ram) in targets {
        match winutil::terminate(pid) {
            KillOutcome::Killed(h) => {
                handles.push(h);
                result.killed += 1;
                result.freed_bytes += ram;
                if closed.insert(key) {
                    result.closed_names.push(name);
                }
            }
            KillOutcome::Gone => {}
            KillOutcome::AccessDenied => {
                result.failed += 1;
                result.access_denied = true;
                if failed.insert(key) {
                    result.failed_names.push(name);
                }
            }
            KillOutcome::Failed => {
                result.failed += 1;
                if failed.insert(key) {
                    result.failed_names.push(name);
                }
            }
        }
    }

    // Ждём, пока процессы исчезнут, чтобы следующий скан не показал умирающие.
    winutil::wait_exit(&handles, Duration::from_millis(1500));
    // Снова открывать будем только то, что действительно закрыли.
    let apps = apps
        .into_iter()
        .filter(|a| closed.contains(&a.key))
        .collect();
    Ok((result, apps))
}

/// Закрытие для игрового режима: ещё и запоминает, как программы были запущены.
pub(crate) fn kill_for_game(
    app: &AppHandle,
    keys: &[String],
) -> Result<(KillResult, Vec<ClosedApp>), String> {
    kill(app, keys, true)
}

/// Имена (ключи) всех запущенных сейчас процессов.
pub(crate) fn running_keys(app: &AppHandle) -> Result<HashSet<String>, String> {
    with_sys(app, |inner| {
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        inner.sys.processes().values().map(process_key).collect()
    })
}

/// Запущен ли процесс с одним из имён `keys`, в командной строке которого есть одно из слов `markers`
/// (в нижнем регистре). Так отличаем Minecraft от TLauncher: оба — javaw.exe. Командную строку прочитать
/// не вышло — считаем, что запущен: лучше попросить закрыть лишний раз, чем испортить файл настроек.
pub(crate) fn running_with_cmd(
    app: &AppHandle,
    keys: &[String],
    markers: &[String],
) -> Result<bool, String> {
    with_sys(app, |inner| {
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        let pids: Vec<Pid> = inner
            .sys
            .processes()
            .iter()
            .filter(|(_, p)| keys.contains(&process_key(p)))
            .map(|(pid, _)| *pid)
            .collect();
        if pids.is_empty() {
            return false;
        }
        let kind = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always);
        inner
            .sys
            .refresh_processes_specifics(ProcessesToUpdate::Some(&pids), false, kind);
        pids.iter()
            .filter_map(|pid| inner.sys.process(*pid))
            .any(|p| {
                let cmd: String = p
                    .cmd()
                    .iter()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .collect::<Vec<_>>()
                    .join(" ");
                cmd.is_empty() || markers.iter().any(|m| cmd.contains(m.as_str()))
            })
    })
}

/// Закрывает все процессы с указанными именами (ключами из `list_processes`).
#[tauri::command]
pub async fn kill_processes(app: AppHandle, keys: Vec<String>) -> Result<KillResult, String> {
    tauri::async_runtime::spawn_blocking(move || kill(&app, &keys, false).map(|(r, _)| r))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_file_description() {
        // Описание у Проводника есть на любом языке Windows («Проводник», «Windows Explorer»…).
        let d = file_description(std::path::Path::new(r"C:\Windows\explorer.exe"));
        assert!(d.is_some_and(|d| !d.is_empty() && d.chars().count() <= 40), "нет описания");
        assert!(file_description(std::path::Path::new(r"C:\Windows\no-such-file.exe")).is_none());
    }

    #[test]
    fn junk_is_stage_one() {
        let c = categorize("onedrive");
        assert!(c.category == Category::Junk && c.stage == 1);
    }

    #[test]
    fn browsers_and_messengers_are_stage_two() {
        assert_eq!(categorize("chrome").stage, 2);
        assert_eq!(categorize("discord").stage, 2);
        assert_eq!(categorize("lghub").stage, 2);
    }

    #[test]
    fn launchers_and_games_never_auto() {
        assert_eq!(categorize("steam").stage, 0);
        assert_eq!(categorize("cs2").stage, 0);
    }

    #[test]
    fn critical_processes_are_protected() {
        for k in [
            "csrss",
            "lsass",
            "explorer",
            "msmpeng",
            "vgc",
            "easyanticheat",
            "faceit",
            "msedgewebview2",
            "upfps",
        ] {
            assert!(is_protected(k), "{k} должен быть защищён");
        }
    }

    #[test]
    fn categories_do_not_overlap_protected() {
        let all = JUNK
            .iter()
            .map(|(n, _)| *n)
            .chain(BROWSERS.iter().copied())
            .chain(MESSENGERS.iter().copied())
            .chain(OVERLAYS.iter().copied())
            .chain(PERIPHERALS.iter().copied())
            .chain(LAUNCHERS.iter().copied());
        for k in all {
            assert!(
                !is_protected(k),
                "{k} одновременно в категории и в защищённых"
            );
        }
    }
}
