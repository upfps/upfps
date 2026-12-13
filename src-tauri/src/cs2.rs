//! Настройки графики CS2. Читаем `cs2_video.txt` из папки Steam, показываем, что сколько стоит,
//! и предлагаем один из трёх уровней под железо. Применяем только при закрытой игре
//! (иначе CS2 перезапишет файл при выходе); перед первым изменением сохраняем копию файла,
//! по кнопке возвращаем всё как было.
//!
//! Значения — по меню игры и гайдам (настройки профессионалов, Valve, Hone, CSDB, декабрь 2026):
//! тяжёлое — MSAA 4x/8x, шейдеры, частицы, затенение; тени оставляем не ниже «Средне»,
//! а динамические тени — «Все»: по ним видно соперника из-за угла.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use crate::fps::{self, Benchmark};
use crate::games::{self, Measured, Recommendation};
use crate::hardware::{self, GpuTier, Hardware};
use crate::i18n::{tk, tr};
use crate::processes;

/// Ключ процесса CS2 (как в списке игр).
pub const GAME_KEY: &str = "cs2";
/// ID игры в Steam.
const APP_ID: &str = "730";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Impact {
    High,
    Medium,
    Low,
}

struct Opt {
    label: &'static str,
    values: &'static [(&'static str, &'static str)],
}

struct Setting {
    id: &'static str,
    title: &'static str,
    impact: Impact,
    note: &'static str,
    /// Только для видеокарт NVIDIA.
    nvidia: bool,
    options: &'static [Opt],
}

const fn o(label: &'static str, values: &'static [(&'static str, &'static str)]) -> Opt {
    Opt { label, values }
}

const MSAA: &str = "setting.msaa_samples";
const CMAA: &str = "setting.r_csgo_cmaa_enable";

