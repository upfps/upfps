//! Раздел «Устройства»: заряд мышей и наушников, DPI и частота опроса мышей Logitech,
//! фирменные программы, которые тоже управляют устройствами. Подсветка — в `rgb.rs`.
//! Откуда берём: Logitech HID++ (`logitech.rs`), HeadsetControl (`headset.rs`), заряд
//! Bluetooth-устройств из Windows (`drivers::bt_batteries`).

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::i18n::tr;
use crate::logitech::{self, Dpi, HidppError, Kind};

/// Заряд меняется медленно: раз в минуту достаточно.
const POLL: Duration = Duration::from_secs(60);
/// Пока ничего не нашли или мышь спит — проверяем чаще, чтобы заряд появился сразу.
const POLL_FAST: Duration = Duration::from_secs(15);
/// Наушников нет — HeadsetControl запускаем не чаще, чем раз в 2 минуты.
const HEADSET_RECHECK: Duration = Duration::from_secs(120);

/// Заряд, при котором пора заряжать (как LOW_BATTERY в интерфейсе).
pub const LOW_BATTERY: u8 = 20;

const GHUB: &str = "Logitech G HUB";

/// Настройки мыши Logitech для интерфейса.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MouseView {
    pub dpi: Option<Dpi>,
    /// Частота опроса: интервал в мс (1 мс = 1000 Гц).
    pub rate_ms: Option<u8>,
    pub rates_ms: Vec<u8>,
    /// UpFPS поменяла DPI или частоту — есть что возвращать.
    pub changed: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    /// "mouse" | "keyboard" | "headset" | "gamepad" | "other"
    pub kind: &'static str,
    pub name: String,
    pub battery: Option<u8>,
    pub charging: bool,
    /// Сейчас не на связи (спит или выключено) — заряд последний известный.
    pub asleep: bool,
    /// "logitech" | "headset" | "bluetooth"
    pub source: &'static str,
    pub mouse: Option<MouseView>,
}

/// Фирменная программа, которая тоже управляет устройствами.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VendorApp {
    pub name: &'static str,
    /// Чем управляет: "logitech" (мыши Logitech), "lighting", "headset".
    pub affects: &'static [&'static str],
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct DevicesStatus {
    pub devices: Vec<Device>,
    /// Первый опрос уже прошёл: до него в интерфейсе «ищу…», а не «не найдено».
    pub scanned: bool,
    pub apps: Vec<VendorApp>,
}

/// DPI и частота, которые задали в UpFPS, и какими они были до этого.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct MouseSaved {
    dpi: Option<u16>,
    rate_ms: Option<u8>,
    orig_dpi: Option<u16>,
    orig_rate_ms: Option<u8>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Saved {
    /// По имени мыши («Logitech G305»).
    mice: BTreeMap<String, MouseSaved>,
}

pub struct DevicesState {
    file: PathBuf,
    status: Mutex<DevicesStatus>,
    saved: Mutex<Saved>,
    /// Доступ к HID: опрос и команды идут по очереди.
    hid: Mutex<Option<hidapi::HidApi>>,
    headset_checked: Mutex<Option<Instant>>,
}

impl DevicesState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        let file = dir.join("devices.json");
        let saved = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            file,
            status: Mutex::default(),
            saved: Mutex::new(saved),
            hid: Mutex::new(None),
            headset_checked: Mutex::new(None),
        }
    }

    fn store(&self) {
        let s = self.saved.lock().unwrap();
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(
            &self.file,
            serde_json::to_string_pretty(&*s).unwrap_or_default(),
        );
    }

    /// Мышь с известным зарядом — для иконки и подсказки трея.
    pub fn mouse(&self) -> Option<Device> {
        let st = self.status.lock().ok()?;
        st.devices
            .iter()
            .find(|d| d.kind == "mouse" && d.battery.is_some())
            .cloned()
    }
}

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Mouse => "mouse",
        Kind::Keyboard => "keyboard",
        Kind::Headset => "headset",
        Kind::Other => "other",
    }
}

