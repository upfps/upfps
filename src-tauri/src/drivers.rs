//! Раздел «Драйверы». Смотрим все подключённые устройства и раскладываем по трём уровням
//! (правила — в CLAUDE.md): критично, рекомендуется, можно не трогать. Ставим только из
//! Windows Update и только по кнопке, перед установкой — точка восстановления. Драйвер
//! видеокарты не ставим сами: даём ссылку на сайт NVIDIA, AMD или Intel.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::i18n::{Lang, tr};
use crate::trf;
use crate::winutil;

/// Драйвер видеокарты старше — советуем обновить.
const GPU_OLD_DAYS: u64 = 180;
const DAY_MS: u64 = 86_400_000;

// Сайты производителей — на языке интерфейса (испанский — латиноамериканские версии).
fn nvidia_site() -> &'static str {
    match crate::i18n::lang() {
        Lang::Ru => "https://www.nvidia.com/ru-ru/drivers/",
        Lang::En => "https://www.nvidia.com/en-us/drivers/",
        Lang::Es => "https://www.nvidia.com/es-la/drivers/",
    }
}

fn amd_site() -> &'static str {
    match crate::i18n::lang() {
        Lang::Ru => "https://www.amd.com/ru/support/download/drivers.html",
        Lang::En => "https://www.amd.com/en/support/download/drivers.html",
        Lang::Es => "https://www.amd.com/es/support/download/drivers.html",
    }
}

/// Сайт Intel и его адрес для подписи.
fn intel_site() -> (&'static str, &'static str) {
    match crate::i18n::lang() {
        Lang::Ru => (
            "https://www.intel.ru/content/www/ru/ru/support/detect.html",
            "intel.ru",
        ),
        Lang::En => (
            "https://www.intel.com/content/www/us/en/support/detect.html",
            "intel.com",
        ),
        Lang::Es => (
            "https://www.intel.la/content/www/xl/es/support/detect.html",
            "intel.la",
        ),
    }
}

/// Часть адреса Dell и Acer с языком.
fn dell_locale() -> &'static str {
    match crate::i18n::lang() {
        Lang::Ru => "ru-ru",
        Lang::En => "en-us",
        Lang::Es => "es-mx",
    }
}

fn acer_locale() -> &'static str {
    match crate::i18n::lang() {
        Lang::Ru => "ru-ru",
        Lang::En => "us-en",
        Lang::Es => "mx-es",
    }
}

// ---------- устройства ----------

/// Устройство, как его видит Windows.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Dev {
    instance: String,
    name: String,
    class: String,
    hwids: Vec<String>,
    compat: Vec<String>,
    provider: Option<String>,
    version: Option<String>,
    /// Дата драйвера, мс с 1970.
    date: Option<u64>,
    inf: Option<String>,
    /// Код ошибки из диспетчера устройств (0 — нет ошибки).
    problem: u32,
}

