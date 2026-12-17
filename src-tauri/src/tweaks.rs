//! Раздел «Настройки Windows»: настройки, которые честно влияют на игры. У каждой — что это,
//! зачем, сколько даёт, варианты и совет под этот ПК. Меняем только по кнопке; перед первым
//! изменением запоминаем, как было, и по кнопке возвращаем ровно это значение.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_SET_VALUE};
use winreg::{HKCU, RegKey};

use crate::gamemode::GameMode;
use crate::hardware::{self, Gpu};
use crate::i18n::{tk, tr};
use crate::trf;
use crate::winsettings::{
    self as ws, BALANCED, GAME_CONFIG, GAME_DVR, GAMEBAR, HIGH_PERF, ULTIMATE,
};
use crate::winutil;

const GRAPHICS_DRIVERS: &str = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
const DX_PREFS: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DX_GLOBAL: &str = "DirectXUserGlobalSettings";
const SWAP_UPGRADE: &str = "SwapEffectUpgradeEnable";

/// Флаг «горячая клавиша включена» у залипания, фильтрации и озвучивания переключения клавиш.
const HOTKEY_ACTIVE: u32 = 4;

// ---------- что было до UpFPS ----------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct RegVal {
    hklm: bool,
    path: String,
    name: String,
    before: Option<u32>,
}

/// Состояние настройки до первого изменения из UpFPS.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Saved {
    Power { scheme: String },
    Reg { values: Vec<RegVal> },
    Hz { hz: u32 },
    Mouse { values: [i32; 3] },
    Keys { flags: [u32; 3] },
    Text { before: Option<String> },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Original {
    saved: Saved,
    /// Подпись прежнего варианта, чтобы показать «было: …».
    label: String,
    /// Когда меняли последний раз — по нему видно, нужна ли ещё перезагрузка.
    changed_at: u64,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Stored {
    originals: HashMap<String, Original>,
    /// Копии схем питания, которые UpFPS создал, если шаблон скрыт (ноутбуки).
    created_high: Option<String>,
    created_ultimate: Option<String>,
}

pub struct TweaksState {
    file: PathBuf,
    lock: Mutex<()>,
}

impl TweaksState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        Self {
            file: dir.join("tweaks.json"),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> Stored {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn write(&self, s: &Stored) -> Result<(), String> {
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let json = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
        std::fs::write(&self.file, json).map_err(|e| trf!("не удалось сохранить, как было: {e}", e))
    }
}

// ---------- окружение ----------

/// Что знаем о ПК, чтобы дать совет.
struct Ctx {
    cpu: Option<String>,
    gpu: Option<Gpu>,
    laptop: bool,
    build: u32,
    game_mode_on: bool,
    game_bar: bool,
}

fn windows_build() -> u32 {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|b| b.trim().parse().ok())
        .unwrap_or(0)
}

/// Есть ли у ПК батарея: тогда это ноутбук (или планшет).
pub(crate) fn is_laptop() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return false;
    }
    // 128 — батареи нет, 255 — неизвестно.
    s.BatteryFlag != 128 && s.BatteryFlag != 255
}

/// Установлен ли Xbox Game Bar (в LTSC и урезанных сборках его нет — тогда и записи нет).
pub fn has_game_bar() -> bool {
    HKCU.open_subkey(r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages")
        .map(|k| k.enum_keys().filter_map(Result::ok).any(|n| n.starts_with("Microsoft.XboxGamingOverlay_")))
        .unwrap_or(false)
}

fn ctx(app: &AppHandle) -> Ctx {
    Ctx {
        cpu: hardware::cpu_name(),
        gpu: hardware::gpu(None),
        laptop: is_laptop(),
        build: windows_build(),
        game_mode_on: app.try_state::<GameMode>().is_some_and(|g| g.is_active()),
        game_bar: has_game_bar(),
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn boot_ms() -> u64 {
    let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    now_ms().saturating_sub(up)
}

// ---------- реестр HKLM ----------

fn hklm_dword(path: &str, name: &str) -> Option<u32> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(path)
        .ok()?
        .get_value(name)
        .ok()
}

fn reg_get(hklm: bool, path: &str, name: &str) -> Option<u32> {
    if hklm {
        hklm_dword(path, name)
    } else {
        ws::get_dword(path, name)
    }
}

fn reg_set(hklm: bool, path: &str, name: &str, v: Option<u32>) -> Result<(), String> {
    let r = if hklm {
        let root = RegKey::predef(HKEY_LOCAL_MACHINE);
        match v {
            Some(v) => root
                .create_subkey(path)
                .and_then(|(k, _)| k.set_value(name, &v)),
            None => match root.open_subkey_with_flags(path, KEY_SET_VALUE) {
                Ok(k) => match k.delete_value(name) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    r => r,
                },
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            },
        }
    } else {
        match v {
            Some(v) => ws::set_dword(path, name, v),
            None => ws::delete_value(path, name),
        }
    };
    r.map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            tr("нужны права администратора — перезапусти UpFPS от имени администратора").to_string()
        } else {
            trf!("не удалось записать в реестр: {e}", e)
        }
    })
}

