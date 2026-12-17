//! Рейтинг игроков на upfps.com. Замер уходит только по кнопке «Отправить» в окне «В рейтинг»:
//! игра, длительность, FPS и 1% low «до/после», ник, отзыв, тип графики и случайный номер установки.
//! Почты нет: по номеру (`player.json`) сервер узнаёт, что новый результат того же игрока заменяет прошлый,
//! и хранит только его хеш. Каждую заявку проверяет автор в Telegram-боте.

use crate::vpn::http;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

const URL: &str = "https://upfps.com/api/upfps/submit";
/// Что из замера уходит на сервер. Остальное (имя процесса, видеокарта, процессор) не отправляем.
const FIELDS: [&str; 8] = ["game", "seconds", "before", "after", "lowBefore", "lowAfter", "alias", "review"];

/// Тип графики для фильтра таблицы: «встроенная» / «ноутбук · дискретная» / «ПК · дискретная».
pub fn gpu_class() -> &'static str {
    match crate::hardware::gpu(None) {
        None => "none",
        Some(g) if crate::hardware::is_integrated(&g.name) => "igpu",
        Some(_) if crate::tweaks::is_laptop() => "laptop",
        Some(_) => "desktop",
    }
}

fn valid(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Случайный номер установки: 16 байт из ключей `RandomState` (их std берёт у ОС) вперемешку со временем.
/// Не секрет — просто чтобы номера не совпадали и не были связаны с ПК.
fn new_id() -> String {
    use sha2::{Digest, Sha256};
    use std::hash::{BuildHasher, Hasher};
    let mut h = Sha256::new();
    for i in 0..4u64 {
        let mut s = std::collections::hash_map::RandomState::new().build_hasher();
        s.write_u64(i);
        h.update(s.finish().to_le_bytes());
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    h.update(nanos.to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    h.finalize()[..16].iter().map(|b| format!("{b:02x}")).collect()
}

fn player_path(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok().map(|d| d.join("player.json"))
}

fn player(app: &AppHandle) -> String {
    let path = player_path(app);
    if let Some(p) = &path
        && let Ok(text) = std::fs::read_to_string(p)
        && let Ok(v) = serde_json::from_str::<Value>(&text)
        && let Some(id) = v["player"].as_str()
        && valid(id)
    {
        return id.to_string();
    }
    let id = new_id();
    if let Some(p) = path {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, json!({ "player": id }).to_string());
    }
    id
}

fn body(mut run: Value, lang: &str, player: &str, gpu: &str) -> Result<Vec<u8>, String> {
    let obj = run.as_object_mut().ok_or("invalid")?;
    obj.retain(|k, _| FIELDS.contains(&k.as_str()));
    obj.insert("gpu".into(), json!(gpu));
    let lang = if ["ru", "en", "es"].contains(&lang) { lang } else { "en" };
    let all = json!({ "run": run, "lang": lang, "accept": true, "source": "app", "player": player, "website": "" });
    serde_json::to_vec(&all).map_err(|e| e.to_string())
}

/// Ошибка — код для интерфейса: `rate`, `content`, `alias`, `category`, `network:…` и т. п.
fn submit(app: &AppHandle, run: Value, lang: &str) -> Result<(), String> {
    let data = body(run, lang, &player(app), gpu_class())?;
    let ua = format!("UpFPS/{}", env!("CARGO_PKG_VERSION"));
    let headers = [("Content-Type", "application/json".to_string())];
    let r = http::request("POST", URL, &ua, &headers, &data, None, 15_000).map_err(|e| format!("network:{e}"))?;
    if r.status == 200 {
        return Ok(());
    }
    Err(serde_json::from_slice::<Value>(&r.body)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or_else(|| format!("http {}", r.status)))
}

#[tauri::command]
pub fn leaderboard_gpu() -> String {
    gpu_class().to_string()
}

#[tauri::command]
pub async fn leaderboard_submit(app: AppHandle, run: Value, lang: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || submit(&app, run, &lang))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_keeps_only_score_fields() {
        let run = json!({"game":"CS2","seconds":60,"before":100.0,"after":120.5,"lowBefore":70,"lowAfter":80,
            "alias":"VOLT","review":"","gpuName":"RTX 4070","exe":"cs2.exe","gpu":"igpu"});
        let v: Value = serde_json::from_slice(&body(run, "ru", &"a".repeat(32), "desktop").unwrap()).unwrap();
        assert_eq!(v["run"]["gpu"], "desktop");
        assert!(v["run"].get("gpuName").is_none() && v["run"].get("exe").is_none());
        assert_eq!(v["source"], "app");
        assert_eq!(v["accept"], true);
        let v: Value = serde_json::from_slice(&body(json!({}), "de", "x", "none").unwrap()).unwrap();
        assert_eq!(v["lang"], "en");
        assert!(body(json!([1]), "ru", "x", "none").is_err());
    }

    #[test]
    fn install_id_is_random_hex() {
        let (a, b) = (new_id(), new_id());
        assert!(valid(&a) && valid(&b));
        assert_ne!(a, b);
        assert!(!valid("ABC") && !valid(&"g".repeat(32)));
    }
}
