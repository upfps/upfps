//! Настройки графики других игр: Dota 2, Deadlock, Rust, GTA V Legacy, War Thunder, Minecraft (Java),
//! игры на Unreal Engine (INI).
//! CS2 — отдельно (`cs2.rs`).
//!
//! Что можно менять и какие три уровня ставить — данные `games_data.json` (проверенные значения из гайдов
//! и настроек профи). Здесь — общий движок:
//! найти файл настроек, прочитать, показать, применить уровень, вернуть как было.
//!
//! Правила: пишем только при закрытой игре; меняем только ключи, которые уже есть в файле; значение,
//! которое не подтверждено (`verified: false`), не пишем никогда — такая настройка остаётся как была.
//! Перед первым изменением сохраняем копию файла, по кнопке возвращаем её.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::cs2::{self, Impact};
use crate::fps::{self, Benchmark};
use crate::hardware::{self, GpuTier, Hardware};
use crate::i18n::{tr, tr_dyn};
use crate::processes;

/// Порядок уровней везде одинаковый.
const PRESET_IDS: [&str; 3] = ["max", "balanced", "quality"];

// ---------- данные ----------

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Format {
    /// Valve KeyValues: `"setting.x"  "1"` (Dota 2, Deadlock).
    Kv,
    /// Консольные переменные по строке: `graphics.af "16"` (Rust).
    Cfg,
    /// XML: `<TextureQuality value="2" />` внутри блоков (GTA V).
    Xml,
    /// Текстовый DataBlock Gaijin: `texquality:t="high"` внутри `graphics{ }` (War Thunder).
    Blk,
    /// Minecraft: строки `ключ:значение` (options.txt, optionsof.txt у OptiFine). В новых версиях часть
    /// значений в кавычках: `renderClouds:"fast"`.
    Mc,
    /// INI Unreal Engine: `[Секция]`, под ней `Ключ=Значение`. Ключ в данных — `<секция>|<ключ>`.
    /// Строки массивов (`+Ключ=`, `-Ключ=`) и комментарии не трогаем.
    Ini,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Base {
    /// Папка игры в библиотеке Steam.
    Game,
    /// `Steam\userdata\<аккаунт>\<appId>`.
    Userdata,
    /// «Документы» пользователя.
    Documents,
    /// `%APPDATA%` (Roaming): там `.minecraft`.
    Appdata,
    /// `%LOCALAPPDATA%`: там настройки игр на Unreal Engine.
    Localappdata,
}

#[derive(Deserialize)]
struct FileLoc {
    base: Base,
    path: String,
}

#[derive(Deserialize)]
struct OptDef {
    label: String,
    values: BTreeMap<String, String>,
    verified: bool,
    /// Ставим только при стольких МБ видеопамяти; меньше — берём вариант ниже (текстуры GTA V на RP-серверах).
    #[serde(default, rename = "minVramMb")]
    min_vram_mb: Option<u64>,
}

#[derive(Deserialize)]
struct SettingDef {
    id: String,
    title: String,
    impact: Impact,
    note: String,
    options: Vec<OptDef>,
    /// Не трогать, если в игре моды или шейдеры (быстрый рендер OptiFine с ними конфликтует).
    #[serde(default, rename = "skipWithMods")]
    skip_with_mods: bool,
}

#[derive(Deserialize)]
struct PresetDef {
    name: String,
    about: String,
    /// Настройка → подпись варианта.
    picks: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GameDef {
    key: String,
    name: String,
    /// Steam; 0 — игра не из Steam (Minecraft).
    #[serde(default)]
    app_id: u32,
    /// Имена exe без расширения, в нижнем регистре (как ключи процессов).
    exe: Vec<String>,
    /// Если не пусто — процесс считается игрой, только когда в его командной строке есть одно из этих слов
    /// (в нижнем регистре): javaw.exe — это и Minecraft, и сам TLauncher.
    #[serde(default)]
    cmd: Vec<String>,
    format: Format,
    files: Vec<FileLoc>,
    /// Версия формата файла, с которой сверены ключи (GTA V: `<version value="27"/>`).
    version: Option<String>,
    #[serde(default)]
    always_write: BTreeMap<String, String>,
    notes: Vec<String>,
    settings: Vec<SettingDef>,
    presets: HashMap<String, PresetDef>,
    /// Только советы, файл не читаем и не пишем (Valorant: Vanguard отстранял за правку файлов игры).
    /// Файлы в данных — только чтобы узнать, что игра установлена.
    #[serde(default)]
    advise_only: bool,
}

fn games() -> &'static [GameDef] {
    static GAMES: OnceLock<Vec<GameDef>> = OnceLock::new();
    GAMES.get_or_init(|| {
        serde_json::from_str(include_str!("games_data.json")).expect("games_data.json")
    })
}

fn game(key: &str) -> Option<&'static GameDef> {
    games().iter().find(|g| g.key == key)
}

// ---------- значения ----------

fn as_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" => Some(true),
        "false" | "no" => Some(false),
        _ => None,
    }
}

/// Одно и то же значение, записанное по-разному: `1` и `1.000000`, `True` и `true`, `1` и `true`.
fn same(file: &str, want: &str) -> bool {
    let (a, b) = (file.trim(), want.trim());
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    if let (Ok(x), Ok(y)) = (a.parse::<f64>(), b.parse::<f64>()) {
        return (x - y).abs() < 1e-6;
    }
    let num_bool = |v: &str| match v.parse::<i64>() {
        Ok(n) => Some(n != 0),
        Err(_) => as_bool(v),
    };
    matches!((num_bool(a), num_bool(b)), (Some(x), Some(y)) if x == y)
}

/// Пишем в том же стиле, что уже в файле: в Dota часть галочек хранится как `0/1`, часть — как `true/false`,
/// в Rust — `True/False`, в War Thunder — `yes/no`.
fn keep_style(old: &str, new: &str) -> String {
    let old = old.trim();
    if matches!(old, "0" | "1") {
        return match as_bool(new) {
            Some(b) => (if b { "1" } else { "0" }).to_string(),
            None => new.to_string(),
        };
    }
    if as_bool(old).is_none() {
        return new.to_string();
    }
    let b = match new.parse::<i64>() {
        Ok(n) => n != 0,
        Err(_) => match as_bool(new) {
            Some(b) => b,
            None => return new.to_string(),
        },
    };
    let lower = old.to_ascii_lowercase();
    let word = match (lower.starts_with('y') || lower.starts_with('n'), b) {
        (true, true) => "yes",
        (true, false) => "no",
        (false, true) => "true",
        (false, false) => "false",
    };
    if old.starts_with(|c: char| c.is_uppercase()) {
        let mut c = word.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    } else {
        word.to_string()
    }
}

// ---------- форматы файлов ----------

/// Одна запись в файле: ключ в виде, как в данных (в нижнем регистре), и где в строке лежит значение.
struct Entry {
    key: String,
    line: usize,
    /// Байты значения в строке (без кавычек).
    span: (usize, usize),
    /// Значение в кавычках (у War Thunder — строки `:t`).
    quoted: bool,
}

fn quote_spans(line: &str) -> Vec<usize> {
    line.match_indices('"').map(|(i, _)| i).collect()
}

