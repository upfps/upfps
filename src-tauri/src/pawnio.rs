//! Температура процессора через драйвер PawnIO (namazso, https://pawnio.eu).
//!
//! Windows сама температуру процессора не отдаёт: её читают из регистров процессора, а это может только драйвер.
//! WinRing0 не используем (Defender считает его уязвимым). PawnIO выполняет лишь подписанные автором модули,
//! у каждого — свой закрытый список действий. Им пользуются LibreHardwareMonitor и FanControl.
//!
//! - Драйвер ставится только по согласию: галочка в установщике UpFPS (по умолчанию снята) или кнопка
//!   в «Мониторинге» (`PawnIO_setup.exe -install -silent`, неизменённый установщик 2.2.0 рядом с программой).
//!   Удаляется по кнопке — если ставили мы. Если PawnIO уже был, не удаляем.
//! - Говорим с драйвером напрямую через DeviceIoControl, без PawnIOLib.dll. Модули AMDFamily17 и IntelMSR
//!   (0.2.12, LGPL-2.1) вшиты в программу. Вызываем только чтение: `ioctl_read_smn`, `ioctl_read_msr`.
//! - AMD Zen 1–5: регистр SMN 0x59800 (Tctl), как Linux k10temp и LHM; общий с HWiNFO мьютекс `Global\Access_PCI`.
//! - Intel: MSR 0x1B1 (температура пакета) и TjMax из 0x1A2.
//!
//! Открыть драйвер может только администратор (UpFPS в релизе так и работает).
//! Подробности и источники — `research/pawnio.md`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

const DEVICE: &str = r"\\?\GLOBALROOT\Device\PawnIO";
const IOCTL_LOAD: u32 = 0xA1B2_2084;
const IOCTL_EXEC: u32 = 0xA1B2_2104;
const IOCTL_VERSION: u32 = 0xA1B2_2184;

static AMD_MODULE: &[u8] = include_bytes!("../binaries/pawnio/AMDFamily17.bin");
static INTEL_MODULE: &[u8] = include_bytes!("../binaries/pawnio/IntelMSR.bin");

/// Как часто пробовать открыть драйвер, если его нет (вдруг поставили).
const RETRY: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// ---------- драйвер ----------

struct Device(HANDLE);