mod setupapi {
    use super::Dev;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_Status, CR_SUCCESS, DIGCF_ALLCLASSES, DIGCF_PRESENT, DN_HAS_PROBLEM,
        SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDevicePropertyW,
    };
    use windows_sys::Win32::Devices::Properties::*;
    use windows_sys::Win32::Foundation::DEVPROPKEY;

    fn prop(set: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<(u32, Vec<u8>)> {
        let mut ty = 0u32;
        let mut need = 0u32;
        unsafe {
            SetupDiGetDevicePropertyW(
                set,
                info,
                key,
                &mut ty,
                std::ptr::null_mut(),
                0,
                &mut need,
                0,
            );
            if need == 0 {
                return None;
            }
            let mut buf = vec![0u8; need as usize];
            if SetupDiGetDevicePropertyW(
                set,
                info,
                key,
                &mut ty,
                buf.as_mut_ptr(),
                need,
                &mut need,
                0,
            ) == 0
            {
                return None;
            }
            Some((ty, buf))
        }
    }

    fn wide(buf: &[u8]) -> Vec<u16> {
        buf.as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect()
    }

    fn string(set: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
        let (ty, buf) = prop(set, info, key)?;
        if ty != DEVPROP_TYPE_STRING {
            return None;
        }
        let w = wide(&buf);
        let end = w.iter().position(|&c| c == 0).unwrap_or(w.len());
        let s = String::from_utf16_lossy(&w[..end]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    fn list(set: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Vec<String> {
        match prop(set, info, key) {
            Some((DEVPROP_TYPE_STRING_LIST, buf)) => String::from_utf16_lossy(&wide(&buf))
                .split('\0')
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }

    fn filetime_ms(set: isize, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u64> {
        let (ty, buf) = prop(set, info, key)?;
        if ty != DEVPROP_TYPE_FILETIME || buf.len() < 8 {
            return None;
        }
        let ft = u64::from_le_bytes(buf[..8].try_into().ok()?);
        // FILETIME — сотни наносекунд с 1601 года.
        (ft / 10_000).checked_sub(11_644_473_600_000)
    }

    /// Все подключённые устройства.
    pub fn devices() -> Vec<Dev> {
        let mut out = Vec::new();
        unsafe {
            let set = SetupDiGetClassDevsW(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_ALLCLASSES | DIGCF_PRESENT,
            );
            if set == -1 || set == 0 {
                return out;
            }
            for i in 0.. {
                let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
                info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(set, i, &mut info) == 0 {
                    break;
                }
                let (mut status, mut problem) = (0u32, 0u32);
                let problem = if CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0)
                    == CR_SUCCESS
                    && status & DN_HAS_PROBLEM != 0
                {
                    problem
                } else {
                    0
                };
                let name = string(set, &info, &DEVPKEY_Device_FriendlyName)
                    .or_else(|| string(set, &info, &DEVPKEY_Device_DeviceDesc))
                    .unwrap_or_else(|| crate::i18n::tr("Неизвестное устройство").into());
                out.push(Dev {
                    instance: string(set, &info, &DEVPKEY_Device_InstanceId).unwrap_or_default(),
                    name,
                    class: string(set, &info, &DEVPKEY_Device_Class).unwrap_or_default(),
                    hwids: list(set, &info, &DEVPKEY_Device_HardwareIds),
                    compat: list(set, &info, &DEVPKEY_Device_CompatibleIds),
                    provider: string(set, &info, &DEVPKEY_Device_DriverProvider),
                    version: string(set, &info, &DEVPKEY_Device_DriverVersion),
                    date: filetime_ms(set, &info, &DEVPKEY_Device_DriverDate),
                    inf: string(set, &info, &DEVPKEY_Device_DriverInfPath),
                    problem,
                });
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        out
    }

    /// Заряд Bluetooth-устройств, который Windows показывает в «Параметрах → Bluetooth»:
    /// свойство {104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2 (байт, проценты). Узлов с зарядом у одного
    /// наушника бывает несколько — собираем по «контейнеру» (одно физическое устройство).
    pub fn bt_batteries() -> Vec<super::BtBattery> {
        use std::collections::BTreeMap;
        const BATTERY: DEVPROPKEY = DEVPROPKEY {
            fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
            pid: 2,
        };
        // контейнер → (имя устройства из класса Bluetooth, заряд, имя узла с зарядом)
        let mut by_box: BTreeMap<Vec<u8>, (Option<String>, Option<u8>, String)> = BTreeMap::new();
        unsafe {
            let set = SetupDiGetClassDevsW(
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                DIGCF_ALLCLASSES | DIGCF_PRESENT,
            );
            if set == -1 || set == 0 {
                return Vec::new();
            }
            for i in 0.. {
                let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
                info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
                if SetupDiEnumDeviceInfo(set, i, &mut info) == 0 {
                    break;
                }
                let instance = string(set, &info, &DEVPKEY_Device_InstanceId)
                    .unwrap_or_default()
                    .to_uppercase();
                if !instance.starts_with("BTH") {
                    continue;
                }
                let Some((DEVPROP_TYPE_GUID, container)) =
                    prop(set, &info, &DEVPKEY_Device_ContainerId)
                else {
                    continue;
                };
                let name = string(set, &info, &DEVPKEY_Device_FriendlyName)
                    .or_else(|| string(set, &info, &DEVPKEY_Device_DeviceDesc));
                let entry = by_box
                    .entry(container)
                    .or_insert((None, None, String::new()));
                if string(set, &info, &DEVPKEY_Device_Class)
                    .is_some_and(|c| c.eq_ignore_ascii_case("Bluetooth"))
                    && entry.0.is_none()
                {
                    entry.0 = name.clone();
                }
                if let Some((DEVPROP_TYPE_BYTE, b)) = prop(set, &info, &BATTERY)
                    && let Some(&level) = b.first()
                    && level <= 100
                {
                    entry.1 = Some(entry.1.map_or(level, |l: u8| l.max(level)));
                    if entry.2.is_empty() {
                        entry.2 = name.unwrap_or_default();
                    }
                }
            }
            SetupDiDestroyDeviceInfoList(set);
        }
        by_box
            .into_iter()
            .filter_map(|(id, (name, level, node))| {
                let percent = level?;
                let name = name.filter(|n| !n.is_empty()).unwrap_or(node);
                let id = id.iter().map(|b| format!("{b:02x}")).collect();
                (!name.is_empty()).then_some(super::BtBattery { id, name, percent })
            })
            .collect()
    }

    /// Включает устройство, отключённое вручную (как «Включить устройство» в диспетчере устройств).
    pub fn enable(instance: &str) -> Result<(), String> {
        use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
            DICS_ENABLE, DICS_FLAG_GLOBAL, DIF_PROPERTYCHANGE, SP_CLASSINSTALL_HEADER,
            SP_PROPCHANGE_PARAMS, SetupDiCallClassInstaller, SetupDiCreateDeviceInfoList,
            SetupDiOpenDeviceInfoW, SetupDiSetClassInstallParamsW,
        };
        use windows_sys::Win32::Foundation::GetLastError;
        let id: Vec<u16> = instance.encode_utf16().chain([0]).collect();
        // SAFETY: строка и структуры живут до конца блока; список устройств закрываем в конце.
        unsafe {
            let set = SetupDiCreateDeviceInfoList(std::ptr::null(), std::ptr::null_mut());
            if set == -1 || set == 0 {
                let code = GetLastError();
                return Err(crate::trf!("код {code}", code));
            }
            let mut info = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            let mut result = Ok(());
            if SetupDiOpenDeviceInfoW(set, id.as_ptr(), std::ptr::null_mut(), 0, &mut info) == 0 {
                result = Err(crate::i18n::tr("устройство не найдено").to_string());
            } else {
                let params = SP_PROPCHANGE_PARAMS {
                    ClassInstallHeader: SP_CLASSINSTALL_HEADER {
                        cbSize: size_of::<SP_CLASSINSTALL_HEADER>() as u32,
                        InstallFunction: DIF_PROPERTYCHANGE,
                    },
                    StateChange: DICS_ENABLE,
                    Scope: DICS_FLAG_GLOBAL,
                    HwProfile: 0,
                };
                if SetupDiSetClassInstallParamsW(
                    set,
                    &info,
                    &params.ClassInstallHeader,
                    size_of::<SP_PROPCHANGE_PARAMS>() as u32,
                ) == 0
                    || SetupDiCallClassInstaller(DIF_PROPERTYCHANGE, set, &info) == 0
                {
                    let code = GetLastError();
                    result = Err(crate::trf!("Windows отказала (код {code})", code));
                }
            }
            SetupDiDestroyDeviceInfoList(set);
            result
        }
    }
}

/// Bluetooth-устройство с зарядом (для раздела «Устройства»).
#[derive(Clone, Debug, PartialEq)]
pub struct BtBattery {
    /// Контейнер Windows: одно физическое устройство.
    pub id: String,
    pub name: String,
    pub percent: u8,
}

pub fn bt_batteries() -> Vec<BtBattery> {
    setupapi::bt_batteries()
}

// ---------- правила ----------

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Critical,
    Recommended,
    Ignore,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Gpu,
    Audio,
    Net,
    Wifi,
    Bluetooth,
    Other,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Gpu => tr("Видеокарта"),
            Kind::Audio => tr("Звук"),
            Kind::Net => tr("Сеть"),
            Kind::Wifi => "Wi-Fi",
            Kind::Bluetooth => "Bluetooth",
            Kind::Other => tr("Устройство"),
        }
    }
    fn important(self) -> bool {
        self != Kind::Other
    }
    /// Без чего что-то перестаёт работать — для текстов.
    fn breaks(self) -> &'static str {
        match self {
            Kind::Gpu => tr("игры будут тормозить или не запустятся"),
            Kind::Audio => tr("может не быть звука или не определяться микрофон"),
            Kind::Net => tr("может не работать проводной интернет"),
            Kind::Wifi => tr("может не работать Wi-Fi"),
            Kind::Bluetooth => tr("не подключатся беспроводные наушники и геймпады"),
            Kind::Other => "",
        }
    }
}

fn has(ids: &[String], prefix: &str) -> bool {
    ids.iter().any(|i| i.to_uppercase().starts_with(prefix))
}

fn kind(d: &Dev) -> Kind {
    let class = d.class.to_lowercase();
    let name = d.name.to_lowercase();
    let ids: Vec<String> = d.hwids.iter().chain(&d.compat).cloned().collect();
    if class == "display" || has(&ids, "PCI\\CC_03") {
        Kind::Gpu
    } else if class == "media"
        || has(&ids, "PCI\\CC_0403")
        || has(&ids, "USB\\CLASS_01")
        || d.instance.to_uppercase().starts_with("HDAUDIO\\")
    {
        Kind::Audio
    } else if class == "net" || has(&ids, "PCI\\CC_02") {
        let wifi = has(&ids, "PCI\\CC_0280")
            || ["wi-fi", "wifi", "wireless", "wlan", "802.11"]
                .iter()
                .any(|w| name.contains(w));
        if wifi { Kind::Wifi } else { Kind::Net }
    } else if class == "bluetooth" || has(&ids, "USB\\CLASS_E0&SUBCLASS_01") {
        Kind::Bluetooth
    } else {
        Kind::Other
    }
}

/// Настоящее железо, а не виртуальный адаптер или служебный узел Windows.
fn physical(d: &Dev) -> bool {
    let i = d.instance.to_uppercase();
    ["PCI\\", "USB\\", "HDAUDIO\\"]
        .iter()
        .any(|p| i.starts_with(p))
}

fn vendor_id(d: &Dev) -> Option<u32> {
    d.hwids.iter().find_map(|id| {
        let id = id.to_uppercase();
        let i = id.find("VEN_")? + 4;
        u32::from_str_radix(id.get(i..i + 4)?, 16).ok()
    })
}

fn gpu_site(d: &Dev) -> Option<(&'static str, &'static str)> {
    match vendor_id(d)? {
        0x10DE => Some((nvidia_site(), "nvidia.com")),
        0x1002 => Some((amd_site(), "amd.com")),
        0x8086 => Some(intel_site()),
        _ => None,
    }
}

// ---------- где скачать драйвер, которого нет в Windows Update ----------

/// Ссылка «скачать» у устройства.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    label: String,
    url: String,
    host: &'static str,
}

/// Модель ПК и страница поддержки её производителя: там драйверы именно под это железо.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PcSupport {
    /// «Материнская плата» или «Компьютер» (ноутбук или готовый ПК).
    what: &'static str,
    maker: String,
    model: String,
    url: Option<String>,
    host: Option<&'static str>,
    /// Ссылка ведёт прямо на страницу модели, а не на поиск по сайту.
    exact: bool,
}

