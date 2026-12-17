//! Замер FPS «до/после».
//!
//! Кадры считает PresentMon от Intel (лицензия MIT, лежит рядом с программой как
//! presentmon.exe). Он читает системный журнал событий Windows (ETW) и в игру не встраивается,
//! поэтому античиты к нему не придираются. Журналу нужны права администратора.
//!
//! Чтобы замер был честным:
//! - считаем только время, пока окно игры активно: свёрнутая игра рисует по-другому;
//! - первую секунду после возврата в игру пропускаем (после Alt+Tab бывает рывок);
//! - средний FPS = кадры / время; 1% low — FPS самого медленного процента кадров
//!   (99-й перцентиль времени кадра);
//! - если во время замера переключили игровой режим, замер не засчитываем.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::gamemode::GameMode;
use crate::i18n::tr;
use crate::winutil;

/// Имя сессии журнала событий: своё, чтобы не мешать другим копиям PresentMon.
const SESSION: &str = "UpFPS";
const TICK: Duration = Duration::from_millis(250);
/// Сколько пропускаем после того, как окно игры стало активным.
const SETTLE_SECS: f64 = 1.0;
/// PresentMon отдаёт кадры с задержкой около секунды: после конца замера ждём хвост.
const TAIL: Duration = Duration::from_millis(1500);
const MIN_FRAMES: usize = 200;
/// Столько секунд пишем без единого кадра — значит, PresentMon игру не видит.
const NO_FRAMES_SECS: f64 = 6.0;
/// Сколько замеров храним.
const KEEP: usize = 60;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Benchmark {
    /// Когда закончили (unix, мс); заодно ID замера.
    pub at: u64,
    pub game_key: String,
    pub game_name: String,
    /// Был ли включён игровой режим UpFPS.
    pub game_mode: bool,
    pub seconds: f64,
    pub frames: u32,
    pub avg_fps: f64,
    pub low1_fps: f64,
    /// Через что игра выводит кадры: DXGI, Vulkan, D3D9…
    pub api: String,
    /// Какую долю времени кадра работала видеокарта (0–1). Около 1 — игра упирается
    /// в видеокарту, заметно меньше — в процессор. Нет у старых замеров.
    #[serde(default)]
    pub gpu_share: Option<f64>,
    /// Уровень настроек UpFPS, который стоял в игре во время замера («Максимум FPS»…).
    /// `None` — свои настройки игрока (или замер старый, тогда это неизвестно).
    #[serde(default)]
    pub preset: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunView {
    /// starting — запускаем PresentMon; waiting — ждём, когда окно игры станет активным;
    /// recording — пишем; finishing — дочитываем последние кадры.
    phase: &'static str,
    game_name: String,
    game_mode: bool,
    done: f64,
    total: u32,
    fps: Option<f64>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GameRef {
    key: String,
    name: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FpsStatus {
    run: Option<RunView>,
    results: Vec<Benchmark>,
    error: Option<String>,
    /// PresentMon лежит рядом с программой.
    ready: bool,
    is_admin: bool,
    game: Option<GameRef>,
    game_mode: bool,
}

#[derive(Default)]
struct Inner {
    run: Option<RunView>,
    cancel: Option<Arc<AtomicBool>>,
    results: Vec<Benchmark>,
    error: Option<String>,
}

pub struct FpsState {
    inner: Mutex<Inner>,
    file: PathBuf,
}

impl FpsState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("fps.json");
        let results = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            inner: Mutex::new(Inner {
                results,
                ..Default::default()
            }),
            file,
        }
    }

    /// Пишем через временный файл, чтобы при сбое не остался обрезанный JSON.
    fn save(&self, results: &[Benchmark]) {
        let Ok(text) = serde_json::to_string_pretty(results) else {
            return;
        };
        let tmp = self.file.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.file);
        }
    }
}

