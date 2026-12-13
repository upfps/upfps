//! Температура и загрузка видеокарты — так же, как их показывает диспетчер задач Windows:
//! температуру сообщает сам драйвер видеокарты (D3DKMT, данные адаптера), загрузку считают
//! счётчики Windows «GPU Engine». Без своих драйверов и без прав администратора.
//! Температуру отдают драйверы WDDM 2.4+ (Windows 10 1803+) — NVIDIA и AMD обычно да,
//! встроенная графика — не всегда; тогда показываем только загрузку.

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_CLOSEADAPTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_QUERYADAPTERINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters2,
    D3DKMTQueryAdapterInfo, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERREGISTRYINFO,
    KMTQUERYADAPTERINFOTYPE,
};
use windows_sys::Win32::Foundation::LUID;
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GpuStats {
    pub name: Option<String>,
    /// °C; `None` — драйвер не сообщает.
    pub temp: Option<f32>,
    /// Загрузка, % (самый занятый движок, как в диспетчере задач).
    pub load: Option<f32>,
}

struct Adapter {
    handle: u32,
    luid: LUID,
    name: String,
}

fn query<T>(handle: u32, ty: KMTQUERYADAPTERINFOTYPE, out: &mut T) -> bool {
    let mut q = D3DKMT_QUERYADAPTERINFO {
        hAdapter: handle,
        Type: ty,
        pPrivateDriverData: out as *mut T as *mut core::ffi::c_void,
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: буфер `out` нужного типа и размера живёт до конца вызова.
    unsafe { D3DKMTQueryAdapterInfo(&mut q) >= 0 }
}

fn close(handle: u32) {
    let c = D3DKMT_CLOSEADAPTER { hAdapter: handle };
    // SAFETY: закрываем ручку, которую открыл D3DKMTEnumAdapters2.
    unsafe {
        D3DKMTCloseAdapter(&c);
    }
}

fn perf(handle: u32) -> Option<D3DKMT_ADAPTER_PERFDATA> {
    // SAFETY: структура из простых чисел, нули допустимы.
    let mut p: D3DKMT_ADAPTER_PERFDATA = unsafe { std::mem::zeroed() };
    query(handle, KMTQAITYPE_ADAPTERPERFDATA, &mut p).then_some(p)
}

fn adapter_name(handle: u32) -> String {
    // SAFETY: структура из массивов u16, нули допустимы.
    let mut r: D3DKMT_ADAPTERREGISTRYINFO = unsafe { std::mem::zeroed() };
    if !query(handle, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut r) {
        return String::new();
    }
    let end = r
        .AdapterString
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(r.AdapterString.len());
    String::from_utf16_lossy(&r.AdapterString[..end])
        .trim()
        .to_string()
}

/// Видеоадаптеры, которые сейчас есть в системе (ручки надо закрыть).
fn enum_adapters() -> Vec<D3DKMT_ADAPTERINFO> {
    let mut e = D3DKMT_ENUMADAPTERS2 {
        NumAdapters: 0,
        pAdapters: std::ptr::null_mut(),
    };
    // SAFETY: первый вызов узнаёт число адаптеров, второй заполняет буфер такого размера.
    unsafe {
        if D3DKMTEnumAdapters2(&mut e) < 0 || e.NumAdapters == 0 {
            return Vec::new();
        }
        let mut buf: Vec<D3DKMT_ADAPTERINFO> = vec![std::mem::zeroed(); e.NumAdapters as usize];
        e.pAdapters = buf.as_mut_ptr();
        if D3DKMTEnumAdapters2(&mut e) < 0 {
            return Vec::new();
        }
        buf.truncate(e.NumAdapters as usize);
        buf
    }
}

fn is_basic(name: &str) -> bool {
    let n = name.to_lowercase();
    n.is_empty() || n.contains("basic render") || n.contains("basic display")
}

/// Названия видеокарт в системе — без программного «Базового видеоадаптера Microsoft».
/// Больше одной — ноутбук с двумя видеокартами (или включена встроенная графика процессора).
pub fn adapter_names() -> Vec<String> {
    let mut out = Vec::new();
    for a in enum_adapters() {
        let name = adapter_name(a.hAdapter);
        close(a.hAdapter);
        if !is_basic(&name) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// Видеокарта, на которой играют: та же, что выбирает `hardware::gpu` (больше всего памяти).
fn pick_adapter() -> Option<Adapter> {
    let list = enum_adapters();
    if list.is_empty() {
        return None;
    }
    let want = crate::hardware::gpu(None).map(|g| g.name.to_lowercase());
    let mut found: Vec<Adapter> = list
        .iter()
        .map(|a| Adapter {
            handle: a.hAdapter,
            luid: a.AdapterLuid,
            name: adapter_name(a.hAdapter),
        })
        .collect();
    let best = found
        .iter()
        .position(|a| want.as_deref().is_some_and(|w| a.name.to_lowercase() == w))
        .or_else(|| {
            found
                .iter()
                .position(|a| !is_basic(&a.name) && perf(a.handle).is_some())
        });
    let chosen = best.map(|i| found.swap_remove(i));
    for a in found {
        close(a.handle);
    }
    chosen
}

struct Pdh {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Pdh {
    fn open() -> Option<Self> {
        let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
            .encode_utf16()
            .chain([0])
            .collect();
        let mut query: PDH_HQUERY = std::ptr::null_mut();
        let mut counter: PDH_HCOUNTER = std::ptr::null_mut();
        // SAFETY: строка с нулём в конце; ручки закрываем в Drop.
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
        }
        Some(Self { query, counter })
    }

    /// Загрузка по экземплярам: (имя экземпляра, %).
    fn sample(&self) -> Vec<(String, f64)> {
        let mut out = Vec::new();
        // SAFETY: буфер выделяем того размера, что вернул PDH; строки имён лежат в нём же.
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return out;
            }
            for _ in 0..3 {
                let (mut size, mut count) = (0u32, 0u32);
                let r = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    std::ptr::null_mut(),
                );
                if r != PDH_MORE_DATA || size == 0 {
                    return out;
                }
                let mut buf = vec![0u64; (size as usize).div_ceil(8)];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                let r = PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    items,
                );
                if r == PDH_MORE_DATA {
                    continue;
                }
                if r != 0 {
                    return out;
                }
                for i in 0..count as usize {
                    let it = &*items.add(i);
                    if it.FmtValue.CStatus > 1 || it.szName.is_null() {
                        continue;
                    }
                    let len = (0..).take_while(|&k| *it.szName.add(k) != 0).count();
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(it.szName, len));
                    out.push((name, it.FmtValue.Anonymous.doubleValue));
                }
                break;
            }
        }
        out
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        // SAFETY: ручка запроса из PdhOpenQueryW.
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// «pid_1_luid_0x00000000_0x0000d4b9_phys_0_eng_3_engtype_3d» → загрузка видеокарты с этим LUID:
/// по каждому движку суммируем все процессы и берём самый занятый движок.
fn load_of(samples: &[(String, f64)], luid: &LUID) -> Option<f32> {
    let tag = format!(
        "luid_0x{:08x}_0x{:08x}_",
        luid.HighPart as u32, luid.LowPart
    );
    let mut engines: Vec<(String, f64)> = Vec::new();
    let mut seen = false;
    for (name, v) in samples {
        let n = name.to_lowercase();
        let Some(i) = n.find(&tag) else { continue };
        seen = true;
        let engine = n[i + tag.len()..].to_string(); // phys_0_eng_3_engtype_3d
        match engines.iter_mut().find(|(e, _)| *e == engine) {
            Some((_, sum)) => *sum += v,
            None => engines.push((engine, *v)),
        }
    }
    seen.then(|| {
        engines
            .iter()
            .map(|(_, v)| *v)
            .fold(0.0, f64::max)
            .clamp(0.0, 100.0) as f32
    })
}