// SAFETY: ручка устройства не привязана к потоку; пользуемся ею под мьютексом `system`.
unsafe impl Send for Device {}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: ручка из CreateFileW, закрываем один раз.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Device {
    fn open() -> Option<Self> {
        let path = wide(DEVICE);
        // SAFETY: строка с нулём в конце; ручку закрывает Drop.
        let h = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            )
        };
        (h != INVALID_HANDLE_VALUE && !h.is_null()).then_some(Self(h))
    }

    fn ioctl(&self, code: u32, input: &[u8], out: &mut [u8]) -> Result<usize, String> {
        let mut got = 0u32;
        // SAFETY: буферы живут до конца вызова, размеры переданы точно.
        let ok = unsafe {
            DeviceIoControl(
                self.0,
                code,
                if input.is_empty() {
                    std::ptr::null()
                } else {
                    input.as_ptr().cast()
                },
                input.len() as u32,
                if out.is_empty() {
                    std::ptr::null_mut()
                } else {
                    out.as_mut_ptr().cast()
                },
                out.len() as u32,
                &mut got,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(got as usize)
    }

    /// Версия драйвера: (major << 16) | (minor << 8) | patch.
    fn version(&self) -> Option<u32> {
        let mut out = [0u8; 4];
        (self.ioctl(IOCTL_VERSION, &[], &mut out).ok()? == 4).then(|| u32::from_le_bytes(out))
    }

    fn load(&self, blob: &[u8]) -> Result<(), String> {
        self.ioctl(IOCTL_LOAD, blob, &mut []).map(|_| ())
    }

    /// Вызов функции модуля: 32 байта имени + входные u64, на выходе `out` u64.
    fn exec(&self, name: &str, input: &[u64], out: usize) -> Result<Vec<u64>, String> {
        let mut buf = [0u8; 32].to_vec();
        buf[..name.len().min(31)].copy_from_slice(&name.as_bytes()[..name.len().min(31)]);
        for v in input {
            buf.extend(v.to_le_bytes());
        }
        let mut o = vec![0u8; out * 8];
        let n = self.ioctl(IOCTL_EXEC, &buf, &mut o)?;
        Ok(o[..n]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect())
    }
}

fn fmt_version(v: u32) -> String {
    format!("{}.{}.{}", v >> 16, (v >> 8) & 0xFF, v & 0xFF)
}

// ---------- процессор ----------

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Vendor {
    Amd,
    Intel,
    Other,
}

#[derive(Debug, Clone, Copy)]
struct Cpu {
    vendor: Vendor,
    family: u32,
    /// Intel: есть датчик пакета (CPUID 06h, EAX бит 6).
    package_sensor: bool,
}

fn cpu() -> Cpu {
    use std::arch::x86_64::__cpuid;
    let (v, f, t) = (__cpuid(0), __cpuid(1), __cpuid(6));
    let mut id = Vec::with_capacity(12);
    for r in [v.ebx, v.edx, v.ecx] {
        id.extend(r.to_le_bytes());
    }
    let vendor = match &id[..] {
        b"AuthenticAMD" => Vendor::Amd,
        b"GenuineIntel" => Vendor::Intel,
        _ => Vendor::Other,
    };
    let base_family = (f.eax >> 8) & 0xF;
    let family = if base_family == 0xF {
        base_family + ((f.eax >> 20) & 0xFF)
    } else {
        base_family
    };
    Cpu {
        vendor,
        family,
        package_sensor: t.eax & (1 << 6) != 0,
    }
}

fn supported(c: &Cpu) -> bool {
    match c.vendor {
        Vendor::Amd => (0x17..=0x1A).contains(&c.family),
        Vendor::Intel => true,
        Vendor::Other => false,
    }
}

/// AMD: THM_TCON_CUR_TMP → °C (Tctl). Как в Linux k10temp.
fn amd_tctl(raw: u32) -> f32 {
    let mut t = ((raw >> 21) & 0x7FF) as f32 * 0.125;
    if raw & (1 << 19) != 0 || raw & 0x30000 == 0x30000 {
        t -= 49.0;
    }
    t
}

/// Tctl первых Ryzen завышен специально (для вентиляторов): Tdie = Tctl − смещение.
fn amd_offset(brand: &str) -> f32 {
    let b = brand.to_lowercase();
    if ["1600x", "1700x", "1800x"].iter().any(|m| b.contains(m)) {
        20.0
    } else if b.contains("2700x") {
        10.0
    } else if b.contains("threadripper 19") || b.contains("threadripper 29") {
        27.0
    } else {
        0.0
    }
}

/// Intel: IA32_(PACKAGE_)THERM_STATUS → °C. `None` — значение не готово (бит 31).
fn intel_temp(tjmax: u32, status: u64) -> Option<f32> {
    (status & (1 << 31) != 0).then_some(tjmax as f32 - ((status >> 16) & 0x7F) as f32)
}

// ---------- датчик для мониторинга ----------

/// Держит драйвер открытым между замерами. Пока драйвера нет — пробует раз в 30 с.
pub struct CpuSensor {
    cpu: Cpu,
    offset: f32,
    dev: Option<Device>,
    pci_mutex: HANDLE,
    tjmax: u32,
    next_try: Option<Instant>,
    /// Пока удаляем драйвер — не открываем.
    paused: bool,
    last: Option<f32>,
}

// SAFETY: ручки драйвера и мьютекса не привязаны к потоку; сэмплер живёт под мьютексом `system`.
unsafe impl Send for CpuSensor {}

impl Default for CpuSensor {
    fn default() -> Self {
        let cpu = cpu();
        let offset = crate::hardware::cpu_name()
            .map(|n| amd_offset(&n))
            .unwrap_or(0.0);
        Self {
            cpu,
            offset,
            dev: None,
            pci_mutex: std::ptr::null_mut(),
            tjmax: 100,
            next_try: None,
            paused: false,
            last: None,
        }
    }
}

impl Drop for CpuSensor {
    fn drop(&mut self) {
        if !self.pci_mutex.is_null() {
            // SAFETY: ручка из CreateMutexW.
            unsafe {
                CloseHandle(self.pci_mutex);
            }
        }
    }
}

impl CpuSensor {
    fn connect(&mut self) {
        if self.paused
            || !supported(&self.cpu)
            || self.next_try.is_some_and(|t| t.elapsed() < RETRY)
        {
            return;
        }
        self.next_try = Some(Instant::now());
        let Some(dev) = Device::open() else { return };
        let blob = if self.cpu.vendor == Vendor::Amd {
            AMD_MODULE
        } else {
            INTEL_MODULE
        };
        if dev.load(blob).is_err() {
            return;
        }
        if self.cpu.vendor == Vendor::Intel {
            self.tjmax = dev
                .exec("ioctl_read_msr", &[0x1A2], 1)
                .ok()
                .and_then(|v| v.first().copied())
                .map(|v| ((v >> 16) & 0xFF) as u32)
                .filter(|&t| t > 0)
                .unwrap_or(100);
        } else if self.pci_mutex.is_null() {
            let name = wide(r"Global\Access_PCI");
            // SAFETY: строка с нулём; ручку закрывает Drop.
            self.pci_mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        }
        self.dev = Some(dev);
    }

    fn read(&self) -> Option<f32> {
        let dev = self.dev.as_ref()?;
        match self.cpu.vendor {
            Vendor::Amd => {
                // Шину PCI делим с HWiNFO, LHM и др.: ждём общий замок не дольше 10 мс.
                let locked = !self.pci_mutex.is_null()
                    // SAFETY: ручка мьютекса открыта.
                    && matches!(unsafe { WaitForSingleObject(self.pci_mutex, 10) }, WAIT_OBJECT_0 | WAIT_ABANDONED);
                if !locked {
                    return None;
                }
                let raw = dev.exec("ioctl_read_smn", &[0x0005_9800], 1);
                // SAFETY: замок наш.
                unsafe {
                    ReleaseMutex(self.pci_mutex);
                }
                let t = amd_tctl(*raw.ok()?.first()? as u32) - self.offset;
                (0.0..125.0).contains(&t).then_some(t)
            }
            Vendor::Intel => {
                let msr = if self.cpu.package_sensor {
                    0x1B1
                } else {
                    0x19C
                };
                let v = *dev.exec("ioctl_read_msr", &[msr], 1).ok()?.first()?;
                intel_temp(self.tjmax, v).filter(|t| (0.0..125.0).contains(t))
            }
            Vendor::Other => None,
        }
    }

    /// Температура процессора, °C. Не прочиталась в этот раз (занят общий замок) — прошлое значение.
    pub fn sample(&mut self) -> Option<f32> {
        if self.dev.is_none() {
            self.connect();
        }
        self.dev.as_ref()?;
        match self.read() {
            Some(t) => self.last = Some(t),
            None if self.dev.as_ref().and_then(Device::version).is_none() => {
                // Драйвер пропал (удалили) — закрываемся и ждём.
                self.dev = None;
                self.last = None;
            }
            None => {}
        }
        self.last
    }

    pub fn working(&self) -> bool {
        self.dev.is_some()
    }

    /// Закрыть драйвер (перед удалением) или снова разрешить открывать.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused {
            self.dev = None;
            self.last = None;
        }
        self.next_try = None;
    }
}