fn presentmon() -> Option<PathBuf> {
    let p = std::env::current_exe()
        .ok()?
        .parent()?
        .join("presentmon.exe");
    p.exists().then_some(p)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

pub fn status(app: &AppHandle) -> FpsStatus {
    let gm = app.state::<GameMode>();
    let game = gm.running_game().map(|(key, name)| GameRef { key, name });
    let game_mode = gm.is_active();
    let st = app.state::<FpsState>();
    let i = st.inner.lock().unwrap();
    FpsStatus {
        run: i.run.clone(),
        results: i.results.clone(),
        error: i.error.clone(),
        ready: presentmon().is_some(),
        is_admin: winutil::is_elevated(),
        game,
        game_mode,
    }
}

fn notify(app: &AppHandle) {
    let _ = app.emit("fps", status(app));
}

fn update_run(app: &AppHandle, f: impl FnOnce(&mut RunView)) {
    if let Some(r) = app.state::<FpsState>().inner.lock().unwrap().run.as_mut() {
        f(r);
    }
}

// ---------- PresentMon ----------

/// Запущенный PresentMon. При выходе из области видимости останавливается сам.
struct PresentMon(Child);

impl PresentMon {
    fn spawn(exe_path: &Path, game_exe: &str, limit_secs: u32) -> Result<Self, String> {
        let limit = limit_secs.to_string();
        let child = Command::new(exe_path)
            .args(["--process_name", game_exe])
            .args(["--output_stdout", "--no_console_stats", "--qpc_time"])
            // Время работы видеокарты нужно (видно, во что упирается игра), ввод — нет.
            .args(["--no_track_input"])
            .args(["--session_name", SESSION, "--stop_existing_session"])
            // Страховка: если UpFPS упадёт, PresentMon закроется сам.
            .args(["--timed", &limit, "--terminate_after_timed"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(winutil::CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| crate::trf!("не удалось запустить PresentMon: {e}", e))?;
        Ok(Self(child))
    }
}

impl Drop for PresentMon {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
            // Убитый PresentMon оставляет за собой сессию журнала событий — закрываем её.
            let logman = format!("{}\\System32\\logman.exe", winutil::system_root());
            let _ = Command::new(logman)
                .args(["stop", SESSION, "-ets"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(winutil::CREATE_NO_WINDOW)
                .status();
        }
    }
}

fn presentmon_error(text: &str, code: Option<i32>) -> String {
    let text = text.trim();
    let lower = text.to_lowercase();
    if lower.contains("access") || lower.contains("elevat") || lower.contains("administrator") {
        return tr(
            "PresentMon не получил доступ к журналу событий Windows — нужны права администратора",
        )
        .into();
    }
    match text.lines().rev().map(str::trim).find(|l| !l.is_empty()) {
        Some(line) => format!("PresentMon: {line}"),
        None => crate::trf!(
            "PresentMon завершился раньше времени (код {code})",
            code = code.unwrap_or(-1)
        ),
    }
}

// ---------- кадры ----------

#[derive(Clone, Copy)]
struct Frame {
    /// Номер цепочки кадров (процесс + swap chain): у игры их бывает несколько.
    chain: usize,
    /// Момент вызова Present, в единицах QueryPerformanceCounter.
    qpc: i64,
    /// Время от предыдущего кадра этой цепочки.
    ms: f64,
    /// Сколько из него работала видеокарта; меньше нуля — неизвестно.
    gpu: f32,
}

#[derive(Default)]
struct Frames {
    /// API каждой цепочки.
    apis: Vec<String>,
    counts: Vec<usize>,
    list: Vec<Frame>,
    bad_format: bool,
}

impl Frames {
    /// Основная цепочка — та, где больше всего кадров.
    fn main_chain(&self) -> Option<usize> {
        self.counts
            .iter()
            .enumerate()
            .filter(|(_, c)| **c > 0)
            .max_by_key(|(_, c)| **c)
            .map(|(i, _)| i)
    }

    /// FPS за последнюю секунду пришедших кадров.
    fn live_fps(&self, freq: i64) -> Option<f64> {
        let chain = self.main_chain()?;
        let last = self.list.iter().rev().find(|f| f.chain == chain)?.qpc;
        let (mut n, mut ms) = (0u32, 0f64);
        for f in self.list.iter().rev() {
            if f.qpc < last - freq {
                break;
            }
            if f.chain == chain {
                n += 1;
                ms += f.ms;
            }
        }
        (ms > 0.0).then(|| n as f64 * 1000.0 / ms)
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        index: &mut HashMap<(u32, String), usize>,
        pid: u32,
        swap: &str,
        api: &str,
        qpc: i64,
        ms: f64,
        gpu: f32,
    ) {
        let key = (pid, swap.to_string());
        let chain = match index.get(&key) {
            Some(&c) => c,
            None => {
                let c = self.apis.len();
                self.apis.push(api.to_string());
                self.counts.push(0);
                index.insert(key, c);
                c
            }
        };
        self.counts[chain] += 1;
        self.list.push(Frame {
            chain,
            qpc,
            ms,
            gpu,
        });
    }
}

/// Номера нужных колонок CSV.
struct Columns {
    pid: usize,
    swap: usize,
    api: usize,
    qpc: usize,
    ms: usize,
    gpu: Option<usize>,
}

impl Columns {
    fn parse(header: &str) -> Option<Self> {
        let names: Vec<&str> = header.split(',').map(str::trim).collect();
        let find = |alts: &[&str]| {
            names
                .iter()
                .position(|n| alts.iter().any(|a| n.eq_ignore_ascii_case(a)))
        };
        Some(Self {
            pid: find(&["ProcessID"])?,
            swap: find(&["SwapChainAddress"])?,
            api: find(&["PresentRuntime", "Runtime"])?,
            qpc: find(&["TimeInQPC"])?,
            ms: find(&["MsBetweenPresents"])?,
            gpu: find(&["MsGPUBusy"]),
        })
    }
}

fn read_frames(out: ChildStdout, frames: Arc<Mutex<Frames>>) {
    let mut lines = BufReader::new(out).lines().map_while(Result::ok);
    // Первая строка с запятыми — заголовок CSV.
    let cols = loop {
        let Some(line) = lines.next() else { return };
        if !line.contains(',') {
            continue;
        }
        match Columns::parse(&line) {
            Some(c) => break c,
            None => {
                frames.lock().unwrap().bad_format = true;
                return;
            }
        }
    };
    let mut index = HashMap::new();
    for line in lines {
        let f: Vec<&str> = line.split(',').collect();
        let get = |i: usize| f.get(i).copied().unwrap_or("").trim();
        let (Ok(pid), Ok(qpc), Ok(ms)) = (
            get(cols.pid).parse::<u32>(),
            get(cols.qpc).parse::<i64>(),
            get(cols.ms).parse::<f64>(),
        ) else {
            continue;
        };
        let gpu = cols
            .gpu
            .and_then(|i| get(i).parse::<f32>().ok())
            .unwrap_or(-1.0);
        if ms > 0.0 {
            frames.lock().unwrap().push(
                &mut index,
                pid,
                get(cols.swap),
                get(cols.api),
                qpc,
                ms,
                gpu,
            );
        }
    }
}

/// Сколько секунд засчитано: время с активным окном игры минус «успокоение» после Alt+Tab.
fn counted(spans: &[(i64, i64)], open: Option<(i64, i64)>, settle: i64, freq: i64) -> f64 {
    let ticks: i64 = spans
        .iter()
        .copied()
        .chain(open)
        .map(|(s, e)| (e - s - settle).max(0))
        .sum();
    ticks as f64 / freq as f64
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let idx = ((sorted.len() as f64 * p).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[idx]
}

struct Summary {
    frames: u32,
    avg: f64,
    low1: f64,
    seconds: f64,
    api: String,
    gpu_share: Option<f64>,
}

fn summarize(f: &Frames, spans: &[(i64, i64)], settle: i64, freq: i64) -> Result<Summary, String> {
    let inside = |q: i64| spans.iter().any(|&(s, e)| q >= s + settle && q <= e);
    let mut counts = vec![0usize; f.apis.len()];
    for fr in f.list.iter().filter(|fr| inside(fr.qpc)) {
        counts[fr.chain] += 1;
    }
    let chain = counts
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| **c)
        .map(|(i, _)| i);
    let picked: Vec<&Frame> = match chain {
        Some(c) => f
            .list
            .iter()
            .filter(|fr| fr.chain == c && inside(fr.qpc))
            .collect(),
        None => Vec::new(),
    };
    let mut ms: Vec<f64> = picked.iter().map(|fr| fr.ms).collect();
    // Доля работы видеокарты — по кадрам, где PresentMon её знает.
    let (gpu_ms, gpu_frame_ms) = picked
        .iter()
        .filter(|fr| fr.gpu >= 0.0)
        .fold((0f64, 0f64), |(g, t), fr| (g + fr.gpu as f64, t + fr.ms));
    let gpu_share = (gpu_frame_ms > 0.0
        && picked.iter().filter(|fr| fr.gpu >= 0.0).count() * 2 >= picked.len())
    .then(|| (gpu_ms / gpu_frame_ms).clamp(0.0, 1.0));
    if ms.len() < MIN_FRAMES {
        return Err(crate::trf!(
            "Слишком мало кадров ({n}) — игра точно была на экране?",
            n = ms.len()
        ));
    }
    let total_ms: f64 = ms.iter().sum();
    ms.sort_by(f64::total_cmp);
    Ok(Summary {
        frames: ms.len() as u32,
        avg: ms.len() as f64 * 1000.0 / total_ms,
        low1: 1000.0 / percentile(&ms, 0.99),
        seconds: counted(spans, None, settle, freq),
        api: chain.map(|c| f.apis[c].clone()).unwrap_or_default(),
        gpu_share,
    })
}

// ---------- сам замер ----------

/// Процесс, который рисует кадры. У FiveM это не `FiveM.exe`, а `FiveM_b<сборка>_GTAProcess.exe`.
fn frames_process(app: &AppHandle, key: &str) -> String {
    if key == "fivem"
        && let Ok(running) = crate::processes::running_keys(app)
        && let Some(k) = running.into_iter().find(|k| {
            k.starts_with("fivem_") && (k.contains("gtaprocess") || k.contains("gameprocess"))
        })
    {
        return k;
    }
    key.to_string()
}

fn measure(
    app: &AppHandle,
    exe_path: &Path,
    key: &str,
    name: &str,
    game_mode: bool,
    total: u32,
    cancel: &AtomicBool,
) -> Result<Option<Benchmark>, String> {
    // Какие настройки игры стоят — до начала: во время замера игрок может их поменять.
    let preset = crate::games::preset_now(key);
    let mut pm = PresentMon::spawn(
        exe_path,
        &format!("{}.exe", frames_process(app, key)),
        total * 4 + 120,
    )?;
    let frames = Arc::new(Mutex::new(Frames::default()));
    let reader = {
        let out = pm.0.stdout.take().ok_or(tr("нет вывода PresentMon"))?;
        let f = frames.clone();
        thread::spawn(move || read_frames(out, f))
    };
    let errors = {
        let mut err = pm.0.stderr.take().ok_or(tr("нет вывода PresentMon"))?;
        thread::spawn(move || {
            let mut s = String::new();
            let _ = err.read_to_string(&mut s);
            s
        })
    };

    let freq = winutil::qpc_freq();
    let settle = (SETTLE_SECS * freq as f64) as i64;
    // Отрезки времени, когда окно игры было активно.
    let mut spans: Vec<(i64, i64)> = Vec::new();
    let mut open: Option<i64> = None;
    let mut beeped = false;
    let mut tick = 0u32;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if let Ok(Some(code)) = pm.0.try_wait() {
            let text = errors.join().unwrap_or_default();
            return Err(presentmon_error(&text, code.code()));
        }
        let gm = app.state::<GameMode>();
        if gm.running_game().map(|g| g.0).as_deref() != Some(key) {
            return Err(crate::trf!("{name}: игра закрылась до конца замера", name));
        }
        if gm.is_active() != game_mode || gm.is_busy() {
            return Err(tr("Во время замера переключился игровой режим — такой замер не сравнить. Запусти заново.").into());
        }

        let now = winutil::qpc_now();
        let focused = winutil::foreground_key().as_deref() == Some(key);
        match (focused, open) {
            (true, None) => open = Some(now),
            (false, Some(s)) => {
                spans.push((s, now));
                open = None;
            }
            _ => {}
        }
        let done = counted(&spans, open.map(|s| (s, now)), settle, freq);
        let (fps, bad) = {
            let f = frames.lock().unwrap();
            (f.live_fps(freq), f.bad_format)
        };
        if bad {
            return Err(tr("PresentMon выдал данные в незнакомом формате").into());
        }
        let recording = open.is_some() || !spans.is_empty();
        if recording && !beeped {
            winutil::beep(false);
            beeped = true;
        }
        if done >= NO_FRAMES_SECS && fps.is_none() {
            return Err(crate::trf!(
                "PresentMon не видит кадров {name}. Игра точно на экране?",
                name
            ));
        }

        let finished = done >= total as f64;
        update_run(app, |r| {
            r.phase = if recording { "recording" } else { "waiting" };
            r.done = done.min(total as f64);
            r.fps = fps.map(round1);
        });
        if tick.is_multiple_of(2) || finished {
            notify(app);
        }
        tick += 1;
        if finished {
            if let Some(s) = open.take() {
                spans.push((s, now));
            }
            break;
        }
        thread::sleep(TICK);
    }

    update_run(app, |r| r.phase = "finishing");
    notify(app);
    thread::sleep(TAIL);
    drop(pm);
    let _ = reader.join();

    let s = summarize(&frames.lock().unwrap(), &spans, settle, freq)?;
    winutil::beep(true);
    Ok(Some(Benchmark {
        at: now_ms(),
        game_key: key.to_string(),
        game_name: name.to_string(),
        game_mode,
        seconds: round1(s.seconds),
        frames: s.frames,
        avg_fps: round1(s.avg),
        low1_fps: round1(s.low1),
        api: s.api,
        gpu_share: s.gpu_share.map(|v| (v * 100.0).round() / 100.0),
        preset,
    }))
}

/// Последний сохранённый замер игры.
pub fn latest(app: &AppHandle, game_key: &str) -> Option<Benchmark> {
    let st = app.state::<FpsState>();
    let i = st.inner.lock().unwrap();
    i.results
        .iter()
        .rev()
        .find(|b| b.game_key == game_key)
        .cloned()
}

// ---------- команды ----------

#[tauri::command]
pub fn fps_status(app: AppHandle) -> FpsStatus {
    status(&app)
}

#[tauri::command]
pub fn fps_start(app: AppHandle, seconds: u32) -> Result<FpsStatus, String> {
    let exe_path = presentmon().ok_or(tr(
        "Не найден PresentMon (presentmon.exe рядом с программой) — переустанови UpFPS",
    ))?;
    if !winutil::is_elevated() {
        return Err(tr(
            "Для замера нужны права администратора — запусти UpFPS от имени администратора",
        )
        .into());
    }
    let gm = app.state::<GameMode>();
    let (key, name) = gm
        .running_game()
        .ok_or(tr("Сначала запусти игру из списка"))?;
    if gm.is_busy() {
        return Err(tr("Игровой режим сейчас переключается — подожди пару секунд").into());
    }
    let game_mode = gm.is_active();
    let total = seconds.clamp(10, 600);
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let st = app.state::<FpsState>();
        let mut i = st.inner.lock().unwrap();
        if i.run.is_some() {
            return Err(tr("Замер уже идёт").into());
        }
        i.error = None;
        i.cancel = Some(cancel.clone());
        i.run = Some(RunView {
            phase: "starting",
            game_name: name.clone(),
            game_mode,
            done: 0.0,
            total,
            fps: None,
        });
    }

    let h = app.clone();
    thread::spawn(move || {
        let res = measure(&h, &exe_path, &key, &name, game_mode, total, &cancel);
        {
            let st = h.state::<FpsState>();
            let mut i = st.inner.lock().unwrap();
            i.run = None;
            i.cancel = None;
            match res {
                Ok(Some(b)) => {
                    i.results.push(b);
                    let extra = i.results.len().saturating_sub(KEEP);
                    i.results.drain(..extra);
                    st.save(&i.results);
                }
                Ok(None) => {}
                Err(e) => i.error = Some(e),
            }
        }
        notify(&h);
    });
    notify(&app);
    Ok(status(&app))
}

#[tauri::command]
pub fn fps_cancel(app: AppHandle) -> FpsStatus {
    if let Some(c) = app
        .state::<FpsState>()
        .inner
        .lock()
        .unwrap()
        .cancel
        .as_ref()
    {
        c.store(true, Ordering::Relaxed);
    }
    status(&app)
}

/// Удаляет замер по его `at`.
#[tauri::command]
pub fn fps_forget(app: AppHandle, at: u64) -> FpsStatus {
    {
        let st = app.state::<FpsState>();
        let mut i = st.inner.lock().unwrap();
        i.results.retain(|b| b.at != at);
        st.save(&i.results);
    }
    notify(&app);
    status(&app)
}

// ---------- карточка «до и после», чтобы поделиться ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcInfo {
    gpu: Option<String>,
    cpu: Option<String>,
    width: u32,
    height: u32,
    hz: u32,
}