/// «G305 Lightspeed Wireless Gaming Mouse» → «Logitech G305».
pub fn short_name(raw: &str) -> String {
    const NOISE: [&str; 7] = [
        "lightspeed",
        "wireless",
        "gaming",
        "mouse",
        "headset",
        "keyboard",
        "logitech",
    ];
    let words: Vec<&str> = raw
        .split_whitespace()
        .filter(|w| !NOISE.contains(&w.to_lowercase().as_str()))
        .collect();
    if words.is_empty() {
        format!("Logitech {}", raw.trim())
    } else {
        format!("Logitech {}", words.join(" "))
    }
}

/// Тип Bluetooth-устройства по имени (Windows отдельно его не сообщает).
fn guess_kind(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&[
        "mouse",
        "мыш", // i18n: нет
        "mx master",
        "mx anywhere",
    ]) {
        "mouse"
    } else if has(&[
        "keyboard", "клав", // i18n: нет
        "keys",
    ]) {
        "keyboard"
    } else if has(&[
        "controller",
        "gamepad",
        "xbox",
        "dualsense",
        "dualshock",
        "joy-con",
        "геймпад", // i18n: нет
    ]) {
        "gamepad"
    } else if has(&[
        "headset",
        "headphone",
        "наушник", // i18n: нет
        "buds",
        "airpods",
        "earbuds",
        "hands-free",
        "wh-",
        "wf-",
        "jbl",
        "jabra",
        "sony",
        "beats",
        "soundcore",
        "freebuds",
        "marshall",
    ]) {
        "headset"
    } else {
        "other"
    }
}

// ---------- фирменные программы ----------

const VENDOR_APPS: &[(&str, &[&str], &[&str])] = &[
    (
        GHUB,
        &["lghub", "lghub_agent", "lghub_system_tray"],
        &["logitech", "lighting"],
    ),
    (
        "ASUS Armoury Crate",
        &[
            "armourycrate",
            "armourycrate.usersessionhelper",
            "lightingservice",
        ],
        &["lighting"],
    ),
    (
        "Razer Synapse",
        &[
            "razer synapse 3",
            "razer synapse service",
            "razer synapse service process",
            "razercentralservice",
            "razerappengine",
        ],
        &["lighting", "headset"],
    ),
    (
        "Corsair iCUE",
        &["icue", "corsair.service"],
        &["lighting", "headset"],
    ),
    (
        "SteelSeries GG",
        &["steelseriesgg", "steelseriesengine"],
        &["lighting", "headset"],
    ),
    (
        "HyperX NGENUITY",
        &["ngenuity", "ngenuity2", "hyperx ngenuity"],
        &["lighting", "headset"],
    ),
    ("SignalRGB", &["signalrgb"], &["lighting"]),
    (
        "MSI Mystic Light",
        &["mysticlight", "mystic_light", "ledkeeper", "ledkeeper2"],
        &["lighting"],
    ),
    ("OpenRGB", &["openrgb"], &["lighting"]),
];

fn vendor_apps_in(keys: &HashSet<String>) -> Vec<VendorApp> {
    VENDOR_APPS
        .iter()
        .filter(|(_, procs, _)| procs.iter().any(|p| keys.contains(*p)))
        .map(|&(name, _, affects)| VendorApp { name, affects })
        .collect()
}

/// Какие фирменные программы сейчас работают. Наш собственный OpenRGB (запущен UpFPS) не в счёт.
pub fn vendor_apps() -> Vec<VendorApp> {
    let Ok(mut sys) = sysinfo::System::new() else {
        return Vec::new();
    };
    sys.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let me = std::process::id();
    let keys: HashSet<String> = sys
        .processes()
        .values()
        .filter(|p| p.parent().is_none_or(|pp| pp.as_u32() != me))
        .map(crate::processes::process_key)
        .collect();
    vendor_apps_in(&keys)
}

// ---------- опрос ----------

fn mouse_view(m: &logitech::MouseInfo, changed: bool) -> MouseView {
    MouseView {
        dpi: m.dpi.clone(),
        rate_ms: m.rate_ms,
        rates_ms: m.rates_ms.clone(),
        changed,
    }
}

/// Ставит мыши то, что задали в UpFPS (после переподключения мышь берёт настройки из своей памяти).
fn reapply(ch: &logitech::Channel, idx: u8, want: &MouseSaved, m: &mut logitech::MouseInfo) {
    if let (Some(d), Some(cur)) = (want.dpi, m.dpi.as_mut())
        && cur.current != d
        && let Ok(v) = logitech::set_dpi(ch, idx, cur.snap(d))
    {
        cur.current = v;
    }
    if let Some(r) = want.rate_ms
        && m.rate_ms.is_some_and(|cur| cur != r)
        && let Ok(v) = logitech::set_rate(ch, idx, r)
    {
        m.rate_ms = Some(v);
    }
}

