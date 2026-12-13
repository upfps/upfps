//! Устройства Logitech по их протоколу HID++ 2.0 — через приёмник Lightspeed/Unifying
//! или по проводу: имя, заряд, у мышей — DPI и частота опроса. Записываем в устройство
//! только DPI и частоту опроса, и только по кнопке пользователя. G HUB при этом может работать.

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

pub const VENDOR: u16 = 0x046D;
/// Наши запросы помечены этим номером, чтобы не путать ответы с ответами G HUB.
const SW_ID: u8 = 0x0B;
const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
/// Ошибка HID++ 1.0 от приёмника: устройство спит, выключено или не сопряжено.
const ERR_V1: u8 = 0x8F;
const ERR_V2: u8 = 0xFF;
const TIMEOUT: Duration = Duration::from_millis(1200);

const FEAT_ROOT: u8 = 0x00;
const FEAT_NAME: u16 = 0x0005;
const FEAT_BATTERY_STATUS: u16 = 0x1000;
const FEAT_BATTERY_VOLTAGE: u16 = 0x1001;
const FEAT_UNIFIED_BATTERY: u16 = 0x1004;
const FEAT_ADJUSTABLE_DPI: u16 = 0x2201;
const FEAT_REPORT_RATE: u16 = 0x8060;
const FEAT_ONBOARD_PROFILES: u16 = 0x8100;

#[derive(Debug, PartialEq)]
pub enum HidppError {
    Io,
    Timeout,
    /// Приёмник ответил, что устройства нет на связи.
    Unreachable,
    /// Устройство ответило ошибкой HID++ 2.0 (например, функция не поддерживается).
    Device(u8),
}

/// Один физический приёмник или проводное устройство: короткие и длинные отчёты HID++
/// в Windows — две отдельные HID-коллекции.
pub struct Channel {
    pub product_id: u16,
    long: HidDevice,
    short: Option<HidDevice>,
}

impl Channel {
    fn drain(&self) {
        let mut buf = [0u8; 64];
        while self.long.read_timeout(&mut buf, 0).unwrap_or(0) > 0 {}
        if let Some(s) = &self.short {
            while s.read_timeout(&mut buf, 0).unwrap_or(0) > 0 {}
        }
    }

    /// Запрос к функции `func` фичи с индексом `feat`. Возвращает 16 байт ответа.
    fn request(&self, idx: u8, feat: u8, func: u8, params: &[u8]) -> Result<[u8; 16], HidppError> {
        let mut msg = [0u8; 20];
        msg[0] = LONG;
        msg[1] = idx;
        msg[2] = feat;
        msg[3] = (func << 4) | SW_ID;
        msg[4..4 + params.len()].copy_from_slice(params);
        self.drain();
        self.long.write(&msg).map_err(|_| HidppError::Io)?;

        let until = Instant::now() + TIMEOUT;
        let mut buf = [0u8; 64];
        while Instant::now() < until {
            // Ответ придёт длинным отчётом, ошибка приёмника — коротким.
            if let Some(s) = &self.short
                && s.read_timeout(&mut buf, 0).unwrap_or(0) >= 6
                && buf[0] == SHORT
                && buf[1] == idx
                && buf[2] == ERR_V1
                && buf[3] == feat
                && buf[4] == msg[3]
            {
                return Err(HidppError::Unreachable);
            }
            let n = self
                .long
                .read_timeout(&mut buf, 30)
                .map_err(|_| HidppError::Io)?;
            if n < 20 || buf[0] != LONG || buf[1] != idx {
                continue;
            }
            if buf[2] == ERR_V2 && buf[3] == feat && buf[4] == msg[3] {
                return Err(HidppError::Device(buf[5]));
            }
            if buf[2] == feat && buf[3] == msg[3] {
                let mut out = [0u8; 16];
                out.copy_from_slice(&buf[4..20]);
                return Ok(out);
            }
            // Чужие ответы и уведомления пропускаем.
        }
        Err(HidppError::Timeout)
    }

    /// Версия протокола устройства (2.0 и выше — есть фичи, в том числе заряд).
    fn protocol(&self, idx: u8) -> Result<(u8, u8), HidppError> {
        let r = self.request(idx, FEAT_ROOT, 1, &[0, 0, 0x5A])?;
        Ok((r[0], r[1]))
    }

