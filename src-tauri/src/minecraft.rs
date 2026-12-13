//! Minecraft (Java): то, чего нет в общих настройках игр (`games.rs` меняет options.txt и optionsof.txt).
//!
//! - Память для игры (`-Xmx`): TLauncher хранит её в `%APPDATA%\.tlauncher\tlauncher-2.0.properties`,
//!   ключ `minecraft.memory.ram3`, в мегабайтах (в журнале TLauncher видно `-Xmx<число>M`).
//! - Ноутбуки с двумя видеокартами: Minecraft (javaw.exe) часто запускается на встроенной. Windows умеет
//!   закрепить за программой мощную видеокарту (Параметры → Дисплей → Графика) — мы пишем тот же ключ
//!   `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`, значение `GpuPreference=2;`.
//!
//! Как везде: меняем только по кнопке, исходное сохраняем в `minecraft.json` и возвращаем по кнопке.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

use crate::i18n::{tk, tr};
use crate::{cs2, processes};

const TL_KEY: &str = "minecraft.memory.ram3";
const GPU_PREFS: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

fn appdata() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

fn mc_dir() -> Option<PathBuf> {
    appdata()
        .map(|d| d.join(".minecraft"))
        .filter(|d| d.is_dir())
}

fn tl_props() -> Option<PathBuf> {
    appdata()
        .map(|d| d.join(".tlauncher").join("tlauncher-2.0.properties"))
        .filter(|p| p.is_file())
}

// ---------- память ----------

/// Значение ключа в файле настроек Java (`ключ=значение`).
fn prop(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

/// Меняет значение ключа на месте; если ключа нет — дописывает в конец.
fn set_prop(text: &str, key: &str, value: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, _)) if k.trim() == key && !found => {
                found = true;
                format!("{key}={value}")
            }
            _ => l.to_string(),
        })
        .collect();
    if !found {
        lines.push(format!("{key}={value}"));
    }
    let mut out = lines.join(eol);
    out.push_str(eol);
    out
}

/// Удаляет ключ (так было до нас: TLauncher сам выберет память).
fn remove_prop(text: &str, key: &str) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out: String = text
        .lines()
        .filter(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != key))
        .collect::<Vec<_>>()
        .join(eol);
    out.push_str(eol);
    out
}

/// Сколько модов лежит в `.minecraft\mods` (у TLauncher папка общая для всех версий).
/// Сам OptiFine не считаем: TLauncher кладёт его jar туда же при запуске версии «OptiFine».
fn mods_count(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("mods"))
        .map(|r| {
            r.filter_map(Result::ok)
                .filter(|e| {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                    // TLauncher на время игры кладёт сюда OptiFine и свой мод скинов — это не сборка модов.
                    p.extension().is_some_and(|x| x.eq_ignore_ascii_case("jar"))
                        && !name.contains("optifine")
                        && !name.starts_with("tl_skin_cape")
                })
                .count()
        })
        .unwrap_or(0)
}

/// Включённые шейдеры: имя пака OptiFine (`optionsshaders.txt`, `shaderPack=`) или Iris
/// (`config\iris.properties`; имя может быть пустым). `None` — шейдеры выключены.
fn shader_pack(dir: &Path) -> Option<String> {
    let read = |p: &str, key: &str| -> Option<String> {
        std::fs::read_to_string(dir.join(p))
            .ok()?
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once('=')?;
                (k.trim() == key).then(|| v.trim().to_string())
            })
    };
    read("optionsshaders.txt", "shaderPack")
        .filter(|v| !v.is_empty() && v != "OFF" && v != "(internal)")
        .or_else(|| {
            read("config\\iris.properties", "enableShaders")
                .filter(|v| v == "true")
                .map(|_| read("config\\iris.properties", "shaderPack").unwrap_or_default())
        })
}

fn shaders_on(dir: &Path) -> bool {
    shader_pack(dir).is_some()
}

/// Папки, из которых играют: `.minecraft` и папки сборок TLauncher (`versions\<сборка>\`, где есть свои
/// `options.txt` или `mods`).
fn game_dirs(mc: &Path) -> Vec<PathBuf> {
    let mut out = vec![mc.to_path_buf()];
    if let Ok(r) = std::fs::read_dir(mc.join("versions")) {
        out.extend(
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.join("options.txt").is_file() || p.join("mods").is_dir()),
        );
    }
    out
}