fn poll_logitech(st: &DevicesState, prev: &[Device], ghub: bool) -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    let mut receivers: Vec<String> = Vec::new();
    let mut hid = st.hid.lock().unwrap();
    if hid.is_none() {
        *hid = hidapi::HidApi::new().ok();
    }
    let Some(api) = hid.as_mut() else { return out };
    let _ = api.refresh_devices();
    let saved = st.saved.lock().unwrap();
    for ch in logitech::channels(api) {
        let prefix = format!("logi-{:04x}-", ch.product_id);
        receivers.push(prefix.clone());
        for f in logitech::scan(&ch) {
            let id = format!("{prefix}{}", f.index);
            let name = short_name(&f.name);
            let want = saved.mice.get(&name);
            let mut info = f.mouse.clone();
            // Мышь только что появилась (проснулась, включили, запустили UpFPS) — вернуть её настройки.
            let was_online = prev.iter().any(|p| p.id == id && !p.asleep);
            if let (Some(w), Some(m), false, false) = (want, info.as_mut(), was_online, ghub) {
                reapply(&ch, f.index, w, m);
            }
            out.push(Device {
                id,
                kind: kind_str(f.kind),
                name,
                battery: f.battery.as_ref().map(|b| b.percent),
                charging: f.battery.as_ref().is_some_and(|b| b.charging),
                asleep: false,
                source: "logitech",
                mouse: info.as_ref().map(|m| mouse_view(m, want.is_some())),
            });
        }
    }
    // Спящие остаются в списке с последним зарядом, пока их приёмник подключён.
    for p in prev.iter().filter(|p| p.source == "logitech") {
        let still_plugged = receivers.iter().any(|r| p.id.starts_with(r.as_str()));
        if still_plugged && !out.iter().any(|d| d.id == p.id) {
            out.push(Device {
                asleep: true,
                charging: false,
                ..p.clone()
            });
        }
    }
    out
}

fn poll_headsets(st: &DevicesState, prev: &[Device], out: &[Device]) -> Vec<Device> {
    let had = prev.iter().any(|d| d.source == "headset");
    {
        let mut last = st.headset_checked.lock().unwrap();
        if !had && last.is_some_and(|t| t.elapsed() < HEADSET_RECHECK) {
            return Vec::new();
        }
        *last = Some(Instant::now());
    }
    let logi_headset = out
        .iter()
        .any(|d| d.source == "logitech" && d.kind == "headset");
    crate::headset::read()
        .into_iter()
        // Наушники Logitech на приёмнике уже показали через HID++.
        .filter(|h| !(logi_headset && h.vendor_id == 0x046d))
        .map(|h| Device {
            id: format!("hs-{:04x}-{:04x}", h.vendor_id, h.product_id),
            kind: "headset",
            name: h.name,
            battery: h.battery,
            charging: h.charging,
            asleep: false,
            source: "headset",
            mouse: None,
        })
        .collect()
}

fn poll_bluetooth(out: &[Device]) -> Vec<Device> {
    crate::drivers::bt_batteries()
        .into_iter()
        .filter(|b| !out.iter().any(|d| d.name.eq_ignore_ascii_case(&b.name)))
        .map(|b| Device {
            id: format!("bt-{}", b.id),
            kind: guess_kind(&b.name),
            name: b.name,
            battery: Some(b.percent),
            charging: false,
            asleep: false,
            source: "bluetooth",
            mouse: None,
        })
        .collect()
}

fn kind_order(k: &str) -> u8 {
    match k {
        "mouse" => 0,
        "keyboard" => 1,
        "headset" => 2,
        "gamepad" => 3,
        _ => 4,
    }
}

/// Один проход по всем источникам.
fn poll(st: &DevicesState, apps: &[VendorApp]) -> Vec<Device> {
    let prev = st.status.lock().unwrap().devices.clone();
    let ghub = apps.iter().any(|a| a.name == GHUB);
    let mut out = poll_logitech(st, &prev, ghub);
    let headsets = poll_headsets(st, &prev, &out);
    out.extend(headsets);
    let bt = poll_bluetooth(&out);
    out.extend(bt);
    out.sort_by(|a, b| (kind_order(a.kind), &a.id).cmp(&(kind_order(b.kind), &b.id)));
    out
}