fn snapshot_reg(list: &[(bool, &str, &str)]) -> Saved {
    Saved::Reg {
        values: list
            .iter()
            .map(|&(hklm, path, name)| RegVal {
                hklm,
                path: path.into(),
                name: name.into(),
                before: reg_get(hklm, path, name),
            })
            .collect(),
    }
}

// ---------- частота монитора ----------

fn current_mode() -> Option<windows_sys::Win32::Graphics::Gdi::DEVMODEW> {
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    unsafe {
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = size_of::<DEVMODEW>() as u16;
        (EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0).then_some(dm)
    }
}

/// Частоты, которые основной монитор умеет при текущем разрешении, от большей к меньшей.
fn refresh_rates() -> Vec<u32> {
    use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, EnumDisplaySettingsW};
    let Some(cur) = current_mode() else {
        return Vec::new();
    };
    let mut rates = Vec::new();
    for i in 0.. {
        let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
        m.dmSize = size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), i, &mut m) } == 0 {
            break;
        }
        if m.dmPelsWidth == cur.dmPelsWidth
            && m.dmPelsHeight == cur.dmPelsHeight
            && m.dmDisplayFrequency > 1
        {
            rates.push(m.dmDisplayFrequency);
        }
    }
    rates.sort_unstable_by(|a, b| b.cmp(a));
    rates.dedup();
    rates
}

/// rustfmt не трогает `trf!`: иначе он разрывает длинный текст на строки, и проверка переводов его не видит.
fn set_refresh(hz: u32) -> Result<(), String> {
    use windows_sys::Win32::Graphics::Gdi::{
        CDS_TEST, CDS_UPDATEREGISTRY, ChangeDisplaySettingsExW, DISP_CHANGE_RESTART,
        DISP_CHANGE_SUCCESSFUL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    };
    let mut dm = current_mode().ok_or(tr("не удалось узнать режим монитора"))?;
    dm.dmDisplayFrequency = hz;
    dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
    unsafe {
        let (no_name, no_param) = (std::ptr::null(), std::ptr::null());
        if ChangeDisplaySettingsExW(no_name, &dm, std::ptr::null_mut(), CDS_TEST, no_param)
            != DISP_CHANGE_SUCCESSFUL
        {
            return Err(trf!("монитор не принимает {hz} Гц при этом разрешении", hz));
        }
        match ChangeDisplaySettingsExW(
            no_name,
            &dm,
            std::ptr::null_mut(),
            CDS_UPDATEREGISTRY,
            no_param,
        ) {
            DISP_CHANGE_SUCCESSFUL | DISP_CHANGE_RESTART => Ok(()),
            code => Err(trf!("Windows не сменил частоту (код {code})", code)),
        }
    }
}

// ---------- мышь и специальные возможности ----------

fn spi_get<T: Copy>(action: u32, value: &mut T) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;
    unsafe {
        SystemParametersInfoW(action, size_of::<T>() as u32, value as *mut T as *mut _, 0) != 0
    }
}

fn spi_set<T: Copy>(action: u32, value: &mut T) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    unsafe {
        SystemParametersInfoW(
            action,
            size_of::<T>() as u32,
            value as *mut T as *mut _,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        ) != 0
    }
}

/// [порог 1, порог 2, ускорение]. Ускорение ≠ 0 — «Повышенная точность установки указателя» включена.
fn mouse_get() -> Option<[i32; 3]> {
    use windows_sys::Win32::UI::WindowsAndMessaging::SPI_GETMOUSE;
    let mut v = [0i32; 3];
    // Для SPI_GETMOUSE uiParam должен быть 0, а не размер.
    let ok = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            SPI_GETMOUSE,
            0,
            v.as_mut_ptr() as *mut _,
            0,
        ) != 0
    };
    ok.then_some(v)
}

fn mouse_set(mut v: [i32; 3]) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_SETMOUSE, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETMOUSE,
            0,
            v.as_mut_ptr() as *mut _,
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        ) != 0
    };
    if ok {
        Ok(())
    } else {
        Err(tr("Windows не принял настройку мыши").into())
    }
}

/// STICKYKEYS и TOGGLEKEYS: размер и флаги.
#[repr(C)]
#[derive(Clone, Copy)]
struct KeysFlags {
    size: u32,
    flags: u32,
}