/// Есть моды (кроме самого OptiFine) или шейдеры — в общей папке или в сборке: тогда пресеты не включают
/// быстрый рендер OptiFine.
pub fn mods_or_shaders() -> bool {
    mc_dir().is_some_and(|d| {
        game_dirs(&d)
            .iter()
            .any(|g| mods_count(g) > 0 || shaders_on(g))
    })
}

// ---------- за что банят на серверах ----------

/// За это банят на публичных серверах (FunTime, HolyWorld, ReallyWorld, MineBlaze, SkyBars, Cristalix,
/// VimeWorld — research/minecraft-mods.md, 4.3): слово в имени файла (буквы и цифры, без `-`, `_`,
/// пробелов и точек) и как это назвать.
const BANNED: &[(&str, &str)] = &[
    ("xray", "X-ray"),
    ("freecam", "FreeCam"),
    ("baritone", "Baritone"),
    ("chestesp", "ESP"),
    ("entityesp", "ESP"),
    ("playeresp", "ESP"),
    ("wurst", tk("чит-клиент Wurst")),
    ("meteorclient", tk("чит-клиент Meteor")),
    ("liquidbounce", tk("чит-клиент LiquidBounce")),
    ("aristois", tk("чит-клиент Aristois")),
];

fn banned_what(name: &str) -> Option<&'static str> {
    let n: String = name
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    BANNED
        .iter()
        .find(|(w, _)| n.contains(w))
        .map(|(_, what)| *what)
}

/// Найденное, за что банят.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Banned {
    /// «X-ray», «FreeCam», «чит-клиент Wurst»…
    what: &'static str,
    /// `pack` — включённый ресурспак, `mod` — файл в `mods`, `shader` — включённые шейдеры.
    kind: &'static str,
    /// Имя пака или файла.
    name: String,
    /// Сборка TLauncher (папка в `versions`), если это её файлы.
    build: Option<String>,
    /// Файл или папка — для кнопки «Показать в папке».
    path: String,
}

/// Строки в кавычках: `resourcePacks:["vanilla","file/Xray.zip"]`.
fn quoted(list: &str) -> Vec<String> {
    list.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect()
}

/// Сборка TLauncher: папка игры — `.minecraft\versions\<сборка>`.
fn build_of(dir: &Path) -> Option<String> {
    let parent = dir.parent()?;
    parent
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("versions"))
        .then(|| dir.file_name().map(|n| n.to_string_lossy().into_owned()))
        .flatten()
}

/// Что включено в папке игры: ресурспаки из `options.txt`, файлы в `mods`, шейдеры.
fn banned_in(dir: &Path) -> Vec<Banned> {
    let build = build_of(dir);
    let mut out = Vec::new();
    let mut add = |kind: &'static str, name: String, path: PathBuf| {
        if let Some(what) = banned_what(&name) {
            out.push(Banned {
                what: tr(what),
                kind,
                name,
                build: build.clone(),
                path: path.to_string_lossy().into_owned(),
            });
        }
    };
    if let Ok(text) = std::fs::read_to_string(dir.join("options.txt"))
        && let Some(list) = text.lines().find_map(|l| l.strip_prefix("resourcePacks:"))
    {
        for p in quoted(list) {
            let name = p.strip_prefix("file/").unwrap_or(&p).to_string();
            let file = dir.join("resourcepacks").join(&name);
            let path = if file.exists() {
                file
            } else {
                dir.join("resourcepacks")
            };
            add("pack", name, path);
        }
    }
    if let Ok(r) = std::fs::read_dir(dir.join("mods")) {
        for e in r.filter_map(Result::ok) {
            let p = e.path();
            if p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("jar") || x.eq_ignore_ascii_case("zip"))
            {
                add("mod", e.file_name().to_string_lossy().into_owned(), p);
            }
        }
    }
    if let Some(pack) = shader_pack(dir).filter(|p| !p.is_empty()) {
        let file = dir.join("shaderpacks").join(&pack);
        let path = if file.exists() {
            file
        } else {
            dir.join("shaderpacks")
        };
        add("shader", pack, path);
    }
    out
}

/// Всё найденное — в общей папке игры и в сборках.
fn banned_all() -> Vec<Banned> {
    mc_dir()
        .map(|d| game_dirs(&d).iter().flat_map(|g| banned_in(g)).collect())
        .unwrap_or_default()
}