const SETTINGS: &[Setting] = &[
    Setting {
        id: "msaa",
        title: tk("Сглаживание"),
        impact: Impact::High,
        note: tk(
            "MSAA 4x и 8x — одна из самых тяжёлых настроек. CMAA2 сглаживает края почти бесплатно.",
        ),
        nvidia: false,
        options: &[
            o(tk("Нет"), &[(MSAA, "0"), (CMAA, "0")]),
            o("CMAA2", &[(MSAA, "0"), (CMAA, "1")]),
            o("2x MSAA", &[(MSAA, "2"), (CMAA, "0")]),
            o("4x MSAA", &[(MSAA, "4"), (CMAA, "0")]),
            o("8x MSAA", &[(MSAA, "8"), (CMAA, "0")]),
        ],
    },
    Setting {
        id: "shadows",
        title: tk("Качество теней"),
        impact: Impact::Medium,
        note: tk(
            "От него зависит, как далеко видны тени игроков — по ним замечают соперника из-за угла.",
        ),
        nvidia: false,
        options: &[
            o(tk("Низко"), &[("setting.videocfg_shadow_quality", "0")]),
            o(tk("Средне"), &[("setting.videocfg_shadow_quality", "1")]),
            o(tk("Высоко"), &[("setting.videocfg_shadow_quality", "2")]),
            o(
                tk("Очень высоко"),
                &[("setting.videocfg_shadow_quality", "3")],
            ),
        ],
    },
    Setting {
        id: "dynamicShadows",
        title: tk("Динамические тени"),
        impact: Impact::Medium,
        note: tk("Valve предупреждает: с «Только солнце» в помещениях не видно теней игроков."),
        nvidia: false,
        options: &[
            o(
                tk("Только солнце"),
                &[("setting.videocfg_dynamic_shadows", "0")],
            ),
            o(tk("Все"), &[("setting.videocfg_dynamic_shadows", "1")]),
        ],
    },
    Setting {
        id: "textures",
        title: tk("Детализация моделей и текстур"),
        impact: Impact::Low,
        note: tk("На FPS почти не влияет, расходует видеопамять."),
        nvidia: false,
        options: &[
            o(tk("Низко"), &[("setting.videocfg_texture_detail", "0")]),
            o(tk("Средне"), &[("setting.videocfg_texture_detail", "1")]),
            o(tk("Высоко"), &[("setting.videocfg_texture_detail", "2")]),
        ],
    },
    Setting {
        id: "filtering",
        title: tk("Фильтрация текстур"),
        impact: Impact::Low,
        note: tk("Чёткость поверхностей под углом; стоит немного."),
        nvidia: false,
        options: &[
            o(
                tk("Билинейная"),
                &[("setting.r_texturefilteringquality", "0")],
            ),
            o(
                tk("Трилинейная"),
                &[("setting.r_texturefilteringquality", "1")],
            ),
            o(
                tk("Анизотропная 2x"),
                &[("setting.r_texturefilteringquality", "2")],
            ),
            o(
                tk("Анизотропная 4x"),
                &[("setting.r_texturefilteringquality", "3")],
            ),
            o(
                tk("Анизотропная 8x"),
                &[("setting.r_texturefilteringquality", "4")],
            ),
            o(
                tk("Анизотропная 16x"),
                &[("setting.r_texturefilteringquality", "5")],
            ),
        ],
    },
    Setting {
        id: "shaders",
        title: tk("Детализация шейдеров"),
        impact: Impact::High,
        note: tk("Заметно стоит FPS и ничего не даёт в игре."),
        nvidia: false,
        options: &[
            o(tk("Низко"), &[("setting.shaderquality", "0")]),
            o(tk("Высоко"), &[("setting.shaderquality", "1")]),
        ],
    },
    Setting {
        id: "particles",
        title: tk("Детализация частиц"),
        impact: Impact::High,
        note: tk("Сильнее всего FPS проседает в дымах, молотовых и взрывах."),
        nvidia: false,
        options: &[
            o(tk("Низко"), &[("setting.videocfg_particle_detail", "0")]),
            o(tk("Средне"), &[("setting.videocfg_particle_detail", "1")]),
            o(tk("Высоко"), &[("setting.videocfg_particle_detail", "2")]),
            o(
                tk("Очень высоко"),
                &[("setting.videocfg_particle_detail", "3")],
            ),
        ],
    },
    Setting {
        id: "ao",
        title: tk("Затенение (Ambient Occlusion)"),
        impact: Impact::Medium,
        note: tk("Мягкие тени в углах: красиво, но соперника не показывает."),
        nvidia: false,
        options: &[
            o(tk("Выкл."), &[("setting.videocfg_ao_detail", "0")]),
            o(tk("Средне"), &[("setting.videocfg_ao_detail", "2")]),
            o(tk("Высоко"), &[("setting.videocfg_ao_detail", "3")]),
        ],
    },
    Setting {
        id: "hdr",
        title: tk("Расширенный динамический диапазон"),
        impact: Impact::Low,
        note: tk("Качество рендера, а не HDR монитора. «Производительность» чуть быстрее."),
        nvidia: false,
        options: &[
            o(tk("Качество"), &[("setting.videocfg_hdr_detail", "-1")]),
            o(
                tk("Производительность"),
                &[("setting.videocfg_hdr_detail", "3")],
            ),
        ],
    },
    Setting {
        id: "fsr",
        title: "FidelityFX Super Resolution",
        impact: Impact::Medium,
        note: tk(
            "Растягивает картинку из меньшего разрешения и размывает её. Если FPS не хватает, честнее снизить разрешение.",
        ),
        nvidia: false,
        options: &[
            o(tk("Выкл."), &[("setting.videocfg_fsr_detail", "0")]),
            o(
                tk("Ультра качество"),
                &[("setting.videocfg_fsr_detail", "1")],
            ),
            o(tk("Качество"), &[("setting.videocfg_fsr_detail", "2")]),
            o(tk("Баланс"), &[("setting.videocfg_fsr_detail", "3")]),
            o(
                tk("Производительность"),
                &[("setting.videocfg_fsr_detail", "4")],
            ),
        ],
    },
    Setting {
        id: "vsync",
        title: tk("Вертикальная синхронизация"),
        impact: Impact::High,
        note: tk(
            "Ограничивает FPS частотой монитора и добавляет задержку. Включать только вместе с G-Sync и Reflex.",
        ),
        nvidia: false,
        options: &[
            o(tk("Выкл."), &[("setting.mat_vsync", "0")]),
            o(tk("Вкл."), &[("setting.mat_vsync", "1")]),
        ],
    },
    Setting {
        id: "reflex",
        title: "NVIDIA Reflex",
        impact: Impact::Low,
        note: tk(
            "Снижает задержку ввода. «+ Boost» — ещё чуть меньше задержка ценой энергопотребления.",
        ),
        nvidia: true,
        options: &[
            o(tk("Выкл."), &[("setting.r_low_latency", "0")]),
            o(tk("Вкл."), &[("setting.r_low_latency", "1")]),
            o(tk("Вкл. + Boost"), &[("setting.r_low_latency", "2")]),
        ],
    },
];