/// Разбирает файл в список записей. Строки, которые не поняли, просто пропускаем — их не трогаем.
fn entries(format: Format, text: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        let lead = line.len() - line.trim_start().len();
        match format {
            Format::Kv => {
                let q = quote_spans(line);
                if q.len() == 4 {
                    out.push(Entry {
                        key: line[q[0] + 1..q[1]].to_ascii_lowercase(),
                        line: n,
                        span: (q[2] + 1, q[3]),
                        quoted: true,
                    });
                }
            }
            Format::Cfg => {
                if t.is_empty() || t.starts_with("//") {
                    continue;
                }
                let Some(sp) = t.find(char::is_whitespace) else {
                    continue;
                };
                let key = &t[..sp];
                let rest = t[sp..].trim_start();
                let start = lead + (t.len() - rest.len());
                let (span, quoted) = match quote_spans(rest).as_slice() {
                    [a, b, ..] if *a == 0 => ((start + a + 1, start + b), true),
                    _ => ((start, start + rest.trim_end().len()), false),
                };
                out.push(Entry {
                    key: key.to_ascii_lowercase(),
                    line: n,
                    span,
                    quoted,
                });
            }
            Format::Xml => {
                if !t.starts_with('<') || t.starts_with("<?") || t.starts_with("<!") {
                    continue;
                }
                if t.starts_with("</") {
                    stack.pop();
                    continue;
                }
                if let Some(v) = t.find("value=\"") {
                    let name = t[1..]
                        .split(|c: char| c.is_whitespace() || c == '/' || c == '>')
                        .next()
                        .unwrap_or("");
                    let from = v + 7;
                    let Some(len) = t[from..].find('"') else {
                        continue;
                    };
                    let path = stack
                        .iter()
                        .skip(1)
                        .map(String::as_str)
                        .chain([name])
                        .collect::<Vec<_>>()
                        .join("/");
                    out.push(Entry {
                        key: path.to_ascii_lowercase(),
                        line: n,
                        span: (lead + from, lead + from + len),
                        quoted: true,
                    });
                } else if t.ends_with('>') && !t.ends_with("/>") && !t.contains("</") {
                    stack.push(
                        t[1..t.len() - 1]
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_string(),
                    );
                }
            }
            Format::Blk => {
                if t.is_empty() || t.starts_with("//") {
                    continue;
                }
                if t == "}" {
                    stack.pop();
                    continue;
                }
                if let Some(name) = t.strip_suffix('{') {
                    stack.push(name.trim().to_string());
                    continue;
                }
                if t.contains('{') {
                    continue; // пустой блок в одну строку: `name{}`
                }
                let Some(eq) = t.find('=') else { continue };
                let name = t[..eq].trim();
                if !name.contains(':') {
                    continue;
                }
                let raw = &t[eq + 1..];
                let val_start = lead + eq + 1 + (raw.len() - raw.trim_start().len());
                let val = raw.trim();
                let (span, quoted) = match quote_spans(val).as_slice() {
                    [a, b, ..] if *a == 0 => ((val_start + 1, val_start + b), true),
                    _ => ((val_start, val_start + val.len()), false),
                };
                let path = stack
                    .iter()
                    .map(String::as_str)
                    .chain([name])
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(Entry {
                    key: path.to_ascii_lowercase(),
                    line: n,
                    span,
                    quoted,
                });
            }
            Format::Ini => {
                let t = t.trim_start_matches('\u{feff}');
                if t.starts_with('[') && t.ends_with(']') {
                    stack.clear();
                    stack.push(t[1..t.len() - 1].trim().to_string());
                    continue;
                }
                if t.is_empty() || t.starts_with([';', '#', '+', '-', '.', '!']) {
                    continue;
                }
                let Some(eq) = line.find('=') else { continue };
                let key = line[..eq].trim();
                if key.is_empty() {
                    continue;
                }
                let raw = &line[eq + 1..];
                let start = eq + 1 + (raw.len() - raw.trim_start().len());
                let val = raw.trim();
                let (span, quoted) = if val.len() >= 2 && val.starts_with('"') && val.ends_with('"')
                {
                    ((start + 1, start + val.len() - 1), true)
                } else {
                    ((start, start + val.len()), false)
                };
                let section = stack.first().map(String::as_str).unwrap_or("");
                out.push(Entry {
                    key: format!("{section}|{key}").to_ascii_lowercase(),
                    line: n,
                    span,
                    quoted,
                });
            }
            Format::Mc => {
                let Some(c) = line.find(':') else { continue };
                let key = line[..c].trim();
                if key.is_empty() || key.contains(char::is_whitespace) {
                    continue;
                }
                let raw = &line[c + 1..];
                let start = c + 1 + (raw.len() - raw.trim_start().len());
                let val = raw.trim();
                let (span, quoted) = if val.len() >= 2 && val.starts_with('"') && val.ends_with('"')
                {
                    ((start + 1, start + val.len() - 1), true)
                } else {
                    ((start, start + val.len()), false)
                };
                out.push(Entry {
                    key: key.to_ascii_lowercase(),
                    line: n,
                    span,
                    quoted,
                });
            }
        }
    }
    out
}

/// Значения из файла: ключ (в нижнем регистре) → значение без кавычек. При повторах — первое.
fn read_values(format: Format, text: &str) -> HashMap<String, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut map = HashMap::new();
    for e in entries(format, text) {
        let v = lines[e.line][e.span.0..e.span.1].to_string();
        map.entry(e.key).or_insert(v);
    }
    map
}

/// Меняет значения ключей на месте. Ключей, которых в файле нет, не добавляет — кроме ключей верхнего уровня
/// War Thunder из `alwaysWrite` (`graphicsQuality:t`): их ставим первой строкой.
fn write_values(format: Format, text: &str, pairs: &[(&str, &str)]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut found: HashSet<String> = HashSet::new();
    for e in entries(format, text).into_iter().rev() {
        let Some((_, want)) = pairs.iter().find(|(k, _)| k.eq_ignore_ascii_case(&e.key)) else {
            continue;
        };
        found.insert(e.key.clone());
        let line = &mut lines[e.line];
        let old = &line[e.span.0..e.span.1];
        if same(old, want) {
            continue; // то же значение, пусть записанное иначе, — строку не трогаем
        }
        let mut new = keep_style(old, want);
        if format == Format::Cfg && !e.quoted && new.contains(char::is_whitespace) {
            new = format!("\"{new}\"");
        }
        line.replace_range(e.span.0..e.span.1, &new);
    }
    if format == Format::Blk {
        for (k, v) in pairs.iter().rev() {
            if !k.contains('/') && !found.contains(&k.to_ascii_lowercase()) {
                let v = if k.ends_with(":t") {
                    format!("\"{v}\"")
                } else {
                    v.to_string()
                };
                lines.insert(0, format!("{k}={v}"));
            }
        }
    }
    let mut out = lines.join(eol);
    if text.ends_with('\n') {
        out.push_str(eol);
    }
    out
}

// ---------- где лежат файлы ----------

/// Библиотеки Steam: сама папка Steam и все из `libraryfolders.vdf`.
pub(crate) fn steam_libraries() -> Vec<PathBuf> {
    let Some(root) = cs2::steam_root() else {
        return Vec::new();
    };
    let mut libs = vec![root.clone()];
    if let Ok(text) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        for line in text.lines() {
            if let [k, v] = cs2::quoted(line).as_slice()
                && k.eq_ignore_ascii_case("path")
            {
                let p = PathBuf::from(v.replace("\\\\", "\\"));
                if !libs.iter().any(|l| {
                    l.to_string_lossy()
                        .eq_ignore_ascii_case(&p.to_string_lossy())
                }) {
                    libs.push(p);
                }
            }
        }
    }
    libs
}

/// Папка установленной игры: по `appmanifest_<id>.acf` (там `installdir`).
fn game_dir(app_id: u32) -> Option<PathBuf> {
    steam_libraries().into_iter().find_map(|lib| {
        let apps = lib.join("steamapps");
        let acf = std::fs::read_to_string(apps.join(format!("appmanifest_{app_id}.acf"))).ok()?;
        let dir = acf.lines().find_map(|l| match cs2::quoted(l).as_slice() {
            [k, v] if k.eq_ignore_ascii_case("installdir") => Some(v.to_string()),
            _ => None,
        })?;
        let p = apps.join("common").join(dir);
        p.is_dir().then_some(p)
    })
}

/// `userdata\<аккаунт>\<appId>`: того, кто сейчас в Steam, иначе — где файл свежее.
fn userdata_file(app_id: u32, rel: &str) -> Option<PathBuf> {
    let userdata = cs2::steam_root()?.join("userdata");
    let in_user = |dir: &Path| dir.join(app_id.to_string()).join(rel);
    if let Some(id) = cs2::active_user() {
        let p = in_user(&userdata.join(id.to_string()));
        if p.exists() {
            return Some(p);
        }
    }
    std::fs::read_dir(&userdata)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| in_user(&e.path()))
        .filter(|p| p.exists())
        .max_by_key(|p| cs2::modified_ms(p))
}

/// «Документы»: через Windows, а не `%USERPROFILE%\Documents` — их часто переносит OneDrive.
fn documents() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Documents)
}

/// «Изображения» (туда сохраняем карточку замера FPS).
pub(crate) fn pictures() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Pictures)
}

/// «Загрузки» — запасное место для карточки, если в «Изображения» писать нельзя
/// (контролируемый доступ к папкам Защитника охраняет «Изображения», но не «Загрузки»).
pub(crate) fn downloads() -> Option<PathBuf> {
    known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut raw: *mut u16 = std::ptr::null_mut();
    // SAFETY: Windows кладёт в `raw` строку, которую мы читаем до нуля и освобождаем CoTaskMemFree.
    unsafe {
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw);
        let path = if hr >= 0 && !raw.is_null() {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            Some(PathBuf::from(String::from_utf16_lossy(
                std::slice::from_raw_parts(raw, len),
            )))
        } else {
            None
        };
        if !raw.is_null() {
            CoTaskMemFree(raw as *const _);
        }
        path
    }
}