/// Коротко для уведомления: «X-ray пак «Xray_Ultimate», мод FreeCam и ещё 2».
fn banned_short(found: &[Banned]) -> String {
    let one = |b: &Banned| match b.kind {
        "pack" => crate::trf!(
            "{what} пак «{name}»",
            what = b.what,
            name = b.name.trim_end_matches(".zip")
        ),
        "shader" => crate::trf!(
            "{what} шейдеры «{name}»",
            what = b.what,
            name = b.name.trim_end_matches(".zip")
        ),
        _ => crate::trf!("мод {what} ({name})", what = b.what, name = b.name),
    };
    let mut s = found.iter().take(2).map(one).collect::<Vec<_>>().join(", ");
    if found.len() > 2 {
        s.push_str(&crate::trf!(" и ещё {n}", n = found.len() - 2));
    }
    s
}

// ---------- предупреждение при запуске игры и входе на сервер ----------

/// Папка игры из командной строки Minecraft (`--gameDir`). `None` — это не Minecraft (например, TLauncher).
fn game_dir_from_cmd(args: &[String]) -> Option<PathBuf> {
    let low: Vec<String> = args.iter().map(|a| a.to_lowercase()).collect();
    let is_game = low.iter().any(|a| {
        a == "--assetsdir"
            || a.starts_with("net.minecraft.client")
            || a.starts_with("-dminecraft.launcher.brand")
    });
    if !is_game {
        return None;
    }
    low.iter()
        .position(|a| a == "--gamedir")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .or_else(mc_dir)
}

/// Сервер в интернете, а не своя сеть (игра по локальной сети, свой сервер на этом ПК).
fn is_public(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_lowercase();
    if h.is_empty() || h == "localhost" || h.ends_with(".local") {
        return false;
    }
    match h.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => !(ip.is_private() || ip.is_loopback() || ip.is_link_local()),
        Err(_) => true,
    }
}

/// Адреса из строк журнала `[22:21:28] [main/INFO]: Connecting to connect.funtime.su., 25565`.
fn connections(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            l.split_once("Connecting to ")?
                .1
                .split_once(',')
                .map(|(h, _)| h)
        })
        .map(|h| h.trim().trim_end_matches('.').to_string())
        .collect()
}

/// Запущенная игра: папка и сколько журнала (`logs\latest.log`) уже прочитано. Журнал узнаём по первой
/// строке: при новом запуске игра начинает новый файл с тем же именем.
struct Running {
    dir: PathBuf,
    head: String,
    pos: u64,
    warned: Vec<String>,
}

impl Running {
    fn new(dir: PathBuf) -> Self {
        let mut r = Running {
            dir,
            head: String::new(),
            pos: 0,
            warned: Vec::new(),
        };
        // Что было в журнале до нас — не наше дело: читаем только новое.
        let _ = r.read_new();
        r
    }

    /// Новые строки журнала (только целые).
    fn read_new(&mut self) -> Option<String> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(self.dir.join("logs").join("latest.log")).ok()?;
        let len = f.metadata().ok()?.len();
        let mut first = [0u8; 120];
        let n = f.read(&mut first).ok()?;
        // Первая строка (с временем запуска) у файла не меняется, пока игра не начнёт новый.
        let n = first[..n]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(n, |i| i + 1);
        let head = String::from_utf8_lossy(&first[..n]).into_owned();
        if head != self.head || len < self.pos {
            self.head = head;
            self.pos = 0;
        }
        // Не больше мегабайта за раз: журнал сборки модов бывает большим.
        let from = self.pos.max(len.saturating_sub(1 << 20));
        if from >= len {
            return None;
        }
        f.seek(SeekFrom::Start(from)).ok()?;
        let mut buf = Vec::new();
        f.take(len - from).read_to_end(&mut buf).ok()?;
        let end = buf.iter().rposition(|&b| b == b'\n')? + 1;
        self.pos = from + end as u64;
        Some(String::from_utf8_lossy(&buf[..end]).into_owned())
    }
}

/// Слежка за Minecraft (зовёт `gamemode::start_monitor` раз в 3 с).
#[derive(Default)]
pub struct Watch {
    games: std::collections::HashMap<u32, Option<Running>>,
}

const HOW_TO: &str = tk("Как убрать — в UpFPS: «Настройки игр» → Minecraft.");

