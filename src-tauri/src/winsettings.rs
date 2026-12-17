//! Настройки Windows, которые меняет игровой режим, и общие функции для раздела
//! «Настройки Windows» (`tweaks.rs`). Каждое изменение запоминает прежнее значение, чтобы его вернуть.

use std::io;
use std::ptr::{null, null_mut};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::System::Power::{
    PowerDuplicateScheme, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
};
use windows_sys::core::GUID;
use winreg::enums::KEY_SET_VALUE;
use winreg::{HKCU, RegKey};

use crate::i18n::tr;
use crate::trf;

pub const HIGH_PERF: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;
pub const ULTIMATE: u128 = 0xe9a42b02_d5df_448d_aa00_03f14749eb61;
pub const BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;

pub const GAMEBAR: &str = r"Software\Microsoft\GameBar";
pub const GAME_CONFIG: &str = r"System\GameConfigStore";
pub const GAME_DVR: &str = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";

// ---------- GUID ----------

fn guid_u128(g: &GUID) -> u128 {
    ((g.data1 as u128) << 96)
        | ((g.data2 as u128) << 80)
        | ((g.data3 as u128) << 64)
        | u64::from_be_bytes(g.data4) as u128
}

pub fn guid_str(v: u128) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        v >> 96,
        (v >> 80) & 0xffff,
        (v >> 64) & 0xffff,
        (v >> 48) & 0xffff,
        v & 0xffff_ffff_ffff
    )
}

pub fn parse_guid(s: &str) -> Option<u128> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

// ---------- Схема питания ----------

pub fn active_scheme() -> Option<u128> {
    unsafe {
        let mut p: *mut GUID = null_mut();
        if PowerGetActiveScheme(null_mut(), &mut p) != ERROR_SUCCESS || p.is_null() {
            return None;
        }
        let v = guid_u128(&*p);
        LocalFree(p as _);
        Some(v)
    }
}

pub fn scheme_name(v: u128) -> Option<String> {
    let g = GUID::from_u128(v);
    unsafe {
        let mut size = 0u32;
        if PowerReadFriendlyName(null_mut(), &g, null(), null(), null_mut(), &mut size)
            != ERROR_SUCCESS
            || size == 0
        {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(null_mut(), &g, null(), null(), buf.as_mut_ptr(), &mut size)
            != ERROR_SUCCESS
        {
            return None;
        }
        let wide: Vec<u16> = buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&c| c != 0)
            .collect();
        Some(String::from_utf16_lossy(&wide))
    }
}

pub fn set_scheme(v: u128) -> bool {
    let g = GUID::from_u128(v);
    unsafe { PowerSetActiveScheme(null_mut(), &g) == ERROR_SUCCESS }
}

pub fn is_high_perf(v: u128) -> bool {
    if v == HIGH_PERF || v == ULTIMATE {
        return true;
    }
    let name = scheme_name(v).unwrap_or_default().to_lowercase();
    [
        "высокая производительность",      // i18n: нет
        "максимальная производительность", // i18n: нет
        "high performance",
        "ultimate performance",
    ]
    .iter()
    .any(|n| name.contains(n))
}

fn display_scheme(v: Option<u128>) -> String {
    match v.and_then(scheme_name) {
        Some(name) => trf!("«{name}»", name),
        None => tr("неизвестная").into(),
    }
}

/// Включает схему по шаблону Windows. На ноутбуках «Высокая» и «Максимальная» часто скрыты —
/// тогда создаём копию шаблона и запоминаем её GUID в `created`, чтобы не плодить копии.
pub fn enable_scheme(template: u128, created: &mut Option<String>) -> Result<(), String> {
    if set_scheme(template) {
        return Ok(());
    }
    if created
        .as_deref()
        .and_then(parse_guid)
        .is_some_and(set_scheme)
    {
        return Ok(());
    }
    unsafe {
        let src = GUID::from_u128(template);
        let mut p: *mut GUID = null_mut();
        if PowerDuplicateScheme(null_mut(), &src, &mut p) == ERROR_SUCCESS && !p.is_null() {
            let v = guid_u128(&*p);
            LocalFree(p as _);
            *created = Some(guid_str(v));
            if set_scheme(v) {
                return Ok(());
            }
        }
    }
    Err(if template == ULTIMATE {
        tr("схема «Максимальная производительность» недоступна на этом ПК").into()
    } else {
        tr("схема «Высокая производительность» недоступна на этом ПК").into()
    })
}