/// Видеокарта, процессор и экран — подпись на карточке.
#[tauri::command]
pub async fn fps_pc() -> Result<PcInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let hw = crate::hardware::detect(None);
        let d = hw.display.as_ref();
        PcInfo {
            gpu: hw.gpu.as_ref().map(|g| g.name.clone()),
            cpu: hw.cpu.clone(),
            width: d.map_or(0, |d| d.width),
            height: d.map_or(0, |d| d.height),
            hz: d.map_or(0, |d| d.hz),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Имя файла без лишних знаков: латиница, цифры, `-`, `_`, `.`.
fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    let s = s.trim_matches('.').to_string();
    if s.is_empty() {
        "UpFPS.png".into()
    } else if s.to_ascii_lowercase().ends_with(".png") {
        s
    } else {
        format!("{s}.png")
    }
}

/// Картинка для буфера обмена (CF_DIB): 24 бита, строки снизу вверх, каждая выровнена на 4 байта.
fn dib24(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let stride = (w as usize * 3 + 3) & !3;
    let size = stride * h as usize;
    let mut out = Vec::with_capacity(40 + size);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes()); // > 0 — снизу вверх, так понимают все программы
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&24u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // разрешение и палитра
    for y in (0..h as usize).rev() {
        let row = &rgba[y * w as usize * 4..(y + 1) * w as usize * 4];
        for px in row.as_chunks::<4>().0 {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(out.len() + stride - w as usize * 3, 0);
    }
    out
}

