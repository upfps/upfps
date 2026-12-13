//! Подсветка через OpenRGB 1.1 — свободную программу (GPL-2.0), которая лежит рядом с UpFPS
//! в папке `openrgb`. OpenRGB запускаем только когда нужна подсветка: скрыто, как сервер на
//! 127.0.0.1, и говорим с ним по его открытому протоколу (OpenRGB SDK, версия 4).
//! Через 3 минуты без дела закрываем.
//!
//! Цвета в память устройств не записываем. Выбор хранится в `rgb.json` и ставится заново при
//! запуске UpFPS. «Вернуть как было» — UpFPS перестаёт задавать подсветку, а прежняя (её
//! хранит само устройство или фирменная программа) возвращается после перезагрузки ПК.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::i18n::tr;
use crate::winutil;

/// Версия протокола OpenRGB SDK, которую понимаем (сервер 1.1 умеет 6 и подстраивается).
const PROTOCOL: u32 = 4;
/// Сколько держим OpenRGB запущенным после последнего действия.
const IDLE_STOP: Duration = Duration::from_secs(180);
/// Через сколько после запуска UpFPS ставим сохранённую подсветку (пусть Windows загрузится).
const START_DELAY: Duration = Duration::from_secs(15);

const REQ_COUNT: u32 = 0;
const REQ_DATA: u32 = 1;
const REQ_PROTOCOL: u32 = 40;
const SET_CLIENT_NAME: u32 = 50;
const RESIZE_ZONE: u32 = 1000;
const UPDATE_LEDS: u32 = 1050;
const UPDATE_MODE: u32 = 1101;

const FLAG_PER_LED_COLOR: u32 = 32;
const COLOR_MODE_PER_LED: u32 = 1;
const COLOR_MODE_SPECIFIC: u32 = 2;

/// Сколько светодиодов считать на разъёме ARGB, если OpenRGB не знает (размер 0). Лишние данные лента
/// просто не получит; а с нулём цвет «напрямую» на разъём не уходит вовсе.
const ARGB_LEDS: u32 = 120;

/// Служба Armoury Crate, которая держит подсветку плат ASUS и сразу возвращает свои цвета.
const ASUS_SERVICE: &str = "LightingService";

// ---------- данные протокола ----------

/// Режим подсветки, как его описывает OpenRGB. Отправляем обратно целиком, меняя только цвета.
#[derive(Clone, Debug, PartialEq, Default)]
struct Mode {
    name: String,
    value: i32,
    flags: u32,
    speed_min: u32,
    speed_max: u32,
    brightness_min: u32,
    brightness_max: u32,
    colors_min: u32,
    colors_max: u32,
    speed: u32,
    brightness: u32,
    direction: u32,
    color_mode: u32,
    colors: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Default)]
struct Controller {
    kind: i32,
    name: String,
    vendor: String,
    location: String,
    modes: Vec<Mode>,
    zones: Vec<Zone>,
    leds: usize,
    /// Мы задали размер разъёмам ARGB: такие устройства красим «напрямую» по светодиодам —
    /// так проверено на плате ASUS (Aura USB), а встроенный режим «Static» на разъёмах — нет.
    argb: bool,
}

/// Зона устройства. У разъёмов ARGB на плате OpenRGB не знает, сколько светодиодов подключено:
/// размер 0 — и цвет «напрямую» им некуда слать.
#[derive(Debug, Clone, PartialEq)]
struct Zone {
    name: String,
    /// 0 — один светодиод, 1 — линейка, 2 — матрица.
    kind: i32,
    min: u32,
    max: u32,
    size: u32,
}

struct Rd<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self
            .b
            .get(self.i..self.i + n)
            .ok_or(tr("OpenRGB прислал неполные данные об устройстве"))?;
        self.i += n;
        Ok(s)
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    /// Строка: длина (u16, вместе с нулём в конце) и байты.
    fn str(&mut self) -> Result<String, String> {
        let n = self.u16()? as usize;
        let b = self.take(n)?;
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        Ok(String::from_utf8_lossy(&b[..end]).trim().to_string())
    }
    fn colors(&mut self) -> Result<Vec<u32>, String> {
        let n = self.u16()? as usize;
        (0..n).map(|_| self.u32()).collect()
    }
}

fn parse_mode(r: &mut Rd) -> Result<Mode, String> {
    Ok(Mode {
        name: r.str()?,
        value: r.i32()?,
        flags: r.u32()?,
        speed_min: r.u32()?,
        speed_max: r.u32()?,
        brightness_min: r.u32()?,
        brightness_max: r.u32()?,
        colors_min: r.u32()?,
        colors_max: r.u32()?,
        speed: r.u32()?,
        brightness: r.u32()?,
        direction: r.u32()?,
        color_mode: r.u32()?,
        colors: r.colors()?,
    })
}