// ---------- установка ----------

#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    /// PawnIO поставил UpFPS — значит, и удалить может.
    installed_by_us: bool,
    /// Установщик попросил перезагрузку.
    reboot: bool,
}

fn saved_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_data_dir()
        .unwrap_or_else(|_| std::env::temp_dir().join("UpFPS"))
        .join("pawnio.json")
}

fn load_saved(app: &AppHandle) -> Saved {
    std::fs::read_to_string(saved_path(app))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn store(app: &AppHandle, s: &Saved) {
    let p = saved_path(app);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, serde_json::to_string_pretty(s).unwrap_or_default());
    // Метка рядом с установщиком PawnIO: по ней деинсталлятор UpFPS предложит удалить и драйвер
    // (папку данных пользователя деинсталлятор не читает).
    if let Some(mark) = setup_exe(app).and_then(|e| e.parent().map(|d| d.join(OURS_MARK))) {
        if s.installed_by_us {
            let _ = std::fs::write(mark, b"");
        } else {
            let _ = std::fs::remove_file(mark);
        }
    }
}

/// Имя метки; то же имя — в `windows/hooks.nsh`. Метку ставит и установщик UpFPS,
/// если драйвер поставили его галочкой.
const OURS_MARK: &str = "installed-by-upfps";

/// Метка «PawnIO ставила UpFPS» рядом с его установщиком (из программы или из установщика UpFPS).
fn marked(app: &AppHandle) -> bool {
    setup_exe(app)
        .and_then(|e| e.parent().map(|d| d.join(OURS_MARK)))
        .is_some_and(|m| m.is_file())
}

