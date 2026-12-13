//! Общий доступ к sysinfo и быстрые показатели: загрузка CPU и ОЗУ, температура и загрузка
//! видеокарты (`gpustats.rs`), температура процессора — через драйвер PawnIO (`pawnio.rs`),
//! если пользователь его поставил: без драйвера Windows её не отдаёт.

use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use serde::Serialize;
use sysinfo::System;
use tauri::{AppHandle, Manager};

pub struct Inner {
    pub sys: System,
    /// Когда последний раз обновлялись процессы: загрузку CPU по процессам
    /// sysinfo считает по разнице между двумя обновлениями.
    pub procs_at: Option<Instant>,
    pub gpu: crate::gpustats::GpuSampler,
    pub cpu: crate::pawnio::CpuSensor,
}

/// Один `System` на всё приложение, под мьютексом.
pub struct SystemState(Mutex<Option<Inner>>);

impl SystemState {
    pub fn new() -> Self {
        let inner = System::new().ok().map(|mut sys| {
            sys.refresh_cpu_usage();
            Inner {
                sys,
                procs_at: None,
                gpu: Default::default(),
                cpu: Default::default(),
            }
        });
        Self(Mutex::new(inner))
    }
}

/// Захватывает `System` и выполняет `f`. Вызывать вне главного потока.
pub fn with_sys<T>(app: &AppHandle, f: impl FnOnce(&mut Inner) -> T) -> Result<T, String> {
    let state = app.state::<SystemState>();
    let mut guard: MutexGuard<'_, Option<Inner>> = state
        .0
        .lock()
        .map_err(|_| crate::i18n::tr("состояние системы недоступно").to_string())?;
    let inner = guard
        .as_mut()
        .ok_or_else(|| crate::i18n::tr("не удалось прочитать данные системы").to_string())?;
    Ok(f(inner))
}

/// Объём оперативной памяти компьютера, байты (без захвата общего `System`).
pub fn total_memory_bytes() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: структура с заполненным полем размера, Windows пишет только в неё.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            m.ullTotalPhys
        } else {
            0
        }
    }
}

/// Логических ядер: нужно, чтобы привести загрузку процесса к процентам от всего CPU.
pub fn logical_cpus(sys: &System) -> usize {
    match sys.cpus().len() {
        0 => std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        n => n,
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    cpu_load: f32,
    ram_used_bytes: u64,
    ram_total_bytes: u64,
    /// °C; `None` — драйвера датчиков (PawnIO) нет.
    cpu_temp: Option<f32>,
    gpu_name: Option<String>,
    /// °C; `None` — драйвер видеокарты температуру не сообщает.
    gpu_temp: Option<f32>,
    gpu_load: Option<f32>,
}

#[tauri::command]
pub async fn system_snapshot(app: AppHandle) -> Result<Snapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        with_sys(&app, |inner| {
            inner.sys.refresh_cpu_usage();
            inner.sys.refresh_memory();
            let gpu = inner.gpu.sample();
            Snapshot {
                cpu_load: inner.sys.global_cpu_usage(),
                ram_used_bytes: inner.sys.used_memory(),
                ram_total_bytes: inner.sys.total_memory(),
                cpu_temp: inner.cpu.sample(),
                gpu_name: gpu.name,
                gpu_temp: gpu.temp,
                gpu_load: gpu.load,
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