/// Описание устройства (ответ на REQUEST_CONTROLLER_DATA, протокол 4).
fn parse_controller(b: &[u8]) -> Result<Controller, String> {
    let mut r = Rd { b, i: 0 };
    r.u32()?; // размер
    let kind = r.i32()?;
    let name = r.str()?;
    let vendor = r.str()?;
    let _description = r.str()?;
    let _version = r.str()?;
    let _serial = r.str()?;
    let location = r.str()?;
    let n_modes = r.u16()?;
    let _active = r.i32()?;
    let modes = (0..n_modes)
        .map(|_| parse_mode(&mut r))
        .collect::<Result<Vec<_>, _>>()?;
    let mut zones = Vec::new();
    for _ in 0..r.u16()? {
        let name = r.str()?;
        let kind = r.i32()?;
        let (min, max, size) = (r.u32()?, r.u32()?, r.u32()?);
        zones.push(Zone {
            name,
            kind,
            min,
            max,
            size,
        });
        let matrix = r.u16()? as usize;
        r.take(matrix)?;
        for _ in 0..r.u16()? {
            r.str()?;
            r.i32()?;
            r.u32()?;
            r.u32()?;
        }
    }
    let leds = r.u16()? as usize;
    for _ in 0..leds {
        r.str()?;
        r.u32()?;
    }
    Ok(Controller {
        kind,
        name,
        vendor,
        location,
        modes,
        zones,
        leds,
        argb: false,
    })
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    out.extend(((s.len() + 1) as u16).to_le_bytes());
    out.extend(s.as_bytes());
    out.push(0);
}

fn mode_bytes(m: &Mode) -> Vec<u8> {
    let mut o = Vec::new();
    put_str(&mut o, &m.name);
    o.extend(m.value.to_le_bytes());
    for v in [
        m.flags,
        m.speed_min,
        m.speed_max,
        m.brightness_min,
        m.brightness_max,
        m.colors_min,
        m.colors_max,
        m.speed,
        m.brightness,
        m.direction,
        m.color_mode,
    ] {
        o.extend(v.to_le_bytes());
    }
    o.extend((m.colors.len() as u16).to_le_bytes());
    for c in &m.colors {
        o.extend(c.to_le_bytes());
    }
    o
}

/// Данные UPDATEMODE: размер (вместе с собой), номер режима, режим.
fn update_mode_data(idx: usize, m: &Mode) -> Vec<u8> {
    let body = mode_bytes(m);
    let mut o = Vec::with_capacity(8 + body.len());
    o.extend(((8 + body.len()) as u32).to_le_bytes());
    o.extend((idx as i32).to_le_bytes());
    o.extend(body);
    o
}

/// Данные UPDATELEDS: размер (вместе с собой), число цветов, цвета.
fn update_leds_data(colors: &[u32]) -> Vec<u8> {
    let mut o = Vec::with_capacity(6 + 4 * colors.len());
    o.extend(((6 + 4 * colors.len()) as u32).to_le_bytes());
    o.extend((colors.len() as u16).to_le_bytes());
    for c in colors {
        o.extend(c.to_le_bytes());
    }
    o
}

// ---------- эффекты ----------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Один цвет.
    Static,
    Breathing,
    Rainbow,
    Off,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Choice {
    pub effect: Effect,
    /// «#rrggbb».
    pub color: String,
}

/// «#B8F34A» → цвет OpenRGB (0x00BBGGRR).
fn rgb_color(hex: &str) -> Option<u32> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    let (r, g, b) = (v >> 16 & 0xFF, v >> 8 & 0xFF, v & 0xFF);
    Some(r | g << 8 | b << 16)
}

/// Цвет для светодиодов. Экран показывает цвета с гаммой sRGB, а яркость светодиода растёт с числом линейно:
/// без поправки средние тона выходят блёклыми и белёсыми (лаймовый — почти белый). Переводим в линейную яркость,
/// как делают библиотеки светодиодных лент (таблицы гаммы 2.2–2.8). Чистые цвета (FF0000) не меняются.
fn led_color(hex: &str) -> Option<u32> {
    let c = rgb_color(hex)?;
    let lin = |v: u32| -> u32 {
        let x = (v as f64 / 255.0).powf(2.2) * 255.0;
        if v > 0 { x.round().max(1.0) as u32 } else { 0 }
    };
    Some(lin(c & 0xFF) | lin(c >> 8 & 0xFF) << 8 | lin(c >> 16 & 0xFF) << 16)
}

fn find(modes: &[Mode], names: &[&str]) -> Option<usize> {
    names
        .iter()
        .find_map(|n| modes.iter().position(|m| m.name.eq_ignore_ascii_case(n)))
}

/// Режим «прямого управления»: каждому светодиоду свой цвет.
fn direct(c: &Controller) -> Option<usize> {
    if c.leds == 0 {
        return None;
    }
    find(&c.modes, &["Direct"]).or_else(|| {
        c.modes
            .iter()
            .position(|m| m.flags & FLAG_PER_LED_COLOR != 0 && m.color_mode == COLOR_MODE_PER_LED)
    })
}

fn static_mode(c: &Controller) -> Option<usize> {
    find(&c.modes, &["Static"]).filter(|&i| c.modes[i].color_mode == COLOR_MODE_SPECIFIC)
}

const RAINBOW: [&str; 8] = [
    "Spectrum Cycle",
    "Rainbow",
    "Rainbow Wave",
    "Color Cycle",
    "Cycle",
    "Spectrum",
    "Wave",
    "Color Wave",
];