struct Preset {
    id: &'static str,
    name: &'static str,
    about: &'static str,
    /// Номер варианта для каждой настройки, в порядке `SETTINGS`.
    picks: [usize; 12],
}

const PRESETS: &[Preset] = &[
    Preset {
        id: "max",
        name: tk("Максимум FPS"),
        about: tk(
            "Для слабых ПК: всё на минимум. Динамические тени остаются «Все», чтобы видеть тени игроков в помещениях.",
        ),
        //     msaa sh dyn tex filt shd part ao hdr fsr vs rfx
        picks: [0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 1],
    },
    Preset {
        id: "balanced",
        name: tk("Золотая середина"),
        about: tk(
            "Как у большинства профи: тяжёлое (шейдеры, частицы, затенение, MSAA) выключено, тени и чёткость оставлены.",
        ),
        picks: [1, 1, 1, 1, 3, 0, 0, 0, 0, 0, 0, 1],
    },
    Preset {
        id: "quality",
        name: tk("Качество"),
        about: tk("Для мощных ПК с большим запасом FPS: красивее, но кадров меньше."),
        picks: [3, 2, 1, 2, 5, 1, 1, 1, 0, 0, 0, 1],
    },
];

fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

// ---------- файл настроек ----------

/// Строки в кавычках: `"setting.x"\t\t"1"` → ["setting.x", "1"].
pub(crate) fn quoted(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

fn parse(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| match quoted(l).as_slice() {
            [k, v] => Some((k.to_string(), v.to_string())),
            _ => None,
        })
        .collect()
}

/// Меняет значения ключей на месте; новых ключей добавляет перед закрывающей скобкой.
fn write_values(text: &str, pairs: &[(&str, &str)]) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut done = vec![false; pairs.len()];
    for line in lines.iter_mut() {
        let q = quoted(line);
        if q.len() != 2 {
            continue;
        }
        if let Some(i) = pairs.iter().position(|(k, _)| *k == q[0]) {
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            *line = format!("{indent}\"{}\"\t\t\"{}\"", pairs[i].0, pairs[i].1);
            done[i] = true;
        }
    }
    let close = lines
        .iter()
        .rposition(|l| l.trim() == "}")
        .unwrap_or(lines.len());
    let missing: Vec<String> = pairs
        .iter()
        .zip(&done)
        .filter(|(_, d)| !**d)
        .map(|((k, v), _)| format!("\t\"{k}\"\t\t\"{v}\""))
        .collect();
    lines.splice(close..close, missing);
    let mut out = lines.join(eol);
    out.push_str(eol);
    out
}

pub(crate) fn steam_root() -> Option<PathBuf> {
    let p: String = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?
        .get_value("SteamPath")
        .ok()?;
    Some(PathBuf::from(p.replace('/', "\\")))
}

pub(crate) fn active_user() -> Option<u32> {
    let id: u32 = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam\ActiveProcess")
        .ok()?
        .get_value("ActiveUser")
        .ok()?;
    (id != 0).then_some(id)
}

fn cfg_in(user_dir: &Path) -> PathBuf {
    user_dir
        .join(APP_ID)
        .join("local")
        .join("cfg")
        .join("cs2_video.txt")
}