/// Для установщика UpFPS: `upfps.exe --pawnio-check` → код 0, если страницу с галочкой стоит
/// показать (температуру этого процессора читать умеем, драйвера ещё нет), иначе 1.
pub const CHECK_ARG: &str = "--pawnio-check";

fn can_offer(supported: bool, presence: Result<bool, String>) -> bool {
    supported && matches!(presence, Ok(false))
}

pub fn cli_check() -> Option<i32> {
    std::env::args().any(|a| a == CHECK_ARG).then(|| {
        if can_offer(supported(&cpu()), installed()) {
            0
        } else {
            1
        }
    })
}

/// Драйвер установлен: есть служба PawnIO.
fn installed() -> Result<bool, String> {
    crate::services::exists("PawnIO")
}

fn setup_exe(app: &AppHandle) -> Option<PathBuf> {
    let p = app
        .path()
        .resource_dir()
        .ok()?
        .join("pawnio")
        .join("PawnIO_setup.exe");
    p.is_file().then_some(p)
}

fn run_setup(app: &AppHandle, arg: &str) -> Result<i32, String> {
    use std::os::windows::process::CommandExt;
    let exe = setup_exe(app).ok_or(crate::i18n::tr(
        "Установщик PawnIO не найден рядом с программой.",
    ))?;
    let status = std::process::Command::new(&exe)
        .args([arg, "-silent"])
        .creation_flags(crate::winutil::CREATE_NO_WINDOW)
        .status()
        .map_err(|e| match e.raw_os_error() {
            Some(740) => {
                crate::i18n::tr("Нужны права администратора: запусти UpFPS от администратора.")
                    .to_string()
            }
            _ => crate::trf!("Не удалось запустить установщик PawnIO: {e}", e),
        })?;
    Ok(status.code().unwrap_or(-1))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SensorsStatus {
    cpu: Option<String>,
    /// Процессор, температуру которого умеем читать (AMD Ryzen, Intel).
    supported: bool,
    installed: bool,
    installed_by_us: bool,
    version: Option<String>,
    /// Драйвер открыт, температура читается.
    working: bool,
    temp: Option<f32>,
    admin: bool,
    reboot: bool,
    /// Установщик лежит рядом с программой.
    available: bool,
}

pub fn status(app: &AppHandle) -> SensorsStatus {
    let saved = load_saved(app);
    let c = cpu();
    let (working, temp) = crate::system::with_sys(app, |i| {
        let t = i.cpu.sample();
        (i.cpu.working(), t)
    })
    .unwrap_or((false, None));
    let installed = installed().unwrap_or(working);
    SensorsStatus {
        cpu: crate::hardware::cpu_name(),
        supported: supported(&c),
        installed,
        installed_by_us: installed && (saved.installed_by_us || marked(app)),
        version: installed
            .then(|| Device::open().and_then(|d| d.version()).map(fmt_version))
            .flatten(),
        working,
        temp,
        admin: crate::winutil::is_elevated(),
        reboot: installed && saved.reboot,
        available: setup_exe(app).is_some(),
    }
}

#[tauri::command]
pub fn sensors_status(app: AppHandle) -> SensorsStatus {
    status(&app)
}

#[tauri::command]
pub async fn sensors_install(app: AppHandle) -> Result<SensorsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if installed()? {
            let _ = crate::system::with_sys(&app, |i| i.cpu.set_paused(false));
            return Ok(status(&app));
        }
        if !crate::winutil::is_elevated() {
            return Err(crate::i18n::tr(
                "Нужны права администратора: запусти UpFPS от администратора.",
            )
            .to_string());
        }
        let code = run_setup(&app, "-install")?;
        if code != 0 && code != 3010 {
            return Err(crate::trf!(
                "Установщик PawnIO завершился с ошибкой (код {code}).",
                code
            ));
        }
        store(
            &app,
            &Saved {
                installed_by_us: true,
                reboot: code == 3010,
            },
        );
        let _ = crate::system::with_sys(&app, |i| i.cpu.set_paused(false));
        Ok(status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sensors_uninstall(app: AppHandle) -> Result<SensorsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let saved = load_saved(&app);
        if !installed()? {
            store(&app, &Saved::default());
            return Ok(status(&app));
        }
        if !saved.installed_by_us && !marked(&app) {
            return Err(crate::i18n::tr("PawnIO поставила другая программа — UpFPS его не удаляет: им могут пользоваться другие.").into());
        }
        // Удаление не пройдёт, пока драйвер открыт: закрываем свой датчик и OpenRGB.
        let _ = crate::system::with_sys(&app, |i| i.cpu.set_paused(true));
        crate::rgb::shutdown(&app);
        let code = run_setup(&app, "-uninstall")?;
        if code != 0 && code != 3010 {
            let _ = crate::system::with_sys(&app, |i| i.cpu.set_paused(false));
            return Err(if code == 0x425 {
                crate::i18n::tr("Драйвер сейчас занят другой программой (LibreHardwareMonitor, FanControl и т. п.) — закрой её и повтори.").into()
            } else {
                crate::trf!("Удаление PawnIO завершилось с ошибкой (код {code}).", code)
            });
        }
        store(&app, &Saved::default());
        let _ = crate::system::with_sys(&app, |i| i.cpu.set_paused(false));
        Ok(status(&app))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_only_when_absence_is_confirmed() {
        assert!(can_offer(true, Ok(false)));
        assert!(!can_offer(true, Ok(true)));
        assert!(!can_offer(true, Err("access denied".into())));
        assert!(!can_offer(false, Ok(false)));
    }

    #[test]
    fn amd_decoding() {
        // 45.5 °C без сдвига: 45.5 / 0.125 = 364.
        assert_eq!(amd_tctl(364 << 21), 45.5);
        // Диапазон со сдвигом −49 (бит 19).
        assert_eq!(amd_tctl((364 << 21) | (1 << 19)), -3.5);
        assert_eq!(amd_tctl((800 << 21) | 0x30000), 51.0);
        assert_eq!(amd_offset("AMD Ryzen 7 1700X Eight-Core Processor"), 20.0);
        assert_eq!(amd_offset("AMD Ryzen 7 7800X3D 8-Core Processor"), 0.0);
    }

    #[test]
    fn intel_decoding() {
        let v = (1u64 << 31) | (35 << 16);
        assert_eq!(intel_temp(100, v), Some(65.0));
        assert_eq!(intel_temp(100, 35 << 16), None);
    }

    #[test]
    fn this_cpu_is_known() {
        let c = cpu();
        eprintln!("{c:?}");
        assert_ne!(c.vendor, Vendor::Other);
    }

    /// От администратора, с установленным PawnIO: `cargo test live_cpu_temp -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_cpu_temp() {
        let mut s = CpuSensor::default();
        for _ in 0..3 {
            eprintln!(
                "температура: {:?}, драйвер открыт: {}",
                s.sample(),
                s.working()
            );
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}