/// Какой уровень UpFPS сейчас стоит в игре, по имени процесса игры — для подписи к замеру FPS.
/// `None` — свои настройки (или игра, настройки которой UpFPS не подбирает).
pub fn preset_now(process_key: &str) -> Option<String> {
    if process_key == cs2::GAME_KEY {
        return cs2::preset_now();
    }
    let g = games()
        .iter()
        .find(|g| g.exe.iter().any(|e| exe_matches(process_key, e)))
        .filter(|g| !g.advise_only)?;
    let texts: Vec<String> = locate(g)
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .collect();
    if texts.is_empty() {
        return None;
    }
    let mut cfg = read_all(g.format, &texts);
    add_facts(g, &mut cfg, vram_mb(&hardware::detect(None)));
    let id = current_preset(g, &cfg)?;
    // По-русски: пишется в замер (fps.json), экран переводит при выводе — язык могут сменить.
    g.presets.get(id).map(|p| p.name.to_string())
}

/// Найденные файлы настроек игры, в порядке из данных.
fn locate(g: &GameDef) -> Vec<PathBuf> {
    let mut dir: Option<Option<PathBuf>> = None;
    g.files
        .iter()
        .filter_map(|f| match f.base {
            Base::Game => dir
                .get_or_insert_with(|| game_dir(g.app_id))
                .as_ref()
                .map(|d| d.join(&f.path)),
            Base::Userdata => userdata_file(g.app_id, &f.path),
            Base::Documents => documents().map(|d| d.join(&f.path)),
            Base::Appdata => std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(&f.path)),
            Base::Localappdata => {
                std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(&f.path))
            }
        })
        .flat_map(|p| expand(&p))
        .filter(|p| p.is_file())
        .collect()
}

/// Часть пути `*` — любая папка (сборки Minecraft: `versions\*\options.txt`). Порядок — по имени.
fn expand(path: &Path) -> Vec<PathBuf> {
    let mut out = vec![PathBuf::new()];
    for part in path.components() {
        if part.as_os_str() == "*" {
            out = out
                .iter()
                .flat_map(|base| {
                    let mut dirs: Vec<PathBuf> = std::fs::read_dir(base)
                        .map(|r| {
                            r.filter_map(Result::ok)
                                .map(|e| e.path())
                                .filter(|p| p.is_dir())
                                .collect()
                        })
                        .unwrap_or_default();
                    dirs.sort();
                    dirs
                })
                .collect();
        } else {
            for p in &mut out {
                p.push(part);
            }
        }
    }
    out
}

// ---------- текущее состояние ----------

/// Значения из всех файлов игры. Ключ есть в нескольких (Deadlock: два video.txt) — берём из первого;
/// у Minecraft ключи в двух файлах разные (options.txt и optionsof.txt OptiFine).
fn read_all(format: Format, texts: &[String]) -> HashMap<String, String> {
    let mut cfg = HashMap::new();
    for t in texts {
        for (k, v) in read_values(format, t) {
            cfg.entry(k).or_insert(v);
        }
    }
    cfg
}

/// Есть ли ключи настройки в файле (все — иначе её не показываем и не меняем).
fn present(s: &SettingDef, cfg: &HashMap<String, String>) -> bool {
    s.options.first().is_some_and(|o| {
        o.values
            .keys()
            .all(|k| cfg.contains_key(&k.to_ascii_lowercase()))
    })
}

fn current_option(s: &SettingDef, cfg: &HashMap<String, String>) -> Option<usize> {
    s.options.iter().position(|o| {
        o.values
            .iter()
            .all(|(k, v)| cfg.get(&k.to_ascii_lowercase()).is_some_and(|f| same(f, v)))
    })
}

/// Что поставит уровень: вариант, если он проверен и ключи есть в файле; иначе настройку не трогаем.
fn preset_option<'a>(
    g: &GameDef,
    preset: &str,
    s: &'a SettingDef,
    cfg: &HashMap<String, String>,
) -> Option<&'a OptDef> {
    let label = g.presets.get(preset)?.picks.get(&s.id)?;
    let i = s.options.iter().position(|o| &o.label == label)?;
    // Не хватает видеопамяти на выбранный вариант — самый высокий из тех, что влезают (варианты идут по возрастанию).
    let vram = cfg.get(VRAM).and_then(|v| v.parse::<u64>().ok());
    let fits = |o: &&OptDef| match (o.min_vram_mb, vram) {
        (Some(need), Some(have)) => have >= need,
        _ => true,
    };
    s.options[..=i]
        .iter()
        .rev()
        .find(fits)
        .filter(|o| o.verified && present(s, cfg))
        .filter(|_| !(s.skip_with_mods && cfg.contains_key(MODS)))
}

/// Служебный ключ: видеопамять, МБ.
const VRAM: &str = "@vram";

/// Служебный ключ в значениях: в игре есть моды или шейдеры (в файлах настроек такого ключа быть не может).
const MODS: &str = "@mods";

/// Что ещё важно знать об игре, кроме файла настроек: у Minecraft — есть ли моды и шейдеры.
fn add_facts(g: &GameDef, cfg: &mut HashMap<String, String>, vram_mb: Option<u64>) {
    if g.key == "minecraft" && crate::minecraft::mods_or_shaders() {
        cfg.insert(MODS.into(), "1".into());
    }
    if let Some(v) = vram_mb.filter(|&v| v > 0) {
        cfg.insert(VRAM.into(), v.to_string());
    }
}

fn vram_mb(hw: &Hardware) -> Option<u64> {
    hw.gpu.as_ref().map(|g| g.vram_bytes >> 20)
}

/// Имя процесса подходит под имя из списка игры: `fivem_*` — любое, что начинается с `fivem_`
/// (у FiveM в имени процесса игры номер сборки: `FiveM_b3095_GTAProcess.exe`).
fn exe_matches(running: &str, pattern: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => running.starts_with(prefix),
        None => running == pattern,
    }
}

/// Версию сверяем в каждом файле: у GTA V их может быть два («Документы» и копия FiveM).
fn files_problem(g: &GameDef, texts: &[String]) -> Option<String> {
    texts
        .iter()
        .find_map(|t| version_problem(g, &read_values(g.format, t)))
}

fn current_preset(g: &GameDef, cfg: &HashMap<String, String>) -> Option<&'static str> {
    PRESET_IDS.into_iter().find(|p| {
        let mut any = false;
        let all = g
            .settings
            .iter()
            .all(|s| match preset_option(g, p, s, cfg) {
                Some(o) => {
                    any = true;
                    current_option(s, cfg).is_some_and(|i| s.options[i].label == o.label)
                }
                None => true,
            });
        any && all
    })
}