/// Файл настроек: того аккаунта, что сейчас в Steam, иначе самый свежий.
fn video_cfg() -> Option<PathBuf> {
    let userdata = steam_root()?.join("userdata");
    if let Some(id) = active_user() {
        let p = cfg_in(&userdata.join(id.to_string()));
        if p.exists() {
            return Some(p);
        }
    }
    std::fs::read_dir(&userdata)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| cfg_in(&e.path()))
        .filter(|p| p.exists())
        .max_by_key(|p| modified_ms(p))
}

pub(crate) fn modified_ms(p: &Path) -> u64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Какой вариант настройки сейчас в файле. Нет ключа — считаем «0» (значение по умолчанию).
fn current_option(s: &Setting, cfg: &HashMap<String, String>) -> Option<usize> {
    s.options.iter().position(|opt| {
        opt.values
            .iter()
            .all(|(k, v)| cfg.get(*k).map(String::as_str).unwrap_or("0") == *v)
    })
}

fn is_nvidia(cfg: &HashMap<String, String>, hw: &Hardware) -> bool {
    match cfg.get("VendorID").and_then(|v| v.parse::<u32>().ok()) {
        Some(v) => v == hardware::VENDOR_NVIDIA,
        None => hw
            .gpu
            .as_ref()
            .is_some_and(|g| g.vendor == hardware::VENDOR_NVIDIA),
    }
}

fn settings_for(nvidia: bool) -> impl Iterator<Item = (usize, &'static Setting)> {
    SETTINGS
        .iter()
        .enumerate()
        .filter(move |(_, s)| nvidia || !s.nvidia)
}

/// Какой уровень сейчас стоит (если ровно совпадает с одним из трёх).
fn current_preset(cfg: &HashMap<String, String>, nvidia: bool) -> Option<&'static str> {
    PRESETS
        .iter()
        .find(|p| settings_for(nvidia).all(|(i, s)| current_option(s, cfg) == Some(p.picks[i])))
        .map(|p| p.id)
}

// ---------- совет ----------

/// Совет — общий для всех игр (`games::recommend`); для CS2 подсказка про разрешение конкретнее.
fn recommend(
    tier: GpuTier,
    gpu: Option<&str>,
    hz: Option<u32>,
    m: Option<Measured>,
    current: Option<&'static str>,
) -> Recommendation {
    games::recommend("CS2", tr(", например 1280×960"), tier, gpu, hz, m, current)
}

// ---------- копия и состояние ----------

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    path: String,
    saved_at: u64,
}

fn backup_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"))
        .join("cs2")
}