/// FILTERKEYS: размер, флаги и четыре задержки.
#[repr(C)]
#[derive(Clone, Copy)]
struct FilterKeys {
    size: u32,
    flags: u32,
    wait: u32,
    delay: u32,
    repeat: u32,
    bounce: u32,
}

/// Флаги залипания, фильтрации и озвучивания переключения клавиш.
fn keys_get() -> Option<[u32; 3]> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETFILTERKEYS, SPI_GETSTICKYKEYS, SPI_GETTOGGLEKEYS,
    };
    let mut sticky = KeysFlags {
        size: size_of::<KeysFlags>() as u32,
        flags: 0,
    };
    let mut toggle = sticky;
    let mut filter = FilterKeys {
        size: size_of::<FilterKeys>() as u32,
        flags: 0,
        wait: 0,
        delay: 0,
        repeat: 0,
        bounce: 0,
    };
    (spi_get(SPI_GETSTICKYKEYS, &mut sticky)
        && spi_get(SPI_GETFILTERKEYS, &mut filter)
        && spi_get(SPI_GETTOGGLEKEYS, &mut toggle))
    .then_some([sticky.flags, filter.flags, toggle.flags])
}

fn keys_set(flags: [u32; 3]) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETFILTERKEYS, SPI_SETFILTERKEYS, SPI_SETSTICKYKEYS, SPI_SETTOGGLEKEYS,
    };
    let mut sticky = KeysFlags {
        size: size_of::<KeysFlags>() as u32,
        flags: flags[0],
    };
    let mut toggle = KeysFlags {
        size: size_of::<KeysFlags>() as u32,
        flags: flags[2],
    };
    // У фильтрации ещё задержки — их берём текущие, меняем только флаги.
    let mut filter = FilterKeys {
        size: size_of::<FilterKeys>() as u32,
        flags: 0,
        wait: 0,
        delay: 0,
        repeat: 0,
        bounce: 0,
    };
    if !spi_get(SPI_GETFILTERKEYS, &mut filter) {
        return Err(tr("не удалось прочитать настройки клавиатуры").into());
    }
    filter.flags = flags[1];
    if spi_set(SPI_SETSTICKYKEYS, &mut sticky)
        && spi_set(SPI_SETFILTERKEYS, &mut filter)
        && spi_set(SPI_SETTOGGLEKEYS, &mut toggle)
    {
        Ok(())
    } else {
        Err(tr("Windows не принял настройку клавиатуры").into())
    }
}

// ---------- оптимизация оконных игр (Windows 11) ----------

/// Значение ключа в строке вида `A=1;B=0;`.
fn dx_get(text: &str, key: &str) -> Option<String> {
    text.split(';')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
}

/// Ставит `key=value` в строке `A=1;B=0;`, остальное не трогает.
fn dx_put(text: &str, key: &str, value: &str) -> String {
    let mut parts: Vec<String> = text
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .filter(|p| p.split_once('=').map(|(k, _)| k.trim()) != Some(key))
        .map(str::to_string)
        .collect();
    parts.push(format!("{key}={value}"));
    let mut out = parts.join(";");
    out.push(';');
    out
}

fn dx_text() -> Option<String> {
    HKCU.open_subkey(DX_PREFS)
        .ok()?
        .get_value::<String, _>(DX_GLOBAL)
        .ok()
}

fn dx_write(text: Option<&str>) -> Result<(), String> {
    let r = match text {
        Some(t) => HKCU
            .create_subkey(DX_PREFS)
            .and_then(|(k, _)| k.set_value(DX_GLOBAL, &t)),
        None => ws::delete_value(DX_PREFS, DX_GLOBAL),
    };
    r.map_err(|e| trf!("не удалось записать в реестр: {e}", e))
}

// ---------- описание настроек ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OptionView {
    id: String,
    label: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TweakView {
    id: &'static str,
    title: &'static str,
    /// Что это такое.
    what: &'static str,
    /// Что даёт в играх — честно, с цифрами, где они есть.
    effect: String,
    options: Vec<OptionView>,
    current: Option<String>,
    current_label: String,
    recommended: Option<String>,
    reason: String,
    /// Стоит ли совет (или совета нет — «без разницы»).
    ok: bool,
    /// Почему сейчас нельзя поменять.
    locked: Option<String>,
    /// Изменено из UpFPS: как было до этого.
    original: Option<String>,
    /// Изменение вступит в силу после перезагрузки.
    reboot_pending: bool,
    reboot: bool,
}

fn opt(id: &str, label: &str) -> OptionView {
    OptionView {
        id: id.into(),
        label: label.into(),
    }
}

const IDS: &[&str] = &[
    "refresh",
    "power",
    "gameMode",
    "gameDvr",
    "hags",
    "windowed",
    "mouseAccel",
    "accessKeys",
];

