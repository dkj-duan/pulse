//! 在独立线程持有 PDH 查询。驱动或提供程序迟滞时，采样线程直接使用回退数据。
use crate::sampler::GpuSample;
use std::collections::BTreeMap;

pub type DiskRates = BTreeMap<String, (u64, u64, f64)>;

pub fn disk_for_mount<'a>(disks: &'a DiskRates, mount: &str) -> Option<(&'a str, u64, u64, f64)> {
    let drive = mount.trim_end_matches(['\\', '/']);
    if drive.len() != 2 || !drive.as_bytes()[0].is_ascii_alphabetic() || !drive.ends_with(':') {
        return None;
    }
    disks
        .iter()
        .find(|(name, _)| {
            name.split_ascii_whitespace()
                .any(|s| s.eq_ignore_ascii_case(drive))
        })
        .map(|(name, &(r, w, pct))| (name.as_str(), r, w, pct))
}

#[test]
fn exact_drive() {
    let disks = DiskRates::from([
        ("0 C: D:".into(), (1, 2, 33.)),
        ("1 E:".into(), (4, 5, 66.)),
    ]);
    assert_eq!(disk_for_mount(&disks, r"d:\"), Some(("0 C: D:", 1, 2, 33.)));
    assert_eq!(disk_for_mount(&disks, "E:").unwrap().1, 4);
    for m in ["", ":", "C", "AC:", "F:", r"C:\mount"] {
        assert_eq!(disk_for_mount(&disks, m), None);
    }
}

#[derive(Default)]
pub struct Counters {
    pub disk: Option<(u64, u64, f64)>,
    pub disks: DiskRates,
    pub gpus: Vec<GpuSample>,
}

#[cfg(windows)]
pub use win::PdhCollector;

#[cfg(not(windows))]
pub struct PdhCollector;
#[cfg(not(windows))]
impl PdhCollector {
    pub fn start() -> Self {
        Self
    }
    pub fn request(&self) {}
    pub fn latest(&self) -> Counters {
        Counters::default()
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        ptr::{null, null_mut},
        sync::mpsc::{Receiver, SyncSender, sync_channel},
    };
    use windows_sys::Wdk::Graphics::Direct3D::*;
    use windows_sys::Win32::{
        Foundation::{FreeLibrary, HMODULE},
        Graphics::Gdi::{DISPLAY_DEVICE_MIRRORING_DRIVER, DISPLAY_DEVICEW, EnumDisplayDevicesW},
        System::{
            LibraryLoader::{GetProcAddress, LoadLibraryW},
            Performance::*,
        },
    };

    type Open = unsafe extern "system" fn(*const u16, usize, *mut isize) -> u32;
    type Add = unsafe extern "system" fn(isize, *const u16, usize, *mut isize) -> u32;
    type QueryFn = unsafe extern "system" fn(isize) -> u32;
    type ValueFn =
        unsafe extern "system" fn(isize, u32, *mut u32, *mut PDH_FMT_COUNTERVALUE) -> u32;
    type ArrayFn = unsafe extern "system" fn(
        isize,
        u32,
        *mut u32,
        *mut u32,
        *mut PDH_FMT_COUNTERVALUE_ITEM_W,
    ) -> u32;

    struct Library(HMODULE);
    impl Drop for Library {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }

    struct Query {
        _lib: Library,
        handle: isize,
        close: QueryFn,
        add: Add,
        collect: QueryFn,
        value: ValueFn,
        array: ArrayFn,
        disk: [Option<isize>; 3],
        disks: [Option<isize>; 3],
        gpu: [Option<isize>; 2],
        adapters: Vec<Adapter>,
    }
    impl Drop for Query {
        fn drop(&mut self) {
            unsafe {
                (self.close)(self.handle);
            }
        }
    }

    struct Adapter {
        name: String,
        luid: String,
        capacity: u64,
    }

    // PDH 实例名以 LUID 标识 GPU，phys_0 在混合显卡机器上并不唯一。
    fn adapters() -> Vec<Adapter> {
        fn text(s: &[u16]) -> String {
            String::from_utf16_lossy(s.split(|&v| v == 0).next().unwrap_or_default())
                .trim()
                .into()
        }
        let mut list = Vec::<Adapter>::new();
        unsafe {
            let mut raw: [D3DKMT_ADAPTERINFO; 64] = std::mem::zeroed();
            let mut args = D3DKMT_ENUMADAPTERS2 {
                NumAdapters: raw.len() as u32,
                pAdapters: raw.as_mut_ptr(),
            };
            if D3DKMTEnumAdapters2(&mut args) >= 0 {
                for a in raw.iter().take(args.NumAdapters as usize) {
                    let mut reg: D3DKMT_ADAPTERREGISTRYINFO = std::mem::zeroed();
                    let mut mem: D3DKMT_SEGMENTSIZEINFO = std::mem::zeroed();
                    let mut q = D3DKMT_QUERYADAPTERINFO {
                        hAdapter: a.hAdapter,
                        Type: KMTQAITYPE_ADAPTERREGISTRYINFO,
                        pPrivateDriverData: (&raw mut reg).cast(),
                        PrivateDriverDataSize: size_of_val(&reg) as u32,
                    };
                    if D3DKMTQueryAdapterInfo(&mut q) < 0 {
                        q.Type = KMTQAITYPE_ADAPTERREGISTRYINFO_RENDER;
                        D3DKMTQueryAdapterInfo(&mut q);
                    }
                    q.Type = KMTQAITYPE_GETSEGMENTSIZE;
                    q.pPrivateDriverData = (&raw mut mem).cast();
                    q.PrivateDriverDataSize = size_of_val(&mem) as u32;
                    D3DKMTQueryAdapterInfo(&mut q);
                    // 只保留可执行硬件渲染的适配器，排除镜像和纯显示驱动。
                    let mut kind: D3DKMT_ADAPTERTYPE = std::mem::zeroed();
                    q.Type = KMTQAITYPE_ADAPTERTYPE;
                    q.pPrivateDriverData = (&raw mut kind).cast();
                    q.PrivateDriverDataSize = size_of_val(&kind) as u32;
                    let typed = D3DKMTQueryAdapterInfo(&mut q) >= 0;
                    D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                        hAdapter: a.hAdapter,
                    });
                    let name = text(&reg.AdapterString);
                    // D3DKMT_ADAPTERTYPE 的 RenderSupported 和 SoftwareDevice 位。
                    if (typed && kind.Anonymous.Value & 5 != 1)
                        || name.is_empty()
                        || name.contains("Microsoft Basic Render")
                    {
                        continue;
                    }
                    let luid = format!(
                        "luid_0x{:08x}_0x{:08x}",
                        a.AdapterLuid.HighPart, a.AdapterLuid.LowPart
                    );
                    list.push(Adapter {
                        name,
                        luid,
                        capacity: mem.DedicatedVideoMemorySize,
                    });
                }
            }
            let mut d: DISPLAY_DEVICEW = std::mem::zeroed();
            d.cb = size_of_val(&d) as u32;
            for i in 0..64 {
                if EnumDisplayDevicesW(null(), i, &mut d, 0) == 0 {
                    break;
                }
                let name = text(&d.DeviceString);
                if d.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0
                    || text(&d.DeviceID).to_ascii_uppercase().starts_with(r"ROOT\")
                    || name.is_empty()
                    || list.iter().any(|a| a.name.eq_ignore_ascii_case(&name))
                {
                    continue;
                }
                let mut open: D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME = std::mem::zeroed();
                open.DeviceName = d.DeviceName;
                let mut luid = String::new();
                if D3DKMTOpenAdapterFromGdiDisplayName(&mut open) >= 0 {
                    D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER {
                        hAdapter: open.hAdapter,
                    });
                    luid = format!(
                        "luid_0x{:08x}_0x{:08x}",
                        open.AdapterLuid.HighPart, open.AdapterLuid.LowPart
                    );
                    if list.iter().any(|a| a.luid == luid) {
                        continue;
                    }
                }
                list.push(Adapter {
                    name,
                    luid,
                    capacity: 0,
                });
            }
        }
        list
    }

    impl Query {
        fn new() -> Option<Self> {
            // 限定系统目录，并在打开查询前解析所有函数，错误路径也会释放库。
            let mut path = [0u16; 512];
            let n = unsafe {
                windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
                    path.as_mut_ptr(),
                    path.len() as u32,
                )
            } as usize;
            if n == 0 || n >= path.len() {
                return None;
            }
            let path: Vec<_> = path[..n]
                .iter()
                .copied()
                .chain("\\pdh.dll\0".encode_utf16())
                .collect();
            let module = unsafe { LoadLibraryW(path.as_ptr()) };
            if module.is_null() {
                return None;
            }
            let lib = Library(module);
            macro_rules! resolve {
                ($name:literal,$ty:ty) => {
                    unsafe {
                        std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(
                            GetProcAddress(module, concat!($name, "\0").as_ptr())?,
                        )
                    }
                };
            }
            let open = resolve!("PdhOpenQueryW", Open);
            let close = resolve!("PdhCloseQuery", QueryFn);
            let add = resolve!("PdhAddEnglishCounterW", Add);
            let collect = resolve!("PdhCollectQueryData", QueryFn);
            let value = resolve!("PdhGetFormattedCounterValue", ValueFn);
            let array = resolve!("PdhGetFormattedCounterArrayW", ArrayFn);
            let mut handle = 0;
            if unsafe { open(null(), 0, &mut handle) } != 0 {
                return None;
            }
            let mut q = Self {
                _lib: lib,
                handle,
                close,
                add,
                collect,
                value,
                array,
                disk: [None; 3],
                disks: [None; 3],
                gpu: [None; 2],
                adapters: adapters(),
            };
            q.disk = [
                q.counter(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
                q.counter(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
                q.counter(r"\PhysicalDisk(_Total)\% Disk Time"),
            ];
            q.disks = [
                q.counter(r"\PhysicalDisk(*)\Disk Read Bytes/sec"),
                q.counter(r"\PhysicalDisk(*)\Disk Write Bytes/sec"),
                q.counter(r"\PhysicalDisk(*)\% Disk Time"),
            ];
            q.gpu = [
                q.counter(r"\GPU Engine(*)\Utilization Percentage"),
                q.counter(r"\GPU Adapter Memory(*)\Dedicated Usage"),
            ];
            unsafe {
                (q.collect)(handle);
            }
            Some(q)
        }
        fn counter(&self, path: &str) -> Option<isize> {
            let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
            let mut counter = 0;
            (unsafe { (self.add)(self.handle, wide.as_ptr(), 0, &mut counter) } == 0)
                .then_some(counter)
        }
        fn valid(v: PDH_FMT_COUNTERVALUE) -> Option<f64> {
            if !matches!(v.CStatus, PDH_CSTATUS_NEW_DATA | PDH_CSTATUS_VALID_DATA) {
                return None;
            }
            // 这两个格式化接口均请求 PDH_FMT_DOUBLE。
            let x = unsafe { v.Anonymous.doubleValue };
            x.is_finite().then_some(x.max(0.0))
        }
        fn scalar(&self, c: Option<isize>) -> Option<f64> {
            let mut v = unsafe { std::mem::zeroed() };
            if unsafe { (self.value)(c?, PDH_FMT_DOUBLE, null_mut(), &mut v) } != 0 {
                return None;
            }
            Self::valid(v)
        }
        fn values(&self, c: Option<isize>) -> Option<Vec<(String, f64)>> {
            let c = c?;
            let (mut bytes, mut count) = (0, 0);
            if unsafe { (self.array)(c, PDH_FMT_DOUBLE, &mut bytes, &mut count, null_mut()) }
                != PDH_MORE_DATA
                || bytes == 0
                || bytes > 16 * 1024 * 1024
            {
                return None;
            }
            // 数组后面还跟着实例名。用结构体而不是字节分配，保证 ABI 对齐。
            let n = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
            let mut buf = Vec::<PDH_FMT_COUNTERVALUE_ITEM_W>::new();
            buf.try_reserve_exact(n).ok()?;
            buf.resize(n, unsafe { std::mem::zeroed() });
            if unsafe { (self.array)(c, PDH_FMT_DOUBLE, &mut bytes, &mut count, buf.as_mut_ptr()) }
                != 0
            {
                return None;
            }
            let end = buf.as_ptr() as usize + std::mem::size_of_val(buf.as_slice());
            let start =
                buf.as_ptr() as usize + count as usize * size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            Some(
                buf.get(..count as usize)?
                    .iter()
                    .filter_map(|item| {
                        let p = item.szName;
                        if !(start..end).contains(&(p as usize)) || !p.is_aligned() {
                            return None;
                        }
                        let words =
                            unsafe { std::slice::from_raw_parts(p, (end - p as usize) / 2) };
                        let name =
                            String::from_utf16_lossy(&words[..words.iter().position(|&w| w == 0)?]);
                        Some((name, Self::valid(item.FmtValue)?))
                    })
                    .collect(),
            )
        }
        fn disks(&self) -> DiskRates {
            let mut map = DiskRates::new();
            for (i, c) in self.disks.iter().enumerate() {
                for (name, value) in self.values(*c).unwrap_or_default() {
                    if name.eq_ignore_ascii_case("_Total") {
                        continue;
                    }
                    let entry = map.entry(name).or_default();
                    match i {
                        0 => entry.0 = value.round() as u64,
                        1 => entry.1 = value.round() as u64,
                        _ => entry.2 = value.min(100.),
                    }
                }
            }
            map
        }
        fn disk(&self) -> Option<(u64, u64, f64)> {
            Some((
                self.scalar(self.disk[0])?.round() as u64,
                self.scalar(self.disk[1])?.round() as u64,
                self.scalar(self.disk[2])?.clamp(0., 100.),
            ))
        }
        fn gpus(&self) -> Vec<GpuSample> {
            let engines = self.values(self.gpu[0]).unwrap_or_default();
            let memory = self.values(self.gpu[1]).unwrap_or_default();
            self.adapters
                .iter()
                .map(|a| {
                    let matches = |key: &str| {
                        if a.luid.is_empty() {
                            self.adapters.len() == 1
                        } else {
                            key.to_ascii_lowercase().contains(&a.luid)
                        }
                    };
                    // 同一硬件引擎按进程求和，再取最忙引擎的占用率。
                    let mut totals = BTreeMap::<&str, f64>::new();
                    for (name, v) in &engines {
                        if matches(name)
                            && let Some((_, engine)) = name.split_once("_phys_")
                        {
                            *totals.entry(engine).or_default() += v;
                        }
                    }
                    let util = totals.into_values().fold(0., f64::max);
                    let used = memory
                        .iter()
                        .filter(|(key, _)| matches(key))
                        .map(|(_, v)| v)
                        .sum::<f64>();
                    GpuSample {
                        name: a.name.clone(),
                        util: util.min(100.).round() as u32,
                        mem_used: used as u64,
                        mem_total: a.capacity,
                        temp: 0,
                        power_watts: 0.,
                        fan_pct: None,
                        source: "pdh",
                    }
                })
                .collect()
        }
        fn poll(&mut self) -> Counters {
            if unsafe { (self.collect)(self.handle) } != 0 {
                return Counters::default();
            }
            Counters {
                disk: self.disk(),
                disks: self.disks(),
                gpus: self.gpus(),
            }
        }
    }

    pub struct PdhCollector {
        requests: SyncSender<()>,
        results: Receiver<Counters>,
    }
    impl PdhCollector {
        pub fn start() -> Self {
            let (requests, rx) = sync_channel(1);
            let (tx, results) = sync_channel(2);
            let _ = std::thread::Builder::new()
                .name("pulse-pdh".into())
                .spawn(move || {
                    let Some(mut query) = Query::new() else {
                        return;
                    };
                    while let Ok(()) = rx.recv() {
                        let _ = tx.try_send(query.poll());
                    }
                });
            Self { requests, results }
        }
        pub fn request(&self) {
            let _ = self.requests.try_send(());
        }
        pub fn latest(&self) -> Counters {
            self.results.try_iter().last().unwrap_or_default()
        }
    }
    #[test]
    fn native_counters() {
        if let Some(mut q) = Query::new() {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let counters = q.poll();
            println!(
                "PDH disk={:?} instances={:?} gpu={:?}",
                counters.disk,
                counters.disks,
                counters
                    .gpus
                    .iter()
                    .map(|g| (&g.name, g.util, g.mem_used))
                    .collect::<Vec<_>>()
            );
            if let Some((_, _, pct)) = counters.disk {
                assert!((0.0..=100.0).contains(&pct));
            }
            for gpu in counters.gpus {
                assert!(gpu.util <= 100);
            }
        }
    }
}