fn read_backup(app: &AppHandle) -> Option<BackupInfo> {
    let text = std::fs::read_to_string(backup_dir(app).join("backup.json")).ok()?;
    serde_json::from_str(&text).ok()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SettingView {
    id: &'static str,
    title: &'static str,
    impact: Impact,
    note: &'static str,
    /// Что сейчас в файле; `None` — значение не из меню.
    current: Option<&'static str>,
    current_raw: String,
    /// Что поставит каждый уровень, в порядке `presets`.
    presets: Vec<&'static str>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PresetView {
    id: &'static str,
    name: &'static str,
    about: &'static str,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Cs2Status {
    /// Нашли файл настроек CS2.
    found: bool,
    path: Option<String>,
    running: bool,
    hardware: Hardware,
    resolution: Option<String>,
    settings: Vec<SettingView>,
    presets: Vec<PresetView>,
    current_preset: Option<&'static str>,
    recommendation: Option<Recommendation>,
    backup: Option<BackupInfo>,
    /// Последний замер CS2 и сделан ли он с нынешними настройками.
    bench: Option<Benchmark>,
    bench_fresh: bool,
}

fn cs2_running(app: &AppHandle) -> bool {
    processes::running_keys(app).is_ok_and(|r| r.contains(GAME_KEY))
}

/// Какой уровень UpFPS сейчас стоит в CS2 — для подписи к замеру FPS. `None` — свои настройки.
pub fn preset_now() -> Option<String> {
    let text = std::fs::read_to_string(video_cfg()?).ok()?;
    let cfg = parse(&text);
    let prefer = match (
        cfg.get("VendorID").and_then(|v| v.parse().ok()),
        cfg.get("DeviceID").and_then(|v| v.parse().ok()),
    ) {
        (Some(v), Some(d)) => Some((v, d)),
        _ => None,
    };
    let nvidia = is_nvidia(&cfg, &hardware::detect(prefer));
    // По-русски: пишется в замер (fps.json), экран переводит при выводе.
    preset(current_preset(&cfg, nvidia)?).map(|p| p.name.to_string())
}

pub fn status(app: &AppHandle) -> Cs2Status {
    let path = video_cfg();
    let text = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok());
    let cfg = text.as_deref().map(parse).unwrap_or_default();
    let prefer = match (
        cfg.get("VendorID").and_then(|v| v.parse().ok()),
        cfg.get("DeviceID").and_then(|v| v.parse().ok()),
    ) {
        (Some(v), Some(d)) => Some((v, d)),
        _ => None,
    };
    let hw = hardware::detect(prefer);
    let nvidia = is_nvidia(&cfg, &hw);
    let found = text.is_some();

    let settings = if found {
        settings_for(nvidia)
            .map(|(i, s)| {
                let cur = current_option(s, &cfg);
                SettingView {
                    id: s.id,
                    title: tr(s.title),
                    impact: s.impact,
                    note: tr(s.note),
                    current: cur.map(|c| tr(s.options[c].label)),
                    current_raw: s.options[0]
                        .values
                        .iter()
                        .map(|(k, _)| cfg.get(*k).cloned().unwrap_or_else(|| "—".into()))
                        .collect::<Vec<_>>()
                        .join(" / "),
                    presets: PRESETS
                        .iter()
                        .map(|p| tr(s.options[p.picks[i]].label))
                        .collect(),
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let current = if found {
        current_preset(&cfg, nvidia)
    } else {
        None
    };

    let bench = fps::latest(app, GAME_KEY);
    let changed_at = path.as_deref().map(modified_ms).unwrap_or(0);
    let bench_fresh = bench.as_ref().is_some_and(|b| b.at > changed_at);
    let measured = bench.as_ref().filter(|_| bench_fresh).map(|b| Measured {
        low1: b.low1_fps,
        gpu_share: b.gpu_share,
    });
    let recommendation = found.then(|| {
        let g = hw.gpu.as_ref();
        recommend(
            g.map(|g| g.tier).unwrap_or(GpuTier::Unknown),
            g.map(|g| g.name.as_str()),
            hw.display.as_ref().map(|d| d.hz),
            measured,
            current,
        )
    });
    let resolution = match (
        cfg.get("setting.defaultres"),
        cfg.get("setting.defaultresheight"),
    ) {
        (Some(w), Some(h)) => Some(format!("{w}×{h}")),
        _ => None,
    };

    Cs2Status {
        found,
        path: path.map(|p| p.to_string_lossy().into_owned()),
        running: cs2_running(app),
        hardware: hw,
        resolution,
        settings,
        presets: PRESETS
            .iter()
            .map(|p| PresetView {
                id: p.id,
                name: tr(p.name),
                about: tr(p.about),
            })
            .collect(),
        current_preset: current,
        recommendation,
        backup: read_backup(app),
        bench,
        bench_fresh,
    }
}

/// Пишем через временный файл рядом, чтобы при сбое не остался обрезанный файл.
pub(crate) fn write_file(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("upfps.tmp");
    std::fs::write(&tmp, text).map_err(|e| crate::trf!("не удалось записать настройки: {e}", e))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        crate::trf!("не удалось записать настройки: {e}", e)
    })
}

const CLOSE_GAME: &str =
    tk("Сначала закрой CS2: при выходе игра перезапишет файл своими настройками.");

#[tauri::command]
pub fn cs2_status(app: AppHandle) -> Cs2Status {
    status(&app)
}

#[tauri::command]
pub fn cs2_apply(app: AppHandle, preset: String) -> Result<Cs2Status, String> {
    let p = self::preset(&preset).ok_or(tr("неизвестный уровень настроек"))?;
    if cs2_running(&app) {
        return Err(tr(CLOSE_GAME).into());
    }
    let path = video_cfg().ok_or(tr(
        "Не нашёл файл настроек CS2. Запусти игру хотя бы раз и зайди в настройки видео.",
    ))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| crate::trf!("не удалось прочитать настройки: {e}", e))?;
    let cfg = parse(&text);

    // Копия исходного файла — один раз, до первого изменения: её и вернёт «Как было».
    let dir = backup_dir(&app);
    if read_backup(&app).is_none() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| crate::trf!("не удалось сохранить копию: {e}", e))?;
        std::fs::write(dir.join("cs2_video.txt"), &text)
            .map_err(|e| crate::trf!("не удалось сохранить копию: {e}", e))?;
        let info = BackupInfo {
            path: path.to_string_lossy().into_owned(),
            saved_at: now_ms(),
        };
        let json = serde_json::to_string_pretty(&info).unwrap_or_default();
        std::fs::write(dir.join("backup.json"), json)
            .map_err(|e| crate::trf!("не удалось сохранить копию: {e}", e))?;
    }

    let hw = hardware::detect(None);
    let nvidia = is_nvidia(&cfg, &hw);
    let pairs: Vec<(&str, &str)> = settings_for(nvidia)
        .flat_map(|(i, s)| s.options[p.picks[i]].values.iter().copied())
        .collect();
    write_file(&path, &write_values(&text, &pairs))?;
    Ok(status(&app))
}