/// Пустышки, которые производители оставляют в SMBIOS вместо названия.
fn placeholder(s: &str) -> bool {
    let l = s.trim().to_lowercase();
    ["", "none", "x.x", "n/a", "na", "-", "sku", "default"].contains(&l.as_str())
        || [
            "to be filled",
            "o.e.m",
            "default string",
            "system product name",
            "system manufacturer",
            "system version",
            "not applicable",
            "not specified",
            "all series",
            "type1productconfigid",
            "undefined",
        ]
        .iter()
        .any(|p| l.contains(p))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Maker {
    Asus,
    Msi,
    Gigabyte,
    Asrock,
    Lenovo,
    Hp,
    Dell,
    Acer,
}

impl Maker {
    fn parse(raw: &str) -> Option<Maker> {
        let l = raw.trim().to_lowercase();
        Some(if l.contains("asus") {
            Maker::Asus
        } else if l.contains("micro-star") || l == "msi" || l.starts_with("msi ") {
            Maker::Msi
        } else if l.contains("gigabyte") {
            Maker::Gigabyte
        } else if l.contains("asrock") {
            Maker::Asrock
        } else if l.contains("lenovo") {
            Maker::Lenovo
        } else if l.contains("hewlett") || l == "hp" || l.starts_with("hp ") {
            Maker::Hp
        } else if l.contains("dell") {
            Maker::Dell
        } else if l.contains("acer") {
            Maker::Acer
        } else {
            return None;
        })
    }
    fn name(self) -> &'static str {
        match self {
            Maker::Asus => "ASUS",
            Maker::Msi => "MSI",
            Maker::Gigabyte => "GIGABYTE",
            Maker::Asrock => "ASRock",
            Maker::Lenovo => "Lenovo",
            Maker::Hp => "HP",
            Maker::Dell => "Dell",
            Maker::Acer => "Acer",
        }
    }
    fn host(self) -> &'static str {
        match self {
            Maker::Asus => "asus.com",
            Maker::Msi => "msi.com",
            Maker::Gigabyte => "gigabyte.com",
            Maker::Asrock => "asrock.com",
            Maker::Lenovo => "lenovo.com",
            Maker::Hp => "hp.com",
            Maker::Dell => "dell.com",
            Maker::Acer => "acer.com",
        }
    }
}

/// Процентное кодирование для пути и параметров ссылки.
fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Название модели без хвостов: «… (MS-7D75)» у MSI, «…_G513QM» у ноутбуков ASUS.
fn clean_model(s: &str) -> String {
    let s = s.split(" (").next().unwrap_or(s);
    let s = s.split('_').next().unwrap_or(s);
    s.trim().to_string()
}

/// Чья это модель и где её страница поддержки. Адреса сверены вручную (12.12.2026).
fn pc_support(b: &crate::hardware::Bios, cpu: &str) -> Option<PcSupport> {
    let board = (!placeholder(&b.board_product)).then(|| clean_model(&b.board_product));
    // Ноутбук или готовый ПК: у системы своё название, а не пустышка или код платы (MSI пишет MS-7D75).
    let sys_named = !placeholder(&b.sys_product)
        && !b.sys_product.to_uppercase().starts_with("MS-")
        && board
            .as_deref()
            .is_none_or(|bp| !clean_model(&b.sys_product).eq_ignore_ascii_case(bp));
    let sys_maker = Maker::parse(&b.sys_maker);
    let maker_name = |m: Option<Maker>, raw: &str| match m {
        Some(m) => m.name().to_string(),
        None if placeholder(raw) => String::new(),
        None => raw.trim().to_string(),
    };

    if sys_named && (sys_maker.is_some() || board.is_none()) {
        // Lenovo пишет в название код (82JW), а понятное имя — в версию или семейство.
        let model = if sys_maker == Some(Maker::Lenovo) {
            [&b.sys_version, &b.sys_family]
                .into_iter()
                .find(|s| !placeholder(s))
                .cloned()
                .unwrap_or_else(|| b.sys_product.clone())
        } else {
            clean_model(&b.sys_product)
        };
        let url = match sys_maker {
            Some(Maker::Asus) => Some(format!(
                "https://www.asus.com/searchresult?searchType=support&searchKey={}",
                enc(&model)
            )),
            Some(Maker::Msi) => Some("https://www.msi.com/support".into()),
            Some(Maker::Gigabyte) => Some(format!(
                "https://www.gigabyte.com/Search?kw={}",
                enc(&model)
            )),
            Some(Maker::Lenovo) => Some(format!(
                "https://pcsupport.lenovo.com/search?query={}",
                enc(&model)
            )),
            Some(Maker::Hp) => Some("https://support.hp.com/drivers".into()),
            Some(Maker::Dell) => Some(format!(
                "https://www.dell.com/support/search/{}#q={}",
                dell_locale(),
                enc(&model)
            )),
            Some(Maker::Acer) => Some(format!(
                "https://www.acer.com/{}/support/drivers-and-manuals",
                acer_locale()
            )),
            Some(Maker::Asrock) | None => None,
        };
        return Some(PcSupport {
            what: tr("Компьютер"),
            maker: maker_name(sys_maker, &b.sys_maker),
            model,
            host: url.as_ref().and(sys_maker.map(Maker::host)),
            url,
            exact: false,
        });
    }

    let model = board?;
    let bm = Maker::parse(&b.board_maker);
    let (url, exact) = match bm {
        Some(Maker::Asus) => (
            Some(format!(
                "https://www.asus.com/supportonly/{}/helpdesk_download/",
                enc(&model)
            )),
            true,
        ),
        Some(Maker::Msi) => (
            Some(format!(
                "https://www.msi.com/Motherboard/{}/support",
                enc(&model.replace(' ', "-"))
            )),
            true,
        ),
        Some(Maker::Asrock) => {
            let chip = if cpu.to_lowercase().contains("intel") {
                "Intel"
            } else {
                "AMD"
            };
            (
                Some(format!(
                    "https://www.asrock.com/mb/{chip}/{}/index.asp#Download",
                    enc(&model)
                )),
                true,
            )
        }
        Some(Maker::Gigabyte) => (
            Some(format!(
                "https://www.gigabyte.com/Search?kw={}",
                enc(&model)
            )),
            false,
        ),
        _ => (None, false),
    };
    Some(PcSupport {
        what: tr("Материнская плата"),
        maker: maker_name(bm, &b.board_maker),
        model,
        host: url.as_ref().and(bm.map(Maker::host)),
        url,
        exact,
    })
}

/// ID устройства для поиска в каталоге Microsoft: без ревизии, интерфейса и подсистемы.
fn catalog_id(d: &Dev) -> Option<String> {
    let id = d.hwids.first()?;
    if !id.contains('\\') {
        return None;
    }
    let keep: Vec<&str> = id
        .split('&')
        .filter(|p| {
            let u = p.to_uppercase();
            !["REV_", "MI_", "SUBSYS_", "CC_", "COL"]
                .iter()
                .any(|x| u.starts_with(x))
        })
        .collect();
    Some(keep.join("&"))
}

/// Беспроводные и сетевые чипы Intel: драйверы на них Intel выкладывает сам.
fn intel_chip(d: &Dev, k: Kind) -> bool {
    matches!(k, Kind::Wifi | Kind::Bluetooth | Kind::Net)
        && (vendor_id(d) == Some(0x8086)
            || d.hwids
                .iter()
                .any(|i| i.to_uppercase().contains("VID_8087")))
}

/// Куда идти за драйвером: сайт производителя ПК или платы, Intel для его чипов, каталог Microsoft.
fn download_links(d: &Dev, k: Kind, pc: Option<&PcSupport>) -> Vec<Link> {
    let mut v = Vec::new();
    if let Some(p) = pc
        && let (Some(url), Some(host)) = (&p.url, p.host)
    {
        v.push(Link {
            label: trf!("Сайт {maker}", maker = p.maker),
            url: url.clone(),
            host,
        });
    }
    if intel_chip(d, k) {
        v.push(Link {
            label: tr("Сайт Intel").into(),
            url: intel_site().0.into(),
            host: intel_site().1,
        });
    }
    if physical(d)
        && let Some(id) = catalog_id(d)
    {
        v.push(Link {
            label: tr("Каталог Microsoft").into(),
            url: format!(
                "https://www.catalog.update.microsoft.com/Search.aspx?q={}",
                enc(&id)
            ),
            host: "catalog.update.microsoft.com",
        });
    }
    v
}