const GAME_MODE_LOCK: &str =
    tk("Сейчас этим управляет игровой режим UpFPS. Выключи его — и можно менять.");

/// Текущее состояние одной настройки: варианты, что стоит, совет.
/// Без rustfmt: он разрывает длинные тексты в `tr(…)`/`trf!(…)` на строки, и проверка переводов их не видит.
fn view(id: &'static str, c: &Ctx) -> Option<TweakView> {
    let mut v = TweakView {
        id,
        title: "",
        what: "",
        effect: String::new(),
        options: Vec::new(),
        current: None,
        current_label: String::new(),
        recommended: None,
        reason: String::new(),
        ok: true,
        locked: None,
        original: None,
        reboot_pending: false,
        reboot: false,
    };
    match id {
        "refresh" => {
            let rates = refresh_rates();
            let mode = current_mode()?;
            if rates.is_empty() {
                return None;
            }
            let (hz, max) = (mode.dmDisplayFrequency, rates[0]);
            v.title = tr("Частота обновления монитора");
            v.what = tr(
                "Сколько раз в секунду монитор обновляет картинку. Windows часто ставит 60 Гц даже на игровом мониторе — например, после переустановки драйвера.",
            );
            v.effect = trf!(
                "Самое заметное из всех настроек: при {hz} Гц ты видишь не больше {hz} кадров в секунду, сколько бы FPS ни выдавала игра.",
                hz
            );
            v.options = rates
                .iter()
                .map(|r| opt(&r.to_string(), &trf!("{hz} Гц", hz = r)))
                .collect();
            v.current = Some(hz.to_string());
            v.current_label = trf!("{hz} Гц", hz);
            v.recommended = Some(max.to_string());
            v.reason = if hz >= max {
                trf!(
                    "Стоит максимум, который монитор умеет при {w}×{h}.",
                    w = mode.dmPelsWidth,
                    h = mode.dmPelsHeight
                )
            } else {
                trf!(
                    "Монитор умеет {max} Гц — включи максимум. Меняется сразу, без перезагрузки.",
                    max
                )
            };
        }
        "power" => {
            let cur = ws::active_scheme();
            let name = cur
                .and_then(ws::scheme_name)
                .unwrap_or_else(|| tr("неизвестная").into());
            let lname = name.to_lowercase();
            v.title = tr("Схема питания");
            v.what = tr(
                "Как Windows управляет частотой процессора: сбрасывать её в простое или держать высокой.",
            );
            v.effect = tr("Обычно 0–3% FPS: на «Высокой» процессор не засыпает между кадрами, реже бывают просадки. Расплата — чуть больше тепла и расход энергии в простое.").into();
            v.options = vec![
                opt("balanced", tr("Сбалансированная")),
                opt("high", tr("Высокая производительность")),
                opt("ultimate", tr("Максимальная производительность")),
            ];
            v.current = match cur {
                Some(g) if g == BALANCED => Some("balanced".into()),
                Some(g)
                    if g == ULTIMATE
                        || lname.contains("максимальная") // i18n: нет
                        || lname.contains("ultimate") =>
                {
                    Some("ultimate".into())
                }
                Some(g) if ws::is_high_perf(g) => Some("high".into()),
                Some(_)
                    if lname.contains("сбаланс") // i18n: нет
                        || lname.contains("balanced") =>
                {
                    Some("balanced".into())
                }
                _ => None,
            };
            v.current_label = name;
            let cpu = c.cpu.clone().unwrap_or_default();
            if ws::needs_balanced(&cpu) {
                v.recommended = Some("balanced".into());
                v.reason = trf!(
                    "У {cpu} два блока ядер: AMD уводит игру на быстрый блок только на «Сбалансированной» схеме вместе с игровым режимом Windows. «Высокая» здесь может снизить FPS.",
                    cpu
                );
            } else if c.laptop {
                v.recommended = Some("balanced".into());
                v.reason = tr("Это ноутбук: «Высокая» постоянно греет его и сажает батарею. Игровой режим UpFPS включает её только на время игры.").into();
            } else {
                v.recommended = Some("high".into());
                v.reason = tr("Настольный ПК: «Высокая» — самый ровный FPS. «Максимальная» почти ничего не добавляет, но тратит больше энергии в простое.").into();
            }
            if c.game_mode_on {
                v.locked = Some(tr(GAME_MODE_LOCK).into());
            }
        }
        "gameMode" => {
            let on = ws::get_dword(GAMEBAR, "AutoGameModeEnabled") != Some(0);
            v.title = tr("Игровой режим Windows");
            v.what = tr(
                "Встроенный в Windows режим: пока идёт игра, она получает приоритет, а обновления Windows не ставятся.",
            );
            v.effect = tr(
                "На FPS почти не влияет, но убирает редкие фризы от фоновых задач и обновлений.",
            )
            .into();
            v.options = vec![opt("on", tr("Включён")), opt("off", tr("Выключен"))];
            v.current = Some(if on { "on" } else { "off" }.into());
            v.current_label = if on {
                tr("Включён")
            } else {
                tr("Выключен")
            }
            .into();
            v.recommended = Some("on".into());
            v.reason = tr("Microsoft и производители процессоров советуют держать включённым. Раньше были жалобы на заикания, в Windows 10 2004+ и 11 их исправили.").into();
            if c.game_mode_on {
                v.locked = Some(tr(GAME_MODE_LOCK).into());
            }
        }
        "gameDvr" => {
            v.title = tr("Запись видео игры в фоне");
            v.what = tr(
                "Windows может всё время записывать видео последних минут игры, чтобы сохранить момент задним числом. Это делает встроенное приложение Xbox Game Bar (Win+G), к приставке Xbox оно отношения не имеет.",
            );
            v.effect = tr("Пока запись включена, видеокарта и диск постоянно кодируют видео: это несколько процентов FPS и лишние просадки.").into();
            v.options = vec![opt("off", tr("Выключена")), opt("on", tr("Включена"))];
            if !c.game_bar {
                v.current = Some("off".into());
                v.current_label = tr("Xbox Game Bar не установлен").into();
                v.recommended = Some("off".into());
                v.reason = tr("На этом ПК нет Xbox Game Bar — записи нет, менять нечего.").into();
                v.locked = Some(tr("Нечего выключать: Xbox Game Bar не установлен.").into());
            } else {
                let off = ws::dvr_off();
                v.current = Some(if off { "off" } else { "on" }.into());
                v.current_label = if off {
                    tr("Выключена")
                } else {
                    tr("Включена")
                }
                .into();
                v.recommended = Some("off".into());
                v.reason = tr("Если нужны клипы, лучше записывать через NVIDIA App или AMD Adrenalin — они нагружают меньше.").into();
                if c.game_mode_on {
                    v.locked = Some(tr(GAME_MODE_LOCK).into());
                }
            }
        }
        "hags" => {
            let gpu = c.gpu.as_ref()?;
            if c.build < 19041 || !hags_capable(gpu) {
                return None;
            }
            let mode = hklm_dword(GRAPHICS_DRIVERS, "HwSchMode");
            v.title = tr("Аппаратное планирование GPU");
            v.what = tr(
                "Видеокарта сама распределяет свою память и очередь задач, без помощи процессора (HAGS).",
            );
            v.effect = tr("На FPS почти не влияет (±1–2%). Обязателен для генерации кадров DLSS 3/4 на RTX 40 и 50.").into();
            v.options = vec![opt("on", tr("Включено")), opt("off", tr("Выключено"))];
            v.reboot = true;
            v.current = match mode {
                Some(2) => Some("on".into()),
                Some(1) => Some("off".into()),
                _ => None,
            };
            v.current_label = match mode {
                Some(2) => tr("Включено").into(),
                Some(1) => tr("Выключено").into(),
                _ => tr("Как решил Windows").into(),
            };
            let lname = gpu.name.to_lowercase();
            if gpu.vendor == hardware::VENDOR_NVIDIA
                && (lname.contains("rtx 40") || lname.contains("rtx 50"))
            {
                v.recommended = Some("on".into());
                v.reason = trf!(
                    "{gpu} умеет генерацию кадров DLSS — без этой настройки она не включится.",
                    gpu = gpu.name
                );
            } else {
                v.reason = tr("Для твоей видеокарты разницы почти нет — оставь как есть. Включай, если в какой-то игре появились заикания с ним или без него, и сравни замером.").into();
            }
        }
        "windowed" => {
            if c.build < 22621 {
                return None;
            }
            let text = dx_text().unwrap_or_default();
            let cur = dx_get(&text, SWAP_UPGRADE);
            v.title = tr("Оптимизация оконных игр");
            v.what = tr(
                "Windows 11 переводит старые игры DirectX 10/11 в окне и «без рамки» на современный способ вывода кадров.",
            );
            v.effect =
                tr("Ниже задержка и ровнее кадры в оконном режиме — почти как в полноэкранном.")
                    .into();
            v.options = vec![opt("on", tr("Включена")), opt("off", tr("Выключена"))];
            v.current = match cur.as_deref() {
                Some("1") => Some("on".into()),
                Some("0") => Some("off".into()),
                _ => None,
            };
            v.current_label = match cur.as_deref() {
                Some("1") => tr("Включена").into(),
                Some("0") => tr("Выключена").into(),
                _ => tr("Как решил Windows").into(),
            };
            v.recommended = Some("on".into());
            v.reason =
                tr("Полезно всем, кто играет в окне без рамки. На полноэкранные игры не влияет.")
                    .into();
        }
        "mouseAccel" => {
            let m = mouse_get()?;
            let on = m[2] != 0;
            v.title = tr("Ускорение мыши");
            v.what = tr(
                "«Повышенная точность установки указателя»: чем быстрее движешь мышь, тем дальше уезжает курсор.",
            );
            v.effect = tr("На FPS не влияет. Без ускорения одно и то же движение всегда поворачивает прицел на один угол — проще набить руку.").into();
            v.options = vec![opt("off", tr("Выключено")), opt("on", tr("Включено"))];
            v.current = Some(if on { "on" } else { "off" }.into());
            v.current_label = if on {
                tr("Включено")
            } else {
                tr("Выключено")
            }
            .into();
            v.recommended = Some("off".into());
            v.reason = tr("Так играют почти все профи. CS2 и Valorant читают мышь напрямую — там это не влияет, но влияет на рабочий стол и игры без «прямого ввода».").into();
        }
        "accessKeys" => {
            let f = keys_get()?;
            let active = f.iter().filter(|x| *x & HOTKEY_ACTIVE != 0).count();
            v.title = tr("Залипание клавиш по Shift");
            v.what = tr(
                "Пять нажатий Shift или долгое удержание правого Shift (и NumLock) открывают окно специальных возможностей.",
            );
            v.effect =
                tr("На FPS не влияет, но такое окно сворачивает игру посреди раунда.").into();
            v.options = vec![
                opt("off", tr("Окна не появляются")),
                opt("on", tr("Как в Windows")),
            ];
            v.current = match active {
                0 => Some("off".into()),
                3 => Some("on".into()),
                _ => None,
            };
            v.current_label = match active {
                0 => tr("Окна не появляются").into(),
                3 => tr("Как в Windows").into(),
                _ => tr("Частично выключено").into(),
            };
            v.recommended = Some("off".into());
            v.reason = tr("Сами специальные возможности остаются в Параметрах Windows — выключаем только сочетания клавиш.").into();
        }
        _ => return None,
    }
    v.ok = v.recommended.is_none() || v.recommended == v.current;
    if id == "power" && v.current.is_none() {
        // Своя схема пользователя: что в ней — не знаем, не считаем ошибкой.
        v.ok = true;
        v.reason = trf!(
            "У тебя своя схема «{name}» — UpFPS её не трогает. {reason}",
            name = v.current_label,
            reason = v.reason
        );
    }
    Some(v)
}

