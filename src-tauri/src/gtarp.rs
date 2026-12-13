//! GTA V на RP-серверах: предупреждение, пока открыт лаунчер проекта (research/gta-rp-launchers.md).

use tauri::AppHandle;

use crate::processes;

/// Вики Majestic («Проблемы и решения»): с этими программами игра вылетает при запуске или пишет
/// «Ошибка внедрения патча». Ключ процесса и как назвать.
const MAJESTIC_CRASH: &[(&str, &str)] = &[
    ("msiafterburner", "MSI Afterburner"),
    ("rtss", "RivaTuner"),
    ("razercortex", "Razer Cortex"),
    ("memreduct", "Mem Reduct"),
    ("asc", "Advanced SystemCare"),
];

/// Предупредили ли за то время, что открыт лаунчер Majestic.
#[derive(Default)]
pub struct Watch {
    warned: bool,
}

/// Что из списка открыто, если открыт лаунчер Majestic. `None` — лаунчер закрыт.
fn majestic_conflicts<'a>(keys: impl Iterator<Item = &'a str>) -> Option<Vec<&'static str>> {
    let mut launcher = false;
    let mut open = Vec::new();
    for k in keys {
        launcher |= k.starts_with("majestic launcher");
        if let Some((_, name)) = MAJESTIC_CRASH.iter().find(|(e, _)| *e == k)
            && !open.contains(name)
        {
            open.push(*name);
        }
    }
    launcher.then_some(open)
}

/// Зовёт `gamemode::start_monitor` раз в 3 с.
pub fn watch(app: &AppHandle, sys: &sysinfo::System, w: &mut Watch) {
    let keys: Vec<String> = sys
        .processes()
        .values()
        .map(processes::process_key)
        .collect();
    match majestic_conflicts(keys.iter().map(String::as_str)) {
        None => w.warned = false,
        Some(open) if !open.is_empty() && !w.warned => {
            w.warned = true;
            crate::toast::show(
                app,
                crate::i18n::tr("Majestic: с этими программами игра вылетает"),
                &crate::trf!(
                    "Открыты: {open}. Majestic пишет, что из-за них игра закрывается при запуске или выдаёт «Ошибку внедрения патча». Закрой их до входа в игру.",
                    open = open.join(", ")
                ),
            );
        }
        Some(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn majestic_list() {
        assert_eq!(majestic_conflicts(["rtss", "steam"].into_iter()), None);
        assert_eq!(
            majestic_conflicts(["majestic launcher", "rtss", "msiafterburner", "rtss"].into_iter()),
            Some(vec!["RivaTuner", "MSI Afterburner"])
        );
        assert_eq!(
            majestic_conflicts(["majestic launcher ru"].into_iter()),
            Some(vec![])
        );
    }
}
