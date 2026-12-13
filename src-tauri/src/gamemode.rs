//! Игровой режим: закрывает фоновые программы (Stage 1 или 2), включает игровые настройки
//! Windows, после игры всё возвращает: настройки — как были, закрытые программы — снова открывает.
//! Сессия хранится на диске, так что откат возможен и после сбоя или перезагрузки.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter, Manager};

use crate::i18n::{tk, tr};
use crate::processes::{self, ClosedApp};
use crate::winsettings::{self, Change, TweakStatus};
use crate::winutil;

/// Игры, при запуске которых режим включается сам. Ключ — имя exe без расширения,
/// в нижнем регистре. Пользователь может убрать любую и добавить свои.
const DEFAULT_GAMES: &[(&str, &str)] = &[
    ("cs2", "Counter-Strike 2"),
    ("dota2", "Dota 2"),
    ("deadlock", "Deadlock"),
    ("valorant-win64-shipping", "Valorant"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("tslgame", "PUBG"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("cod", "Call of Duty"),
    ("gta5", "GTA V"),
    ("gta5_enhanced", "GTA V Enhanced"),
    ("fivem", "GTA V (FiveM)"),
    ("rustclient", "Rust"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("league of legends", "League of Legends"),
    ("overwatch", "Overwatch 2"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("rainbowsix_vulkan", "Rainbow Six Siege"),
    ("worldoftanks", tk("Мир танков / World of Tanks")),
    ("aces", "War Thunder"),
    ("stalker2-win64-shipping", "S.T.A.L.K.E.R. 2"),
    ("deadbydaylight-win64-shipping", "Dead by Daylight"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("eldenring", "Elden Ring"),
    ("cyberpunk2077", "Cyberpunk 2077"),
    ("helldivers2", "Helldivers 2"),
    ("genshinimpact", "Genshin Impact"),
    ("wow", "World of Warcraft"),
    ("pathofexile_x64", "Path of Exile"),
    ("lostark", "Lost Ark"),
    ("robloxplayerbeta", "Roblox"),
];

/// Сколько тиков подряд (по 3 с) игры нет, прежде чем выключить автоматический режим:
/// игры иногда перезапускаются через лаунчер.
const GONE_TICKS: u32 = 3;
const TICK: Duration = Duration::from_secs(3);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub key: String,
    pub name: String,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub stage: u8,
    pub auto_enable: bool,
    /// После игры снова открыть закрытые программы.
    pub relaunch: bool,
    pub custom_games: Vec<Game>,
    /// Игры из списка по умолчанию, которые пользователь убрал.
    pub removed_games: Vec<String>,
    /// Копия схемы «Высокая производительность», если её пришлось создать.
    pub created_power_scheme: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stage: 1,
            auto_enable: true,
            relaunch: true,
            custom_games: Vec::new(),
            removed_games: Vec::new(),
            created_power_scheme: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Trigger {
    Manual,
    Auto { game: String },
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub started_at: u64,
    pub stage: u8,
    pub trigger: Trigger,
    pub changes: Vec<Change>,
    pub closed: Vec<ClosedApp>,
    pub closed_names: Vec<String>,
    pub freed_bytes: u64,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// "on" — включили, "off" — выключили и вернули.
    pub kind: &'static str,
    pub at: u64,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameEntry {
    key: String,
    name: String,
    custom: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    active: bool,
    busy: bool,
    stage: u8,
    auto_enable: bool,
    relaunch: bool,
    session: Option<SessionView>,
    games: Vec<GameEntry>,
    removed_defaults: usize,
    running_game: Option<String>,
    tweaks: Vec<TweakStatus>,
    last: Option<Outcome>,
    is_admin: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    started_at: u64,
    stage: u8,
    trigger: Trigger,
    closed_names: Vec<String>,
    freed_bytes: u64,
    changes: Vec<String>,
}

#[derive(Default)]
struct State {
    settings: Settings,
    session: Option<Session>,
    running_game: Option<(String, String)>,
    /// Пользователь выключил режим вручную при запущенной игре: не включать снова, пока она идёт.
    suppressed: Option<String>,
    busy: bool,
    last: Option<Outcome>,
}

pub struct GameMode {
    /// Одна операция (включение/выключение) за раз.
    op: Mutex<()>,
    state: Mutex<State>,
    dir: PathBuf,
}

impl GameMode {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        let _ = std::fs::create_dir_all(&dir);
        let settings = read_json(&dir.join("settings.json")).unwrap_or_default();
        let session = read_json(&dir.join("session.json"));
        Self {
            op: Mutex::new(()),
            state: Mutex::new(State {
                settings,
                session,
                ..Default::default()
            }),
            dir,
        }
    }

    fn save_settings(&self, s: &Settings) {
        write_json(&self.dir.join("settings.json"), s);
    }

    fn save_session(&self, s: Option<&Session>) {
        let path = self.dir.join("session.json");
        match s {
            Some(s) => write_json(&path, s),
            None => {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    fn games(settings: &Settings) -> Vec<GameEntry> {
        let removed: HashSet<&str> = settings.removed_games.iter().map(String::as_str).collect();
        let mut out: Vec<GameEntry> = settings
            .custom_games
            .iter()
            .map(|g| GameEntry {
                key: g.key.clone(),
                name: g.name.clone(),
                custom: true,
            })
            .collect();
        let mut names: HashSet<String> = out.iter().map(|g| g.name.clone()).collect();
        for (key, name) in DEFAULT_GAMES {
            if removed.contains(key) || out.iter().any(|g| g.key == *key) {
                continue;
            }
            // Одна игра — одна строка, даже если у неё несколько exe.
            if !names.insert(name.to_string()) {
                continue;
            }
            out.push(GameEntry {
                key: key.to_string(),
                name: tr(name).to_string(),
                custom: false,
            });
        }
        out
    }

    /// Все exe, по которым узнаём игры: ключ → название.
    fn game_keys(settings: &Settings) -> HashMap<String, String> {
        let removed: HashSet<&str> = settings.removed_games.iter().map(String::as_str).collect();
        let mut map: HashMap<String, String> = DEFAULT_GAMES
            .iter()
            .filter(|(k, n)| {
                !removed.contains(k)
                    && !DEFAULT_GAMES
                        .iter()
                        .any(|(k2, n2)| n2 == n && removed.contains(k2))
            })
            .map(|(k, n)| (k.to_string(), tr(n).to_string()))
            .collect();
        for g in &settings.custom_games {
            map.insert(g.key.clone(), g.name.clone());
        }
        map
    }

    pub fn status(&self) -> Status {
        let st = self.state.lock().unwrap();
        Status {
            active: st.session.is_some(),
            busy: st.busy,
            stage: st.settings.stage,
            auto_enable: st.settings.auto_enable,
            relaunch: st.settings.relaunch,
            session: st.session.as_ref().map(|s| SessionView {
                started_at: s.started_at,
                stage: s.stage,
                trigger: s.trigger.clone(),
                closed_names: s.closed_names.clone(),
                freed_bytes: s.freed_bytes,
                changes: s
                    .changes
                    .iter()
                    .map(Change::describe)
                    .filter(|d| !d.is_empty())
                    .collect(),
            }),
            games: Self::games(&st.settings),
            removed_defaults: DEFAULT_GAMES
                .iter()
                .filter(|(k, _)| st.settings.removed_games.iter().any(|r| r == k))
                .map(|(_, n)| *n)
                .collect::<HashSet<_>>()
                .len(),
            running_game: st.running_game.as_ref().map(|(_, n)| n.clone()),
            tweaks: winsettings::game_status(),
            last: st.last.clone(),
            is_admin: winutil::is_elevated(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.state.lock().unwrap().session.is_some()
    }

    /// Режим сейчас включается или выключается.
    pub fn is_busy(&self) -> bool {
        self.state.lock().unwrap().busy
    }

    /// Запущенная игра из списка: (ключ exe, название).
    pub fn running_game(&self) -> Option<(String, String)> {
        self.state.lock().unwrap().running_game.clone()
    }

    /// Ключи (имена exe без расширения, в нижнем регистре) всех игр из списка.
    pub fn list_keys(&self) -> Vec<String> {
        let st = self.state.lock().unwrap();
        Self::games(&st.settings)
            .into_iter()
            .map(|g| g.key)
            .collect()
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &std::path::Path) -> Option<T> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Пишем через временный файл, чтобы при сбое не остался обрезанный JSON.
fn write_json<T: Serialize>(path: &std::path::Path, value: &T) {
    let Ok(text) = serde_json::to_string_pretty(value) else {
        return;
    };
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn notify(app: &AppHandle) {
    let gm = app.state::<GameMode>();
    let _ = app.emit("game-mode", gm.status());
    crate::tray::sync_menu(app);
}

fn set_busy(app: &AppHandle, busy: bool) {
    app.state::<GameMode>().state.lock().unwrap().busy = busy;
    notify(app);
}

/// Включает игровой режим. Ничего не делает, если он уже включён.
pub fn enable(app: &AppHandle, trigger: Trigger) -> Result<(), String> {
    let gm = app.state::<GameMode>();
    let _op = gm
        .op
        .lock()
        .map_err(|_| tr("игровой режим занят").to_string())?;
    let (stage, games, mut created) = {
        let st = gm.state.lock().unwrap();
        if st.session.is_some() {
            return Ok(());
        }
        (
            st.settings.stage,
            GameMode::game_keys(&st.settings),
            st.settings.created_power_scheme.clone(),
        )
    };
    set_busy(app, true);

    // 1. Фоновые программы — по тому же правилу, что галочки на странице «Процессы».
    let mut warnings = Vec::new();
    let keys: Vec<String> = match processes::scan(app) {
        Ok(list) => list
            .groups
            .iter()
            .filter(|g| {
                g.stage >= 1 && g.stage <= stage && !g.service && !games.contains_key(&g.key)
            })
            .map(|g| g.key.clone())
            .collect(),
        Err(e) => {
            warnings.push(crate::trf!("не удалось получить список программ: {e}", e));
            Vec::new()
        }
    };
    let (killed, closed) = if keys.is_empty() {
        (None, Vec::new())
    } else {
        match processes::kill_for_game(app, &keys) {
            Ok((r, apps)) => (Some(r), apps),
            Err(e) => {
                warnings.push(crate::trf!("не удалось закрыть программы: {e}", e));
                (None, Vec::new())
            }
        }
    };

    // 2. Настройки Windows.
    let (changes, setting_warnings) = winsettings::apply_game(&mut created);
    warnings.extend(setting_warnings);

    let (closed_names, freed_bytes) = killed
        .as_ref()
        .map(|r| (r.closed_names.clone(), r.freed_bytes))
        .unwrap_or_default();
    if let Some(r) = killed.as_ref().filter(|r| !r.failed_names.is_empty()) {
        let names = r.failed_names.join(", ");
        warnings.push(if r.access_denied {
            crate::trf!("не закрылись: {names} — нужны права администратора", names)
        } else {
            crate::trf!("не закрылись: {names}", names)
        });
    }

    let session = Session {
        started_at: now(),
        stage,
        trigger,
        changes,
        closed,
        closed_names,
        freed_bytes,
    };

    let mut lines = Vec::new();
    if session.closed_names.is_empty() {
        lines.push(tr("Фоновых программ для закрытия не нашлось").to_string());
    } else {
        lines.push(crate::trf!(
            "Закрыто: {names}",
            names = session.closed_names.join(", ")
        ));
    }
    lines.extend(
        session
            .changes
            .iter()
            .map(Change::describe)
            .filter(|d| !d.is_empty()),
    );

    gm.save_session(Some(&session));
    {
        let mut st = gm.state.lock().unwrap();
        if st.settings.created_power_scheme != created {
            st.settings.created_power_scheme = created;
            gm.save_settings(&st.settings);
        }
        st.session = Some(session);
        st.last = Some(Outcome {
            kind: "on",
            at: now(),
            lines,
            warnings,
        });
        st.busy = false;
    }
    notify(app);
    Ok(())
}

/// Выключает игровой режим и возвращает всё как было.
/// `by_user` — выключил человек (а не автоматика после выхода из игры).
pub fn disable(app: &AppHandle, by_user: bool) -> Result<(), String> {
    let gm = app.state::<GameMode>();
    let _op = gm
        .op
        .lock()
        .map_err(|_| tr("игровой режим занят").to_string())?;
    let (session, relaunch) = {
        let mut st = gm.state.lock().unwrap();
        let Some(session) = st.session.clone() else {
            return Ok(());
        };
        if by_user {
            st.suppressed = st.running_game.as_ref().map(|(k, _)| k.clone());
        }
        (session, st.settings.relaunch)
    };
    set_busy(app, true);

    let mut warnings = winsettings::revert(&session.changes);
    let mut lines: Vec<String> = Vec::new();
    if !session.changes.is_empty() {
        lines.push(tr("Настройки Windows возвращены").into());
    }

    if relaunch && !session.closed.is_empty() {
        let running = processes::running_keys(app).unwrap_or_default();
        let mut opened = Vec::new();
        let mut failed = Vec::new();
        let mut done: HashSet<&str> = HashSet::new();
        let mut launched_pkgs: HashSet<&str> = HashSet::new();
        for a in &session.closed {
            // Уже запущена (сама или пользователем) — второй раз не открываем.
            if running.contains(&a.key) {
                continue;
            }
            let pkg = a
                .aumid
                .as_deref()
                .map(|id| id.split('!').next().unwrap_or(id));
            // Приложения одного пакета из Store часто запускают друг друга. Даём соседу
            // время поднять это приложение, иначе Windows покажет ошибку о повторном запуске.
            if pkg.is_some_and(|p| launched_pkgs.contains(p))
                && appeared(app, &a.key, Duration::from_secs(4))
            {
                if done.insert(&a.key) {
                    opened.push(a.name.clone());
                }
                continue;
            }
            let res = match &a.aumid {
                // Приложение из Microsoft Store — через оболочку, как его запускает сама Windows.
                Some(id) => winutil::open_store_app(id),
                None if !std::path::Path::new(&a.exe).exists() => continue,
                None => winutil::spawn_unelevated(&a.exe, &a.args, a.cwd.as_deref()),
            };
            match res {
                Ok(()) => {
                    if let Some(p) = pkg {
                        launched_pkgs.insert(p);
                    }
                    if done.insert(&a.key) {
                        opened.push(a.name.clone());
                    }
                }
                Err(e) => failed.push(format!("{} ({e})", a.name)),
            }
        }
        if !opened.is_empty() {
            lines.push(crate::trf!(
                "Снова открыты: {names}",
                names = opened.join(", ")
            ));
        }
        if !failed.is_empty() {
            warnings.push(crate::trf!(
                "не удалось открыть: {names}",
                names = failed.join(", ")
            ));
        }
    }
    if lines.is_empty() {
        lines.push(tr("Возвращать было нечего").into());
    }

    gm.save_session(None);
    {
        let mut st = gm.state.lock().unwrap();
        st.session = None;
        st.last = Some(Outcome {
            kind: "off",
            at: now(),
            lines,
            warnings,
        });
        st.busy = false;
    }
    notify(app);
    Ok(())
}

/// Ждёт, пока процесс с этим ключом появится сам (до `limit`).
fn appeared(app: &AppHandle, key: &str, limit: Duration) -> bool {
    let until = std::time::Instant::now() + limit;
    loop {
        if processes::running_keys(app).is_ok_and(|r| r.contains(key)) {
            return true;
        }
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
}

pub fn toggle(app: &AppHandle) -> Result<(), String> {
    if app.state::<GameMode>().is_active() {
        disable(app, true)
    } else {
        enable(app, Trigger::Manual)
    }
}

/// Следит за играми из списка: включает режим при запуске игры и выключает после выхода,
/// если включал сам.
pub fn start_monitor(app: AppHandle) {
    std::thread::spawn(move || {
        let Ok(mut sys) = System::new() else { return };
        let mut gone_ticks = 0u32;
        let mut minecraft = crate::minecraft::Watch::default();
        let mut gta = crate::gtarp::Watch::default();
        loop {
            sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing(),
            );
            let gm = app.state::<GameMode>();

            let (games, auto, active_auto, active, busy, suppressed) = {
                let st = gm.state.lock().unwrap();
                (
                    GameMode::game_keys(&st.settings),
                    st.settings.auto_enable,
                    matches!(
                        st.session.as_ref().map(|s| &s.trigger),
                        Some(Trigger::Auto { .. })
                    ),
                    st.session.is_some(),
                    st.busy,
                    st.suppressed.clone(),
                )
            };

            let found = sys.processes().values().find_map(|p| {
                let key = processes::process_key(p);
                games.get(&key).map(|name| (key, name.clone()))
            });

            let changed = {
                let mut st = gm.state.lock().unwrap();
                let changed =
                    st.running_game.as_ref().map(|g| &g.0) != found.as_ref().map(|g| &g.0);
                st.running_game = found.clone();
                if found.is_none() {
                    st.suppressed = None;
                }
                changed
            };
            if changed {
                notify(&app);
            }
            crate::minecraft::watch(&app, &mut sys, &mut minecraft);
            crate::gtarp::watch(&app, &sys, &mut gta);

            if !busy {
                match &found {
                    Some((key, name)) => {
                        gone_ticks = 0;
                        if !active && auto && suppressed.as_deref() != Some(key.as_str()) {
                            let _ = enable(&app, Trigger::Auto { game: name.clone() });
                        }
                    }
                    None if active_auto => {
                        gone_ticks += 1;
                        if gone_ticks >= GONE_TICKS {
                            gone_ticks = 0;
                            let _ = disable(&app, false);
                        }
                    }
                    None => gone_ticks = 0,
                }
            }
            std::thread::sleep(TICK);
        }
    });
}

// ---------- Команды для интерфейса ----------

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn game_mode_status(app: AppHandle) -> Result<Status, String> {
    blocking(move || app.state::<GameMode>().status()).await
}

#[tauri::command]
pub async fn game_mode_set(app: AppHandle, enabled: bool) -> Result<Status, String> {
    blocking(move || {
        if enabled {
            enable(&app, Trigger::Manual)?;
        } else {
            disable(&app, true)?;
        }
        Ok(app.state::<GameMode>().status())
    })
    .await?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    stage: Option<u8>,
    auto_enable: Option<bool>,
    relaunch: Option<bool>,
}

#[tauri::command]
pub async fn game_mode_configure(app: AppHandle, patch: SettingsPatch) -> Result<Status, String> {
    blocking(move || {
        let gm = app.state::<GameMode>();
        {
            let mut st = gm.state.lock().unwrap();
            if let Some(stage) = patch.stage.filter(|s| (1..=2).contains(s)) {
                st.settings.stage = stage;
            }
            if let Some(v) = patch.auto_enable {
                st.settings.auto_enable = v;
            }
            if let Some(v) = patch.relaunch {
                st.settings.relaunch = v;
            }
            gm.save_settings(&st.settings);
        }
        notify(&app);
        gm.status()
    })
    .await
}

/// Добавляет игру по пути к exe (из диалога выбора файла).
#[tauri::command]
pub async fn game_add(app: AppHandle, path: String) -> Result<Status, String> {
    blocking(move || {
        let p = std::path::Path::new(&path);
        let ext_ok = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        let stem = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !ext_ok || stem.is_empty() {
            return Err(tr("Выбери файл игры .exe").to_string());
        }
        let key = stem.to_lowercase();
        if processes::is_protected_key(&key) {
            return Err(tr("Это системная программа, её нельзя считать игрой").to_string());
        }
        let gm = app.state::<GameMode>();
        {
            let mut st = gm.state.lock().unwrap();
            st.settings.removed_games.retain(|k| k != &key);
            if !st.settings.custom_games.iter().any(|g| g.key == key)
                && !DEFAULT_GAMES.iter().any(|(k, _)| *k == key)
            {
                st.settings.custom_games.push(Game { key, name: stem });
            }
            gm.save_settings(&st.settings);
        }
        notify(&app);
        Ok(gm.status())
    })
    .await?
}

#[tauri::command]
pub async fn game_remove(app: AppHandle, key: String) -> Result<Status, String> {
    blocking(move || {
        let gm = app.state::<GameMode>();
        {
            let mut st = gm.state.lock().unwrap();
            st.settings.custom_games.retain(|g| g.key != key);
            // У игры из списка по умолчанию может быть несколько exe: убираем все.
            let name = DEFAULT_GAMES
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, n)| *n);
            for (k, n) in DEFAULT_GAMES {
                if (*k == key || Some(*n) == name)
                    && !st.settings.removed_games.iter().any(|r| r == k)
                {
                    st.settings.removed_games.push(k.to_string());
                }
            }
            gm.save_settings(&st.settings);
        }
        notify(&app);
        gm.status()
    })
    .await
}

/// Возвращает убранные игры стандартного списка (свои игры остаются).
#[tauri::command]
pub async fn games_reset(app: AppHandle) -> Result<Status, String> {
    blocking(move || {
        let gm = app.state::<GameMode>();
        {
            let mut st = gm.state.lock().unwrap();
            st.settings.removed_games.clear();
            gm.save_settings(&st.settings);
        }
        notify(&app);
        gm.status()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_games_are_not_background_junk() {
        for (key, _) in DEFAULT_GAMES {
            assert!(!processes::is_protected_key(key), "{key} защищён");
            assert_eq!(
                processes::stage_of(key),
                0,
                "{key} закроется игровым режимом"
            );
        }
    }

    #[test]
    fn removing_a_game_removes_all_its_exes() {
        let s = Settings {
            removed_games: vec!["r5apex".into(), "r5apex_dx12".into()],
            ..Settings::default()
        };
        let keys = GameMode::game_keys(&s);
        assert!(!keys.contains_key("r5apex") && !keys.contains_key("r5apex_dx12"));
        assert!(GameMode::games(&s).iter().all(|g| g.name != "Apex Legends"));
        // Остальные на месте, каждая игра одной строкой.
        let games = GameMode::games(&Settings::default());
        assert_eq!(
            games
                .iter()
                .filter(|g| g.name == "Rainbow Six Siege")
                .count(),
            1
        );
    }

    #[test]
    fn session_survives_json() {
        let s = Session {
            started_at: 1,
            stage: 2,
            trigger: Trigger::Auto {
                game: "Dota 2".into(),
            },
            changes: vec![],
            closed: vec![],
            closed_names: vec!["Discord".into()],
            freed_bytes: 10,
        };
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.trigger == s.trigger && back.stage == 2);
    }
}