/// Поддерживает ли видеокарта HAGS (по поколению: NVIDIA GTX 10 и новее, AMD RX 5000+, Intel Arc).
fn hags_capable(gpu: &Gpu) -> bool {
    let n = gpu.name.to_lowercase();
    if n.contains("rtx") || n.contains("gtx 16") || n.contains("gtx 10") {
        return true;
    }
    if n.contains("arc") {
        return true;
    }
    // Radeon RX 5500–5700, 6000, 7000, 9000 (RDNA); RX 580 и старше — нет.
    n.split_whitespace()
        .skip_while(|w| *w != "rx")
        .nth(1)
        .and_then(|m| {
            m.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse::<u32>()
                .ok()
        })
        .is_some_and(|m| (5500..10000).contains(&m))
}

/// Снимок того, как настройка стоит сейчас — чтобы потом вернуть.
fn snapshot(id: &str) -> Option<Saved> {
    Some(match id {
        "refresh" => Saved::Hz {
            hz: current_mode()?.dmDisplayFrequency,
        },
        "power" => Saved::Power {
            scheme: ws::guid_str(ws::active_scheme()?),
        },
        "gameMode" => snapshot_reg(&[
            (false, GAMEBAR, "AutoGameModeEnabled"),
            (false, GAMEBAR, "AllowAutoGameMode"),
        ]),
        "gameDvr" => snapshot_reg(&[
            (false, GAME_CONFIG, "GameDVR_Enabled"),
            (false, GAME_DVR, "AppCaptureEnabled"),
        ]),
        "hags" => snapshot_reg(&[(true, GRAPHICS_DRIVERS, "HwSchMode")]),
        "windowed" => Saved::Text { before: dx_text() },
        "mouseAccel" => Saved::Mouse {
            values: mouse_get()?,
        },
        "accessKeys" => Saved::Keys { flags: keys_get()? },
        _ => return None,
    })
}