/// Подсказка, где на сайте лежит драйвер.
/// rustfmt не трогает `trf!`: иначе он разрывает длинный текст на строки, и проверка переводов его не видит.
fn site_hint(k: Kind, pc: Option<&PcSupport>) -> String {
    let section = match k {
        Kind::Audio => "Audio",
        Kind::Net => "LAN",
        Kind::Wifi => tr("Wireless или WLAN"),
        Kind::Bluetooth => "Bluetooth",
        _ => tr("с названием устройства"),
    };
    match pc {
        Some(p) if p.url.is_some() && p.exact => trf!(
            "Он есть на странице поддержки: {what} {maker} {model} — выбери свою Windows и найди раздел «{section}».",
            what = p.what.to_lowercase(),
            maker = p.maker,
            model = p.model,
            section
        ),
        Some(p) if p.url.is_some() => trf!(
            "Найди на сайте {maker} модель «{model}» и скачай драйвер из раздела «{section}».",
            maker = p.maker,
            model = p.model,
            section
        ),
        Some(p) => trf!(
            "Скачай его с сайта производителя: {what} {maker} {model}.",
            what = p.what.to_lowercase(),
            maker = p.maker,
            model = p.model
        ),
        None => tr("Скачай его с сайта производителя ноутбука или материнской платы.").into(),
    }
}

fn basic_display(d: &Dev) -> bool {
    let n = d.name.to_lowercase();
    d.inf
        .as_deref()
        .is_some_and(|i| i.eq_ignore_ascii_case("display.inf"))
        || [
            "basic display",
            "базовый видеоадаптер", // i18n: нет
            "standard vga",
            "стандартный vga", // i18n: нет
        ]
        .iter()
        .any(|t| n.contains(t))
}

fn problem_text(code: u32) -> &'static str {
    match code {
        1 => tr("устройство неправильно настроено"),
        3 => tr("драйвер повреждён"),
        10 => tr("устройство не запускается"),
        12 => tr("конфликт ресурсов"),
        14 => tr("нужна перезагрузка"),
        18 => tr("драйвер нужно переустановить"),
        19 => tr("ошибка в реестре"),
        24 => tr("устройство не найдено или нет драйвера"),
        28 => tr("драйвер не установлен"),
        29 => tr("отключено в BIOS"),
        31 => tr("драйвер не загружается"),
        32 => tr("служба драйвера отключена"),
        37 => tr("ошибка запуска драйвера"),
        39 => tr("драйвер повреждён или отсутствует"),
        41 => tr("драйвер загружен, но устройство не найдено"),
        43 => tr("устройство сообщило о сбое"),
        48 => tr("Windows не даёт запустить этот драйвер"),
        52 => tr("у драйвера нет цифровой подписи"),
        _ => tr("ошибка устройства"),
    }
}

fn fmt_date(ms: u64) -> String {
    // Дни с 1970 → гражданская дата (алгоритм Хиннанта).
    let z = (ms / DAY_MS) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    match crate::i18n::lang() {
        Lang::Ru => format!("{d:02}.{m:02}.{y}"),
        // Английский — с названием месяца: «03/04» американцы и англичане читают по-разному.
        Lang::En => {
            const M: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            format!("{} {d}, {y}", M[(m - 1) as usize])
        }
        Lang::Es => format!("{d:02}/{m:02}/{y}"),
    }
}

// ---------- Windows Update ----------

/// Обновление драйвера, которое предлагает Windows Update.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WuUpdate {
    id: String,
    title: String,
    #[serde(default)]
    hwid: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    size: u64,
}

fn matches(d: &Dev, u: &WuUpdate) -> bool {
    !u.hwid.is_empty()
        && d.hwids
            .iter()
            .chain(&d.compat)
            .any(|id| id.eq_ignore_ascii_case(&u.hwid))
}

/// OLE DATE (дни с 30.12.1899) → «дд.мм.гггг».
fn ole_date(days: f64) -> String {
    if days.is_nan() || days <= 25_569.0 {
        return String::new();
    }
    fmt_date(((days - 25_569.0) * DAY_MS as f64) as u64)
}

/// Windows Update напрямую через COM (Windows Update Agent), без PowerShell:
/// антивирусы (360 Total Security и др.) не дают незнакомым программам запускать PowerShell.
mod wua {
    use super::WuUpdate;
    use crate::i18n::tr;
    use windows::Win32::Foundation::VARIANT_FALSE;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::UpdateAgent::*;
    use windows::core::{BSTR, Interface};

    /// COM на время вызова в этом потоке.
    struct Com(bool);
    impl Com {
        fn init() -> Self {
            // SAFETY: инициализация COM для текущего потока; парный CoUninitialize — в Drop.
            Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
        }
    }
    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: CoInitializeEx в этом потоке прошёл успешно.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn err(e: windows::core::Error) -> String {
        let code = e.code().0 as u32;
        match code {
            0x8024_402C | 0x8024_401B | 0x8024_4022 | 0x8007_2EE7 | 0x8007_2EFD | 0x8007_2EE2 => {
                tr("нет связи с серверами Windows Update — проверь интернет").into()
            }
            0x8024_0438 | 0x8024_402F => {
                tr("Windows Update недоступен — проверь интернет и попробуй позже").into()
            }
            0x8007_0422 => tr("служба «Центр обновления Windows» отключена").into(),
            0x8024_0044 => tr("нужны права администратора").into(),
            _ => {
                let msg = e.message();
                let msg = msg.trim();
                if msg.is_empty() {
                    crate::trf!("код {code}", code = format!("0x{code:08X}"))
                } else {
                    format!("{msg} (0x{code:08X})")
                }
            }
        }
    }

    fn session() -> windows::core::Result<IUpdateSession> {
        // SAFETY: обычное создание COM-объекта; COM инициализирован вызывающим.
        unsafe {
            let s: IUpdateSession = CoCreateInstance(&UpdateSession, None, CLSCTX_ALL)?;
            s.SetClientApplicationID(&BSTR::from("UpFPS"))?;
            Ok(s)
        }
    }

    fn text(r: windows::core::Result<BSTR>) -> String {
        r.map(|b| b.to_string()).unwrap_or_default()
    }

    /// Драйверы, которые Windows Update предлагает и которые ещё не стоят.
    pub fn search() -> Result<Vec<WuUpdate>, String> {
        let _com = Com::init();
        // SAFETY: вызовы методов COM-интерфейсов WUA, полученных выше; все объекты живут до конца блока.
        unsafe {
            let searcher = session()
                .and_then(|s| s.CreateUpdateSearcher())
                .map_err(err)?;
            let res = searcher
                .Search(&BSTR::from(
                    "IsInstalled=0 and Type='Driver' and IsHidden=0",
                ))
                .map_err(err)?;
            let list = res.Updates().map_err(err)?;
            let n = list.Count().map_err(err)?;
            let mut out = Vec::with_capacity(n.max(0) as usize);
            for i in 0..n {
                let u = list.get_Item(i).map_err(err)?;
                let drv: Option<IWindowsDriverUpdate> = u.cast().ok();
                let size = u
                    .MaxDownloadSize()
                    .map(|d| {
                        if d.Hi32 == 0 {
                            d.Anonymous2.Lo64
                        } else {
                            u64::MAX
                        }
                    })
                    .unwrap_or(0);
                out.push(WuUpdate {
                    id: text(u.Identity().and_then(|x| x.UpdateID())),
                    title: text(u.Title()),
                    hwid: drv
                        .as_ref()
                        .map(|d| text(d.DriverHardwareID()))
                        .unwrap_or_default(),
                    class: drv
                        .as_ref()
                        .map(|d| text(d.DriverClass()))
                        .unwrap_or_default(),
                    date: drv
                        .as_ref()
                        .and_then(|d| d.DriverVerDate().ok())
                        .map(super::ole_date)
                        .unwrap_or_default(),
                    size,
                });
            }
            Ok(out)
        }
    }