fn enable_high_perf(created: &mut Option<String>) -> Result<(), String> {
    enable_scheme(HIGH_PERF, created)
}

/// Ryzen X3D с двумя блоками ядер (7900X3D, 7950X3D, 9900X3D, 9950X3D): AMD прячет «медленный»
/// блок от игры только на «Сбалансированной» схеме вместе с игровым режимом Windows.
/// «Высокая производительность» здесь мешает — FPS может стать ниже.
pub fn needs_balanced(cpu: &str) -> bool {
    let c = cpu.to_lowercase();
    c.contains("x3d")
        && ["7900x3d", "7950x3d", "9900x3d", "9950x3d"]
            .iter()
            .any(|m| c.contains(m))
}

fn cpu_needs_balanced() -> bool {
    crate::hardware::cpu_name().is_some_and(|c| needs_balanced(&c))
}

// ---------- Реестр ----------

pub fn get_dword(path: &str, name: &str) -> Option<u32> {
    HKCU.open_subkey(path).ok()?.get_value::<u32, _>(name).ok()
}

pub fn set_dword(path: &str, name: &str, v: u32) -> io::Result<()> {
    let (key, _) = HKCU.create_subkey(path)?;
    key.set_value(name, &v)
}

pub fn delete_value(path: &str, name: &str) -> io::Result<()> {
    let key: RegKey = match HKCU.open_subkey_with_flags(path, KEY_SET_VALUE) {
        Ok(k) => k,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    match key.delete_value(name) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

// ---------- Изменения и откат ----------

/// Одно изменение: что было до него. Сохраняется на диск вместе с сессией игрового режима.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Change {
    Power {
        before: String,
    },
    /// Параметр DWORD в HKCU; `before: None` — параметра не было.
    Reg {
        path: String,
        name: String,
        before: Option<u32>,
    },
}

// rustfmt не трогает `trf!`: иначе он разрывает длинный текст на строки, и проверка переводов его не видит.
impl Change {
    /// Что поменяли, по-человечески — для карточки игрового режима.
    pub fn describe(&self) -> String {
        match self {
            Change::Power { before } => {
                let scheme = display_scheme(parse_guid(before));
                trf!(
                    "Схема питания «Высокая производительность» вместо {scheme}",
                    scheme
                )
            }
            Change::Reg { name, .. } if name == "AutoGameModeEnabled" => {
                tr("Включён игровой режим Windows").into()
            }
            Change::Reg { name, .. } if name == "GameDVR_Enabled" => {
                tr("Выключена запись видео игры в фоне").into()
            }
            Change::Reg { .. } => String::new(),
        }
    }
}

fn reg_change(changes: &mut Vec<Change>, path: &str, name: &str, value: u32) -> io::Result<()> {
    let before = get_dword(path, name);
    if before == Some(value) {
        return Ok(());
    }
    set_dword(path, name, value)?;
    changes.push(Change::Reg {
        path: path.into(),
        name: name.into(),
        before,
    });
    Ok(())
}

/// Включает игровые настройки, которые сейчас не включены.
/// Возвращает сделанные изменения и предупреждения о том, что не получилось.
pub fn apply_game(created_scheme: &mut Option<String>) -> (Vec<Change>, Vec<String>) {
    let mut changes = Vec::new();
    let mut warnings = Vec::new();

    match active_scheme() {
        Some(cur) if is_high_perf(cur) => {}
        // На двухблочных X3D «Высокая» только вредит — схему не трогаем.
        _ if cpu_needs_balanced() => {}
        cur => match enable_high_perf(created_scheme) {
            Ok(()) => changes.push(Change::Power {
                before: guid_str(cur.unwrap_or(BALANCED)),
            }),
            Err(e) => warnings.push(e),
        },
    }

    if get_dword(GAMEBAR, "AutoGameModeEnabled") == Some(0) {
        let r = reg_change(&mut changes, GAMEBAR, "AutoGameModeEnabled", 1)
            .and_then(|_| reg_change(&mut changes, GAMEBAR, "AllowAutoGameMode", 1));
        if r.is_err() {
            warnings.push(tr("не удалось включить игровой режим Windows").into());
        }
    }

    if crate::tweaks::has_game_bar() && !dvr_off() {
        let r = reg_change(&mut changes, GAME_CONFIG, "GameDVR_Enabled", 0)
            .and_then(|_| reg_change(&mut changes, GAME_DVR, "AppCaptureEnabled", 0));
        if r.is_err() {
            warnings.push(tr("не удалось выключить запись видео игры в фоне").into());
        }
    }

    (changes, warnings)
}

/// Возвращает всё как было, в обратном порядке. Возвращает предупреждения.
pub fn revert(changes: &[Change]) -> Vec<String> {
    let mut warnings = Vec::new();
    for change in changes.iter().rev() {
        match change {
            Change::Power { before } => {
                // Если прежней схемы уже нет (удалили), включаем «Сбалансированную».
                let ok = parse_guid(before).is_some_and(set_scheme) || set_scheme(BALANCED);
                if !ok {
                    warnings.push(tr("не удалось вернуть схему питания").into());
                }
            }
            Change::Reg { path, name, before } => {
                let r = match before {
                    Some(v) => set_dword(path, name, *v),
                    None => delete_value(path, name),
                };
                if r.is_err() {
                    warnings.push(trf!("не удалось вернуть {name}", name));
                }
            }
        }
    }
    warnings
}

// ---------- Состояние для интерфейса ----------

pub fn dvr_off() -> bool {
    get_dword(GAME_CONFIG, "GameDVR_Enabled") == Some(0)
        && get_dword(GAME_DVR, "AppCaptureEnabled") != Some(1)
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TweakStatus {
    pub id: &'static str,
    pub title: &'static str,
    pub ok: bool,
    pub detail: String,
}

/// Состояние настроек, которые включает игровой режим.
pub fn game_status() -> Vec<TweakStatus> {
    let scheme = active_scheme();
    let gm = get_dword(GAMEBAR, "AutoGameModeEnabled") != Some(0);
    // Без Xbox Game Bar (LTSC) записи нет — считаем выключенной.
    let dvr = !crate::tweaks::has_game_bar() || dvr_off();
    vec![
        TweakStatus {
            id: "power",
            title: tr("Схема питания"),
            ok: scheme.is_some_and(is_high_perf),
            detail: display_scheme(scheme),
        },
        TweakStatus {
            id: "gameMode",
            title: tr("Игровой режим Windows"),
            ok: gm,
            detail: if gm {
                tr("Включён")
            } else {
                tr("Выключен")
            }
            .into(),
        },
        TweakStatus {
            id: "gameDvr",
            title: tr("Запись видео игры в фоне"),
            ok: dvr,
            detail: if dvr {
                tr("Выключена")
            } else {
                tr("Включена")
            }
            .into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guid_roundtrip() {
        let s = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
        let v = parse_guid(s).unwrap();
        assert_eq!(v, HIGH_PERF);
        assert_eq!(guid_str(v), s);
        assert_eq!(guid_u128(&GUID::from_u128(v)), v);
    }

    #[test]
    fn dual_ccd_x3d_needs_balanced() {
        assert!(needs_balanced("AMD Ryzen 9 7950X3D 16-Core Processor"));
        assert!(needs_balanced("AMD Ryzen 9 9900X3D 12-Core Processor"));
        assert!(!needs_balanced("AMD Ryzen 7 7800X3D 8-Core Processor"));
        assert!(!needs_balanced("AMD Ryzen 7 9800X3D 8-Core Processor"));
        assert!(!needs_balanced("Intel(R) Core(TM) i5-12400F"));
    }

    #[test]
    fn high_perf_is_known() {
        assert!(is_high_perf(HIGH_PERF));
        assert!(is_high_perf(ULTIMATE));
    }

    #[test]
    fn change_survives_json() {
        let c = vec![
            Change::Power {
                before: guid_str(BALANCED),
            },
            Change::Reg {
                path: GAME_DVR.into(),
                name: "AppCaptureEnabled".into(),
                before: None,
            },
        ];
        let json = serde_json::to_string(&c).unwrap();
        let back: Vec<Change> = serde_json::from_str(&json).unwrap();
        assert_eq!(back.len(), 2);
    }
}