/// Предупреждает при запуске Minecraft и при входе на сервер, если включено то, за что банят.
pub fn watch(app: &AppHandle, sys: &mut sysinfo::System, w: &mut Watch) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let javas: Vec<sysinfo::Pid> = sys
        .processes()
        .iter()
        .filter(|(_, p)| matches!(processes::process_key(p).as_str(), "javaw" | "java"))
        .map(|(pid, _)| *pid)
        .collect();
    w.games
        .retain(|pid, _| javas.iter().any(|p| p.as_u32() == *pid));
    let new: Vec<sysinfo::Pid> = javas
        .into_iter()
        .filter(|p| !w.games.contains_key(&p.as_u32()))
        .collect();
    if !new.is_empty() {
        let kind = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always);
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&new), false, kind);
        for pid in new {
            let args: Vec<String> = sys
                .process(pid)
                .map(|p| {
                    p.cmd()
                        .iter()
                        .map(|s| s.to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            let game = game_dir_from_cmd(&args).map(|dir| {
                let found = banned_in(&dir);
                if !found.is_empty() {
                    crate::toast::show(
                        app,
                        tr("Minecraft: за это банят на серверах"),
                        &crate::trf!(
                            "Включено: {found}. На FunTime, HolyWorld, ReallyWorld, SkyBars и других серверах за это бан. Убери до входа на сервер. {how}",
                            found = banned_short(&found),
                            how = tr(HOW_TO)
                        ),
                    );
                }
                Running::new(dir)
            });
            w.games.insert(pid.as_u32(), game);
        }
    }
    for r in w.games.values_mut().flatten() {
        let Some(text) = r.read_new() else { continue };
        for host in connections(&text) {
            if !is_public(&host) || r.warned.contains(&host) {
                continue;
            }
            // Пак могли выключить уже в игре — смотрим заново.
            let found = banned_in(&r.dir);
            if found.is_empty() {
                continue;
            }
            crate::toast::show(
                app,
                &crate::trf!("Вход на {host}: за это банят", host),
                &crate::trf!(
                    "Включено: {found}. Выйди с сервера и убери, пока не проверили. {how}",
                    found = banned_short(&found),
                    how = tr(HOW_TO)
                ),
            );
            r.warned.push(host);
        }
    }
}

/// Сколько памяти дать игре, МБ. Без модов (в том числе с OptiFine) — 4 ГБ, со сборкой модов — 6,
/// с большой (больше 100 модов) — 8. Но не больше половины памяти компьютера и не меньше 2 ГБ,
/// которые ставит сам Mojang.
fn recommend_mb(total_mb: u64, mods: usize) -> u64 {
    // Mojang: не больше половины ОЗУ; Prism и бенчмарки флагов: 4 ГБ хватает почти всегда,
    // большой сборке (100+ модов) — 6 ГБ (research/minecraft.md, 5.4).
    let want: u64 = if mods >= 100 { 6144 } else { 4096 };
    let half = (total_mb / 2 + 256) / 512 * 512;
    want.min(half.max(2048))
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum MemVerdict {
    Ok,
    /// Меньше, чем нужно: возможны подвисания при загрузке мира.
    Low,
    /// Намного больше, чем нужно: прироста нет, память забирается у Windows и браузера.
    High,
    /// TLauncher выбирает сам (ключа нет).
    Auto,
}

fn verdict(current: Option<u64>, rec: u64) -> MemVerdict {
    match current {
        None => MemVerdict::Auto,
        Some(c) if c * 4 < rec * 3 => MemVerdict::Low,
        Some(c) if c > rec * 2 && c > 8192 => MemVerdict::High,
        Some(_) => MemVerdict::Ok,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryView {
    launcher: &'static str,
    current_mb: Option<u64>,
    recommended_mb: u64,
    total_mb: u64,
    mods: usize,
    verdict: MemVerdict,
    /// UpFPS менял: есть что вернуть.
    changed: bool,
}

// ---------- видеокарта для javaw.exe ----------

/// Все javaw.exe, которыми лаунчеры запускают игру: среды Java в `.minecraft\runtime`
/// (их качают TLauncher и официальный лаунчер) и Java самого TLauncher.
fn java_paths() -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if p.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, out);
                }
            } else if p
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("javaw.exe"))
            {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    if let Some(a) = appdata() {
        walk(&a.join(".minecraft").join("runtime"), 6, &mut out);
        walk(
            &a.join(".tlauncher").join("starter").join("jre_default"),
            3,
            &mut out,
        );
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        // Официальный лаунчер из Microsoft Store / Xbox App.
        let store = PathBuf::from(l)
            .join(r"Packages\Microsoft.4297127D64EC6_8wekyb3d8bbwe\LocalCache\Local\runtime");
        walk(&store, 6, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// `GpuPreference=2;` в строке настроек программы (там же Windows 11 хранит и другие флаги — их не трогаем).
fn with_gpu_pref(old: Option<&str>) -> String {
    let mut parts: Vec<String> = old
        .unwrap_or("")
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.to_ascii_lowercase().starts_with("gpupreference="))
        .map(str::to_string)
        .collect();
    parts.insert(0, "GpuPreference=2".into());
    parts.iter().map(|p| format!("{p};")).collect()
}

fn has_gpu_pref(v: Option<&str>) -> bool {
    v.is_some_and(|v| {
        v.split(';')
            .any(|p| p.trim().eq_ignore_ascii_case("GpuPreference=2"))
    })
}

fn read_pref(path: &Path) -> Option<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(GPU_PREFS, KEY_READ)
        .ok()?;
    key.get_value::<String, _>(path.as_os_str()).ok()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuPrefView {
    /// Видеокарты в системе.
    adapters: Vec<String>,
    /// Сколько найдено javaw.exe и у скольких уже стоит «Высокая производительность».
    javas: usize,
    set: usize,
    /// UpFPS ставил: есть что вернуть.
    changed: bool,
}

// ---------- сохранённое ----------

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Saved {
    /// Исходное значение памяти в TLauncher: `Some(None)` — ключа не было.
    #[serde(default)]
    tl_ram: Option<Option<String>>,
    /// javaw.exe → что было в реестре до нас (`None` — значения не было).
    #[serde(default)]
    gpu: BTreeMap<String, Option<String>>,
}

fn saved_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"))
        .join("minecraft.json")
}

fn load(app: &AppHandle) -> Saved {
    std::fs::read_to_string(saved_path(app))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn store(app: &AppHandle, s: &Saved) -> Result<(), String> {
    let p = saved_path(app);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&p, serde_json::to_string_pretty(s).unwrap_or_default())
        .map_err(|e| crate::trf!("не удалось сохранить: {e}", e))
}

// ---------- состояние ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftStatus {
    /// Есть `.minecraft`.
    found: bool,
    /// Версии из `.minecraft\versions` (как их называет лаунчер).
    versions: Vec<String>,
    optifine: bool,
    sodium: bool,
    mods: usize,
    tlauncher: bool,
    /// TLauncher открыт: память менять нельзя — при выходе он перезапишет файл своими настройками.
    tlauncher_running: bool,
    memory: Option<MemoryView>,
    /// Только если в компьютере больше одной видеокарты.
    gpu: Option<GpuPrefView>,
    /// Включено то, за что банят на серверах (X-ray, FreeCam, чит-клиенты…).
    banned: Vec<Banned>,
}

