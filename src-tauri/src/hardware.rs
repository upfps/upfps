//! Что за железо: видеокарта (имя, память, грубый класс), процессор, частота монитора.
//! Нужно, чтобы советовать настройки игр под конкретный ПК, а не одни на всех.

use serde::Serialize;
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

/// Класс адаптеров дисплея в реестре.
const DISPLAY_CLASS: &str =
    r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

pub const VENDOR_NVIDIA: u32 = 0x10DE;

/// Грубый класс видеокарты для CS2 и похожих игр в 1080p.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum GpuTier {
    Weak,
    Mid,
    Strong,
    Unknown,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    pub vram_bytes: u64,
    pub tier: GpuTier,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    /// Самая высокая частота, которую монитор умеет при этом разрешении.
    pub max_hz: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub gpu: Option<Gpu>,
    pub cpu: Option<String>,
    pub threads: usize,
    pub display: Option<Display>,
}

/// `pci\ven_10de&dev_2783` → (0x10DE, 0x2783).
fn parse_pci_id(id: &str) -> Option<(u32, u32)> {
    let id = id.to_lowercase();
    let hex = |tag: &str| {
        let i = id.find(tag)? + tag.len();
        u32::from_str_radix(id.get(i..i + 4)?, 16).ok()
    };
    Some((hex("ven_")?, hex("dev_")?))
}

fn vram(key: &RegKey) -> u64 {
    if let Ok(v) = key.get_value::<u64, _>("HardwareInformation.qwMemorySize") {
        return v;
    }
    if let Ok(v) = key.get_value::<u32, _>("HardwareInformation.MemorySize") {
        return v as u64;
    }
    // У некоторых драйверов размер записан двоичным значением.
    for name in [
        "HardwareInformation.qwMemorySize",
        "HardwareInformation.MemorySize",
    ] {
        if let Ok(raw) = key.get_raw_value(name) {
            let mut b = [0u8; 8];
            let n = raw.bytes.len().min(8);
            b[..n].copy_from_slice(&raw.bytes[..n]);
            return u64::from_le_bytes(b);
        }
    }
    0
}

/// Все видеоадаптеры из реестра (без виртуальных «базовых» и удалённых).
fn adapters() -> Vec<Gpu> {
    let Ok(class) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(DISPLAY_CLASS) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sub in class.enum_keys().map_while(Result::ok) {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(key) = class.open_subkey(&sub) else {
            continue;
        };
        let Ok(name) = key.get_value::<String, _>("DriverDesc") else {
            continue;
        };
        let lower = name.to_lowercase();
        if lower.contains("basic display")
            || lower.contains("basic render")
            || lower.contains("remote")
        {
            continue;
        }
        let (vendor, device) = key
            .get_value::<String, _>("MatchingDeviceId")
            .ok()
            .and_then(|id| parse_pci_id(&id))
            .unwrap_or((0, 0));
        let vram_bytes = vram(&key);
        out.push(Gpu {
            tier: gpu_tier(&name, vram_bytes),
            name: name.trim().to_string(),
            vendor,
            device,
            vram_bytes,
        });
    }
    out
}

/// Видеокарта, на которой играют: та, что указана в настройках игры, иначе с наибольшей памятью.
pub fn gpu(prefer: Option<(u32, u32)>) -> Option<Gpu> {
    let list = adapters();
    if let Some(p) = prefer
        && let Some(g) = list.iter().find(|g| (g.vendor, g.device) == p)
    {
        return Some(g.clone());
    }
    list.into_iter().max_by_key(|g| g.vram_bytes)
}