fn restore(saved: &Saved) -> Result<(), String> {
    match saved {
        Saved::Hz { hz } => set_refresh(*hz),
        Saved::Power { scheme } => {
            if ws::parse_guid(scheme).is_some_and(ws::set_scheme) || ws::set_scheme(BALANCED) {
                Ok(())
            } else {
                Err(tr("не удалось вернуть схему питания").into())
            }
        }
        Saved::Reg { values } => values
            .iter()
            .try_for_each(|r| reg_set(r.hklm, &r.path, &r.name, r.before)),
        Saved::Text { before } => dx_write(before.as_deref()),
        Saved::Mouse { values } => mouse_set(*values),
        Saved::Keys { flags } => keys_set(*flags),
    }
}

fn apply(id: &str, option: &str, st: &mut Stored) -> Result<(), String> {
    let on = option == "on";
    match (id, option) {
        ("refresh", hz) => {
            let hz: u32 = hz.parse().map_err(|_| tr("неизвестная частота"))?;
            if !refresh_rates().contains(&hz) {
                return Err(trf!("монитор не умеет {hz} Гц при этом разрешении", hz));
            }
            set_refresh(hz)
        }
        ("power", "balanced") => {
            if ws::set_scheme(BALANCED) {
                Ok(())
            } else {
                Err(tr("не удалось включить «Сбалансированную» схему").into())
            }
        }
        ("power", "high") => ws::enable_scheme(HIGH_PERF, &mut st.created_high),
        ("power", "ultimate") => ws::enable_scheme(ULTIMATE, &mut st.created_ultimate),
        ("gameMode", "on" | "off") => {
            reg_set(false, GAMEBAR, "AutoGameModeEnabled", Some(on as u32))?;
            reg_set(false, GAMEBAR, "AllowAutoGameMode", Some(on as u32))
        }
        ("gameDvr", "on" | "off") => {
            reg_set(false, GAME_CONFIG, "GameDVR_Enabled", Some(on as u32))?;
            reg_set(false, GAME_DVR, "AppCaptureEnabled", Some(on as u32))
        }
        ("hags", "on" | "off") => reg_set(
            true,
            GRAPHICS_DRIVERS,
            "HwSchMode",
            Some(if on { 2 } else { 1 }),
        ),
        ("windowed", "on" | "off") => {
            let text = dx_text().unwrap_or_default();
            dx_write(Some(&dx_put(
                &text,
                SWAP_UPGRADE,
                if on { "1" } else { "0" },
            )))
        }
        ("mouseAccel", "on") => mouse_set([6, 10, 1]),
        ("mouseAccel", "off") => mouse_set([0, 0, 0]),
        ("accessKeys", "on" | "off") => {
            let f = keys_get().ok_or(tr("не удалось прочитать настройки клавиатуры"))?;
            let set = |x: u32| {
                if on {
                    x | HOTKEY_ACTIVE
                } else {
                    x & !HOTKEY_ACTIVE
                }
            };
            keys_set([set(f[0]), set(f[1]), set(f[2])])
        }
        _ => Err(tr("неизвестная настройка").into()),
    }
}