fn effects(c: &Controller) -> Vec<Effect> {
    let mut e = Vec::new();
    if static_mode(c).is_some() || direct(c).is_some() {
        e.push(Effect::Static);
    }
    if find(&c.modes, &["Breathing"]).is_some() {
        e.push(Effect::Breathing);
    }
    if find(&c.modes, &RAINBOW).is_some() {
        e.push(Effect::Rainbow);
    }
    if find(&c.modes, &["Off"]).is_some() || direct(c).is_some() {
        e.push(Effect::Off);
    }
    e
}

#[derive(Debug, PartialEq)]
enum Cmd {
    Mode(usize, Mode),
    Leds(Vec<u32>),
}

fn with_color(m: &Mode, color: u32) -> Mode {
    let mut m = m.clone();
    if m.color_mode == COLOR_MODE_SPECIFIC {
        m.colors = vec![color; m.colors_min.max(1) as usize];
    }
    m
}

/// Что отправить устройству, чтобы получить эффект. `None` — устройство так не умеет.
fn plan(c: &Controller, effect: Effect, color: u32) -> Option<Vec<Cmd>> {
    let by_direct = |color: u32| {
        direct(c).map(|i| {
            vec![
                Cmd::Mode(i, c.modes[i].clone()),
                Cmd::Leds(vec![color; c.leds]),
            ]
        })
    };
    if c.argb && matches!(effect, Effect::Static | Effect::Off) {
        let color = if effect == Effect::Off { 0 } else { color };
        if let Some(cmds) = by_direct(color) {
            return Some(cmds);
        }
    }
    match effect {
        Effect::Static => match static_mode(c) {
            Some(i) => Some(vec![Cmd::Mode(i, with_color(&c.modes[i], color))]),
            None => by_direct(color),
        },
        Effect::Breathing => find(&c.modes, &["Breathing"])
            .map(|i| vec![Cmd::Mode(i, with_color(&c.modes[i], color))]),
        Effect::Rainbow => find(&c.modes, &RAINBOW).map(|i| vec![Cmd::Mode(i, c.modes[i].clone())]),
        Effect::Off => match find(&c.modes, &["Off"]) {
            Some(i) => Some(vec![Cmd::Mode(i, c.modes[i].clone())]),
            None => by_direct(0),
        },
    }
}

fn kind_str(t: i32) -> &'static str {
    match t {
        0 => "motherboard",
        1 => "ram",
        2 => "gpu",
        3 => "cooler",
        4 | 11 => "ledstrip",
        5 | 18 => "keyboard",
        6 => "mouse",
        7 => "mousemat",
        8 | 9 => "headset",
        10 => "gamepad",
        12 => "speaker",
        15 => "case",
        16 => "microphone",
        _ => "other",
    }
}

/// Устройство для интерфейса.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RgbDevice {
    /// Имя и место подключения: номер у OpenRGB от запуска к запуску может меняться.
    pub key: String,
    pub name: String,
    /// Имя, как у устройств с зарядом («Logitech G305») — чтобы показать их одной карточкой.
    pub short: String,
    pub vendor: String,
    pub kind: &'static str,
    pub effects: Vec<Effect>,
    pub choice: Option<Choice>,
}

fn device_key(c: &Controller) -> String {
    format!("{}|{}", c.name, c.location)
}

fn short_name(c: &Controller) -> String {
    if c.vendor.eq_ignore_ascii_case("logitech") {
        crate::devices::short_name(&c.name)
    } else {
        c.name.clone()
    }
}

// ---------- связь с OpenRGB ----------

struct Client {
    s: TcpStream,
}

