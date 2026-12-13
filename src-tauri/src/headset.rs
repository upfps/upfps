//! Беспроводные наушники через HeadsetControl 4.3 — свободную программу (GPL-3.0), которая
//! лежит рядом с UpFPS как `headsetcontrol.exe`. Знает SteelSeries, HyperX, Corsair, Logitech,
//! Razer, Audeze и другие модели. Только читаем заряд, в наушники ничего не пишем.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::winutil;

#[derive(Debug, Clone, PartialEq)]
pub struct Headset {
    pub name: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub battery: Option<u8>,
    pub charging: bool,
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    devices: Vec<DeviceJson>,
}

#[derive(Deserialize)]
struct DeviceJson {
    #[serde(default)]
    device: String,
    #[serde(default)]
    product: String,
    #[serde(default)]
    id_vendor: String,
    #[serde(default)]
    id_product: String,
    battery: Option<BatteryJson>,
}

#[derive(Deserialize)]
struct BatteryJson {
    #[serde(default)]
    status: String,
    #[serde(default = "minus_one")]
    level: i32,
}

fn minus_one() -> i32 {
    -1
}

fn hex_id(s: &str) -> u16 {
    u16::from_str_radix(s.trim().trim_start_matches("0x"), 16).unwrap_or(0)
}

/// Ответ `headsetcontrol -b -o json`.
fn parse(text: &str) -> Vec<Headset> {
    let Some(start) = text.find('{') else {
        return Vec::new();
    };
    let Ok(out) = serde_json::from_str::<Output>(&text[start..]) else {
        return Vec::new();
    };
    out.devices
        .into_iter()
        .map(|d| {
            let bat = d.battery.as_ref();
            let available = bat.is_some_and(|b| b.status != "BATTERY_UNAVAILABLE" && b.level >= 0);
            Headset {
                name: if d.device.trim().is_empty() {
                    d.product.trim().to_string()
                } else {
                    d.device.trim().to_string()
                },
                vendor_id: hex_id(&d.id_vendor),
                product_id: hex_id(&d.id_product),
                battery: if available {
                    bat.map(|b| b.level.clamp(0, 100) as u8)
                } else {
                    None
                },
                charging: bat.is_some_and(|b| b.status == "BATTERY_CHARGING"),
            }
        })
        .filter(|h| !h.name.is_empty())
        .collect()
}

fn exe() -> Option<PathBuf> {
    let p = std::env::current_exe()
        .ok()?
        .parent()?
        .join("headsetcontrol.exe");
    p.exists().then_some(p)
}

/// Наушники, которые сейчас подключены, с зарядом. Пусто — нет поддерживаемых или нет программы.
pub fn read() -> Vec<Headset> {
    let Some(exe) = exe() else { return Vec::new() };
    let Ok(mut child) = Command::new(exe)
        .args(["-b", "-o", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(winutil::CREATE_NO_WINDOW)
        .spawn()
    else {
        return Vec::new();
    };
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stdout.read_to_string(&mut s);
        s
    });
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Vec::new();
            }
        }
    }
    parse(&reader.join().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_output() {
        let empty = r#"{ "name": "HeadsetControl", "version": "4.3.0", "device_count": 0, "devices": [ ] }"#;
        assert!(parse(empty).is_empty());
        let one = r#"{
          "name": "HeadsetControl", "version": "4.3.0", "api_version": "1.9", "device_count": 2,
          "devices": [
            { "status": "success", "device": "SteelSeries Arctis Nova 7", "vendor": "SteelSeries",
              "product": "Arctis Nova 7", "id_vendor": "0x1038", "id_product": "0x2202",
              "capabilities": ["CAP_BATTERY_STATUS"], "battery": { "status": "BATTERY_CHARGING", "level": 75 } },
            { "status": "partial", "device": "HyperX Cloud Alpha Wireless", "vendor": "HP", "product": "",
              "id_vendor": "0x03f0", "id_product": "0x098d",
              "battery": { "status": "BATTERY_UNAVAILABLE", "level": -1 } }
          ]
        }"#;
        let h = parse(one);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].name, "SteelSeries Arctis Nova 7");
        assert_eq!(
            (h[0].vendor_id, h[0].product_id, h[0].battery, h[0].charging),
            (0x1038, 0x2202, Some(75), true)
        );
        assert_eq!((h[1].battery, h[1].charging), (None, false));
    }
}