// ---------- команды ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TweaksStatus {
    items: Vec<TweakView>,
    is_admin: bool,
    laptop: bool,
    windows_build: u32,
}

fn status(app: &AppHandle) -> TweaksStatus {
    let c = ctx(app);
    let stored = app.state::<TweaksState>().read();
    let boot = boot_ms();
    let items = IDS
        .iter()
        .filter_map(|id| view(id, &c))
        .map(|mut v| {
            if let Some(o) = stored.originals.get(v.id) {
                v.original = Some(o.label.clone());
                v.reboot_pending = v.reboot && o.changed_at > boot;
            }
            v
        })
        .collect();
    TweaksStatus {
        items,
        is_admin: winutil::is_elevated(),
        laptop: c.laptop,
        windows_build: c.build,
    }
}

#[tauri::command]
pub fn tweaks_status(app: AppHandle) -> TweaksStatus {
    status(&app)
}

#[tauri::command]
pub fn tweak_set(app: AppHandle, id: String, option: String) -> Result<TweaksStatus, String> {
    let c = ctx(&app);
    let before = view(
        IDS.iter()
            .find(|i| **i == id)
            .ok_or(tr("неизвестная настройка"))?,
        &c,
    )
    .ok_or(tr("эта настройка недоступна на этом ПК"))?;
    if let Some(why) = before.locked {
        return Err(why);
    }
    if !before.options.iter().any(|o| o.id == option) {
        return Err(tr("неизвестный вариант").into());
    }
    let state = app.state::<TweaksState>();
    let _guard = state.lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut stored = state.read();
    // Как было — только при первом изменении: «Вернуть» возвращает состояние до UpFPS.
    if !stored.originals.contains_key(&id) {
        let saved = snapshot(&id).ok_or(tr("не удалось прочитать текущее значение"))?;
        stored.originals.insert(
            id.clone(),
            Original {
                saved,
                label: before.current_label.clone(),
                changed_at: 0,
            },
        );
    }
    apply(&id, &option, &mut stored)?;
    // Вернули ровно как было — запоминать больше нечего.
    let now_saved = snapshot(&id);
    if let Some(o) = stored.originals.get_mut(&id) {
        if now_saved.as_ref() == Some(&o.saved) {
            stored.originals.remove(&id);
        } else {
            o.changed_at = now_ms();
        }
    }
    state.write(&stored)?;
    drop(_guard);
    Ok(status(&app))
}