fn pairs_for<'a>(
    g: &'a GameDef,
    preset: &str,
    cfg: &HashMap<String, String>,
) -> Vec<(&'a str, &'a str)> {
    g.settings
        .iter()
        .filter_map(|s| preset_option(g, preset, s, cfg))
        .flat_map(|o| o.values.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .chain(g.always_write.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .collect()
}

// ---------- совет ----------

#[derive(Clone, Copy)]
pub(crate) struct Measured {
    pub low1: f64,
    pub gpu_share: Option<f64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Recommendation {
    pub preset: &'static str,
    pub reasons: Vec<String>,
}

fn pct(v: f64) -> u32 {
    (v * 100.0).round() as u32
}

/// На ступень легче: «Качество» → «Середина» → «Максимум FPS».
fn lighter(id: &str) -> &'static str {
    match id {
        "quality" => "balanced",
        _ => "max",
    }
}

/// Совет по железу и, если есть, по замеру FPS с текущими настройками. Общий для всех игр:
/// `low_res_hint` — подсказка про разрешение, когда облегчать уже нечего.
pub(crate) fn recommend(
    game: &str,
    low_res_hint: &str,
    tier: GpuTier,
    gpu: Option<&str>,
    hz: Option<u32>,
    m: Option<Measured>,
    current: Option<&str>,
) -> Recommendation {
    let gpu = gpu.unwrap_or(tr("Видеокарта"));
    let base = if tier == GpuTier::Weak {
        "max"
    } else {
        "balanced"
    };
    let mut reasons = vec![match tier {
        GpuTier::Strong => crate::trf!(
            "{gpu} — мощная видеокарта: «Золотая середина» даст высокий FPS и чистую картинку.",
            gpu
        ),
        GpuTier::Mid => crate::trf!(
            "{gpu} — видеокарта среднего уровня: «Золотая середина» — лучший баланс.",
            gpu
        ),
        GpuTier::Weak => crate::trf!(
            "{gpu} — для {game} слабовата: сначала нужен FPS.",
            gpu,
            game
        ),
        GpuTier::Unknown => {
            crate::trf!(
                "{gpu} — модель не удалось оценить, начинаем с середины.",
                gpu
            )
        }
    }];
    let target = hz.unwrap_or(144) as f64;
    let hz_text = crate::trf!("{hz} Гц", hz = hz.unwrap_or(144));

    let Some(m) = m else {
        reasons.push(crate::trf!(
            "Чтобы подобрать точнее, сделай замер FPS в {game} с текущими настройками: по нему видно, упирается ли игра в видеокарту.",
            game
        ));
        return Recommendation {
            preset: base,
            reasons,
        };
    };
    let low_ok = m.low1 >= target;
    let low = format!("{:.0}", m.low1);
    let preset = match m.gpu_share {
        Some(s) if s >= 0.85 => {
            if low_ok {
                reasons.push(crate::trf!(
                    "По замеру видеокарта загружена на {pct}%, но запас есть: 1% low — {low} FPS при мониторе {hz_text}.",
                    pct = pct(s),
                    low,
                    hz_text
                ));
                base
            } else {
                let from = current.unwrap_or(base);
                reasons.push(crate::trf!(
                    "По замеру видеокарта загружена на {pct}%, а 1% low — {low} FPS, ниже частоты монитора ({hz_text}). Графику нужно облегчить.",
                    pct = pct(s),
                    low,
                    hz_text
                ));
                if from == "max" {
                    reasons.push(crate::trf!(
                        "Это уже минимум: дальше FPS поднимет только меньшее разрешение{low_res_hint}.",
                        low_res_hint
                    ));
                }
                lighter(from)
            }
        }
        Some(s) if s < 0.7 => {
            reasons.push(crate::trf!(
                "По замеру видеокарта загружена только на {pct}%: FPS упирается в процессор, а не в графику. Настройки графики почти не изменят FPS.",
                pct = pct(s)
            ));
            if tier == GpuTier::Strong && m.low1 >= target * 1.5 {
                reasons
                    .push(tr("Если хочется красивее, «Качество» почти не отнимет кадров.").into());
            }
            if base == "max" && low_ok {
                "balanced"
            } else {
                base
            }
        }
        _ => {
            if low_ok {
                reasons.push(crate::trf!(
                    "По замеру 1% low — {low} FPS при мониторе {hz_text}: запас есть.",
                    low,
                    hz_text
                ));
                base
            } else {
                reasons.push(crate::trf!(
                    "По замеру 1% low — {low} FPS, ниже частоты монитора ({hz_text}): графику стоит облегчить.",
                    low,
                    hz_text
                ));
                lighter(current.unwrap_or(base))
            }
        }
    };
    Recommendation { preset, reasons }
}

// ---------- копия ----------

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    /// Какие файлы сохранены, по порядку: копия `i` лежит в `<i>.bak`.
    files: Vec<String>,
    saved_at: u64,
}

fn backup_dir(app: &AppHandle, key: &str) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"))
        .join("games")
        .join(key)
}

fn read_backup(app: &AppHandle, key: &str) -> Option<BackupInfo> {
    let text = std::fs::read_to_string(backup_dir(app, key).join("backup.json")).ok()?;
    serde_json::from_str(&text).ok()
}