/// Держит открытыми видеокарту и счётчики между замерами (загрузка считается по разнице).
#[derive(Default)]
pub struct GpuSampler {
    adapter: Option<Adapter>,
    pdh: Option<Pdh>,
    tried: bool,
}

// SAFETY: ручки PDH и D3DKMT не привязаны к потоку; сэмплер живёт под мьютексом.
unsafe impl Send for GpuSampler {}

impl GpuSampler {
    pub fn sample(&mut self) -> GpuStats {
        if !self.tried {
            self.tried = true;
            self.adapter = pick_adapter();
            self.pdh = Pdh::open();
        }
        let Some(a) = &self.adapter else {
            return GpuStats::default();
        };
        let temp = perf(a.handle)
            .map(|p| p.Temperature)
            .filter(|&t| t > 0 && t < 1500)
            .map(|t| t as f32 / 10.0);
        let load = self
            .pdh
            .as_ref()
            .and_then(|p| load_of(&p.sample(), &a.luid));
        GpuStats {
            name: Some(a.name.clone()),
            temp,
            load,
        }
    }
}

impl Drop for GpuSampler {
    fn drop(&mut self) {
        if let Some(a) = self.adapter.take() {
            close(a.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_busiest_engine() {
        let luid = LUID {
            LowPart: 0xD4B9,
            HighPart: 0,
        };
        let s = vec![
            (
                "pid_1_luid_0x00000000_0x0000D4B9_phys_0_eng_0_engtype_3D".to_string(),
                30.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000D4B9_phys_0_eng_0_engtype_3D".to_string(),
                25.0,
            ),
            (
                "pid_2_luid_0x00000000_0x0000D4B9_phys_0_eng_3_engtype_VideoDecode".to_string(),
                40.0,
            ),
            (
                "pid_9_luid_0x00000000_0x0000AAAA_phys_0_eng_0_engtype_3D".to_string(),
                99.0,
            ),
        ];
        assert_eq!(load_of(&s, &luid), Some(55.0));
        assert_eq!(
            load_of(
                &s,
                &LUID {
                    LowPart: 1,
                    HighPart: 0
                }
            ),
            None
        );
    }

    /// Живой замер: `cargo test live_gpu -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_gpu() {
        let mut g = GpuSampler::default();
        for _ in 0..3 {
            eprintln!("{:?}", g.sample());
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
    }
}