#[tauri::command]
pub fn tweak_revert(app: AppHandle, id: String) -> Result<TweaksStatus, String> {
    let c = ctx(&app);
    if let Some(why) = IDS
        .iter()
        .find(|i| **i == id)
        .and_then(|i| view(i, &c))
        .and_then(|v| v.locked)
    {
        return Err(why);
    }
    let state = app.state::<TweaksState>();
    let _guard = state.lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut stored = state.read();
    let o = stored
        .originals
        .get(&id)
        .cloned()
        .ok_or(tr("Возвращать нечего: UpFPS эту настройку не менял."))?;
    restore(&o.saved)?;
    stored.originals.remove(&id);
    state.write(&stored)?;
    drop(_guard);
    Ok(status(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dx_string_keeps_other_keys() {
        assert_eq!(dx_put("", SWAP_UPGRADE, "1"), "SwapEffectUpgradeEnable=1;");
        assert_eq!(
            dx_put(
                "VRROptimizeEnable=0;SwapEffectUpgradeEnable=0;",
                SWAP_UPGRADE,
                "1"
            ),
            "VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;"
        );
        assert_eq!(
            dx_get(
                "VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;",
                SWAP_UPGRADE
            )
            .as_deref(),
            Some("1")
        );
        assert_eq!(dx_get("VRROptimizeEnable=0;", SWAP_UPGRADE), None);
    }

    #[test]
    fn saved_survives_json() {
        let list = vec![
            Saved::Power {
                scheme: ws::guid_str(BALANCED),
            },
            Saved::Reg {
                values: vec![RegVal {
                    hklm: true,
                    path: GRAPHICS_DRIVERS.into(),
                    name: "HwSchMode".into(),
                    before: None,
                }],
            },
            Saved::Hz { hz: 144 },
            Saved::Mouse { values: [6, 10, 1] },
            Saved::Keys {
                flags: [510, 126, 62],
            },
            Saved::Text {
                before: Some("A=1;".into()),
            },
        ];
        let json = serde_json::to_string(&list).unwrap();
        let back: Vec<Saved> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, list);
    }

    #[test]
    fn hags_by_generation() {
        let g = |name: &str| Gpu {
            name: name.into(),
            vendor: 0,
            device: 0,
            vram_bytes: 0,
            tier: hardware::GpuTier::Unknown,
        };
        assert!(hags_capable(&g("NVIDIA GeForce RTX 4070 SUPER")));
        assert!(hags_capable(&g("NVIDIA GeForce GTX 1060 6GB")));
        assert!(hags_capable(&g("AMD Radeon RX 6600")));
        assert!(!hags_capable(&g("NVIDIA GeForce GTX 970")));
        assert!(!hags_capable(&g("AMD Radeon RX 580")));
        assert!(!hags_capable(&g("AMD Radeon(TM) RX 560 Series")));
        assert!(hags_capable(&g("AMD Radeon RX 5700 XT")));
        assert!(hags_capable(&g("AMD Radeon RX 9070 XT")));
        assert!(!hags_capable(&g("Intel(R) UHD Graphics 630")));
    }

    /// Только читает: что видит раздел на этом ПК.
    #[test]
    #[ignore = "читает настройки этого ПК (ничего не меняет)"]
    fn live_view() {
        let c = Ctx {
            cpu: hardware::cpu_name(),
            gpu: hardware::gpu(None),
            laptop: is_laptop(),
            build: windows_build(),
            game_mode_on: false,
            game_bar: has_game_bar(),
        };
        println!(
            "build {} laptop {} game bar {}",
            c.build, c.laptop, c.game_bar
        );
        for id in IDS {
            match view(id, &c) {
                Some(v) => println!(
                    "{:<11} сейчас {:<28} совет {:<10} ok {} | {:?}",
                    v.id,
                    v.current_label,
                    v.recommended.unwrap_or_default(),
                    v.ok,
                    v.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>()
                ),
                None => println!("{id:<11} недоступно"),
            }
        }
        println!("mouse {:?} keys {:?}", mouse_get(), keys_get());
    }
}