// ---------- для интерфейса ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingView {
    id: &'static str,
    title: &'static str,
    impact: Impact,
    note: &'static str,
    /// Что сейчас в файле; `None` — значение не из меню.
    current: Option<&'static str>,
    current_raw: String,
    /// Что поставит каждый уровень (в порядке `presets`); `None` — эту настройку уровень не трогает.
    presets: Vec<Option<&'static str>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetView {
    id: &'static str,
    name: &'static str,
    about: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameView {
    key: &'static str,
    name: &'static str,
    /// Нашли файл настроек.
    found: bool,
    files: Vec<String>,
    running: bool,
    /// Почему менять нельзя, хотя файл есть (другая версия формата).
    problem: Option<String>,
    settings: Vec<SettingView>,
    presets: Vec<PresetView>,
    current_preset: Option<&'static str>,
    recommendation: Option<Recommendation>,
    backup: Option<BackupInfo>,
    bench: Option<Benchmark>,
    bench_fresh: bool,
    notes: Vec<&'static str>,
    /// Только советы: значения выставляет игрок в меню игры.
    advise_only: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GamesStatus {
    hardware: Hardware,
    games: Vec<GameView>,
}

fn version_problem(g: &GameDef, cfg: &HashMap<String, String>) -> Option<String> {
    let want = g.version.as_deref()?;
    match cfg.get("version") {
        Some(v) if v == want => None,
        Some(v) => Some(crate::trf!(
            "Файл настроек другой версии ({v}, а мы сверяли {want}) — менять не будем, чтобы ничего не сломать.",
            v,
            want
        )),
        None => Some(
            tr("В файле настроек нет номера версии — менять не будем, чтобы ничего не сломать.")
                .into(),
        ),
    }
}

/// «Только советы»: что выставить в меню для каждого уровня, без чтения файла.
fn advice_view(g: &'static GameDef, s: &'static SettingDef) -> SettingView {
    SettingView {
        id: &s.id,
        title: tr(&s.title),
        impact: s.impact,
        note: tr(&s.note),
        current: None,
        current_raw: String::new(),
        presets: PRESET_IDS
            .iter()
            .map(|p| g.presets.get(*p)?.picks.get(&s.id).map(|l| tr(l)))
            .collect(),
    }
}

fn view(app: &AppHandle, g: &'static GameDef, hw: &Hardware, running: bool) -> GameView {
    let files = locate(g);
    let texts: Vec<String> = if g.advise_only {
        Vec::new()
    } else {
        files
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .collect()
    };
    let mut cfg = read_all(g.format, &texts);
    add_facts(g, &mut cfg, vram_mb(hw));
    let found = if g.advise_only {
        !files.is_empty()
    } else {
        !texts.is_empty()
    };

    if g.advise_only && found {
        let settings = g.settings.iter().map(|s| advice_view(g, s)).collect();
        return finish(app, g, hw, running, found, files, None, settings, None);
    }

    let settings: Vec<SettingView> = g
        .settings
        .iter()
        .filter(|s| found && present(s, &cfg))
        .map(|s| SettingView {
            id: &s.id,
            title: tr(&s.title),
            impact: s.impact,
            note: tr(&s.note),
            current: current_option(s, &cfg).map(|i| tr(&s.options[i].label)),
            current_raw: s.options[0]
                .values
                .keys()
                .map(|k| {
                    cfg.get(&k.to_ascii_lowercase())
                        .cloned()
                        .unwrap_or_else(|| "—".into())
                })
                .collect::<Vec<_>>()
                .join(" / "),
            presets: PRESET_IDS
                .iter()
                .map(|p| preset_option(g, p, s, &cfg).map(|o| tr(&o.label)))
                .collect(),
        })
        .collect();
    let current = if found { current_preset(g, &cfg) } else { None };
    let problem = if found {
        files_problem(g, &texts)
    } else {
        None
    };
    finish(
        app, g, hw, running, found, files, problem, settings, current,
    )
}

/// Общая часть вида игры: совет, замер, копия.
#[allow(clippy::too_many_arguments)]
fn finish(
    app: &AppHandle,
    g: &'static GameDef,
    hw: &Hardware,
    running: bool,
    found: bool,
    files: Vec<PathBuf>,
    problem: Option<String>,
    settings: Vec<SettingView>,
    current: Option<&'static str>,
) -> GameView {
    let bench = fps::latest(app, &g.key);
    let changed_at = files.first().map(|p| cs2::modified_ms(p)).unwrap_or(0);
    let bench_fresh = bench.as_ref().is_some_and(|b| b.at > changed_at);
    let measured = bench.as_ref().filter(|_| bench_fresh).map(|b| Measured {
        low1: b.low1_fps,
        gpu_share: b.gpu_share,
    });
    let recommendation = (found && problem.is_none()).then(|| {
        let gpu = hw.gpu.as_ref();
        recommend(
            tr(&g.name),
            tr(" в настройках игры"),
            gpu.map(|g| g.tier).unwrap_or(GpuTier::Unknown),
            gpu.map(|g| g.name.as_str()),
            hw.display.as_ref().map(|d| d.hz),
            measured,
            current,
        )
    });

    GameView {
        key: &g.key,
        name: tr(&g.name),
        found,
        files: files
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
        running,
        problem,
        settings,
        presets: PRESET_IDS
            .into_iter()
            .filter_map(|id| {
                g.presets.get(id).map(|p| PresetView {
                    id,
                    name: tr(&p.name),
                    about: tr(&p.about),
                })
            })
            .collect(),
        current_preset: current,
        recommendation,
        backup: read_backup(app, &g.key),
        bench,
        bench_fresh,
        notes: g.notes.iter().map(|n| tr(n)).collect(),
        advise_only: g.advise_only,
    }
}

pub fn status(app: &AppHandle) -> GamesStatus {
    let hw = hardware::detect(None);
    let running = processes::running_keys(app).unwrap_or_default();
    let mut list: Vec<GameView> = games()
        .iter()
        .map(|g| {
            let on = if g.cmd.is_empty() {
                g.exe
                    .iter()
                    .any(|e| running.iter().any(|r| exe_matches(r, e)))
            } else {
                processes::running_with_cmd(app, &g.exe, &g.cmd).unwrap_or(false)
            };
            view(app, g, &hw, on)
        })
        .collect();
    // Установленные — первыми, порядок внутри групп — как в данных.
    list.sort_by_key(|v| !v.found);
    GamesStatus {
        hardware: hw,
        games: list,
    }
}

fn close_first(g: &GameDef) -> String {
    crate::trf!(
        "Сначала закрой {game}: при выходе игра перезапишет файл своими настройками.",
        game = tr_dyn(&g.name)
    )
}

fn advise_only_error(g: &GameDef) -> String {
    crate::trf!(
        "Настройки {game} UpFPS не меняет — выставь их в меню игры.",
        game = tr_dyn(&g.name)
    )
}

fn is_running(app: &AppHandle, g: &GameDef) -> bool {
    if !g.cmd.is_empty() {
        return processes::running_with_cmd(app, &g.exe, &g.cmd).unwrap_or(true);
    }
    processes::running_keys(app)
        .is_ok_and(|r| g.exe.iter().any(|e| r.iter().any(|k| exe_matches(k, e))))
}

#[tauri::command]
pub fn games_status(app: AppHandle) -> GamesStatus {
    status(&app)
}

#[tauri::command]
pub fn game_apply(app: AppHandle, key: String, preset: String) -> Result<GamesStatus, String> {
    let g = game(&key).ok_or(tr("неизвестная игра"))?;
    if g.advise_only {
        return Err(advise_only_error(g));
    }
    if !PRESET_IDS.contains(&preset.as_str()) || !g.presets.contains_key(&preset) {
        return Err(tr("неизвестный уровень настроек").into());
    }
    if is_running(&app, g) {
        return Err(close_first(g));
    }
    let files = locate(g);
    if files.is_empty() {
        return Err(crate::trf!(
            "Не нашёл файл настроек {game}. Запусти игру хотя бы раз, зайди в настройки графики и закрой её — файл появится.",
            game = tr(&g.name)
        ));
    }
    let texts: Vec<String> = files
        .iter()
        .map(|p| {
            std::fs::read_to_string(p)
                .map_err(|e| crate::trf!("не удалось прочитать настройки: {e}", e))
        })
        .collect::<Result<_, _>>()?;
    let mut cfg = read_all(g.format, &texts);
    add_facts(g, &mut cfg, vram_mb(&hardware::detect(None)));
    if let Some(p) = files_problem(g, &texts) {
        return Err(p);
    }

    // Копия исходных файлов — один раз, до первого изменения: её и вернёт «Как было».
    // Файл появился позже (новая сборка Minecraft) — докладываем его копию к прежним.
    if let Some(mut info) = read_backup(&app, &g.key) {
        let dir = backup_dir(&app, &g.key);
        let fail = |e: std::io::Error| crate::trf!("не удалось сохранить копию: {e}", e);
        let mut added = false;
        for (p, t) in files.iter().zip(&texts) {
            let p = p.to_string_lossy().into_owned();
            if !info.files.contains(&p) {
                std::fs::write(dir.join(format!("{}.bak", info.files.len())), t).map_err(fail)?;
                info.files.push(p);
                added = true;
            }
        }
        if added {
            std::fs::write(
                dir.join("backup.json"),
                serde_json::to_string_pretty(&info).unwrap_or_default(),
            )
            .map_err(fail)?;
        }
    }
    if read_backup(&app, &g.key).is_none() {
        let dir = backup_dir(&app, &g.key);
        let fail = |e: std::io::Error| crate::trf!("не удалось сохранить копию: {e}", e);
        std::fs::create_dir_all(&dir).map_err(fail)?;
        for (i, t) in texts.iter().enumerate() {
            std::fs::write(dir.join(format!("{i}.bak")), t).map_err(fail)?;
        }
        let info = BackupInfo {
            files: files
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            saved_at: cs2::now_ms(),
        };
        std::fs::write(
            dir.join("backup.json"),
            serde_json::to_string_pretty(&info).unwrap_or_default(),
        )
        .map_err(fail)?;
    }

    let pairs = pairs_for(g, &preset, &cfg);
    for (path, text) in files.iter().zip(&texts) {
        let out = write_values(g.format, text, &pairs);
        if &out != text {
            cs2::write_file(path, &out)?;
        }
    }
    Ok(status(&app))
}

#[tauri::command]
pub fn game_revert(app: AppHandle, key: String) -> Result<GamesStatus, String> {
    let g = game(&key).ok_or(tr("неизвестная игра"))?;
    let info = read_backup(&app, &g.key).ok_or_else(|| {
        crate::trf!(
            "Возвращать нечего: UpFPS настройки {game} не менял.",
            game = tr(&g.name)
        )
    })?;
    if is_running(&app, g) {
        return Err(close_first(g));
    }
    let dir = backup_dir(&app, &g.key);
    for (i, path) in info.files.iter().enumerate() {
        let text = std::fs::read_to_string(dir.join(format!("{i}.bak")))
            .map_err(|e| crate::trf!("копия настроек не читается: {e}", e))?;
        cs2::write_file(Path::new(path), &text)?;
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(status(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(key: &str) -> &'static GameDef {
        game(key).unwrap_or_else(|| panic!("нет игры {key}"))
    }

    /// После применения уровень узнаётся, чужие строки на месте, повтор ничего не меняет.
    fn check_apply(key: &str, sample: &str, preset: &str) -> String {
        let g = def(key);
        let cfg = read_values(g.format, sample);
        let out = write_values(g.format, sample, &pairs_for(g, preset, &cfg));
        let after = read_values(g.format, &out);
        assert_eq!(current_preset(g, &after), Some(preset), "{key}: {preset}");
        assert_eq!(
            write_values(g.format, &out, &pairs_for(g, preset, &after)),
            out,
            "{key}: повтор"
        );
        assert_eq!(out.lines().count(), sample.lines().count(), "{key}: строки");
        out
    }

    #[test]
    fn data_is_consistent() {
        assert_eq!(games().len(), 8);
        for g in games() {
            assert!(!g.exe.is_empty() && !g.files.is_empty(), "{}", g.key);
            for id in PRESET_IDS {
                let p = g
                    .presets
                    .get(id)
                    .unwrap_or_else(|| panic!("{}: нет уровня {id}", g.key));
                for (sid, label) in &p.picks {
                    let s = g
                        .settings
                        .iter()
                        .find(|s| &s.id == sid)
                        .unwrap_or_else(|| panic!("{}: {sid}", g.key));
                    assert!(
                        s.options.iter().any(|o| &o.label == label),
                        "{}: {sid} = {label}",
                        g.key
                    );
                }
            }
            // Вертикальная синхронизация на любом уровне — выключена.
            for id in PRESET_IDS {
                if let Some(v) = g.presets[id].picks.get("vsync") {
                    assert_eq!(v, "Выкл.", "{}", g.key);
                }
            }
        }
    }

    #[test]
    fn unreal_ini() {
        let text = "[ScalabilityGroups]\r\nsg.ShadowQuality=3\r\nsg.TextureQuality=2\r\n\r\n\
[/Script/Game.UserSettings]\r\nbUseVSync=True\r\n+Paths=a=b\r\n; sg.ShadowQuality=0\r\nName=\"x y\"\r\n\r\n\
[Other]\r\nsg.ShadowQuality=1\r\n";
        let cfg = read_values(Format::Ini, text);
        assert_eq!(cfg["scalabilitygroups|sg.shadowquality"], "3");
        assert_eq!(cfg["other|sg.shadowquality"], "1");
        assert_eq!(cfg["/script/game.usersettings|busevsync"], "True");
        assert_eq!(cfg["/script/game.usersettings|name"], "x y");
        assert!(!cfg.keys().any(|k| k.contains("paths")));
        let out = write_values(
            Format::Ini,
            text,
            &[
                ("ScalabilityGroups|sg.ShadowQuality", "0"),
                ("/Script/Game.UserSettings|bUseVSync", "false"),
                ("ScalabilityGroups|sg.Missing", "1"),
            ],
        );
        assert_eq!(
            out,
            text.replace("sg.ShadowQuality=3", "sg.ShadowQuality=0")
                .replace("bUseVSync=True", "bUseVSync=False")
        );
    }

    const FORTNITE: &str = ";METADATA=(Diff=true, UseCommands=true)\r\n\
[/Script/FortniteGame.FortGameUserSettings]\r\nFortAntiAliasingMethod=Disabled\r\nbMotionBlur=False\r\n\
bShowGrass=True\r\nbUseVSync=True\r\nbUseNanite=False\r\nbRayTracing=False\r\nDesiredGlobalIlluminationQuality=0\r\n\
DesiredReflectionQuality=0\r\nFrameRateLimit=0.000000\r\nResolutionSizeX=1920\r\n\r\n[ScalabilityGroups]\r\n\
sg.ResolutionQuality=100.000000\r\nsg.ViewDistanceQuality=3\r\nsg.AntiAliasingQuality=3\r\nsg.ShadowQuality=3\r\n\
sg.GlobalIlluminationQuality=0\r\nsg.ReflectionQuality=0\r\nsg.PostProcessQuality=3\r\nsg.TextureQuality=3\r\n\
sg.EffectsQuality=3\r\nsg.FoliageQuality=3\r\nsg.ShadingQuality=3\r\n\r\n[PerformanceMode]\r\nMeshQuality=1\r\n\r\n\
[D3DRHIPreference]\r\nPreferredRHI=dx12\r\nPreferredFeatureLevel=sm6\r\n";

    #[test]
    fn fortnite_ini() {
        let key = "fortniteclient-win64-shipping";
        let g = def(key);
        assert!(
            g.exe
                .iter()
                .any(|e| exe_matches("fortniteclient-win64-shipping_eac_eos", e))
        );
        let out = check_apply(key, FORTNITE, "max");
        assert!(out.contains("PreferredRHI=dx12\r\nPreferredFeatureLevel=es31\r\n"));
        assert!(out.contains("sg.ShadowQuality=0\r\n") && out.contains("MeshQuality=0\r\n"));
        assert!(out.contains("bUseVSync=False\r\n"));
        // Разрешение, сглаживание движка и трава не меняются.
        for keep in [
            "sg.ResolutionQuality=100.000000",
            "sg.AntiAliasingQuality=3",
            "bShowGrass=True",
        ] {
            assert!(out.contains(keep), "{keep}");
        }
        let out = check_apply(key, FORTNITE, "quality");
        assert!(
            out.contains("PreferredFeatureLevel=sm6\r\n")
                && out.contains("sg.TextureQuality=3\r\n")
        );
        // Видеопамяти 6 ГБ: «Эпические» текстуры не ставим — «Высокие».
        let mut cfg = read_values(g.format, FORTNITE);
        cfg.insert(VRAM.into(), "6144".into());
        let pairs = pairs_for(g, "quality", &cfg);
        assert!(pairs.contains(&("ScalabilityGroups|sg.TextureQuality", "2")));
    }

    #[test]
    fn valorant_advice_only() {
        let g = def("valorant-win64-shipping");
        assert!(g.advise_only);
        // У каждой настройки каждый уровень что-то советует.
        for s in &g.settings {
            let v = advice_view(g, s);
            assert!(v.presets.iter().all(Option::is_some), "{}", s.id);
        }
    }

    #[test]
    fn values_compare_by_meaning() {
        assert!(same("1.000000", "1"));
        assert!(same("True", "true"));
        assert!(same("1", "true") && same("no", "0"));
        assert!(!same("2", "1") && !same("high", "low"));
        assert_eq!(keep_style("1", "false"), "0");
        assert_eq!(keep_style("true", "0"), "false");
        assert_eq!(keep_style("True", "false"), "False");
        assert_eq!(keep_style("yes", "false"), "no");
        assert_eq!(keep_style("2", "0"), "0");
    }

    const DOTA: &str = "\"config\"\r\n{\r\n\t\"Version\"\t\t\"16\"\r\n\t\"VendorID\"\t\t\"4318\"\r\n\
\t\"setting.cl_globallight_shadow_mode\"\t\t\"3\"\r\n\t\"setting.r_dota_fxaa\"\t\t\"1\"\r\n\
\t\"setting.r_deferred_specular\"\t\t\"true\"\r\n\t\"setting.r_deferred_specular_bloom\"\t\t\"true\"\r\n\
\t\"setting.r_deferred_additive_pass\"\t\t\"true\"\r\n\t\"setting.r_deferred_simple_light\"\t\t\"1\"\r\n\
\t\"setting.r_ssao\"\t\t\"true\"\r\n\t\"setting.r_deferred_height_fog\"\t\t\"true\"\r\n\t\"setting.dota_cheap_water\"\t\t\"false\"\r\n\
\t\"setting.r_dota_normal_maps\"\t\t\"true\"\r\n\t\"setting.r_dota_allow_parallax_mapping\"\t\t\"true\"\r\n\
\t\"setting.r_grass_quality\"\t\t\"2\"\r\n\t\"setting.r_dota_allow_wind_on_trees\"\t\t\"true\"\r\n\t\"setting.dota_ambient_cloth\"\t\t\"true\"\r\n\
\t\"setting.dota_ambient_creatures\"\t\t\"true\"\r\n\t\"setting.dota_portrait_animate\"\t\t\"true\"\r\n\
\t\"setting.r_dashboard_render_quality\"\t\t\"true\"\r\n\t\"setting.r_low_latency\"\t\t\"0\"\r\n\t\"setting.mat_vsync\"\t\t\"0\"\r\n\
\t\"setting.defaultres\"\t\t\"1920\"\r\n}\r\n";

    #[test]
    fn dota_keyvalues() {
        let g = def("dota2");
        let cfg = read_values(g.format, DOTA);
        let label = |id: &str| {
            let s = g.settings.iter().find(|s| s.id == id).unwrap();
            current_option(s, &cfg).map(|i| s.options[i].label.clone())
        };
        assert_eq!(label("shadows").as_deref(), Some("Ультра"));
        assert_eq!(label("fxaa").as_deref(), Some("Вкл.")); // «1» читается как «вкл.»
        assert_eq!(label("water").as_deref(), Some("Вкл.")); // ключ инвертирован
        assert_eq!(current_preset(g, &cfg), None);

        let out = check_apply("dota2", DOTA, "max");
        // Стиль файла сохранён: галочка, записанная как 0/1, так и осталась.
        assert!(out.contains("\"setting.r_dota_fxaa\"\t\t\"0\"\r\n"));
        assert!(out.contains("\"setting.r_ssao\"\t\t\"false\""));
        assert!(out.contains("\"setting.dota_cheap_water\"\t\t\"true\""));
        assert!(out.contains("\"setting.defaultres\"\t\t\"1920\""));
        // «Средне» у теней не проверено — «Золотая середина» тени не трогает.
        let cfg = read_values(g.format, DOTA);
        let shadows = g.settings.iter().find(|s| s.id == "shadows").unwrap();
        assert!(preset_option(g, "balanced", shadows, &cfg).is_none());
        let out = check_apply("dota2", DOTA, "balanced");
        assert!(out.contains("\"setting.cl_globallight_shadow_mode\"\t\t\"3\""));
    }

    const DEADLOCK: &str = "\"video.cfg\"\n{\n\t\"Version\"\t\t\"20\"\n\t\"setting.r_citadel_shadow_quality\"\t\t\"3\"\n\
\t\"setting.r_citadel_ssao_quality\"\t\t\"4\"\n\t\"setting.r_citadel_shader_quality\"\t\t\"2\"\n\t\"setting.r_citadel_fog_quality\"\t\t\"1\"\n\
\t\"setting.r_texture_stream_mip_bias\"\t\t\"0\"\n\t\"setting.r_citadel_antialiasing\"\t\t\"1\"\n\t\"setting.r_post_bloom\"\t\t\"true\"\n\
\t\"setting.r_effects_bloom\"\t\t\"true\"\n\t\"setting.r_depth_of_field\"\t\t\"true\"\n\t\"setting.r_citadel_motion_blur\"\t\t\"1\"\n\
\t\"setting.r_dashboard_render_quality\"\t\t\"1\"\n\t\"setting.r_low_latency\"\t\t\"1\"\n\t\"setting.mat_vsync\"\t\t\"1\"\n}\n";

    #[test]
    fn deadlock_presets() {
        for p in PRESET_IDS {
            let out = check_apply("deadlock", DEADLOCK, p);
            assert!(out.contains("\"setting.mat_vsync\"\t\t\"0\""));
            // Размытие в движении не проверено — остаётся как было.
            assert!(out.contains("\"setting.r_citadel_motion_blur\"\t\t\"1\""));
        }
    }

    const RUST: &str = "graphics.drawdistance \"2500\"\r\ngraphics.lodbias \"1\"\r\nmesh.quality \"200\"\r\ntree.quality \"200\"\r\n\
tree.meshes \"100\"\r\nterrain.quality \"100\"\r\ngrass.quality \"100\"\r\ngrass.displacement \"True\"\r\ndecor.quality \"100\"\r\n\
particle.quality \"100\"\r\nwater.quality \"2\"\r\nwater.reflections \"2\"\r\ngraphics.shadowlights \"3\"\r\ngraphics.contactshadows \"True\"\r\n\
effects.antialiasing \"2\"\r\neffects.ao \"True\"\r\neffects.bloom \"True\"\r\neffects.shafts \"True\"\r\neffects.lensdirt \"True\"\r\n\
effects.motionblur \"True\"\r\neffects.vignet \"True\"\r\ngraphics.dof \"False\"\r\neffects.sharpen \"True\"\r\ngraphics.af \"16\"\r\n\
graphics.parallax \"2\"\r\ngraphics.volumetric_clouds \"4\"\r\neffects.maxgibs \"1000\"\r\neffects.creationeffects \"True\"\r\n\
graphics.reflexmode \"1\"\r\ngraphics.renderscale \"1\"\r\ngraphics.vsync \"1\"\r\nfps.limit \"240\"\r\ngraphics.fov \"90\"\r\n";

    #[test]
    fn rust_console_cfg() {
        let g = def("rustclient");
        let cfg = read_values(g.format, RUST);
        assert_eq!(
            cfg.get("graphics.drawdistance").map(String::as_str),
            Some("2500")
        );
        let out = check_apply("rustclient", RUST, "max");
        assert!(out.contains("graphics.drawdistance \"1500\"\r\n"));
        assert!(out.contains("effects.ao \"False\"\r\n"));
        assert!(out.contains("graphics.vsync \"0\""));
        // Чужое не тронуто: лимит FPS и поле зрения — выбор игрока.
        assert!(out.contains("fps.limit \"240\"") && out.contains("graphics.fov \"90\""));
        // Смещение LOD и сглаживание не проверены — как было.
        assert!(
            out.contains("graphics.lodbias \"1\"") && out.contains("effects.antialiasing \"2\"")
        );
        check_apply("rustclient", RUST, "balanced");
        check_apply("rustclient", RUST, "quality");
    }

    const GTA: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n\r\n<Settings>\r\n  <version value=\"27\" />\r\n  <configSource>SMC_USER</configSource>\r\n\
  <graphics>\r\n    <Tessellation value=\"3\" />\r\n    <LodScale value=\"1.000000\" />\r\n    <PedLodBias value=\"0.200000\" />\r\n\
    <VehicleLodBias value=\"0.000000\" />\r\n    <ShadowQuality value=\"3\" />\r\n    <ReflectionQuality value=\"3\" />\r\n\
    <ReflectionMSAA value=\"0\" />\r\n    <SSAO value=\"2\" />\r\n    <AnisotropicFiltering value=\"16\" />\r\n    <MSAA value=\"0\" />\r\n\
    <MSAAFragments value=\"0\" />\r\n    <MSAAQuality value=\"0\" />\r\n    <TextureQuality value=\"2\" />\r\n    <ParticleQuality value=\"2\" />\r\n\
    <WaterQuality value=\"2\" />\r\n    <GrassQuality value=\"3\" />\r\n    <ShaderQuality value=\"2\" />\r\n    <Shadow_SoftShadows value=\"4\" />\r\n\
    <UltraShadows_Enabled value=\"false\" />\r\n    <Shadow_ParticleShadows value=\"true\" />\r\n    <Shadow_Distance value=\"1.000000\" />\r\n\
    <Shadow_LongShadows value=\"false\" />\r\n    <Shadow_SplitZStart value=\"0.930000\" />\r\n    <Reflection_MipBlur value=\"true\" />\r\n\
    <FXAA_Enabled value=\"true\" />\r\n    <TXAA_Enabled value=\"false\" />\r\n    <Lighting_FogVolumes value=\"true\" />\r\n\
    <Shader_SSA value=\"true\" />\r\n    <DX_Version value=\"2\" />\r\n    <CityDensity value=\"1.000000\" />\r\n\
    <PedVarietyMultiplier value=\"1.000000\" />\r\n    <VehicleVarietyMultiplier value=\"1.000000\" />\r\n    <PostFX value=\"3\" />\r\n\
    <DoF value=\"false\" />\r\n    <HdStreamingInFlight value=\"false\" />\r\n    <MaxLodScale value=\"0.000000\" />\r\n\
    <MotionBlurStrength value=\"0.000000\" />\r\n  </graphics>\r\n  <system>\r\n    <numBytesPerReplayBlock value=\"9000000\" />\r\n\
  </system>\r\n  <video>\r\n    <AdapterIndex value=\"0\" />\r\n    <ScreenWidth value=\"1920\" />\r\n    <Windowed value=\"0\" />\r\n\
    <VSync value=\"1\" />\r\n  </video>\r\n  <VideoCardDescription>NVIDIA GeForce RTX 3060</VideoCardDescription>\r\n</Settings>\r\n";

    #[test]
    fn gta_xml() {
        let g = def("gta5");
        let cfg = read_values(g.format, GTA);
        assert_eq!(cfg.get("version").map(String::as_str), Some("27"));
        assert_eq!(
            cfg.get("graphics/lodscale").map(String::as_str),
            Some("1.000000")
        );
        assert_eq!(cfg.get("video/vsync").map(String::as_str), Some("1"));
        assert!(version_problem(g, &cfg).is_none());
        let out = check_apply("gta5", GTA, "max");
        assert!(out.contains("<LodScale value=\"0.500000\" />\r\n"));
        assert!(out.contains("<PostFX value=\"0\" />"));
        assert!(out.contains("<VSync value=\"0\" />"));
        // Трава не проверена — не трогаем; блок «система» и описание видеокарты — тоже.
        assert!(out.contains("<GrassQuality value=\"3\" />"));
        assert!(
            out.contains("<VideoCardDescription>NVIDIA GeForce RTX 3060</VideoCardDescription>")
        );
        check_apply("gta5", GTA, "balanced");
        check_apply("gta5", GTA, "quality");
        // Другая версия файла — отказ.
        let other = GTA.replace("<version value=\"27\" />", "<version value=\"28\" />");
        assert!(version_problem(g, &read_values(g.format, &other)).is_some());
    }

    const WT: &str = "graphicsQuality:t=\"high\"\nclouds2:b=no\nvideo{\n  driver:t=\"dx11\"\n  vsync:b=yes\n  antialiasing_mode:t=\"taa\"\n\
  latency:i=0\n}\ngraphics{\n  texquality:t=\"high\"\n  shadowQuality:t=\"high\"\n  waterQuality:t=\"high\"\n  waterEffectsQuality:t=\"high\"\n\
  fxQuality:t=\"high\"\n  fxDistortionStrength:r=1.0\n  landquality:i=3\n  displacementQuality:i=2\n  lastClipSize:i=8192\n\
  rendinstDistMul:r=1.3\n  rendinstExDistMul:r=1.3\n  grassRadiusMul:r=1.0\n  grassQuality:t=\"high\"\n  volfogQuality:t=\"medium\"\n\
  physicsQuality:i=4\n  cloudsQuality:i=1\n  skyQuality:i=1\n  panoramaResolution:i=2560\n  giQuality:t=\"medium\"\n\
  contactShadowsQuality:i=1\n  anisotropy:i=16\n  bloomQuality:i=3\n  lenseFlares:b=yes\n  localTone:b=yes\n  motionBlurStrength:i=0\n\
  mirrorQuality:i=10\n  tireTracksQuality:i=2\n  advancedShore:b=yes\n  riGpuObjects:b=yes\n  backgroundScale:r=1\n  ssaa:r=1.0\n\
  enableBVH:b=no\n  bvhMode:t=\"off\"\n  compatibilityMode:b=no\n}\nrender{\n  ssaoQuality:i=2\n  ssrQuality:i=1\n  selfReflection:b=yes\n}\n\
sound{\n  fmod_sound_enable:b=yes\n}\n";

    #[test]
    fn war_thunder_blk() {
        let g = def("aces");
        let cfg = read_values(g.format, WT);
        assert_eq!(
            cfg.get("graphics/texquality:t").map(String::as_str),
            Some("high")
        );
        assert_eq!(
            cfg.get("graphicsquality:t").map(String::as_str),
            Some("high")
        );
        let out = check_apply("aces", WT, "max");
        // Режим «свои настройки», иначе игра при запуске перепишет всё по пресету.
        assert!(out.starts_with("graphicsQuality:t=\"custom\"\n"));
        assert!(out.contains("  texquality:t=\"medium\"\n"));
        assert!(out.contains("\nrendinstDistMul:r=0.5\n")); // в образце без отступа: перенос строки с `\` съедает пробелы
        assert!(out.contains("  vsync:b=no\n"));
        assert!(out.contains("  driver:t=\"dx11\"\n") && out.contains("fmod_sound_enable:b=yes"));
        check_apply("aces", WT, "balanced");
        check_apply("aces", WT, "quality");
        // Ключа режима нет — добавляется первой строкой.
        let bare = WT.replacen("graphicsQuality:t=\"high\"\n", "", 1);
        let cfg = read_values(g.format, &bare);
        let out = write_values(g.format, &bare, &pairs_for(g, "max", &cfg));
        assert!(out.starts_with("graphicsQuality:t=\"custom\"\n"));
    }

    #[test]
    fn missing_keys_are_not_added() {
        let g = def("rustclient");
        let short = "graphics.af \"16\"\n";
        let cfg = read_values(g.format, short);
        let out = write_values(g.format, short, &pairs_for(g, "max", &cfg));
        assert_eq!(out, "graphics.af \"2\"\n");
    }

    #[test]
    fn minecraft_lines() {
        // 1.16.5: мягкое освещение числом, облака без кавычек.
        let old = "version:2586\r\nao:2\r\nrenderClouds:true\r\nchatDelay: 0.0\r\nkey_key.attack:key.mouse.left\r\n";
        let cfg = read_values(Format::Mc, old);
        assert_eq!(cfg["ao"], "2");
        assert_eq!(cfg["renderclouds"], "true");
        assert_eq!(cfg["chatdelay"], "0.0");
        assert_eq!(cfg["key_key.attack"], "key.mouse.left");
        let out = write_values(Format::Mc, old, &[("ao", "0"), ("renderClouds", "fast")]);
        assert_eq!(
            out,
            "version:2586\r\nao:0\r\nrenderClouds:fast\r\nchatDelay: 0.0\r\nkey_key.attack:key.mouse.left\r\n"
        );
        // 1.19+: галочка true/false, облака в кавычках.
        let new = "ao:true\nrenderClouds:\"true\"\nparticles:0\n";
        assert!(same("true", "2") && same("false", "0") && !same("true", "0"));
        let out = write_values(
            Format::Mc,
            new,
            &[("ao", "0"), ("renderClouds", "false"), ("particles", "2")],
        );
        assert_eq!(out, "ao:false\nrenderClouds:\"false\"\nparticles:2\n");
        let back = write_values(Format::Mc, &out, &[("ao", "2")]);
        assert_eq!(back, "ao:true\nrenderClouds:\"false\"\nparticles:2\n");
    }

    #[test]
    fn wildcard_paths() {
        let base = std::env::temp_dir().join(format!("upfps-expand-{}", std::process::id()));
        for d in ["b", "a", "c"] {
            std::fs::create_dir_all(base.join("versions").join(d)).unwrap();
        }
        std::fs::write(base.join("versions").join("a").join("options.txt"), "x").unwrap();
        std::fs::write(base.join("versions").join("c").join("options.txt"), "x").unwrap();
        let found: Vec<PathBuf> = expand(&base.join("versions").join("*").join("options.txt"))
            .into_iter()
            .filter(|p| p.is_file())
            .collect();
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("a/options.txt") || found[0].ends_with(r"a\options.txt"));
        assert_eq!(
            expand(Path::new(r"C:\x\options.txt")),
            vec![PathBuf::from(r"C:\x\options.txt")]
        );
    }

    #[test]
    fn gta_rp_rules() {
        assert!(exe_matches("fivem_b3095_gtaprocess", "fivem_*") && exe_matches("gta5", "gta5"));
        assert!(!exe_matches("fivem", "fivem_*") && !exe_matches("gta5_enhanced", "gta5"));
        let g = def("gta5");
        let tex = g
            .settings
            .iter()
            .find(|s| s.id == "textures")
            .expect("textures");
        let mut cfg: HashMap<String, String> = tex.options[0]
            .values
            .keys()
            .map(|k| (k.to_ascii_lowercase(), "0".to_string()))
            .collect();
        let pick = |cfg: &HashMap<String, String>| {
            preset_option(g, "quality", tex, cfg).map(|o| o.label.clone())
        };
        assert_eq!(
            pick(&cfg).as_deref(),
            Some("Очень высокое"),
            "видеопамять неизвестна — как в данных"
        );
        cfg.insert(VRAM.into(), "6144".into());
        assert_eq!(
            pick(&cfg).as_deref(),
            Some("Высокое"),
            "6 ГБ — на ступень ниже"
        );
        cfg.insert(VRAM.into(), "3072".into());
        assert_eq!(pick(&cfg).as_deref(), Some("Обычное"));
        cfg.insert(VRAM.into(), "12282".into());
        assert_eq!(pick(&cfg).as_deref(), Some("Очень высокое"));
        // Версию сверяем в каждом файле.
        let other = GTA.replace("<version value=\"27\"", "<version value=\"28\"");
        assert!(files_problem(g, &[GTA.to_string()]).is_none());
        assert!(files_problem(g, &[GTA.to_string(), other]).is_some());
    }

    #[test]
    fn minecraft_presets() {
        // 1.16.5 из TLauncher с OptiFine (ключи двух файлов — в одном образце, они не пересекаются).
        let old = "version:2586\r\nenableVsync:true\r\nentityShadows:true\r\nrenderDistance:12\r\nentityDistanceScaling:1.0\r\n\
                   particles:0\r\nmaxFps:120\r\ngraphicsMode:1\r\nao:2\r\nbiomeBlendRadius:2\r\nrenderClouds:true\r\n\
                   mipmapLevels:4\r\nofFastRender:false\r\nofTrees:0\r\nofVignette:0\r\nofAaLevel:0\r\nofDynamicLights:3\r\n";
        for p in PRESET_IDS {
            check_apply("minecraft", old, p);
        }
        let out = check_apply("minecraft", old, "max");
        assert!(
            out.contains("ao:0\r\n")
                && out.contains("renderClouds:false\r\n")
                && out.contains("maxFps:260\r\n")
        );
        assert!(out.starts_with("version:2586\r\n") && out.contains("ofFastRender:true\r\n"));
        let g = def("minecraft");
        let mut cfg = read_values(g.format, old);
        cfg.insert(MODS.into(), "1".into());
        let out = write_values(g.format, old, &pairs_for(g, "max", &cfg));
        assert!(
            out.contains("ofFastRender:false\r\n") && out.contains("ao:0\r\n"),
            "с модами быстрый рендер не включаем"
        );
        // 1.21.11: галочки true/false, строки в кавычках, набор графики.
        let new = "version:4671\ngraphicsPreset:\"fancy\"\nrenderDistance:16\nsimulationDistance:12\nao:true\n\
                   renderClouds:\"true\"\ncutoutLeaves:true\nprioritizeChunkUpdates:1\nenableVsync:true\nmaxFps:120\n";
        let out = check_apply("minecraft", new, "max");
        assert_eq!(
            out,
            "version:4671\ngraphicsPreset:\"custom\"\nrenderDistance:8\nsimulationDistance:6\nao:false\n\
             renderClouds:\"false\"\ncutoutLeaves:false\nprioritizeChunkUpdates:0\nenableVsync:false\nmaxFps:260\n"
        );
    }

    /// Что поменяет каждый уровень в настоящих файлах Minecraft на этом ПК (ничего не пишет).
    #[test]
    #[ignore = "читает файлы Minecraft на этом ПК (ничего не пишет)"]
    fn live_minecraft_dry_run() {
        let g = def("minecraft");
        let texts: Vec<String> = locate(g)
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .collect();
        let mut cfg = read_all(g.format, &texts);
        add_facts(g, &mut cfg, None);
        println!("моды или шейдеры: {}", cfg.contains_key(MODS));
        println!("сейчас: {:?}", current_preset(g, &cfg));
        for p in PRESET_IDS {
            let pairs = pairs_for(g, p, &cfg);
            for t in &texts {
                let out = write_values(g.format, t, &pairs);
                assert_eq!(out.lines().count(), t.lines().count());
                let changed: Vec<String> = t
                    .lines()
                    .zip(out.lines())
                    .filter(|(a, b)| a != b)
                    .map(|(a, b)| format!("{a} → {b}"))
                    .collect();
                println!("{p}: {}", changed.join(", "));
            }
        }
    }

    #[test]
    #[ignore = "ищет игры на этом ПК (ничего не пишет)"]
    fn live_locate() {
        println!("библиотеки: {:?}", steam_libraries());
        println!("документы: {:?}", documents());
        for g in games() {
            println!("{}: {:?}", g.name, locate(g));
        }
    }
}