fn refresh(app: &AppHandle) -> DevicesStatus {
    let st = app.state::<DevicesState>();
    let apps = vendor_apps();
    let devices = poll(&st, &apps);
    let status = DevicesStatus {
        devices,
        scanned: true,
        apps,
    };
    *st.status.lock().unwrap() = status.clone();
    let _ = app.emit("devices", &status);
    crate::tray::refresh_icon(app);
    status
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let status = refresh(&app);
            let fast = status.devices.is_empty() || status.devices.iter().any(|d| d.asleep);
            std::thread::sleep(if fast { POLL_FAST } else { POLL });
        }
    });
}

// ---------- DPI и частота опроса ----------

fn hidpp_text(e: HidppError) -> String {
    match e {
        HidppError::Unreachable | HidppError::Timeout => {
            tr("Мышь не на связи — пошевели её и попробуй ещё раз").into()
        }
        HidppError::Io => tr("Нет связи с приёмником мыши — переподключи его").into(),
        HidppError::Device(c) => crate::trf!("Мышь не приняла настройку (код {c})", c),
    }
}

/// «logi-c53f-1» → (0xC53F, 1).
fn parse_id(id: &str) -> Option<(u16, u8)> {
    let mut it = id.strip_prefix("logi-")?.split('-');
    let pid = u16::from_str_radix(it.next()?, 16).ok()?;
    let idx = it.next()?.parse().ok()?;
    Some((pid, idx))
}

fn with_mouse<T>(
    st: &DevicesState,
    id: &str,
    f: impl FnOnce(&logitech::Channel, u8) -> Result<T, HidppError>,
) -> Result<T, String> {
    let (pid, idx) = parse_id(id).ok_or(tr("Это не мышь Logitech"))?;
    let mut hid = st.hid.lock().unwrap();
    if hid.is_none() {
        *hid = hidapi::HidApi::new().ok();
    }
    let api = hid.as_mut().ok_or(tr("Нет доступа к USB-устройствам"))?;
    let _ = api.refresh_devices();
    let ch = logitech::channels(api)
        .into_iter()
        .find(|c| c.product_id == pid)
        .ok_or(tr("Приёмник мыши не найден — он подключён?"))?;
    f(&ch, idx).map_err(hidpp_text)
}

fn find_mouse(st: &DevicesState, id: &str) -> Result<(String, MouseView), String> {
    let s = st.status.lock().unwrap();
    let d = s
        .devices
        .iter()
        .find(|d| d.id == id)
        .ok_or(tr("Мышь не найдена"))?;
    let m = d
        .mouse
        .clone()
        .ok_or(tr("У этого устройства нет настроек мыши"))?;
    Ok((d.name.clone(), m))
}

fn ghub_guard() -> Result<(), String> {
    if vendor_apps().iter().any(|a| a.name == GHUB) {
        return Err(tr("Сейчас мышью управляет Logitech G HUB — он вернёт свои настройки. Закрой G HUB (значок в трее → Quit) или настрой мышь в нём.").into());
    }
    Ok(())
}

fn set_mouse(
    app: &AppHandle,
    id: &str,
    dpi: Option<u16>,
    rate_ms: Option<u8>,
) -> Result<(), String> {
    ghub_guard()?;
    let st = app.state::<DevicesState>();
    let (name, cur) = find_mouse(&st, id)?;
    let dpi = match (dpi, &cur.dpi) {
        (Some(want), Some(d)) => Some(d.snap(want)),
        (Some(_), None) => return Err(tr("Эта мышь не даёт менять DPI").into()),
        _ => None,
    };
    if let Some(r) = rate_ms
        && !cur.rates_ms.contains(&r)
    {
        return Err(tr("Такую частоту опроса мышь не поддерживает").into());
    }
    with_mouse(&st, id, |ch, idx| {
        if let Some(d) = dpi {
            logitech::set_dpi(ch, idx, d)?;
        }
        if let Some(r) = rate_ms {
            logitech::set_rate(ch, idx, r)?;
        }
        Ok(())
    })?;
    {
        let mut saved = st.saved.lock().unwrap();
        let e = saved.mice.entry(name).or_default();
        if let Some(d) = dpi {
            e.orig_dpi = e.orig_dpi.or(cur.dpi.as_ref().map(|x| x.current));
            e.dpi = Some(d);
        }
        if let Some(r) = rate_ms {
            e.orig_rate_ms = e.orig_rate_ms.or(cur.rate_ms);
            e.rate_ms = Some(r);
        }
    }
    st.store();
    Ok(())
}