    /// Скачивает и ставит одно обновление. Возвращает, нужна ли перезагрузка.
    pub fn install(id: &str) -> Result<bool, String> {
        let _com = Com::init();
        // SAFETY: как в `search`.
        unsafe {
            let s = session().map_err(err)?;
            let found = s
                .CreateUpdateSearcher()
                .and_then(|x| x.Search(&BSTR::from(format!("UpdateID='{id}'"))))
                .and_then(|r| r.Updates())
                .map_err(err)?;
            if found.Count().map_err(err)? == 0 {
                return Err(tr("обновление больше не предлагается — проверь заново").into());
            }
            let u = found.get_Item(0).map_err(err)?;
            if u.EulaAccepted().map_err(err)? == VARIANT_FALSE {
                u.AcceptEula().map_err(err)?;
            }
            let coll: IUpdateCollection =
                CoCreateInstance(&UpdateCollection, None, CLSCTX_ALL).map_err(err)?;
            coll.Add(&u).map_err(err)?;

            let dl = s.CreateUpdateDownloader().map_err(err)?;
            dl.SetUpdates(&coll).map_err(err)?;
            let code = dl.Download().and_then(|r| r.ResultCode()).map_err(err)?;
            if code != orcSucceeded {
                return Err(crate::trf!("не скачалось (код {code})", code = code.0));
            }

            let inst = s.CreateUpdateInstaller().map_err(err)?;
            inst.SetUpdates(&coll).map_err(err)?;
            let res = inst.Install().map_err(err)?;
            let code = res.ResultCode().map_err(err)?;
            if code != orcSucceeded && code != orcSucceededWithErrors {
                return Err(crate::trf!("не установилось (код {code})", code = code.0));
            }
            Ok(res
                .RebootRequired()
                .map(|b| b != VARIANT_FALSE)
                .unwrap_or(false))
        }
    }
}

fn wu_search() -> Result<Vec<WuUpdate>, String> {
    wua::search().map_err(|e| trf!("Windows Update не ответил: {e}", e))
}

/// Точка восстановления «перед установкой драйвера» (как «Создать» в «Защите системы»).
fn restore_point() -> Result<(), String> {
    use windows::Win32::System::Restore::{
        BEGIN_SYSTEM_CHANGE, DEVICE_DRIVER_INSTALL, END_SYSTEM_CHANGE, RESTOREPOINTINFOW,
        SRSetRestorePointW, STATEMGRSTATUS,
    };
    // Структура упакована (pack 1): описание собираем отдельно и кладём целиком.
    let mut description = [0u16; 256];
    for (dst, src) in description
        .iter_mut()
        .zip(tr("UpFPS: перед установкой драйвера").encode_utf16())
    {
        *dst = src;
    }
    let mut info = RESTOREPOINTINFOW {
        dwEventType: BEGIN_SYSTEM_CHANGE,
        dwRestorePtType: DEVICE_DRIVER_INSTALL,
        llSequenceNumber: 0,
        szDescription: description,
    };
    let mut st = STATEMGRSTATUS::default();
    // SAFETY: структуры живут на стеке до конца вызова.
    if !unsafe { SRSetRestorePointW(&info, &mut st) }.as_bool() {
        return Err(match st.nStatus.0 {
            1058 => tr("защита системы выключена").into(),
            112 => tr("мало места на диске").into(),
            code => trf!("код {code}", code),
        });
    }
    info.dwEventType = END_SYSTEM_CHANGE;
    info.llSequenceNumber = st.llSequenceNumber;
    // SAFETY: как выше.
    let _ = unsafe { SRSetRestorePointW(&info, &mut st) };
    Ok(())
}

fn wu_install(id: &str) -> Result<bool, String> {
    if !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(tr("неверный номер обновления").into());
    }
    wua::install(id)
}

