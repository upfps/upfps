//! Языки интерфейса: русский, английский, испанский.
//!
//! Ключ словаря — сам русский текст из кода: `tr("Готовность ПК")`. Словари общие с интерфейсом:
//! `src/i18n/en.json` и `src/i18n/es.json` (русский текст → перевод). Нет перевода — остаётся
//! русский. Шаблоны с подстановкой — `trf!("Драйверу {days} дней", days)`: в словаре ключ —
//! шаблон с `{days}`, форматирование чисел (`{:.1}`) делать заранее.
//!
//! Язык хранится в `lang.json` в папке данных; нет файла — берём язык Windows. Установщик
//! передаёт выбранный язык аргументом `--lang=<LANGID>` (см. `autostart::startup`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ru,
    En,
    Es,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
            Lang::Es => "es",
        }
    }

    pub fn parse(code: &str) -> Option<Lang> {
        match code.trim().to_ascii_lowercase().as_str() {
            "ru" => Some(Lang::Ru),
            "en" => Some(Lang::En),
            "es" => Some(Lang::Es),
            _ => None,
        }
    }

    /// LANGID Windows или установщика NSIS: 1049 — русский, 1034/3082 — испанский.
    /// Языки СНГ — русский интерфейс; остальные — английский.
    pub fn from_langid(id: u32) -> Lang {
        match id & 0x3ff {
            // русский, украинский, белорусский, казахский, узбекский, киргизский, таджикский,
            // туркменский, азербайджанский, армянский, грузинский
            0x19 | 0x22 | 0x23 | 0x3f | 0x43 | 0x40 | 0x28 | 0x42 | 0x2c | 0x2b | 0x37 => Lang::Ru,
            0x0a => Lang::Es,
            _ => Lang::En,
        }
    }

    fn index(self) -> u8 {
        self as u8
    }

    fn from_index(i: u8) -> Lang {
        match i {
            1 => Lang::En,
            2 => Lang::Es,
            _ => Lang::Ru,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    Lang::from_index(LANG.load(Ordering::Relaxed))
}

pub fn set(l: Lang) {
    LANG.store(l.index(), Ordering::Relaxed);
}

type Dict = HashMap<&'static str, &'static str>;

/// Словари живут всю работу программы, поэтому строки из них — `&'static str`.
fn load(json: &'static str) -> Dict {
    let map: HashMap<String, String> = serde_json::from_str(json).unwrap_or_default();
    map.into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| -> (&'static str, &'static str) {
            (Box::leak(k.into_boxed_str()), Box::leak(v.into_boxed_str()))
        })
        .collect()
}

fn dict(l: Lang) -> Option<&'static Dict> {
    static EN: OnceLock<Dict> = OnceLock::new();
    static ES: OnceLock<Dict> = OnceLock::new();
    match l {
        Lang::Ru => None,
        Lang::En => Some(EN.get_or_init(|| load(include_str!("../../src/i18n/en.json")))),
        Lang::Es => Some(ES.get_or_init(|| load(include_str!("../../src/i18n/es.json")))),
    }
}

/// Метка ключа для текстов в `const` и таблицах: `tk("Текст")` там, `tr(значение)` при выводе.
pub const fn tk(ru: &'static str) -> &'static str {
    ru
}

/// Перевод строки из кода. Русский текст — сам ключ.
pub fn tr(ru: &'static str) -> &'static str {
    dict(lang()).and_then(|d| d.get(ru).copied()).unwrap_or(ru)
}

/// Перевод строки не из кода (данные игр, сохранённые тексты).
pub fn tr_dyn(ru: &str) -> String {
    dict(lang())
        .and_then(|d| d.get(ru).copied())
        .unwrap_or(ru)
        .to_string()
}

/// Подстановка `{имя}` в уже переведённый шаблон.
pub fn fill(template: &str, args: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (k, v) in args {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

/// `trf!("При {hz} Гц", hz)` или `trf!("Осталось {n} мин", n = left / 60)`.
#[macro_export]
macro_rules! trf {
    (@v $k:ident = $v:expr) => {
        $v
    };
    (@v $k:ident) => {
        $k
    };
    ($s:literal $(, $k:ident $(= $v:expr)?)* $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::tr($s),
            &[$((stringify!($k), ($crate::trf!(@v $k $(= $v)?)).to_string())),*],
        )
    };
}

// ---------- выбор языка ----------

fn saved_path() -> Option<PathBuf> {
    // Тот же путь, что app_data_dir у Tauri: до запуска Tauri (установщик) его не спросить.
    std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join("app.upfps.desktop").join("lang.json"))
}

fn system_lang() -> Lang {
    let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    Lang::from_langid(id as u32)
}

/// При запуске: сохранённый язык или язык Windows.
pub fn init() {
    let saved = saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("lang")?.as_str().and_then(Lang::parse));
    set(saved.unwrap_or_else(system_lang));
}

pub fn save(l: Lang) {
    if let Some(p) = saved_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, format!("{{\"lang\":\"{}\"}}", l.code()));
    }
    set(l);
}

#[tauri::command]
pub fn get_lang() -> &'static str {
    lang().code()
}

/// Переключение в программе: сохраняем, перестраиваем меню трея, окна перезагружаются сами.
#[tauri::command]
pub fn set_lang(app: tauri::AppHandle, lang: String) -> Result<(), String> {
    use tauri::Emitter;
    let l = Lang::parse(&lang).ok_or("unknown language")?;
    save(l);
    crate::tray::sync_menu(&app);
    // Тексты драйверов и устройств считаются при проверке и хранятся — проверяем заново,
    // чтобы они пришли уже на новом языке. Остальное собирается при каждом запросе.
    let h = app.clone();
    std::thread::spawn(move || {
        crate::drivers::drivers_scan(h);
    });
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = crate::devices::devices_rescan(h).await;
    });
    let _ = app.emit("lang-changed", l.code());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langids() {
        assert_eq!(Lang::from_langid(1049), Lang::Ru);
        assert_eq!(Lang::from_langid(1058), Lang::Ru); // украинский
        assert_eq!(Lang::from_langid(1033), Lang::En);
        assert_eq!(Lang::from_langid(2057), Lang::En); // английский (Британия)
        assert_eq!(Lang::from_langid(1034), Lang::Es);
        assert_eq!(Lang::from_langid(3082), Lang::Es);
        assert_eq!(Lang::from_langid(2058), Lang::Es); // Мексика
        assert_eq!(Lang::from_langid(1031), Lang::En); // немецкий
    }

    #[test]
    fn fill_and_macro() {
        let hz = 144;
        assert_eq!(
            fill("{hz} Hz, {hz}", &[("hz", "144".into())]),
            "144 Hz, 144"
        );
        // Русский — исходный язык: без словаря шаблон остаётся как есть.
        set(Lang::Ru);
        assert_eq!(
            trf!("При {hz} Гц — {n} кадров", hz, n = hz * 2),
            "При 144 Гц — 288 кадров"
        );
    }

    #[test]
    fn dictionaries_parse() {
        // Битый словарь молча дал бы русский интерфейс — проверяем, что оба читаются.
        for json in [
            include_str!("../../src/i18n/en.json"),
            include_str!("../../src/i18n/es.json"),
        ] {
            let map: HashMap<String, String> = serde_json::from_str(json).expect("словарь");
            assert!(map.keys().all(|k| !k.is_empty()));
        }
    }
}