#[tauri::command]
pub fn cs2_revert(app: AppHandle) -> Result<Cs2Status, String> {
    let info = read_backup(&app).ok_or(tr("Возвращать нечего: UpFPS настройки CS2 не менял."))?;
    if cs2_running(&app) {
        return Err(tr(CLOSE_GAME).into());
    }
    let dir = backup_dir(&app);
    let text = std::fs::read_to_string(dir.join("cs2_video.txt"))
        .map_err(|e| crate::trf!("копия настроек не читается: {e}", e))?;
    write_file(Path::new(&info.path), &text)?;
    let _ = std::fs::remove_file(dir.join("cs2_video.txt"));
    let _ = std::fs::remove_file(dir.join("backup.json"));
    Ok(status(&app))
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Файл с этого ПК (всё на максимуме).
    const SAMPLE: &str = "\"video.cfg\"\r\n{\r\n\t\"setting.defaultres\"\t\t\"1920\"\r\n\t\"setting.mat_vsync\"\t\t\"0\"\r\n\
\t\"VendorID\"\t\t\"4318\"\r\n\t\"setting.shaderquality\"\t\t\"1\"\r\n\t\"setting.r_texturefilteringquality\"\t\t\"5\"\r\n\
\t\"setting.msaa_samples\"\t\t\"4\"\r\n\t\"setting.r_csgo_cmaa_enable\"\t\t\"0\"\r\n\t\"setting.videocfg_shadow_quality\"\t\t\"3\"\r\n\
\t\"setting.videocfg_dynamic_shadows\"\t\t\"1\"\r\n\t\"setting.videocfg_texture_detail\"\t\t\"2\"\r\n\
\t\"setting.videocfg_particle_detail\"\t\t\"3\"\r\n\t\"setting.videocfg_ao_detail\"\t\t\"3\"\r\n\
\t\"setting.videocfg_hdr_detail\"\t\t\"-1\"\r\n\t\"setting.videocfg_fsr_detail\"\t\t\"0\"\r\n\t\"setting.r_low_latency\"\t\t\"1\"\r\n}\r\n";

    #[test]
    fn presets_cover_every_setting() {
        for p in PRESETS {
            for (i, s) in SETTINGS.iter().enumerate() {
                assert!(p.picks[i] < s.options.len(), "{}: {}", p.id, s.id);
            }
        }
        // Динамические тени — «Все» на любом уровне (совет Valve), FSR и V-Sync выключены.
        for p in PRESETS {
            assert_eq!(SETTINGS[2].options[p.picks[2]].label, "Все");
            assert_eq!(SETTINGS[9].options[p.picks[9]].label, "Выкл.");
            assert_eq!(SETTINGS[10].options[p.picks[10]].label, "Выкл.");
        }
    }

    #[test]
    fn reads_current_settings() {
        let cfg = parse(SAMPLE);
        assert_eq!(
            cfg.get("setting.msaa_samples").map(String::as_str),
            Some("4")
        );
        let label = |id: &str| {
            let s = SETTINGS.iter().find(|s| s.id == id).unwrap();
            current_option(s, &cfg).map(|i| s.options[i].label)
        };
        assert_eq!(label("msaa"), Some("4x MSAA"));
        assert_eq!(label("shadows"), Some("Очень высоко"));
        assert_eq!(label("ao"), Some("Высоко"));
        assert_eq!(label("hdr"), Some("Качество"));
        assert_eq!(current_preset(&cfg, true), None);
    }

    #[test]
    fn applying_a_preset_rewrites_in_place() {
        let p = preset("balanced").unwrap();
        let pairs: Vec<(&str, &str)> = settings_for(true)
            .flat_map(|(i, s)| s.options[p.picks[i]].values.iter().copied())
            .collect();
        let out = write_values(SAMPLE, &pairs);
        assert!(out.contains("\r\n") && !out.contains("\r\r"));
        let cfg = parse(&out);
        assert_eq!(current_preset(&cfg, true), Some("balanced"));
        // Чужие ключи не тронуты, порядок и разрешение на месте.
        assert_eq!(
            cfg.get("setting.defaultres").map(String::as_str),
            Some("1920")
        );
        assert!(out.starts_with("\"video.cfg\"\r\n{\r\n\t\"setting.defaultres\""));
        assert!(out.trim_end().ends_with('}'));
        // Повторное применение ничего не меняет.
        assert_eq!(write_values(&out, &pairs), out);
    }

    #[test]
    fn missing_keys_are_added_before_brace() {
        let out = write_values(
            "\"video.cfg\"\n{\n\t\"a\"\t\t\"1\"\n}\n",
            &[("a", "2"), ("b", "3")],
        );
        assert_eq!(
            out,
            "\"video.cfg\"\n{\n\t\"a\"\t\t\"2\"\n\t\"b\"\t\t\"3\"\n}\n"
        );
    }

    #[test]
    fn advice_follows_hardware_and_measurement() {
        use GpuTier::*;
        let m = |low1, share| {
            Some(Measured {
                low1,
                gpu_share: Some(share),
            })
        };
        // Без замера — по видеокарте.
        assert_eq!(
            recommend(Strong, None, Some(180), None, None).preset,
            "balanced"
        );
        assert_eq!(recommend(Weak, None, Some(144), None, None).preset, "max");
        // Видеокарта не тянет — на ступень легче текущего.
        assert_eq!(
            recommend(Mid, None, Some(144), m(90.0, 0.97), Some("quality")).preset,
            "balanced"
        );
        assert_eq!(
            recommend(Mid, None, Some(144), m(90.0, 0.97), Some("balanced")).preset,
            "max"
        );
        let r = recommend(Weak, None, Some(144), m(60.0, 0.99), Some("max"));
        assert_eq!(r.preset, "max");
        assert!(r.reasons.iter().any(|t| t.contains("разрешение")));
        // Упор в процессор — графика не поможет, честно говорим.
        let r = recommend(Strong, None, Some(180), m(300.0, 0.45), None);
        assert_eq!(r.preset, "balanced");
        assert!(r.reasons.iter().any(|t| t.contains("процессор")));
        // Слабая видеокарта, но FPS с запасом и упор в процессор — можно середину.
        assert_eq!(
            recommend(Weak, None, Some(60), m(120.0, 0.5), None).preset,
            "balanced"
        );
    }

    #[test]
    #[ignore = "читает настоящий cs2_video.txt этого ПК (ничего не пишет)"]
    fn live_cfg() {
        let p = video_cfg().expect("файл");
        let cfg = parse(&std::fs::read_to_string(&p).unwrap());
        println!("{}", p.display());
        for s in SETTINGS {
            println!(
                "{:<34} {:?}",
                s.title,
                current_option(s, &cfg).map(|i| s.options[i].label)
            );
        }
        println!("уровень: {:?}", current_preset(&cfg, true));
    }
}