    /// Индекс фичи у устройства; `None` — фичи нет.
    fn feature(&self, idx: u8, id: u16) -> Result<Option<u8>, HidppError> {
        let r = self.request(idx, FEAT_ROOT, 0, &id.to_be_bytes())?;
        Ok((r[0] != 0).then_some(r[0]))
    }
}

/// Все приёмники и проводные устройства Logitech с каналом HID++.
pub fn channels(api: &HidApi) -> Vec<Channel> {
    use std::collections::BTreeMap;
    // Коллекции одного интерфейса: путь до «&colNN» у них общий
    // (`\\?\hid#vid_046d&pid_c53f&mi_02&col01#…` и `…&col02#…`).
    let mut groups: BTreeMap<
        String,
        (
            u16,
            Option<&hidapi::DeviceInfo>,
            Option<&hidapi::DeviceInfo>,
        ),
    > = BTreeMap::new();
    for d in api.device_list() {
        if d.vendor_id() != VENDOR || d.usage_page() != 0xFF00 {
            continue;
        }
        let path = d.path().to_string_lossy().to_lowercase();
        let key = match path.find("&col") {
            Some(i) => path[..i].to_string(),
            None => path.clone(),
        };
        let e = groups.entry(key).or_insert((d.product_id(), None, None));
        match d.usage() {
            1 => e.1 = Some(d),
            2 => e.2 = Some(d),
            _ => {}
        }
    }
    groups
        .into_values()
        .filter_map(|(pid, short, long)| {
            let long = long?.open_device(api).ok()?;
            let short = short.and_then(|s| s.open_device(api).ok());
            Some(Channel {
                product_id: pid,
                long,
                short,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// Чувствительность сенсора: текущая, заводская и что можно поставить.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dpi {
    pub current: u16,
    pub default: u16,
    pub min: u16,
    pub max: u16,
    /// Шаг диапазона; 0 — можно только значения из `list`.
    pub step: u16,
    pub list: Vec<u16>,
}

impl Dpi {
    /// Ближайшее допустимое значение.
    pub fn snap(&self, want: u16) -> u16 {
        if self.step > 0 {
            let v = want.clamp(self.min, self.max);
            let k = ((v - self.min) as u32 + self.step as u32 / 2) / self.step as u32;
            (self.min as u32 + k * self.step as u32).min(self.max as u32) as u16
        } else {
            *self
                .list
                .iter()
                .min_by_key(|v| (**v as i32 - want as i32).abs())
                .unwrap_or(&self.current)
        }
    }
}

/// Настройки мыши, которые читаем и меняем.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MouseInfo {
    pub dpi: Option<Dpi>,
    /// Частота опроса: интервал в мс (1 мс = 1000 Гц) и допустимые интервалы.
    pub rate_ms: Option<u8>,
    pub rates_ms: Vec<u8>,
    /// Мышь работает по профилю из своей памяти (`true`) или под управлением программы (`false`).
    pub onboard: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct Found {
    /// Номер устройства на приёмнике (1–6) или 0xFF для проводного.
    pub index: u8,
    pub name: String,
    pub kind: Kind,
    pub battery: Option<Battery>,
    pub mouse: Option<MouseInfo>,
}

/// Ответ getSensorDpiList: значения big-endian до нуля; `0xE000 | шаг` между двумя
/// значениями означает диапазон «от — до с шагом» (так же читает открытый проект Solaar).
pub fn parse_dpi_list(r: &[u8]) -> (Vec<u16>, u16) {
    let mut vals = Vec::new();
    let mut step = 0;
    for c in r.get(1..).unwrap_or(&[]).as_chunks::<2>().0 {
        let v = u16::from_be_bytes(*c);
        if v == 0 {
            break;
        }
        if v >> 13 == 0b111 {
            step = v & 0x1FFF;
        } else {
            vals.push(v);
        }
    }
    (vals, step)
}

fn read_dpi(ch: &Channel, idx: u8) -> Result<Option<Dpi>, HidppError> {
    let Some(f) = ch.feature(idx, FEAT_ADJUSTABLE_DPI)? else {
        return Ok(None);
    };
    let (list, step) = parse_dpi_list(&ch.request(idx, f, 1, &[0])?);
    let r = ch.request(idx, f, 2, &[0])?;
    let current = u16::from_be_bytes([r[1], r[2]]);
    let default = u16::from_be_bytes([r[3], r[4]]);
    let (min, max) = match (list.iter().min(), list.iter().max()) {
        (Some(a), Some(b)) => (*a, *b),
        _ => (current, current),
    };
    let (step, list) = if step > 0 && list.len() == 2 {
        (step, Vec::new())
    } else {
        (0, list)
    };
    Ok(Some(Dpi {
        current,
        default: if default == 0 { current } else { default },
        min,
        max,
        step,
        list,
    }))
}

fn read_mouse(ch: &Channel, idx: u8) -> Result<MouseInfo, HidppError> {
    let mut m = MouseInfo {
        dpi: read_dpi(ch, idx)?,
        ..Default::default()
    };
    if let Some(f) = ch.feature(idx, FEAT_REPORT_RATE)? {
        let mask = ch.request(idx, f, 0, &[])?[0];
        m.rates_ms = (0..8u8)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| i + 1)
            .collect();
        m.rate_ms = Some(ch.request(idx, f, 1, &[])?[0]);
    }
    if let Some(f) = ch.feature(idx, FEAT_ONBOARD_PROFILES)? {
        // getOnboardMode: 1 — профиль из памяти мыши, 2 — управляет программа.
        m.onboard = ch.request(idx, f, 2, &[]).ok().map(|r| r[0] == 1);
    }
    Ok(m)
}

/// Ставит DPI сенсора. Мышь держит его до выключения или смены профиля кнопкой.
pub fn set_dpi(ch: &Channel, idx: u8, dpi: u16) -> Result<u16, HidppError> {
    let f = ch
        .feature(idx, FEAT_ADJUSTABLE_DPI)?
        .ok_or(HidppError::Device(2))?;
    let [hi, lo] = dpi.to_be_bytes();
    ch.request(idx, f, 3, &[0, hi, lo])?;
    let r = ch.request(idx, f, 2, &[0])?;
    Ok(u16::from_be_bytes([r[1], r[2]]))
}

/// Ставит частоту опроса (интервал в мс).
pub fn set_rate(ch: &Channel, idx: u8, ms: u8) -> Result<u8, HidppError> {
    let f = ch
        .feature(idx, FEAT_REPORT_RATE)?
        .ok_or(HidppError::Device(2))?;
    ch.request(idx, f, 2, &[ms])?;
    Ok(ch.request(idx, f, 1, &[])?[0])
}

/// Ответ устройства о заряде → проценты.
fn read_battery(ch: &Channel, idx: u8) -> Result<Option<Battery>, HidppError> {
    if let Some(f) = ch.feature(idx, FEAT_UNIFIED_BATTERY)? {
        let r = ch.request(idx, f, 1, &[])?;
        // [заряд %, уровень, состояние зарядки, внешнее питание]
        return Ok(Some(Battery {
            percent: r[0].min(100),
            charging: matches!(r[2], 1..=3),
        }));
    }
    if let Some(f) = ch.feature(idx, FEAT_BATTERY_STATUS)? {
        let r = ch.request(idx, f, 0, &[])?;
        // [заряд %, следующий уровень, состояние]
        return Ok(Some(Battery {
            percent: r[0].min(100),
            charging: matches!(r[2], 1..=4),
        }));
    }
    if let Some(f) = ch.feature(idx, FEAT_BATTERY_VOLTAGE)? {
        let r = ch.request(idx, f, 0, &[])?;
        let mv = u16::from_be_bytes([r[0], r[1]]);
        return Ok(Some(Battery {
            percent: voltage_to_percent(mv),
            charging: r[2] & 0x80 != 0,
        }));
    }
    Ok(None)
}

/// Напряжение аккумулятора → проценты по кривой разряда Li-ion из G HUB
/// (та же таблица, что в открытом проекте Solaar).
pub fn voltage_to_percent(mv: u16) -> u8 {
    const CURVE: [(u16, u8); 13] = [
        (4186, 100),
        (4067, 90),
        (3989, 80),
        (3922, 70),
        (3859, 60),
        (3811, 50),
        (3778, 40),
        (3751, 30),
        (3717, 20),
        (3671, 10),
        (3646, 5),
        (3579, 2),
        (3500, 0),
    ];
    if mv >= CURVE[0].0 {
        return 100;
    }
    for w in CURVE.windows(2) {
        let ((v_hi, p_hi), (v_lo, p_lo)) = (w[0], w[1]);
        if mv >= v_lo {
            let span = (v_hi - v_lo) as u32;
            let part = (mv - v_lo) as u32;
            return p_lo + ((p_hi - p_lo) as u32 * part / span) as u8;
        }
    }
    0
}

fn read_name(ch: &Channel, idx: u8) -> Result<(String, Kind), HidppError> {
    let Some(f) = ch.feature(idx, FEAT_NAME)? else {
        return Ok((String::new(), Kind::Other));
    };
    let len = ch.request(idx, f, 0, &[])?[0] as usize;
    let mut name = Vec::new();
    while name.len() < len.min(64) {
        let part = ch.request(idx, f, 1, &[name.len() as u8])?;
        let take = (len - name.len()).min(16);
        name.extend_from_slice(&part[..take]);
    }
    let kind = match ch.request(idx, f, 2, &[]).map(|r| r[0]) {
        Ok(3..=5) => Kind::Mouse,
        Ok(0 | 2) => Kind::Keyboard,
        Ok(8) => Kind::Headset,
        _ => Kind::Other,
    };
    let name = String::from_utf8_lossy(&name)
        .trim_matches(char::from(0))
        .trim()
        .to_string();
    Ok((name, kind))
}

/// Опрашивает все устройства на канале. Спящие и несопряжённые пропускает.
pub fn scan(ch: &Channel) -> Vec<Found> {
    let mut out = Vec::new();
    for idx in (1..=6).chain([0xFF]) {
        match ch.protocol(idx) {
            Ok((major, _)) if major >= 2 => {}
            _ => continue,
        }
        let Ok((name, kind)) = read_name(ch, idx) else {
            continue;
        };
        let battery = read_battery(ch, idx).ok().flatten();
        let mouse = (kind == Kind::Mouse)
            .then(|| read_mouse(ch, idx).ok())
            .flatten();
        out.push(Found {
            index: idx,
            name,
            kind,
            battery,
            mouse,
        });
    }
    // Проводное устройство с тем же именем, что и на приёмнике, — дубль (мышь на кабеле).
    out.dedup_by(|a, b| a.name == b.name);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voltage_curve() {
        assert_eq!(voltage_to_percent(4200), 100);
        assert_eq!(voltage_to_percent(3811), 50);
        assert_eq!(voltage_to_percent(3835), 55);
        assert_eq!(voltage_to_percent(3400), 0);
    }

    #[test]
    fn dpi_list_and_snap() {
        // Диапазон 100–25600 с шагом 50: [100, 0xE000|50, 25600].
        let r = [
            0, 0x00, 0x64, 0xE0, 0x32, 0x64, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(parse_dpi_list(&r), (vec![100, 25600], 50));
        let d = Dpi {
            current: 800,
            default: 800,
            min: 100,
            max: 25600,
            step: 50,
            list: vec![],
        };
        assert_eq!(d.snap(1234), 1250);
        assert_eq!(d.snap(30000), 25600);
        let l = Dpi {
            current: 800,
            default: 800,
            min: 400,
            max: 3200,
            step: 0,
            list: vec![400, 800, 1600, 3200],
        };
        assert_eq!(l.snap(1000), 800);
    }

    /// Живой опрос: `cargo test live_logitech -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_logitech() {
        let api = HidApi::new().unwrap();
        for ch in channels(&api) {
            eprintln!("channel {:04X} short={}", ch.product_id, ch.short.is_some());
            for f in scan(&ch) {
                eprintln!("  found {f:?}");
                // Пишем те же значения, что уже стоят: проверяем запись, ничего не меняя.
                if let Some(m) = &f.mouse {
                    if let Some(d) = &m.dpi {
                        eprintln!(
                            "    set_dpi({}) -> {:?}",
                            d.current,
                            set_dpi(&ch, f.index, d.current)
                        );
                    }
                    if let Some(r) = m.rate_ms {
                        eprintln!("    set_rate({r}) -> {:?}", set_rate(&ch, f.index, r));
                    }
                }
                for id in [
                    FEAT_UNIFIED_BATTERY,
                    FEAT_BATTERY_STATUS,
                    FEAT_BATTERY_VOLTAGE,
                ] {
                    eprintln!("    feature {id:04X} -> {:?}", ch.feature(f.index, id));
                }
            }
        }
    }
}