/// Первое число после `tag` в названии: «rtx 4070 super» → 4070, «arc a770» → 770.
fn model_number(name: &str, tag: &str) -> Option<u32> {
    let rest = &name[name.find(tag)? + tag.len()..];
    let digits: String = rest
        .trim_start()
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Встроенная в процессор графика (для фильтра рейтинга игроков). Дискретные у Intel — только Arc с номером
/// модели (A770, B580); «Arc Graphics» без номера — встроенная Core Ultra. У AMD дискретные — RX, Pro, VII.
pub fn is_integrated(name: &str) -> bool {
    let n = name.to_lowercase().replace("(tm)", "").replace("(r)", "");
    if n.contains("intel") {
        return model_number(&n, "arc").is_none();
    }
    n.contains("radeon") && !n.contains(" rx") && !n.contains(" pro") && !n.contains(" vii")
}

/// Грубая оценка по названию (на сколько FPS в CS2 в 1080p можно рассчитывать),
/// а если модель незнакома — по объёму видеопамяти.
pub fn gpu_tier(name: &str, vram: u64) -> GpuTier {
    use GpuTier::*;
    let n = name.to_lowercase().replace("(tm)", "").replace("(r)", "");
    let gb = vram as f64 / (1u64 << 30) as f64;

    if let Some(m) = model_number(&n, "rtx") {
        let (series, class) = (m / 1000, m % 100);
        return match (series, class) {
            (s, c) if s >= 3 && c >= 70 => Strong,
            (s, 60) if s >= 4 => Strong,
            _ => Mid,
        };
    }
    if let Some(m) = model_number(&n, "gtx") {
        return match m {
            1070 | 1080 | 1660 => Mid,
            _ => Weak,
        };
    }
    if n.contains(" mx") || n.contains(" gt ") || (n.contains("quadro") && gb < 4.0) {
        return Weak;
    }
    if let Some(m) = model_number(&n, "rx") {
        return match m {
            9000.. => Strong,
            7700..=7999 | 6700..=6999 => Strong,
            7600..=7699 | 6600..=6699 | 5600..=5799 => Mid,
            _ => Weak,
        };
    }
    if let Some(m) = model_number(&n, "arc") {
        return if m >= 570 { Mid } else { Weak };
    }
    // Встроенная графика процессора.
    if n.contains("uhd")
        || n.contains("iris")
        || n.contains("radeon(tm) graphics")
        || n.contains("radeon graphics")
        || n.contains("vega")
    {
        return Weak;
    }
    match gb {
        g if g <= 0.0 => Unknown,
        g if g < 3.5 => Weak,
        _ => Unknown,
    }
}

pub fn cpu_name() -> Option<String> {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .ok()?
        .get_value::<String, _>("ProcessorNameString")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Сведения о ПК из SMBIOS: Windows кладёт их в реестр при загрузке.
#[derive(Clone, Debug, Default)]
pub struct Bios {
    pub sys_maker: String,
    pub sys_product: String,
    pub sys_family: String,
    pub sys_version: String,
    pub board_maker: String,
    pub board_product: String,
}

pub fn bios() -> Bios {
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"HARDWARE\DESCRIPTION\System\BIOS")
        .ok();
    let get = |name: &str| {
        key.as_ref()
            .and_then(|k| k.get_value::<String, _>(name).ok())
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    Bios {
        sys_maker: get("SystemManufacturer"),
        sys_product: get("SystemProductName"),
        sys_family: get("SystemFamily"),
        sys_version: get("SystemVersion"),
        board_maker: get("BaseBoardManufacturer"),
        board_product: get("BaseBoardProduct"),
    }
}

/// Основной монитор: текущий режим и наибольшая частота при том же разрешении.
pub fn display() -> Option<Display> {
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    unsafe {
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) == 0 {
            return None;
        }
        let (width, height, hz) = (dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency);
        let mut max_hz = hz;
        let mut i = 0u32;
        loop {
            let mut m: DEVMODEW = std::mem::zeroed();
            m.dmSize = size_of::<DEVMODEW>() as u16;
            if EnumDisplaySettingsW(std::ptr::null(), i, &mut m) == 0 {
                break;
            }
            if m.dmPelsWidth == width && m.dmPelsHeight == height {
                max_hz = max_hz.max(m.dmDisplayFrequency);
            }
            i += 1;
        }
        Some(Display {
            width,
            height,
            hz,
            max_hz,
        })
    }
}

pub fn detect(prefer_gpu: Option<(u32, u32)>) -> Hardware {
    Hardware {
        gpu: gpu(prefer_gpu),
        cpu: cpu_name(),
        threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0),
        display: display(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn pci_id() {
        assert_eq!(
            parse_pci_id(r"pci\ven_10de&dev_2783"),
            Some((0x10DE, 0x2783))
        );
        assert_eq!(
            parse_pci_id(r"PCI\VEN_1002&DEV_164E&SUBSYS_88771043&REV_CB"),
            Some((0x1002, 0x164E))
        );
        assert_eq!(parse_pci_id("root\\basicdisplay"), None);
    }

    #[test]
    fn tiers() {
        use GpuTier::*;
        let t = |n: &str, gb: u64| gpu_tier(n, gb * GB);
        assert_eq!(t("NVIDIA GeForce RTX 4070 SUPER", 12), Strong);
        assert_eq!(t("NVIDIA GeForce RTX 4060", 8), Strong);
        assert_eq!(t("NVIDIA GeForce RTX 3060", 12), Mid);
        assert_eq!(t("NVIDIA GeForce RTX 3080", 10), Strong);
        assert_eq!(t("NVIDIA GeForce RTX 2060", 6), Mid);
        assert_eq!(t("NVIDIA GeForce GTX 1660 SUPER", 6), Mid);
        assert_eq!(t("NVIDIA GeForce GTX 1650", 4), Weak);
        assert_eq!(t("NVIDIA GeForce GTX 1060 6GB", 6), Weak);
        assert_eq!(t("AMD Radeon RX 7800 XT", 16), Strong);
        assert_eq!(t("AMD Radeon RX 6600", 8), Mid);
        assert_eq!(t("Radeon RX 580 Series", 8), Weak);
        assert_eq!(t("AMD Radeon(TM) Graphics", 0), Weak);
        assert_eq!(t("Intel(R) UHD Graphics 630", 1), Weak);
        assert_eq!(t("Intel(R) Arc(TM) A770 Graphics", 16), Mid);
        assert_eq!(t("Intel(R) Arc(TM) A380 Graphics", 6), Weak);
        assert_eq!(t("Some Future GPU 9000", 16), Unknown);
    }

    #[test]
    fn integrated() {
        for n in ["Intel(R) UHD Graphics 630", "Intel(R) Iris(R) Xe Graphics", "Intel(R) Arc(TM) Graphics",
            "AMD Radeon(TM) Graphics", "AMD Radeon 780M Graphics", "AMD Radeon(TM) Vega 8 Graphics"] {
            assert!(is_integrated(n), "{n}");
        }
        for n in ["NVIDIA GeForce RTX 4070 SUPER", "Intel(R) Arc(TM) A770 Graphics", "Intel(R) Arc(TM) B580 Graphics",
            "AMD Radeon RX 7800 XT", "Radeon RX 580 Series", "AMD Radeon Pro W6800", "AMD Radeon VII"] {
            assert!(!is_integrated(n), "{n}");
        }
    }

    #[test]
    #[ignore = "печатает железо этого ПК"]
    fn live_hardware() {
        println!("{:#?}", detect(None));
    }
}