/// Кладёт картинку карточки (PNG в теле запроса) в буфер обмена — и как картинку (CF_DIB), и как PNG:
/// Discord и Telegram вставляют её по Ctrl+V. Через Windows, а не браузер: WebView может не дать
/// странице доступ к буферу.
#[tauri::command]
pub fn fps_card_copy(
    window: tauri::WebviewWindow,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    const CF_DIB: u32 = 8;
    let png = card_png(&request)?;
    let png = png.as_slice();
    let img = tauri::image::Image::from_bytes(png)
        .map_err(|e| crate::trf!("картинка не читается: {e}", e))?;
    let dib = dib24(img.rgba(), img.width(), img.height());
    let png_name: Vec<u16> = "PNG".encode_utf16().chain([0]).collect();
    let hwnd = window
        .hwnd()
        .map(|h| h.0 as _)
        .unwrap_or(std::ptr::null_mut());
    // SAFETY: обычная работа с буфером обмена Windows: память из GlobalAlloc после SetClipboardData
    // принадлежит системе; если SetClipboardData не взял её — освобождаем сами.
    unsafe {
        let png_format = RegisterClipboardFormatW(png_name.as_ptr());
        // Буфер может держать другая программа — пробуем несколько раз.
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(hwnd) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if !opened {
            return Err(tr("буфер обмена занят другой программой — попробуй ещё раз").into());
        }
        EmptyClipboard();
        let mut ok = true;
        for (format, data) in [(CF_DIB, dib.as_slice()), (png_format, png)] {
            if format == 0 {
                continue;
            }
            let mem = GlobalAlloc(GMEM_MOVEABLE, data.len());
            if mem.is_null() {
                ok = false;
                continue;
            }
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() {
                GlobalFree(mem);
                ok = false;
                continue;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            GlobalUnlock(mem);
            if SetClipboardData(format, mem).is_null() {
                GlobalFree(mem);
                ok = false;
            }
        }
        CloseClipboard();
        if ok {
            Ok(())
        } else {
            Err(tr("не удалось положить картинку в буфер обмена").into())
        }
    }
}

/// PNG карточки из тела запроса. Обычно приходит как есть (Raw); если WebView отправил запрос
/// запасным путём (postMessage), байты приходят JSON-массивом чисел — принимаем и так.
fn card_png(request: &tauri::ipc::Request<'_>) -> Result<Vec<u8>, String> {
    let png = match request.body() {
        tauri::ipc::InvokeBody::Raw(b) => b.clone(),
        tauri::ipc::InvokeBody::Json(serde_json::Value::Array(a)) => a
            .iter()
            .map(|v| v.as_u64().and_then(|n| u8::try_from(n).ok()))
            .collect::<Option<Vec<u8>>>()
            .ok_or(tr("нет картинки"))?,
        _ => return Err(tr("нет картинки").into()),
    };
    if !png.starts_with(b"\x89PNG") {
        return Err(tr("это не PNG").into());
    }
    Ok(png)
}

/// Сохраняет картинку карточки (PNG в теле запроса) в «Изображения\UpFPS», а если туда нельзя
/// (папку охраняет Защитник Windows или её нет) — в «Загрузки\UpFPS». Возвращает путь.
#[tauri::command]
pub fn fps_card_save(request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let png = card_png(&request)?;
    let name = request
        .headers()
        .get("x-name")
        .and_then(|v| v.to_str().ok())
        .map_or_else(|| "UpFPS.png".to_string(), safe_name);
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let dirs = [
        crate::games::pictures().or_else(|| home.as_ref().map(|h| h.join("Pictures"))),
        crate::games::downloads().or_else(|| home.as_ref().map(|h| h.join("Downloads"))),
    ];
    let mut last = tr("не нашёл папку «Изображения»").to_string();
    for dir in dirs.into_iter().flatten() {
        let dir = dir.join("UpFPS");
        let path = dir.join(&name);
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &png)) {
            Ok(()) => return Ok(path.to_string_lossy().into_owned()),
            Err(e) => last = crate::trf!("не удалось сохранить: {e}", e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_bitmap() {
        // 2×2: красный, зелёный / синий, белый. Строка 2×3 = 6 байт → выровнена до 8.
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let d = dib24(&rgba, 2, 2);
        assert_eq!(d.len(), 40 + 16);
        assert_eq!(&d[4..8], &2i32.to_le_bytes());
        assert_eq!(&d[14..16], &24u16.to_le_bytes());
        // Первая строка в файле — нижняя (синий, белый), цвета в порядке BGR.
        assert_eq!(&d[40..48], &[255, 0, 0, 255, 255, 255, 0, 0]);
        assert_eq!(&d[48..56], &[0, 0, 255, 0, 255, 0, 0, 0]);
    }

    #[test]
    fn card_file_names() {
        assert_eq!(
            safe_name("UpFPS-cs2-20261213-1530.png"),
            "UpFPS-cs2-20261213-1530.png"
        );
        assert_eq!(safe_name(r"..\..\evil"), "evil.png");
        assert_eq!(safe_name("Ведьмак"), "UpFPS.png");
    }

    const FREQ: i64 = 10_000_000;

    /// Ровные кадры по `ms` миллисекунд с момента `from` (в секундах) до `to`.
    fn steady(
        f: &mut Frames,
        index: &mut HashMap<(u32, String), usize>,
        pid: u32,
        from: f64,
        to: f64,
        ms: f64,
    ) {
        let mut t = from * 1000.0;
        while t < to * 1000.0 {
            t += ms;
            f.push(
                index,
                pid,
                "0x1",
                "DXGI",
                (t / 1000.0 * FREQ as f64) as i64,
                ms,
                -1.0,
            );
        }
    }

    #[test]
    fn header_from_presentmon() {
        let h = "Application,ProcessID,SwapChainAddress,PresentRuntime,SyncInterval,PresentFlags,TimeInQPC,\
                 MsBetweenSimulationStart,MsBetweenPresents,MsInPresentAPI,MsRenderPresentLatency,CPUStartQPC";
        let c = Columns::parse(h).expect("колонки");
        assert_eq!(
            (c.pid, c.swap, c.api, c.qpc, c.ms, c.gpu),
            (1, 2, 3, 6, 8, None)
        );
        let c = Columns::parse(&format!("{h},MsGPUBusy")).expect("колонки");
        assert_eq!(c.gpu, Some(12));
        assert!(Columns::parse("Application,ProcessID").is_none());
    }

    #[test]
    fn percentile_takes_slow_tail() {
        let mut v: Vec<f64> = (1..=100).map(f64::from).collect();
        v.sort_by(f64::total_cmp);
        assert_eq!(percentile(&v, 0.99), 99.0);
        assert_eq!(percentile(&[5.0], 0.99), 5.0);
    }

    #[test]
    fn counts_only_focused_time() {
        // 0–10 с в игре, 10–20 с свёрнута, 20–25 с снова в игре.
        let spans = [(0, 10 * FREQ), (20 * FREQ, 25 * FREQ)];
        assert!((counted(&spans, None, FREQ, FREQ) - 13.0).abs() < 1e-9);
        assert!((counted(&[], Some((0, FREQ / 2)), FREQ, FREQ)).abs() < 1e-9);
    }

    #[test]
    fn summary_is_honest() {
        let mut f = Frames::default();
        let mut idx = HashMap::new();
        // Игра: 200 FPS, но во время Alt+Tab (10–20 с) — 30 FPS; это не считается.
        steady(&mut f, &mut idx, 7, 0.0, 10.0, 5.0);
        steady(&mut f, &mut idx, 7, 10.0, 20.0, 33.3);
        steady(&mut f, &mut idx, 7, 20.0, 30.0, 5.0);
        // Лаунчер рядом рисует 60 FPS — основная цепочка всё равно игра.
        steady(&mut f, &mut idx, 9, 0.0, 30.0, 16.7);
        let spans = [(0, 10 * FREQ), (20 * FREQ, 30 * FREQ)];
        let s = summarize(&f, &spans, FREQ, FREQ).expect("замер");
        assert!((s.avg - 200.0).abs() < 0.5, "avg {}", s.avg);
        assert!((s.low1 - 200.0).abs() < 0.5, "low {}", s.low1);
        assert!((s.seconds - 18.0).abs() < 1e-9);
        assert_eq!(s.api, "DXGI");
    }

    #[test]
    fn stutters_lower_one_percent() {
        let mut f = Frames::default();
        let mut idx = HashMap::new();
        steady(&mut f, &mut idx, 7, 0.0, 10.0, 4.0);
        // Каждый 50-й кадр — рывок 25 мс (2% кадров).
        for (i, fr) in f.list.iter_mut().enumerate() {
            if i % 50 == 0 {
                fr.ms = 25.0;
            }
        }
        let s = summarize(&f, &[(0, 10 * FREQ)], 0, FREQ).expect("замер");
        assert!(s.low1 < 41.0, "1% low {}", s.low1);
        assert!(s.avg > 200.0 && s.avg < 250.0, "avg {}", s.avg);
    }

    #[test]
    fn gpu_share_shows_the_bottleneck() {
        let mut f = Frames::default();
        let mut idx = HashMap::new();
        steady(&mut f, &mut idx, 7, 0.0, 5.0, 4.0);
        for fr in f.list.iter_mut() {
            fr.gpu = 1.0; // видеокарта работает 1 мс из 4 — упор в процессор
        }
        let s = summarize(&f, &[(0, 5 * FREQ)], 0, FREQ).expect("замер");
        assert!((s.gpu_share.unwrap() - 0.25).abs() < 1e-6);
        // Без данных о видеокарте доли нет.
        let mut f = Frames::default();
        steady(&mut f, &mut idx, 8, 0.0, 5.0, 4.0);
        assert!(
            summarize(&f, &[(0, 5 * FREQ)], 0, FREQ)
                .unwrap()
                .gpu_share
                .is_none()
        );
    }

    #[test]
    fn too_few_frames_is_an_error() {
        let mut f = Frames::default();
        let mut idx = HashMap::new();
        steady(&mut f, &mut idx, 7, 0.0, 1.0, 10.0);
        assert!(summarize(&f, &[(0, FREQ)], 0, FREQ).is_err());
    }

    /// Запуск от администратора: `upfps_lib-….exe fps::tests::live_presentmon --ignored --nocapture`.
    /// Цель — переменная UPFPS_PM_TARGET (по умолчанию dwm.exe).
    #[test]
    #[ignore = "нужны права администратора: 10 с пишет кадры через PresentMon"]
    fn live_presentmon() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("binaries/presentmon-x86_64-pc-windows-msvc.exe");
        let target = std::env::var("UPFPS_PM_TARGET").unwrap_or_else(|_| "dwm.exe".into());
        let mut pm = PresentMon::spawn(&exe, &target, 60).expect("запуск PresentMon");
        let frames = Arc::new(Mutex::new(Frames::default()));
        let out = pm.0.stdout.take().unwrap();
        let shared = frames.clone();
        let reader = thread::spawn(move || read_frames(out, shared));
        let freq = winutil::qpc_freq();
        let start = winutil::qpc_now();
        for _ in 0..5 {
            thread::sleep(Duration::from_secs(2));
            println!("сейчас: {:?} FPS", frames.lock().unwrap().live_fps(freq));
        }
        let end = winutil::qpc_now();
        thread::sleep(TAIL);
        drop(pm);
        reader.join().unwrap();
        let f = frames.lock().unwrap();
        println!(
            "цепочек: {:?}, кадров всего: {}, формат ок: {}",
            f.apis,
            f.list.len(),
            !f.bad_format
        );
        match summarize(&f, &[(start, end)], 0, freq) {
            Ok(s) => println!(
                "итог: {:.1} FPS, 1% low {:.1}, {} кадров за {:.1} с, {}",
                s.avg, s.low1, s.frames, s.seconds, s.api
            ),
            Err(e) => println!("итог: {e}"),
        }
        let logman = format!("{}\\System32\\logman.exe", winutil::system_root());
        let q = Command::new(logman)
            .args(["query", SESSION, "-ets"])
            .output()
            .unwrap();
        println!(
            "сессия после остановки: {}",
            String::from_utf8_lossy(&q.stdout)
                .lines()
                .last()
                .unwrap_or("")
                .trim()
        );
        assert!(!f.list.is_empty(), "PresentMon не прислал ни одного кадра");
    }

    #[test]
    fn live_fps_uses_last_second() {
        let mut f = Frames::default();
        let mut idx = HashMap::new();
        steady(&mut f, &mut idx, 7, 0.0, 5.0, 10.0);
        steady(&mut f, &mut idx, 7, 5.0, 7.0, 4.0);
        let fps = f.live_fps(FREQ).expect("fps");
        assert!((fps - 250.0).abs() < 1.0, "fps {fps}");
    }
}