fn total_mb() -> u64 {
    crate::system::total_memory_bytes() / (1024 * 1024)
}

fn tlauncher_running(app: &AppHandle) -> bool {
    let keys = [
        "javaw".to_string(),
        "java".to_string(),
        "tlauncher".to_string(),
    ];
    processes::running_with_cmd(app, &keys, &["tlauncher".to_string()]).unwrap_or(false)
}

pub fn status(app: &AppHandle) -> MinecraftStatus {
    let saved = load(app);
    let Some(dir) = mc_dir() else {
        return MinecraftStatus {
            found: false,
            versions: Vec::new(),
            optifine: false,
            sodium: false,
            mods: 0,
            tlauncher: false,
            tlauncher_running: false,
            memory: None,
            gpu: None,
            banned: Vec::new(),
        };
    };
    let mut versions: Vec<String> = std::fs::read_dir(dir.join("versions"))
        .map(|r| {
            r.filter_map(Result::ok)
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    versions.sort();
    let mods = mods_count(&dir);
    let mod_names: Vec<String> = std::fs::read_dir(dir.join("mods"))
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let optifine = dir.join("optionsof.txt").is_file()
        || versions
            .iter()
            .any(|v| v.to_lowercase().contains("optifine"))
        || mod_names.iter().any(|m| m.contains("optifine"));
    let sodium = mod_names
        .iter()
        .any(|m| m.contains("sodium") || m.contains("embeddium"));

    let props = tl_props();
    let memory = props
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|text| {
            let current = prop(&text, TL_KEY).and_then(|v| v.parse::<u64>().ok());
            let total = total_mb();
            let rec = recommend_mb(total, mods);
            MemoryView {
                launcher: "TLauncher",
                current_mb: current,
                recommended_mb: rec,
                total_mb: total,
                mods,
                verdict: verdict(current, rec),
                changed: saved.tl_ram.is_some(),
            }
        });

    let adapters = crate::gpustats::adapter_names();
    let gpu = (adapters.len() > 1).then(|| {
        let javas = java_paths();
        GpuPrefView {
            set: javas
                .iter()
                .filter(|p| has_gpu_pref(read_pref(p).as_deref()))
                .count(),
            javas: javas.len(),
            adapters,
            changed: !saved.gpu.is_empty(),
        }
    });

    MinecraftStatus {
        found: true,
        versions,
        optifine,
        sodium,
        mods,
        tlauncher: props.is_some(),
        tlauncher_running: props.is_some() && tlauncher_running(app),
        memory,
        gpu,
        banned: banned_all(),
    }
}

// ---------- команды ----------

#[tauri::command]
pub fn minecraft_status(app: AppHandle) -> MinecraftStatus {
    status(&app)
}

const CLOSE_TL: &str = tk(
    "Сначала закрой TLauncher (и Minecraft): при выходе он перезапишет файл своими настройками.",
);

#[tauri::command]
pub fn minecraft_set_memory(app: AppHandle, mb: u64) -> Result<MinecraftStatus, String> {
    let path = tl_props().ok_or(tr("Не нашёл настройки TLauncher."))?;
    if !(1024..=65536).contains(&mb) {
        return Err(tr("Странное значение памяти.").into());
    }
    if tlauncher_running(&app) {
        return Err(tr(CLOSE_TL).into());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| crate::trf!("не удалось прочитать настройки TLauncher: {e}", e))?;
    let mut saved = load(&app);
    if saved.tl_ram.is_none() {
        saved.tl_ram = Some(prop(&text, TL_KEY));
        store(&app, &saved)?;
    }
    cs2::write_file(&path, &set_prop(&text, TL_KEY, &mb.to_string()))?;
    Ok(status(&app))
}

#[tauri::command]
pub fn minecraft_revert_memory(app: AppHandle) -> Result<MinecraftStatus, String> {
    let mut saved = load(&app);
    let Some(orig) = saved.tl_ram.clone() else {
        return Ok(status(&app));
    };
    let path = tl_props().ok_or(tr("Не нашёл настройки TLauncher."))?;
    if tlauncher_running(&app) {
        return Err(tr(CLOSE_TL).into());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| crate::trf!("не удалось прочитать настройки TLauncher: {e}", e))?;
    let out = match orig {
        Some(v) => set_prop(&text, TL_KEY, &v),
        None => remove_prop(&text, TL_KEY),
    };
    cs2::write_file(&path, &out)?;
    saved.tl_ram = None;
    store(&app, &saved)?;
    Ok(status(&app))
}

/// Закрепляет за всеми javaw.exe Minecraft мощную видеокарту. Повторный вызов добавит новые среды Java.
#[tauri::command]
pub fn minecraft_gpu_set(app: AppHandle) -> Result<MinecraftStatus, String> {
    let javas = java_paths();
    if javas.is_empty() {
        return Err(tr(
            "Не нашёл Java, на которой запускается Minecraft. Запусти игру хотя бы раз.",
        )
        .into());
    }
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(GPU_PREFS)
        .map_err(|e| crate::trf!("не удалось открыть настройки графики Windows: {e}", e))?
        .0;
    let mut saved = load(&app);
    for p in &javas {
        let name = p.to_string_lossy().into_owned();
        let old = read_pref(p);
        if has_gpu_pref(old.as_deref()) {
            continue;
        }
        saved.gpu.entry(name.clone()).or_insert(old.clone());
        store(&app, &saved)?;
        key.set_value(&name, &with_gpu_pref(old.as_deref()))
            .map_err(|e| crate::trf!("не удалось записать: {e}", e))?;
    }
    Ok(status(&app))
}

#[tauri::command]
pub fn minecraft_gpu_revert(app: AppHandle) -> Result<MinecraftStatus, String> {
    let mut saved = load(&app);
    if saved.gpu.is_empty() {
        return Ok(status(&app));
    }
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(GPU_PREFS, KEY_SET_VALUE)
        .map_err(|e| crate::trf!("не удалось открыть настройки графики Windows: {e}", e))?;
    for (name, old) in std::mem::take(&mut saved.gpu) {
        let r = match old {
            Some(v) => key.set_value(&name, &v),
            None => match key.delete_value(&name) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            },
        };
        r.map_err(|e| crate::trf!("не удалось вернуть: {e}", e))?;
    }
    store(&app, &saved)?;
    Ok(status(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banned_names() {
        assert_eq!(banned_what("Xray_Ultimate_1.21_v5.3.1.zip"), Some("X-ray"));
        assert_eq!(banned_what("Advanced X-Ray 1.12.zip"), Some("X-ray"));
        assert_eq!(
            banned_what("freecam-fabric-1.2.4+mc1.21.jar"),
            Some("FreeCam")
        );
        assert_eq!(
            banned_what("meteor-client-0.5.8.jar"),
            Some("чит-клиент Meteor")
        );
        for ok in [
            "vanilla",
            "Faithful 32x.zip",
            "sodium-fabric-0.6.jar",
            "respawn-anchor.jar",
            "OptiFine_1.21.4_HD_U_J3.jar",
        ] {
            assert_eq!(banned_what(ok), None, "{ok}");
        }
        assert_eq!(
            quoted(r#"["file/Xray_Ultimate_1.21_v5.3.1.zip","vanilla"]"#),
            ["file/Xray_Ultimate_1.21_v5.3.1.zip", "vanilla"]
        );
        assert!(quoted("[]").is_empty());
    }

    #[test]
    fn banned_in_game_folder() {
        let base = std::env::temp_dir().join(format!("upfps-mc-banned-{}", std::process::id()));
        let build = base.join("versions").join("MyPack");
        for d in [
            base.join("resourcepacks"),
            base.join("mods"),
            build.join("mods"),
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(base.join("resourcepacks").join("Xray_Ultimate.zip"), "x").unwrap();
        std::fs::write(
            base.join("options.txt"),
            "version:3955\r\nresourcePacks:[\"file/Xray_Ultimate.zip\",\"vanilla\"]\r\nincompatibleResourcePacks:[]\r\n",
        )
        .unwrap();
        std::fs::write(base.join("mods").join("sodium.jar"), "x").unwrap();
        std::fs::write(build.join("mods").join("freecam-1.2.jar"), "x").unwrap();
        std::fs::write(build.join("mods").join("baritone.jar.disabled"), "x").unwrap();
        std::fs::write(
            base.join("optionsshaders.txt"),
            "shaderPack=XRay_Shader.zip\n",
        )
        .unwrap();

        let main = banned_in(&base);
        let pack = main.iter().find(|b| b.kind == "pack").expect("пак");
        assert_eq!(
            (pack.what, pack.name.as_str(), pack.build.as_deref()),
            ("X-ray", "Xray_Ultimate.zip", None)
        );
        assert!(pack.path.ends_with("Xray_Ultimate.zip"));
        assert!(main.iter().any(|b| b.kind == "shader" && b.what == "X-ray"));
        assert_eq!(main.len(), 2, "{main:?}");
        let mods = banned_in(&build);
        assert_eq!(
            mods.len(),
            1,
            "выключенный мод (.disabled) не считаем: {mods:?}"
        );
        assert_eq!(
            (mods[0].what, mods[0].build.as_deref()),
            ("FreeCam", Some("MyPack"))
        );
        assert_eq!(
            banned_short(&main),
            "X-ray пак «Xray_Ultimate», X-ray шейдеры «XRay_Shader»"
        );

        // Журнал: читаем только новое; новый файл (другая первая строка) — с начала.
        let logs = base.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let log = logs.join("latest.log");
        std::fs::write(&log, "[10:00:00] [main/INFO]: start\n[10:01:00] [main/INFO]: Connecting to old.server.ru., 25565\n").unwrap();
        let mut r = Running::new(base.clone());
        assert!(r.read_new().is_none());
        let mut f = std::fs::OpenOptions::new().append(true).open(&log).unwrap();
        std::io::Write::write_all(
            &mut f,
            b"[10:02:00] [main/INFO]: Connecting to connect.funtime.su., 25565\n[10:02:01] half",
        )
        .unwrap();
        drop(f);
        assert_eq!(connections(&r.read_new().unwrap()), ["connect.funtime.su"]);
        std::fs::write(&log, "[11:00:00] [main/INFO]: new game\n[11:00:05] [Render thread/INFO]: Connecting to mc.example.net, 25565\n").unwrap();
        assert_eq!(connections(&r.read_new().unwrap()), ["mc.example.net"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    #[ignore = "читает папку Minecraft на этом ПК"]
    fn live_banned() {
        for b in banned_all() {
            println!("{b:?}");
        }
    }

    #[test]
    fn game_dir_and_servers() {
        let args = |s: &[&str]| s.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert_eq!(
            game_dir_from_cmd(&args(&[
                "javaw.exe",
                "-Dminecraft.launcher.brand=minecraft-launcher",
                "net.minecraft.client.main.Main",
                "--gameDir",
                r"C:\Users\x\AppData\Roaming\.minecraft\versions\My Pack",
                "--assetsDir",
                "assets",
            ])),
            Some(PathBuf::from(
                r"C:\Users\x\AppData\Roaming\.minecraft\versions\My Pack"
            ))
        );
        assert_eq!(
            game_dir_from_cmd(&args(&["javaw.exe", "-jar", "TLauncher.jar"])),
            None
        );
        assert_eq!(
            build_of(Path::new(r"C:\x\.minecraft\versions\My Pack")).as_deref(),
            Some("My Pack")
        );
        assert_eq!(build_of(Path::new(r"C:\x\.minecraft")), None);
        assert!(is_public("connect.funtime.su.") && is_public("5.9.1.2"));
        for local in [
            "localhost",
            "127.0.0.1",
            "192.168.1.5",
            "10.0.0.2",
            "172.20.1.1",
            "",
        ] {
            assert!(!is_public(local), "{local}");
        }
    }

    #[test]
    fn properties_edit_in_place() {
        let t = "# TLauncher\r\nlocale1=ru\r\nminecraft.memory.ram3=21599\r\nminecraft.size=925;530\r\n";
        assert_eq!(prop(t, TL_KEY).as_deref(), Some("21599"));
        let s = set_prop(t, TL_KEY, "4096");
        assert_eq!(
            s,
            "# TLauncher\r\nlocale1=ru\r\nminecraft.memory.ram3=4096\r\nminecraft.size=925;530\r\n"
        );
        assert_eq!(
            set_prop("a=1\n", TL_KEY, "4096"),
            "a=1\nminecraft.memory.ram3=4096\n"
        );
        assert_eq!(
            remove_prop(t, TL_KEY),
            "# TLauncher\r\nlocale1=ru\r\nminecraft.size=925;530\r\n"
        );
    }

    #[test]
    fn memory_advice() {
        assert_eq!(recommend_mb(32_000, 0), 4096);
        assert_eq!(recommend_mb(32_000, 40), 4096);
        assert_eq!(recommend_mb(32_000, 250), 6144);
        assert_eq!(recommend_mb(7_900, 0), 4096);
        assert_eq!(recommend_mb(6_000, 0), 3072);
        assert_eq!(recommend_mb(3_900, 0), 2048);
        assert_eq!(verdict(Some(21599), 4096), MemVerdict::High);
        assert_eq!(verdict(Some(2048), 4096), MemVerdict::Low);
        assert_eq!(verdict(Some(4096), 4096), MemVerdict::Ok);
        assert_eq!(verdict(Some(8192), 4096), MemVerdict::Ok);
        assert_eq!(verdict(None, 4096), MemVerdict::Auto);
    }

    #[test]
    fn gpu_pref_keeps_other_flags() {
        assert_eq!(with_gpu_pref(None), "GpuPreference=2;");
        assert_eq!(
            with_gpu_pref(Some("SwapEffectUpgradeEnable=1;")),
            "GpuPreference=2;SwapEffectUpgradeEnable=1;"
        );
        assert_eq!(
            with_gpu_pref(Some("GpuPreference=1;SwapEffectUpgradeEnable=0;")),
            "GpuPreference=2;SwapEffectUpgradeEnable=0;"
        );
        assert!(has_gpu_pref(Some(
            "SwapEffectUpgradeEnable=1;GpuPreference=2;"
        )));
        assert!(!has_gpu_pref(Some("GpuPreference=1;")));
    }

    /// `cargo test live_minecraft -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_minecraft() {
        eprintln!("javaw: {:#?}", java_paths());
        eprintln!("адаптеры: {:?}", crate::gpustats::adapter_names());
        if let Some(p) = tl_props() {
            let t = std::fs::read_to_string(p).unwrap();
            eprintln!(
                "TLauncher память: {:?} МБ, ОЗУ {} МБ",
                prop(&t, TL_KEY),
                total_mb()
            );
        }
    }
}