fn revert_mouse(app: &AppHandle, id: &str) -> Result<(), String> {
    ghub_guard()?;
    let st = app.state::<DevicesState>();
    let (name, _) = find_mouse(&st, id)?;
    let Some(was) = st.saved.lock().unwrap().mice.get(&name).cloned() else {
        return Ok(());
    };
    with_mouse(&st, id, |ch, idx| {
        if let Some(d) = was.orig_dpi {
            logitech::set_dpi(ch, idx, d)?;
        }
        if let Some(r) = was.orig_rate_ms {
            logitech::set_rate(ch, idx, r)?;
        }
        Ok(())
    })?;
    st.saved.lock().unwrap().mice.remove(&name);
    st.store();
    Ok(())
}

// ---------- команды ----------

#[tauri::command]
pub fn devices_status(state: tauri::State<'_, DevicesState>) -> DevicesStatus {
    let mut s = state.status.lock().map(|s| s.clone()).unwrap_or_default();
    s.apps = vendor_apps();
    s
}

async fn blocking(
    app: AppHandle,
    f: impl FnOnce(&AppHandle) -> Result<(), String> + Send + 'static,
) -> Result<DevicesStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let r = f(&app);
        let status = refresh(&app);
        r.map(|_| status)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// «Найти снова»: опросить всё сейчас (и наушники тоже).
#[tauri::command]
pub async fn devices_rescan(app: AppHandle) -> Result<DevicesStatus, String> {
    blocking(app, |a| {
        *a.state::<DevicesState>().headset_checked.lock().unwrap() = None;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn mouse_set(
    app: AppHandle,
    id: String,
    dpi: Option<u16>,
    rate_ms: Option<u8>,
) -> Result<DevicesStatus, String> {
    blocking(app, move |a| set_mouse(a, &id, dpi, rate_ms)).await
}

#[tauri::command]
pub async fn mouse_revert(app: AppHandle, id: String) -> Result<DevicesStatus, String> {
    blocking(app, move |a| revert_mouse(a, &id)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_short() {
        assert_eq!(
            short_name("G305 Lightspeed Wireless Gaming Mouse"),
            "Logitech G305"
        );
        assert_eq!(
            short_name("PRO X Wireless Gaming Headset"),
            "Logitech PRO X"
        );
        assert_eq!(short_name("Wireless Mouse"), "Logitech Wireless Mouse");
    }

    #[test]
    fn ids_and_kinds() {
        assert_eq!(parse_id("logi-c53f-1"), Some((0xC53F, 1)));
        assert_eq!(parse_id("hs-1038-2202"), None);
        assert_eq!(guess_kind("WH-1000XM4 Hands-Free AG"), "headset");
        assert_eq!(guess_kind("MX Master 3S"), "mouse");
        assert_eq!(guess_kind("Xbox Wireless Controller"), "gamepad");
        assert_eq!(guess_kind("Неизвестное"), "other");
    }

    #[test]
    fn vendor_apps_by_process() {
        let keys: HashSet<String> = ["lghub_agent", "lightingservice", "explorer"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let names: Vec<&str> = vendor_apps_in(&keys).iter().map(|a| a.name).collect();
        assert_eq!(names, ["Logitech G HUB", "ASUS Armoury Crate"]);
        // Служба обновления G HUB работает всегда — это ещё не G HUB.
        let keys: HashSet<String> = ["lghub_updater"].iter().map(|s| s.to_string()).collect();
        assert!(vendor_apps_in(&keys).is_empty());
    }

    /// Живой опрос всех источников: `cargo test live_devices_all -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_devices_all() {
        eprintln!("программы: {:?}", vendor_apps());
        eprintln!("bluetooth: {:?}", crate::drivers::bt_batteries());
        eprintln!(
            "headsetcontrol (рядом с тестом его нет — пусто): {:?}",
            crate::headset::read()
        );
    }
}