// ---------- состояние ----------

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[serde(tag = "kind")]
pub enum Action {
    /// Поставить из Windows Update.
    Update {
        id: String,
        title: String,
        size: u64,
    },
    /// Скачать с сайта производителя.
    Site {
        url: &'static str,
        host: &'static str,
    },
    /// Включить отключённое устройство.
    Enable,
    /// Сначала проверить Windows Update.
    Search,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Устройство (instance id) или псевдо-строка вроде `chipset:amd`.
    id: String,
    name: String,
    kind: &'static str,
    level: Level,
    text: String,
    driver: Option<String>,
    action: Option<Action>,
    /// Где скачать, если в Windows Update драйвера нет.
    links: Vec<Link>,
    hidden: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OkItem {
    name: String,
    kind: &'static str,
    driver: Option<String>,
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct WuView {
    searching: bool,
    at: Option<u64>,
    found: usize,
    error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DriversStatus {
    scanned: bool,
    total: usize,
    items: Vec<Item>,
    ok: Vec<OkItem>,
    ok_count: usize,
    wu: WuView,
    /// Что сейчас ставим (id обновления) и чем закончилась последняя установка.
    installing: Option<String>,
    message: Option<String>,
    message_ok: bool,
    is_admin: bool,
    /// Модель ПК и страница поддержки производителя.
    pc: Option<PcSupport>,
}

#[derive(Default)]
struct Inner {
    devices: Option<Vec<Dev>>,
    scanning: bool,
    wu_searching: bool,
    wu_at: Option<u64>,
    wu_error: Option<String>,
    updates: Vec<WuUpdate>,
    installing: Option<String>,
    message: Option<(String, bool)>,
}

#[derive(Serialize, Deserialize, Default)]
struct Stored {
    hidden: HashSet<String>,
}

pub struct DriversState {
    inner: Mutex<Inner>,
    file: PathBuf,
}

impl DriversState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        Self {
            inner: Mutex::new(Inner::default()),
            file: dir.join("drivers.json"),
        }
    }
    fn stored(&self) -> Stored {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }
    fn save(&self, s: &Stored) {
        if let Some(d) = self.file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(j) = serde_json::to_string_pretty(s) {
            let _ = std::fs::write(&self.file, j);
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn driver_line(d: &Dev) -> Option<String> {
    match (&d.version, d.date) {
        (Some(v), Some(t)) => Some(trf!("{v} от {date}", v, date = fmt_date(t))),
        (Some(v), None) => Some(v.clone()),
        _ => None,
    }
}

/// Раскладывает устройства по уровням. Чистая функция — проверяется тестами.
/// rustfmt не трогает `trf!`: иначе он разрывает длинный текст на строки, и проверка переводов его не видит.
fn classify(
    devs: &[Dev],
    updates: &[WuUpdate],
    wu_checked: bool,
    cpu: &str,
    pc: Option<&PcSupport>,
    hidden: &HashSet<String>,
    now: u64,
) -> (Vec<Item>, Vec<OkItem>, usize) {
    let mut items = Vec::new();
    let mut ok = Vec::new();
    let mut ok_count = 0;

    for d in devs {
        let k = kind(d);
        let update = updates.iter().find(|u| matches(d, u));
        let upd_action = update.map(|u| Action::Update {
            id: u.id.clone(),
            title: u.title.clone(),
            size: u.size,
        });
        let mut push = |level: Level, text: String, action: Option<Action>| {
            items.push(Item {
                id: d.instance.clone(),
                name: d.name.clone(),
                kind: k.label(),
                level,
                text,
                driver: driver_line(d),
                action,
                links: Vec::new(),
                hidden: hidden.contains(&d.instance),
            })
        };
        let important = k.important() && physical(d);

        if d.problem == 22 {
            let text = if important {
                trf!(
                    "Отключено вручную. Включи, если нужно: без него {breaks}.",
                    breaks = k.breaks()
                )
            } else {
                tr("Отключено вручную. Если ты его не отключал и не знаешь, что это, — не трогай.")
                    .into()
            };
            push(Level::Ignore, text, important.then_some(Action::Enable));
            continue;
        }
        if d.problem == 14 {
            push(
                Level::Recommended,
                tr("Windows ждёт перезагрузки, чтобы запустить устройство. Перезагрузи ПК.").into(),
                None,
            );
            continue;
        }
        if d.problem != 0 {
            let what = problem_text(d.problem);
            if important {
                let action = if k == Kind::Gpu {
                    gpu_site(d).map(|(url, host)| Action::Site { url, host })
                } else {
                    upd_action
                        .clone()
                        .or((!wu_checked).then_some(Action::Search))
                };
                let links = match &action {
                    Some(Action::Update { .. } | Action::Site { .. }) => Vec::new(),
                    _ => download_links(d, k, pc),
                };
                let tail = match &action {
                    Some(Action::Update { .. }) => {
                        tr("Подходящий драйвер есть в Windows Update.").to_string()
                    }
                    Some(Action::Site { .. }) => {
                        tr("Скачай драйвер с сайта производителя видеокарты.").into()
                    }
                    Some(Action::Search) => {
                        tr("Сначала проверь Windows Update — там часто есть подходящий драйвер.")
                            .into()
                    }
                    _ => trf!(
                        "В Windows Update драйвера нет. {hint}",
                        hint = site_hint(k, pc)
                    ),
                };
                push(
                    Level::Critical,
                    trf!(
                        "{what} (код {code}): {breaks}. {tail}",
                        what = capitalize(what),
                        code = d.problem,
                        breaks = k.breaks(),
                        tail
                    ),
                    action,
                );
                if let Some(last) = items.last_mut() {
                    last.links = links;
                }
            } else {
                push(
                    Level::Ignore,
                    trf!(
                        "{what} (код {code}). Служебное устройство — на игры и то, чем ты пользуешься, не влияет.",
                        what = capitalize(what),
                        code = d.problem
                    ),
                    upd_action,
                );
            }
            continue;
        }

        if k == Kind::Gpu && physical(d) {
            let site = gpu_site(d).map(|(url, host)| Action::Site { url, host });
            if basic_display(d) {
                push(
                    Level::Critical,
                    tr("Стоит «Базовый видеоадаптер» Windows — видеокарта работает без драйвера: игры будут тормозить или не запустятся.").into(),
                    site,
                );
                continue;
            }
            let age = d.date.map(|t| now.saturating_sub(t) / DAY_MS);
            if let Some(days) = age.filter(|a| *a > GPU_OLD_DAYS) {
                let wu = update.map(|u| trf!(" В Windows Update есть версия {date}, но драйвер видеокарты надёжнее ставить с сайта.", date = u.date)).unwrap_or_default();
                push(
                    Level::Recommended,
                    trf!(
                        "Драйверу {days} дн. Новые версии исправляют вылеты и добавляют оптимизации под свежие игры.{wu}",
                        days,
                        wu
                    ),
                    site,
                );
                continue;
            }
        } else if let Some(a) = upd_action {
            if important {
                push(Level::Recommended, tr("В Windows Update есть более новый драйвер — обычно в нём исправлены ошибки. Перед установкой создадим точку восстановления.").into(), Some(a));
            } else {
                push(
                    Level::Ignore,
                    tr("В Windows Update есть обновление. На игры не влияет — ставить по желанию.")
                        .into(),
                    Some(a),
                );
            }
            continue;
        }

        ok_count += 1;
        // В «главном» — само железо; шина HD Audio (контроллер на PCI) — лишний шум.
        let hda_bus = k == Kind::Audio && d.instance.to_uppercase().starts_with("PCI\\");
        if physical(d) && k.important() && !hda_bus {
            ok.push(OkItem {
                name: d.name.clone(),
                kind: k.label(),
                driver: driver_line(d),
            });
        }
    }

    // Чипсет AMD: без родного драйвера Windows хуже раскладывает нагрузку по ядрам и питание.
    if cpu.to_lowercase().contains("amd") {
        let amd_chipset = devs.iter().any(|d| {
            d.class.eq_ignore_ascii_case("system")
                && d.provider.as_deref().is_some_and(|p| {
                    let p = p.to_lowercase();
                    p.contains("advanced micro devices") || p == "amd"
                })
        });
        if !amd_chipset {
            items.push(Item {
                id: "chipset:amd".into(),
                name: tr("Чипсет AMD").into(),
                kind: tr("Чипсет"),
                level: Level::Recommended,
                text: tr("Стоит стандартный драйвер Microsoft. Родной от AMD правильнее управляет ядрами процессора и питанием.").into(),
                driver: None,
                action: Some(Action::Site { url: amd_site(), host: "amd.com" }),
                links: Vec::new(),
                hidden: hidden.contains("chipset:amd"),
            });
        }
    }

    items.sort_by_key(|i| match i.level {
        Level::Critical => 0,
        Level::Recommended => 1,
        Level::Ignore => 2,
    });
    (items, ok, ok_count)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

fn status(app: &AppHandle) -> DriversStatus {
    let st = app.state::<DriversState>();
    let stored = st.stored();
    let inner = st.lock();
    let cpu = crate::hardware::cpu_name().unwrap_or_default();
    let pc = pc_support(&crate::hardware::bios(), &cpu);
    let (items, ok, ok_count, total) = match &inner.devices {
        Some(devs) => {
            let (i, o, c) = classify(
                devs,
                &inner.updates,
                inner.wu_at.is_some(),
                &cpu,
                pc.as_ref(),
                &stored.hidden,
                now_ms(),
            );
            (i, o, c, devs.len())
        }
        None => (Vec::new(), Vec::new(), 0, 0),
    };
    DriversStatus {
        scanned: inner.devices.is_some(),
        total,
        items,
        ok,
        ok_count,
        wu: WuView {
            searching: inner.wu_searching,
            at: inner.wu_at,
            found: inner.updates.len(),
            error: inner.wu_error.clone(),
        },
        installing: inner.installing.clone(),
        message: inner.message.as_ref().map(|m| m.0.clone()),
        message_ok: inner.message.as_ref().is_some_and(|m| m.1),
        is_admin: winutil::is_elevated(),
        pc,
    }
}

fn notify(app: &AppHandle) {
    let _ = app.emit("drivers", status(app));
}

fn scan(app: &AppHandle) {
    {
        let st = app.state::<DriversState>();
        let mut i = st.lock();
        if i.scanning {
            return;
        }
        i.scanning = true;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let devs = setupapi::devices();
        {
            let st = app.state::<DriversState>();
            let mut i = st.lock();
            i.devices = Some(devs);
            i.scanning = false;
        }
        notify(&app);
    });
}

#[tauri::command]
pub fn drivers_status(app: AppHandle) -> DriversStatus {
    let never = app.state::<DriversState>().lock().devices.is_none();
    if never {
        scan(&app);
    }
    status(&app)
}

#[tauri::command]
pub fn drivers_scan(app: AppHandle) -> DriversStatus {
    scan(&app);
    status(&app)
}

#[tauri::command]
pub fn drivers_search(app: AppHandle) -> DriversStatus {
    {
        let st = app.state::<DriversState>();
        let mut i = st.lock();
        if i.wu_searching {
            drop(i);
            return status(&app);
        }
        i.wu_searching = true;
        i.wu_error = None;
    }
    let bg = app.clone();
    std::thread::spawn(move || {
        let r = wu_search();
        {
            let st = bg.state::<DriversState>();
            let mut i = st.lock();
            i.wu_searching = false;
            match r {
                Ok(list) => {
                    i.updates = list;
                    i.wu_at = Some(now_ms());
                }
                Err(e) => i.wu_error = Some(e),
            }
        }
        notify(&bg);
    });
    notify(&app);
    status(&app)
}

/// Ставит обновление из Windows Update. Сначала — точка восстановления; если её не создать,
/// без `force` не ставим и говорим почему.
/// rustfmt не трогает `trf!`: иначе он разрывает длинный текст на строки, и проверка переводов его не видит.
#[tauri::command]
pub fn drivers_install(app: AppHandle, id: String, force: bool) -> Result<DriversStatus, String> {
    if !winutil::is_elevated() {
        return Err(tr("Для установки драйверов нужны права администратора.").into());
    }
    {
        let st = app.state::<DriversState>();
        let mut i = st.lock();
        if i.installing.is_some() {
            return Err(tr("Уже идёт установка — дождись её.").into());
        }
        if !i.updates.iter().any(|u| u.id == id) {
            return Err(tr("Такого обновления нет — проверь Windows Update заново.").into());
        }
        // Драйвер видеокарты из Windows Update не ставим (правило 1.0).
        if i.updates
            .iter()
            .any(|u| u.id == id && u.class.eq_ignore_ascii_case("display"))
        {
            return Err(tr("Драйвер видеокарты ставь с сайта производителя.").into());
        }
        i.installing = Some(id.clone());
        i.message = None;
    }
    notify(&app);
    let bg = app.clone();
    std::thread::spawn(move || {
        let r = (|| {
            if let Err(e) = restore_point()
                && !force
            {
                return Err(trf!(
                    "Не получилось создать точку восстановления ({e}). Обычно это значит, что защита системы выключена. Без неё не ставим — или нажми «Ставить без точки».",
                    e
                ));
            }
            wu_install(&id)
        })();
        {
            let st = bg.state::<DriversState>();
            let mut i = st.lock();
            i.installing = None;
            i.message = Some(match &r {
                Ok(true) => (
                    tr("Драйвер установлен. Перезагрузи ПК, чтобы он заработал.").into(),
                    true,
                ),
                Ok(false) => (tr("Драйвер установлен.").into(), true),
                Err(e) => (e.clone(), false),
            });
            if r.is_ok() {
                i.updates.retain(|u| u.id != id);
            }
        }
        scan(&bg);
        notify(&bg);
    });
    Ok(status(&app))
}

#[tauri::command]
pub fn drivers_enable(app: AppHandle, id: String) -> Result<DriversStatus, String> {
    if !winutil::is_elevated() {
        return Err(tr("Чтобы включить устройство, нужны права администратора.").into());
    }
    let known = app
        .state::<DriversState>()
        .lock()
        .devices
        .as_ref()
        .is_some_and(|d| d.iter().any(|x| x.instance == id && x.problem == 22));
    if !known {
        return Err(tr("Устройство не найдено — обнови список.").into());
    }
    setupapi::enable(&id).map_err(|e| trf!("Не удалось включить: {e}", e))?;
    let devs = setupapi::devices();
    app.state::<DriversState>().lock().devices = Some(devs);
    notify(&app);
    Ok(status(&app))
}

#[tauri::command]
pub fn drivers_hide(app: AppHandle, id: String, hide: bool) -> DriversStatus {
    let st = app.state::<DriversState>();
    let mut s = st.stored();
    if hide {
        s.hidden.insert(id);
    } else {
        s.hidden.remove(&id);
    }
    st.save(&s);
    notify(&app);
    status(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(instance: &str, name: &str, class: &str, problem: u32) -> Dev {
        Dev {
            instance: instance.into(),
            name: name.into(),
            class: class.into(),
            problem,
            ..Default::default()
        }
    }

    const NOW: u64 = 1_800_000_000_000;

    fn run(devs: &[Dev], ups: &[WuUpdate], cpu: &str) -> (Vec<Item>, usize) {
        let (i, _, c) = classify(devs, ups, true, cpu, None, &HashSet::new(), NOW);
        (i, c)
    }

    #[test]
    fn missing_sound_driver_is_critical() {
        let mut d = dev(
            r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897\4&1",
            "Аудиоустройство на шине High Definition Audio",
            "",
            28,
        );
        d.hwids = vec![r"HDAUDIO\FUNC_01&VEN_10EC&DEV_0897".into()];
        let up = WuUpdate {
            id: "abc-1".into(),
            title: "Realtek - Audio".into(),
            hwid: r"hdaudio\func_01&ven_10ec&dev_0897".into(),
            class: "MEDIA".into(),
            date: "01.01.2025".into(),
            size: 1,
        };
        let (items, _) = run(&[d], &[up], "Intel");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].level, Level::Critical);
        assert_eq!(items[0].kind, "Звук");
        assert!(matches!(items[0].action, Some(Action::Update { .. })));
    }

    #[test]
    fn basic_display_and_old_gpu() {
        let mut basic = dev(
            r"PCI\VEN_10DE&DEV_2783&SUBSYS_1&REV_A1\4&1",
            "Базовый видеоадаптер (Майкрософт)",
            "Display",
            0,
        );
        basic.hwids = vec![r"PCI\VEN_10DE&DEV_2783".into()];
        let (items, _) = run(&[basic.clone()], &[], "Intel");
        assert_eq!(items[0].level, Level::Critical);
        assert!(matches!(
            items[0].action,
            Some(Action::Site {
                host: "nvidia.com",
                ..
            })
        ));

        let mut old = basic;
        old.name = "NVIDIA GeForce RTX 4070 SUPER".into();
        old.date = Some(NOW - 200 * DAY_MS);
        let (items, _) = run(&[old.clone()], &[], "Intel");
        assert_eq!(items[0].level, Level::Recommended);
        assert!(items[0].text.contains("200 дн."));

        old.date = Some(NOW - 30 * DAY_MS);
        let (items, ok) = run(&[old], &[], "Intel");
        assert!(items.is_empty());
        assert_eq!(ok, 1);
    }

    #[test]
    fn disabled_and_service_devices_are_left_alone() {
        let mut bt = dev(
            r"USB\VID_8087&PID_0029\5&1",
            "Intel Wireless Bluetooth",
            "Bluetooth",
            22,
        );
        bt.hwids = vec![r"USB\VID_8087&PID_0029".into()];
        let svc = dev(
            r"ACPI\VEN_AMDI&DEV_0010\0",
            "Базовое системное устройство",
            "",
            28,
        );
        let virt = dev(r"ROOT\NET\0000", "TAP-Windows Adapter", "Net", 10);
        let (items, _) = run(&[bt, svc, virt], &[], "Intel");
        assert!(items.iter().all(|i| i.level == Level::Ignore));
        assert!(matches!(items[0].action, Some(Action::Enable)));
    }

    #[test]
    fn amd_chipset_needs_amd_driver() {
        let ms = Dev {
            provider: Some("Microsoft".into()),
            ..dev(
                r"PCI\VEN_1022&DEV_14D8\3&1",
                "Корневой комплекс PCI",
                "System",
                0,
            )
        };
        let (items, _) = run(
            std::slice::from_ref(&ms),
            &[],
            "AMD Ryzen 7 7800X3D 8-Core Processor",
        );
        assert_eq!(items.iter().filter(|i| i.id == "chipset:amd").count(), 1);
        let amd = Dev {
            provider: Some("Advanced Micro Devices, Inc".into()),
            ..dev(r"PCI\VEN_1022&DEV_790B\3&2", "AMD SMBus", "System", 0)
        };
        let (items, _) = run(&[ms, amd], &[], "AMD Ryzen 7 7800X3D 8-Core Processor");
        assert!(items.iter().all(|i| i.id != "chipset:amd"));
    }

    fn bios(sm: &str, sp: &str, sv: &str, bm: &str, bp: &str) -> crate::hardware::Bios {
        crate::hardware::Bios {
            sys_maker: sm.into(),
            sys_product: sp.into(),
            sys_family: sv.into(),
            sys_version: sv.into(),
            board_maker: bm.into(),
            board_product: bp.into(),
        }
    }

    #[test]
    fn support_page_of_board_or_laptop() {
        // Этот ПК: своя сборка на плате ASUS.
        let p = pc_support(
            &bios(
                "ASUS",
                "System Product Name",
                "System Version",
                "ASUSTeK COMPUTER INC.",
                "TUF GAMING X670E-PLUS WIFI",
            ),
            "AMD Ryzen",
        )
        .unwrap();
        assert_eq!(
            (p.what, p.maker.as_str(), p.model.as_str(), p.exact),
            (
                "Материнская плата",
                "ASUS",
                "TUF GAMING X670E-PLUS WIFI",
                true
            )
        );
        assert_eq!(
            p.url.as_deref(),
            Some(
                "https://www.asus.com/supportonly/TUF%20GAMING%20X670E-PLUS%20WIFI/helpdesk_download/"
            )
        );

        // MSI пишет в название системы код платы.
        let p = pc_support(
            &bios(
                "Micro-Star International Co., Ltd.",
                "MS-7D75",
                "1.0",
                "Micro-Star International Co., Ltd.",
                "MAG B650 TOMAHAWK WIFI (MS-7D75)",
            ),
            "AMD",
        )
        .unwrap();
        assert_eq!(
            p.url.as_deref(),
            Some("https://www.msi.com/Motherboard/MAG-B650-TOMAHAWK-WIFI/support")
        );

        // GIGABYTE: название системы совпадает с платой.
        let p = pc_support(
            &bios(
                "Gigabyte Technology Co., Ltd.",
                "B650 AORUS ELITE AX",
                "Default string",
                "Gigabyte Technology Co., Ltd.",
                "B650 AORUS ELITE AX",
            ),
            "AMD",
        )
        .unwrap();
        assert_eq!((p.what, p.exact), ("Материнская плата", false));
        assert_eq!(
            p.url.as_deref(),
            Some("https://www.gigabyte.com/Search?kw=B650%20AORUS%20ELITE%20AX")
        );

        let p = pc_support(
            &bios(
                "To Be Filled By O.E.M.",
                "To Be Filled By O.E.M.",
                "To Be Filled By O.E.M.",
                "ASRock",
                "B760M Pro RS",
            ),
            "13th Gen Intel(R) Core(TM) i5-13400F",
        )
        .unwrap();
        assert_eq!(
            p.url.as_deref(),
            Some("https://www.asrock.com/mb/Intel/B760M%20Pro%20RS/index.asp#Download")
        );

        // Ноутбуки: модель — по системе, а не по плате.
        let p = pc_support(
            &bios(
                "LENOVO",
                "82JW",
                "Legion 5 15ACH6H",
                "LENOVO",
                "LNVNB161216",
            ),
            "AMD",
        )
        .unwrap();
        assert_eq!(
            (p.what, p.maker.as_str(), p.model.as_str()),
            ("Компьютер", "Lenovo", "Legion 5 15ACH6H")
        );
        assert_eq!(
            p.url.as_deref(),
            Some("https://pcsupport.lenovo.com/search?query=Legion%205%2015ACH6H")
        );
        let p = pc_support(
            &bios(
                "ASUSTeK COMPUTER INC.",
                "ROG Strix G513QM_G513QM",
                "1.0",
                "ASUSTeK COMPUTER INC.",
                "G513QM",
            ),
            "AMD",
        )
        .unwrap();
        assert_eq!(
            (p.what, p.model.as_str()),
            ("Компьютер", "ROG Strix G513QM")
        );

        // Неизвестный производитель — модель знаем, ссылки нет.
        let p = pc_support(
            &bios(
                "Default string",
                "Default string",
                "",
                "BIOSTAR Group",
                "B650MT",
            ),
            "AMD",
        )
        .unwrap();
        assert_eq!((p.maker.as_str(), p.url.is_none()), ("BIOSTAR Group", true));

        assert!(
            pc_support(
                &bios(
                    "To be filled by O.E.M.",
                    "To be filled by O.E.M.",
                    "",
                    "",
                    "Default string"
                ),
                "AMD"
            )
            .is_none()
        );
    }

    #[test]
    fn missing_bluetooth_gets_download_links() {
        let mut bt = dev(
            r"USB\VID_0489&PID_E0E2&MI_00\9&2",
            "Generic Bluetooth Adapter",
            "Bluetooth",
            43,
        );
        bt.hwids = vec![
            r"USB\VID_0489&PID_E0E2&REV_0100&MI_00".into(),
            r"USB\VID_0489&PID_E0E2&MI_00".into(),
        ];
        assert_eq!(catalog_id(&bt).as_deref(), Some(r"USB\VID_0489&PID_E0E2"));

        let pc = pc_support(
            &bios(
                "ASUS",
                "System Product Name",
                "",
                "ASUSTeK COMPUTER INC.",
                "TUF GAMING X670E-PLUS WIFI",
            ),
            "AMD",
        );
        let (items, _, _) = classify(
            std::slice::from_ref(&bt),
            &[],
            true,
            "AMD",
            pc.as_ref(),
            &HashSet::new(),
            NOW,
        );
        assert_eq!(items[0].level, Level::Critical);
        assert!(items[0].action.is_none());
        assert!(
            items[0].text.contains("TUF GAMING X670E-PLUS WIFI")
                && items[0].text.contains("«Bluetooth»"),
            "{}",
            items[0].text
        );
        let labels: Vec<&str> = items[0].links.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["Сайт ASUS", "Каталог Microsoft"]);
        assert_eq!(
            items[0].links[1].url,
            "https://www.catalog.update.microsoft.com/Search.aspx?q=USB%5CVID_0489%26PID_E0E2"
        );

        // Чип Intel: ещё и сайт Intel; без модели ПК — общий совет.
        let mut intel = bt.clone();
        intel.hwids = vec![r"USB\VID_8087&PID_0029&REV_0001".into()];
        let (items, _, _) = classify(&[intel], &[], true, "AMD", None, &HashSet::new(), NOW);
        let labels: Vec<&str> = items[0].links.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["Сайт Intel", "Каталог Microsoft"]);
        assert!(items[0].text.contains("ноутбука или материнской платы"));

        // Есть в Windows Update — ссылок не нужно.
        let up = WuUpdate {
            id: "x".into(),
            title: "MediaTek - Bluetooth".into(),
            hwid: r"usb\vid_0489&pid_e0e2&mi_00".into(),
            class: "Bluetooth".into(),
            date: "".into(),
            size: 1,
        };
        let (items, _, _) = classify(&[bt], &[up], true, "AMD", pc.as_ref(), &HashSet::new(), NOW);
        assert!(items[0].links.is_empty());
    }

    #[test]
    fn dates_are_human() {
        assert_eq!(fmt_date(0), "01.01.1970");
        assert_eq!(fmt_date(1_733_011_200_000), "01.12.2024");
    }

    #[test]
    #[ignore = "читает устройства этого ПК (ничего не меняет)"]
    fn live_devices() {
        let devs = setupapi::devices();
        let cpu = crate::hardware::cpu_name().unwrap_or_default();
        let pc = pc_support(&crate::hardware::bios(), &cpu);
        println!("ПК: {pc:?}");
        let (items, ok, count) = classify(
            &devs,
            &[],
            true,
            &cpu,
            pc.as_ref(),
            &HashSet::new(),
            now_ms(),
        );
        println!("устройств: {}, в порядке: {count}", devs.len());
        for i in &items {
            println!(
                "{:?} | {} | {} | {} | {:?}",
                i.level, i.kind, i.name, i.text, i.driver
            );
            for l in &i.links {
                println!("    {} → {}", l.label, l.url);
            }
        }
        for o in &ok {
            println!("ok | {} | {} | {:?}", o.kind, o.name, o.driver);
        }
    }

    #[test]
    #[ignore = "спрашивает Windows Update (ничего не ставит), до нескольких минут"]
    fn live_wu_search() {
        let r = wu_search();
        println!("{r:#?}");
    }
}