impl Client {
    fn connect(port: u16, until: Instant) -> Result<Self, String> {
        let s = loop {
            match TcpStream::connect(("127.0.0.1", port)) {
                Ok(s) => break s,
                Err(_) if Instant::now() < until => std::thread::sleep(Duration::from_millis(200)),
                Err(_) => return Err(tr("OpenRGB не запустился").into()),
            }
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
        let _ = s.set_nodelay(true);
        let mut c = Self { s };
        c.send(0, REQ_PROTOCOL, &PROTOCOL.to_le_bytes())?;
        let server = c.recv(REQ_PROTOCOL)?;
        if server.len() < 4 || u32::from_le_bytes(server[..4].try_into().unwrap()) < PROTOCOL {
            return Err(tr("Версия OpenRGB слишком старая").into());
        }
        c.send(0, SET_CLIENT_NAME, b"UpFPS\0")?;
        Ok(c)
    }

    fn send(&mut self, dev: u32, id: u32, data: &[u8]) -> Result<(), String> {
        let mut p = Vec::with_capacity(16 + data.len());
        p.extend(b"ORGB");
        p.extend(dev.to_le_bytes());
        p.extend(id.to_le_bytes());
        p.extend((data.len() as u32).to_le_bytes());
        p.extend(data);
        self.s
            .write_all(&p)
            .map_err(|e| crate::trf!("связь с OpenRGB оборвалась: {e}", e))
    }

    /// Ждём ответ `want`; уведомления (например, «список устройств изменился») пропускаем.
    fn recv(&mut self, want: u32) -> Result<Vec<u8>, String> {
        loop {
            let mut h = [0u8; 16];
            self.s
                .read_exact(&mut h)
                .map_err(|e| crate::trf!("OpenRGB не ответил: {e}", e))?;
            if &h[..4] != b"ORGB" {
                return Err(tr("OpenRGB ответил что-то непонятное").into());
            }
            let id = u32::from_le_bytes(h[8..12].try_into().unwrap());
            let size = u32::from_le_bytes(h[12..16].try_into().unwrap()) as usize;
            if size > 16 << 20 {
                return Err(tr("OpenRGB прислал слишком большой ответ").into());
            }
            let mut data = vec![0u8; size];
            self.s
                .read_exact(&mut data)
                .map_err(|e| crate::trf!("OpenRGB не ответил: {e}", e))?;
            if id == want {
                return Ok(data);
            }
        }
    }

    fn count(&mut self) -> Result<u32, String> {
        self.send(0, REQ_COUNT, &[])?;
        let d = self.recv(REQ_COUNT)?;
        Ok(d.get(..4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .unwrap_or(0))
    }

    fn controller(&mut self, i: u32) -> Result<Controller, String> {
        self.send(i, REQ_DATA, &PROTOCOL.to_le_bytes())?;
        parse_controller(&self.recv(REQ_DATA)?)
    }

    fn run(&mut self, dev: u32, cmds: &[Cmd]) -> Result<(), String> {
        for c in cmds {
            match c {
                Cmd::Mode(i, m) => self.send(dev, UPDATE_MODE, &update_mode_data(*i, m))?,
                Cmd::Leds(colors) => self.send(dev, UPDATE_LEDS, &update_leds_data(colors))?,
            }
        }
        // Пустой запрос с ответом: так узнаём, что OpenRGB всё принял.
        self.count().map(|_| ())
    }
}

struct Server {
    child: Child,
    client: Client,
    controllers: Vec<Controller>,
}

impl Server {
    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn free_port() -> Option<u16> {
    TcpListener::bind(("127.0.0.1", 0))
        .ok()?
        .local_addr()
        .ok()
        .map(|a| a.port())
}

/// Запуск OpenRGB как сервера и ожидание, пока он найдёт устройства.
fn launch(exe: &Path, config: &Path) -> Result<Server, String> {
    let port = free_port().ok_or(tr("Не нашёл свободный порт для OpenRGB"))?;
    let _ = std::fs::create_dir_all(config);
    let mut child = Command::new(exe)
        .args([
            "--server",
            "--server-host",
            "127.0.0.1",
            "--server-port",
            &port.to_string(),
            "--noautoconnect",
            "--config",
        ])
        .arg(config)
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(winutil::CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| crate::trf!("Не удалось запустить OpenRGB: {e}", e))?;
    let mut client = match Client::connect(port, Instant::now() + Duration::from_secs(12)) {
        Ok(c) => c,
        Err(e) => {
            let _ = child.kill();
            return Err(e);
        }
    };
    // Устройства OpenRGB находит в фоне: ждём, пока их число перестанет меняться.
    let t0 = Instant::now();
    let (mut last, mut since) = (u32::MAX, t0);
    let n = loop {
        let n = match client.count() {
            Ok(n) => n,
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        };
        if n != last {
            (last, since) = (n, Instant::now());
        }
        let need = if n == 0 {
            Duration::from_secs(5)
        } else {
            Duration::from_secs(3)
        };
        if (since.elapsed() >= Duration::from_millis(2500) && t0.elapsed() >= need)
            || t0.elapsed() >= Duration::from_secs(15)
        {
            break n;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    let mut controllers = Vec::new();
    for i in 0..n {
        match client.controller(i) {
            Ok(c) => controllers.push(c),
            Err(e) => {
                let _ = child.kill();
                return Err(e);
            }
        }
    }
    for (i, c) in controllers.iter_mut().enumerate() {
        let empty: Vec<(usize, u32)> = c
            .zones
            .iter()
            .enumerate()
            .filter(|(_, z)| z.kind == 1 && z.size == 0 && z.max > 0)
            .map(|(n, z)| (n, z.max.min(ARGB_LEDS).max(z.min)))
            .collect();
        if empty.is_empty() {
            continue;
        }
        for (z, size) in empty {
            let _ = client.send(i as u32, RESIZE_ZONE, &resize_data(z, size));
        }
        if let Ok(mut fresh) = client.count().and_then(|_| client.controller(i as u32)) {
            fresh.argb = true;
            *c = fresh;
        }
    }
    Ok(Server {
        child,
        client,
        controllers,
    })
}

/// Данные RESIZEZONE: номер зоны и новый размер.
fn resize_data(zone: usize, size: u32) -> Vec<u8> {
    let mut o = (zone as i32).to_le_bytes().to_vec();
    o.extend((size as i32).to_le_bytes());
    o
}

// ---------- состояние ----------

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    /// Подсветку уже искали: дальше ищем сами при открытии раздела.
    scanned: bool,
    choices: BTreeMap<String, Choice>,
    /// Как запускалась служба подсветки ASUS до того, как UpFPS её отключил (`None` — не трогали).
    asus_start: Option<u32>,
}

#[derive(Serialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Scanning,
    Ready,
}

#[derive(Default)]
struct View {
    phase: Phase,
    devices: Vec<RgbDevice>,
    error: Option<String>,
    last_used: Option<Instant>,
}

pub struct RgbState {
    dir: PathBuf,
    view: Mutex<View>,
    /// Запущенный OpenRGB. Под этим замком идут все разговоры с ним — по одному.
    op: Mutex<Option<Server>>,
    saved: Mutex<Saved>,
}

impl RgbState {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app
            .path()
            .app_data_dir()
            .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"));
        let saved = std::fs::read_to_string(dir.join("rgb.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Self {
            dir,
            view: Mutex::default(),
            op: Mutex::default(),
            saved: Mutex::new(saved),
        }
    }

    fn store(&self) {
        let s = self.saved.lock().unwrap();
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(
            self.dir.join("rgb.json"),
            serde_json::to_string_pretty(&*s).unwrap_or_default(),
        );
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RgbStatus {
    phase: Phase,
    devices: Vec<RgbDevice>,
    error: Option<String>,
    /// Подсветку уже искали раньше.
    scanned: bool,
    /// OpenRGB есть рядом с программой.
    available: bool,
    /// UpFPS сейчас задаёт подсветку хотя бы одному устройству.
    changed: bool,
    /// Служба подсветки ASUS (Armoury Crate), если она есть.
    asus: Option<AsusService>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AsusService {
    running: bool,
    /// Убрана из автозапуска (тип запуска «Отключена»).
    disabled: bool,
    /// Убрал из автозапуска UpFPS — можно вернуть как было.
    off_by_us: bool,
}

fn openrgb_exe(app: &AppHandle) -> Option<PathBuf> {
    let p = app
        .path()
        .resource_dir()
        .ok()?
        .join("openrgb")
        .join("OpenRGB.exe");
    p.exists().then_some(p)
}

fn status(app: &AppHandle) -> RgbStatus {
    let st = app.state::<RgbState>();
    let v = st.view.lock().unwrap();
    let saved = st.saved.lock().unwrap();
    RgbStatus {
        phase: v.phase,
        devices: v.devices.clone(),
        error: v.error.clone(),
        scanned: saved.scanned,
        available: openrgb_exe(app).is_some(),
        changed: !saved.choices.is_empty(),
        asus: crate::services::query(ASUS_SERVICE).map(|q| AsusService {
            running: q.running,
            disabled: q.start_type == crate::services::DISABLED,
            off_by_us: saved.asus_start.is_some(),
        }),
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit("rgb", status(app));
}

fn devices_view(st: &RgbState, controllers: &[Controller]) -> Vec<RgbDevice> {
    let saved = st.saved.lock().unwrap();
    controllers
        .iter()
        .filter(|c| c.kind != 13) // виртуальные устройства OpenRGB
        .map(|c| {
            let key = device_key(c);
            RgbDevice {
                choice: saved.choices.get(&key).cloned(),
                key,
                name: c.name.clone(),
                short: short_name(c),
                vendor: c.vendor.clone(),
                kind: kind_str(c.kind),
                effects: effects(c),
            }
        })
        .filter(|d| !d.effects.is_empty())
        .collect()
}

/// Запускает OpenRGB, если он ещё не запущен (или упал), и обновляет список устройств.
fn ensure<'a>(
    app: &AppHandle,
    slot: &'a mut Option<Server>,
    rescan: bool,
) -> Result<&'a mut Server, String> {
    let st = app.state::<RgbState>();
    if let Some(s) = slot.as_mut()
        && (rescan || !s.alive())
    {
        slot.take().unwrap().stop();
    }
    if slot.is_none() {
        let exe = openrgb_exe(app).ok_or(tr(
            "Не найден OpenRGB (папка openrgb рядом с программой) — переустанови UpFPS",
        ))?;
        {
            let mut v = st.view.lock().unwrap();
            v.phase = Phase::Scanning;
            v.error = None;
        }
        emit(app);
        let server = launch(&exe, &st.dir.join("openrgb"));
        let mut v = st.view.lock().unwrap();
        match server {
            Ok(s) => {
                v.devices = devices_view(&st, &s.controllers);
                v.phase = Phase::Ready;
                *slot = Some(s);
            }
            Err(e) => {
                v.phase = Phase::Idle;
                return Err(e);
            }
        }
    }
    Ok(slot.as_mut().unwrap())
}

fn touch(app: &AppHandle) {
    app.state::<RgbState>().view.lock().unwrap().last_used = Some(Instant::now());
}

fn scan(app: &AppHandle) -> Result<(), String> {
    let st = app.state::<RgbState>();
    let mut slot = st.op.lock().unwrap();
    let r = ensure(app, &mut slot, true).map(|_| ());
    touch(app);
    if r.is_ok() {
        st.saved.lock().unwrap().scanned = true;
        st.store();
    }
    r
}

/// Ставит эффект устройствам (`keys`; пусто — всем) и запоминает выбор.
fn apply(app: &AppHandle, keys: &[String], choice: &Choice) -> Result<(), String> {
    let color = led_color(&choice.color).ok_or(tr("Непонятный цвет"))?;
    let st = app.state::<RgbState>();
    let mut slot = st.op.lock().unwrap();
    let server = ensure(app, &mut slot, false)?;
    let mut done = 0;
    let mut failed: Vec<String> = Vec::new();
    for (i, c) in server.controllers.clone().iter().enumerate() {
        let key = device_key(c);
        if !keys.is_empty() && !keys.contains(&key) {
            continue;
        }
        let Some(cmds) = plan(c, choice.effect, color) else {
            if !keys.is_empty() {
                failed.push(format!("{}: {}", c.name, tr("так не умеет")));
            }
            continue;
        };
        match server.client.run(i as u32, &cmds) {
            Ok(()) => {
                done += 1;
                st.saved.lock().unwrap().choices.insert(key, choice.clone());
            }
            Err(e) => failed.push(format!("{}: {e}", c.name)),
        }
    }
    let devices = devices_view(&st, &server.controllers);
    drop(slot);
    st.store();
    touch(app);
    st.view.lock().unwrap().devices = devices;
    if failed.is_empty() || done > 0 && failed.iter().all(|f| f.ends_with(tr("так не умеет")))
    {
        Ok(())
    } else {
        Err(failed.join(" · "))
    }
}

/// Ставит сохранённую подсветку (после запуска UpFPS).
fn restore(app: &AppHandle) {
    let choices = app
        .state::<RgbState>()
        .saved
        .lock()
        .unwrap()
        .choices
        .clone();
    if choices.is_empty() {
        return;
    }
    // Одинаковые эффекты — одной командой.
    let mut groups: Vec<(Choice, Vec<String>)> = Vec::new();
    for (key, ch) in choices {
        match groups.iter_mut().find(|(c, _)| *c == ch) {
            Some((_, keys)) => keys.push(key),
            None => groups.push((ch, vec![key])),
        }
    }
    for (ch, keys) in groups {
        if let Err(e) = apply(app, &keys, &ch) {
            app.state::<RgbState>().view.lock().unwrap().error = Some(e);
        }
    }
    emit(app);
}

fn stop_server(app: &AppHandle) {
    let st = app.state::<RgbState>();
    if let Some(s) = st.op.lock().unwrap().take() {
        s.stop();
    }
    let mut v = st.view.lock().unwrap();
    if v.phase == Phase::Ready {
        v.phase = Phase::Idle;
    }
}

/// Фон: сохранённая подсветка после запуска UpFPS и закрытие OpenRGB, когда он не нужен.
pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(START_DELAY);
        restore(&app);
        loop {
            std::thread::sleep(Duration::from_secs(20));
            let st = app.state::<RgbState>();
            let idle = st
                .view
                .lock()
                .unwrap()
                .last_used
                .is_none_or(|t| t.elapsed() >= IDLE_STOP);
            let running = st.op.try_lock().map(|s| s.is_some()).unwrap_or(false);
            if idle && running {
                stop_server(&app);
            }
        }
    });
}

/// Выход из UpFPS: закрыть OpenRGB.
pub fn shutdown(app: &AppHandle) {
    if let Some(st) = app.try_state::<RgbState>()
        && let Ok(mut slot) = st.op.lock()
        && let Some(s) = slot.take()
    {
        s.stop();
    }
}

// ---------- команды ----------

#[tauri::command]
pub fn rgb_status(app: AppHandle) -> RgbStatus {
    status(&app)
}

async fn blocking(
    app: AppHandle,
    f: impl FnOnce(&AppHandle) -> Result<(), String> + Send + 'static,
) -> RgbStatus {
    let a = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || f(&a))
        .await
        .unwrap_or_else(|e| Err(e.to_string()));
    app.state::<RgbState>().view.lock().unwrap().error = r.err();
    emit(&app);
    status(&app)
}

#[tauri::command]
pub async fn rgb_scan(app: AppHandle) -> RgbStatus {
    blocking(app, scan).await
}

#[tauri::command]
pub async fn rgb_apply(
    app: AppHandle,
    keys: Vec<String>,
    effect: Effect,
    color: String,
) -> RgbStatus {
    blocking(app, move |a| apply(a, &keys, &Choice { effect, color })).await
}

/// «Вернуть как было»: UpFPS больше не задаёт подсветку.
/// Служба подсветки ASUS (для всех пользователей ПК — это служба Windows):
/// - `stop` — остановить до перезагрузки (после неё Windows запустит её сама);
/// - `disable` — убрать из автозапуска и остановить (исходный тип запуска сохраняем в rgb.json);
/// - `restore` — вернуть тип запуска как было и запустить.
///
/// После остановки снова ставим выбранную подсветку. Без службы Armoury Crate перестаёт управлять подсветкой —
/// вся она, включая память и видеокарту, остаётся в последнем цвете.
#[tauri::command]
pub async fn rgb_asus_service(app: AppHandle, action: String) -> RgbStatus {
    blocking(app, move |app| {
        let st = app.state::<RgbState>();
        let q = crate::services::query(ASUS_SERVICE)
            .ok_or(tr("Службы подсветки ASUS нет на этом ПК."))?;
        let fail = |e: String| crate::trf!("Не удалось: {e}", e);
        match action.as_str() {
            "stop" => {
                crate::services::set(ASUS_SERVICE, None, false).map_err(fail)?;
                restore(app);
            }
            "disable" => {
                {
                    let mut s = st.saved.lock().unwrap();
                    if s.asus_start.is_none() && q.start_type != crate::services::DISABLED {
                        s.asus_start = Some(q.start_type);
                    }
                }
                st.store();
                crate::services::set(ASUS_SERVICE, Some(crate::services::DISABLED), false)
                    .map_err(fail)?;
                restore(app);
            }
            "restore" => {
                let saved = st.saved.lock().unwrap().asus_start;
                // Отключили не мы — включаем автозапуск, как у ASUS по умолчанию.
                let start = saved.or((q.start_type == crate::services::DISABLED)
                    .then_some(crate::services::AUTO_START));
                crate::services::set(ASUS_SERVICE, start, true).map_err(fail)?;
                st.saved.lock().unwrap().asus_start = None;
                st.store();
            }
            _ => return Err(tr("неизвестное действие").into()),
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn rgb_revert(app: AppHandle) -> RgbStatus {
    let st = app.state::<RgbState>();
    st.saved.lock().unwrap().choices.clear();
    st.store();
    {
        let mut v = st.view.lock().unwrap();
        for d in &mut v.devices {
            d.choice = None;
        }
        v.error = None;
    }
    emit(&app);
    status(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(name: &str, flags: u32, color_mode: u32, colors_min: u32) -> Mode {
        Mode {
            name: name.into(),
            flags,
            color_mode,
            colors_min,
            colors_max: colors_min,
            ..Default::default()
        }
    }

    /// Описание устройства в формате протокола 4 (как его шлёт OpenRGB).
    fn controller_bytes(c: &Controller) -> Vec<u8> {
        let mut o = Vec::new();
        o.extend(c.kind.to_le_bytes());
        for s in [&c.name, &c.vendor, "desc", "1.0", "", &c.location] {
            put_str(&mut o, s);
        }
        o.extend((c.modes.len() as u16).to_le_bytes());
        o.extend(0i32.to_le_bytes());
        for m in &c.modes {
            o.extend(mode_bytes(m));
        }
        o.extend(1u16.to_le_bytes()); // одна зона
        put_str(&mut o, "Zone");
        o.extend(0i32.to_le_bytes());
        for v in [c.leds as u32; 3] {
            o.extend(v.to_le_bytes());
        }
        o.extend(0u16.to_le_bytes()); // без матрицы
        o.extend(1u16.to_le_bytes()); // один сегмент
        put_str(&mut o, "Seg");
        o.extend(0i32.to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend((c.leds as u32).to_le_bytes());
        o.extend((c.leds as u16).to_le_bytes());
        for i in 0..c.leds {
            put_str(&mut o, &format!("LED {i}"));
            o.extend((i as u32).to_le_bytes());
        }
        o.extend((c.leds as u16).to_le_bytes());
        for _ in 0..c.leds {
            o.extend(0u32.to_le_bytes());
        }
        let mut full = ((o.len() + 4) as u32).to_le_bytes().to_vec();
        full.extend(o);
        full
    }

    fn aura() -> Controller {
        Controller {
            kind: 0,
            name: "ASUS TUF GAMING X670E-PLUS WIFI".into(),
            vendor: "ASUS".into(),
            location: "HID: \\\\?\\hid#vid_0b05&pid_19af".into(),
            modes: vec![
                mode("Direct", 0x20, 1, 0),
                mode("Off", 0x100, 0, 0),
                mode("Static", 0x140, 2, 1),
                mode("Breathing", 0x140, 2, 1),
                mode("Spectrum Cycle", 0x100, 0, 0),
            ],
            zones: vec![Zone {
                name: "Zone".into(),
                kind: 0,
                min: 3,
                max: 3,
                size: 3,
            }],
            leds: 3,
            argb: false,
        }
    }

    fn g213() -> Controller {
        Controller {
            kind: 5,
            name: "Logitech G213".into(),
            vendor: "Logitech".into(),
            location: "HID: g213".into(),
            modes: vec![
                mode("Direct", 0x20, 1, 0),
                mode("Off", 0, 0, 0),
                mode("Cycle", 1, 0, 0),
                mode("Breathing", 0x41, 2, 1),
            ],
            zones: vec![Zone {
                name: "Zone".into(),
                kind: 0,
                min: 5,
                max: 5,
                size: 5,
            }],
            leds: 5,
            argb: false,
        }
    }

    #[test]
    fn argb_boards_are_painted_directly() {
        let mut c = aura();
        c.argb = true;
        let cmds = plan(&c, Effect::Static, 0xFF).unwrap();
        assert_eq!(
            cmds,
            vec![Cmd::Mode(0, c.modes[0].clone()), Cmd::Leds(vec![0xFF; 3])]
        );
        let off = plan(&c, Effect::Off, 0xFF).unwrap();
        assert_eq!(off[1], Cmd::Leds(vec![0; 3]));
        // Дыхание и радуга — встроенными режимами.
        assert!(matches!(
            plan(&c, Effect::Breathing, 0xFF).unwrap()[0],
            Cmd::Mode(3, _)
        ));
        assert_eq!(resize_data(2, 120), [2, 0, 0, 0, 120, 0, 0, 0]);
    }

    #[test]
    fn controller_round_trip() {
        for c in [aura(), g213()] {
            assert_eq!(parse_controller(&controller_bytes(&c)).unwrap(), c);
        }
    }

    #[test]
    fn colors_and_effects() {
        assert_eq!(rgb_color("#B8F34A"), Some(0x4A_F3_B8));
        assert_eq!(rgb_color("nope"), None);
        // Чистые цвета без изменений, средние тона — насыщеннее.
        assert_eq!(led_color("#FF0000"), Some(0x00_00_FF));
        assert_eq!(led_color("#FFFFFF"), Some(0xFF_FF_FF));
        assert_eq!(led_color("#B8F34A"), Some(17 << 16 | 229 << 8 | 124));
        assert_eq!(led_color("#010000"), Some(1));
        let all = vec![
            Effect::Static,
            Effect::Breathing,
            Effect::Rainbow,
            Effect::Off,
        ];
        assert_eq!(effects(&aura()), all);
        assert_eq!(effects(&g213()), all);

        // Плата: «Static» с одним цветом.
        let a = aura();
        match plan(&a, Effect::Static, 0xFF).unwrap().as_slice() {
            [Cmd::Mode(2, m)] => assert_eq!(m.colors, vec![0xFF]),
            p => panic!("{p:?}"),
        }
        // У G213 нет «Static»: прямое управление, все 5 светодиодов одним цветом.
        let k = g213();
        match plan(&k, Effect::Static, 0xFF).unwrap().as_slice() {
            [Cmd::Mode(0, _), Cmd::Leds(c)] => assert_eq!(c, &vec![0xFF; 5]),
            p => panic!("{p:?}"),
        }
        match plan(&k, Effect::Rainbow, 0).unwrap().as_slice() {
            [Cmd::Mode(2, m)] => assert_eq!(m.name, "Cycle"),
            p => panic!("{p:?}"),
        }
        assert!(matches!(
            plan(&a, Effect::Off, 0).unwrap().as_slice(),
            [Cmd::Mode(1, _)]
        ));
    }

    #[test]
    fn packets_have_sizes() {
        let d = update_leds_data(&[1, 2, 3]);
        assert_eq!(
            u32::from_le_bytes(d[..4].try_into().unwrap()) as usize,
            d.len()
        );
        let m = update_mode_data(2, &aura().modes[2]);
        assert_eq!(
            u32::from_le_bytes(m[..4].try_into().unwrap()) as usize,
            m.len()
        );
        assert_eq!(i32::from_le_bytes(m[4..8].try_into().unwrap()), 2);
        let mut r = Rd { b: &m[8..], i: 0 };
        assert_eq!(parse_mode(&mut r).unwrap(), aura().modes[2]);
    }

    /// Живой список (без изменений подсветки):
    /// `cargo test live_openrgb -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_aura_red() {
        // Проверка платы ASUS: «Статичный» красный, потом разъёмы ARGB по 60 светодиодов и «напрямую» красный.
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/openrgb/OpenRGB.exe");
        let cfg = std::env::temp_dir().join("upfps-openrgb-test");
        let mut server = launch(&exe, &cfg).expect("OpenRGB");
        let i = server
            .controllers
            .iter()
            .position(|c| c.vendor == "ASUS")
            .expect("нет ASUS") as u32;
        let c = server.controllers[i as usize].clone();
        let red = 0x00FF_0000u32; // синий
        let green = 0x0000_FF00u32;
        let st = c.modes.iter().position(|m| m.name == "Static").unwrap();
        let mut m = c.modes[st].clone();
        m.colors = vec![red];
        server.client.run(i, &[Cmd::Mode(st, m)]).unwrap();
        eprintln!("Статичный красный отправлен");
        std::thread::sleep(Duration::from_secs(10));
        for (z, zone) in c.zones.iter().enumerate() {
            if zone.size == 0 && zone.max > 0 {
                let mut d = (z as i32).to_le_bytes().to_vec();
                d.extend(60i32.to_le_bytes());
                server.client.send(i, 1000, &d).unwrap();
            }
        }
        server.client.count().unwrap();
        let c2 = server.client.controller(i).unwrap();
        eprintln!("после изменения размеров: {} светодиодов", c2.leds);
        let di = c2.modes.iter().position(|m| m.name == "Direct").unwrap();
        server
            .client
            .run(
                i,
                &[
                    Cmd::Mode(di, c2.modes[di].clone()),
                    Cmd::Leds(vec![green; c2.leds]),
                ],
            )
            .unwrap();
        eprintln!("напрямую красный отправлен");
        std::thread::sleep(Duration::from_secs(3));
        server.stop();
    }

    #[test]
    #[ignore]
    fn live_openrgb() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries/openrgb/OpenRGB.exe");
        let cfg = std::env::temp_dir().join("upfps-openrgb-test");
        let t = Instant::now();
        let server = launch(&exe, &cfg).expect("OpenRGB");
        eprintln!(
            "за {:.1} с найдено {}",
            t.elapsed().as_secs_f32(),
            server.controllers.len()
        );
        for c in &server.controllers {
            eprintln!(
                "  {} | {} | {} | LED {} | {:?}",
                kind_str(c.kind),
                c.vendor,
                c.name,
                c.leds,
                effects(c)
            );
            for z in &c.zones {
                eprintln!(
                    "      зона «{}» тип {} светодиодов {} (можно {}–{})",
                    z.name, z.kind, z.size, z.min, z.max
                );
            }
            for m in &c.modes {
                eprintln!(
                    "      режим «{}» value {} flags {:#x} color_mode {} colors {}–{}",
                    m.name, m.value, m.flags, m.color_mode, m.colors_min, m.colors_max
                );
            }
        }
        server.stop();
    }
}
