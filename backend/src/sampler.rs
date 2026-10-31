use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use serde::Serialize;
use sysinfo::{CpuRefreshKind, DiskKind, Disks, Components, Networks, ProcessesToUpdate, System};
use tauri::Manager;

use crate::history;
use crate::AppState;

/// 环形缓冲容量：1 秒一个采样点，保留 1 小时
pub const HISTORY_CAP: usize = 3600;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskSample {
    pub name: String,
    pub mount: String,
    pub fs: String,
    pub kind: String,
    pub total: u64,
    pub free: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetSample {
    pub name: String,
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub total_rx: u64,
    pub total_tx: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuSample {
    pub name: String,
    pub util: u32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub temp: u32,
    pub power_watts: f32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TempSample {
    pub label: String,
    pub celsius: f32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatterySample {
    pub percent: u8,
    pub ac_online: bool,
}

/// Windows 电源状态（无电池返回 None）
#[cfg(windows)]
fn read_battery() -> Option<BatterySample> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut st: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    unsafe {
        if GetSystemPowerStatus(&mut st) == 0 {
            return None;
        }
    }
    // BatteryFlag 第 7 位 = 无系统电池
    if st.BatteryFlag & 128 != 0 || st.BatteryLifePercent == 255 {
        return None;
    }
    Some(BatterySample {
        percent: st.BatteryLifePercent,
        ac_online: st.ACLineStatus == 1,
    })
}
#[cfg(not(windows))]
fn read_battery() -> Option<BatterySample> {
    None
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub ts: u64,
    pub cpu_total: f32,
    pub cpu_cores: Vec<f32>,
    pub cpu_freq_mhz: u64,
    pub mem_used: u64,
    pub mem_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// 全系统磁盘读写速率：所有进程 IO 聚合（sysinfo 0.32 没有按分区统计的接口）
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub disks: Vec<DiskSample>,
    pub nets: Vec<NetSample>,
    pub gpu: Option<GpuSample>,
    pub temps: Vec<TempSample>,
    pub battery: Option<BatterySample>,
    pub uptime_secs: u64,
    pub proc_count: usize,
}

pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || run(app));
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn kind_str(k: DiskKind) -> String {
    match k {
        DiskKind::HDD => "HDD".into(),
        DiskKind::SSD => "SSD".into(),
        _ => "未知".into(),
    }
}

fn read_gpu(nvml: &Nvml) -> Option<GpuSample> {
    let dev = nvml.device_by_index(0).ok()?;
    let name = dev.name().ok()?;
    let util = dev.utilization_rates().ok()?;
    let mem = dev.memory_info().ok()?;
    let temp = dev.temperature(TemperatureSensor::Gpu).unwrap_or(0);
    let power_mw = dev.power_usage().unwrap_or(0);
    Some(GpuSample {
        name,
        util: util.gpu,
        mem_used: mem.used,
        mem_total: mem.total,
        temp,
        power_watts: power_mw as f32 / 1000.0,
    })
}

impl Sample {
    fn collect(
        sys: &System,
        disks: &Disks,
        nets: &Networks,
        comps: &Components,
        gpu: Option<GpuSample>,
        swap: Option<(u64, u64)>,
        battery: Option<BatterySample>,
    ) -> Self {
        let cpus = sys.cpus();
        let cpu_cores: Vec<f32> = cpus.iter().map(|c| c.cpu_usage()).collect();
        let cpu_total = if cpu_cores.is_empty() {
            0.0
        } else {
            cpu_cores.iter().sum::<f32>() / cpu_cores.len() as f32
        };
        let cpu_freq_mhz = cpus.first().map(|c| c.frequency()).unwrap_or(0);

        let (disk_read_bps, disk_write_bps) = sys
            .processes()
            .values()
            .map(|p| {
                let io = p.disk_usage();
                (io.read_bytes, io.written_bytes)
            })
            .reduce(|(r1, w1), (r2, w2)| (r1 + r2, w1 + w2))
            .unwrap_or((0, 0));

        let disks = disks
            .list()
            .iter()
            .map(|d| DiskSample {
                name: d.name().to_string_lossy().into_owned(),
                mount: d.mount_point().to_string_lossy().into_owned(),
                fs: d.file_system().to_string_lossy().into_owned(),
                kind: kind_str(d.kind()),
                total: d.total_space(),
                free: d.available_space(),
            })
            .collect();

        let nets = nets
            .list()
            .iter()
            .map(|(name, data)| NetSample {
                name: name.clone(),
                rx_bps: data.received(),
                tx_bps: data.transmitted(),
                total_rx: data.total_received(),
                total_tx: data.total_transmitted(),
            })
            .collect();

        let temps = comps
            .list()
            .iter()
            .map(|c| TempSample {
                label: c.label().to_string(),
                celsius: c.temperature(),
            })
            .filter(|t| t.celsius > 0.0 && t.celsius < 150.0)
            .collect();

        let (swap_used, swap_total) = match swap {
            Some((used, total)) => (used, total),
            None => (sys.used_swap(), sys.total_swap()),
        };

        Sample {
            ts: now_ms(),
            cpu_total,
            cpu_cores,
            cpu_freq_mhz,
            mem_used: sys.used_memory(),
            mem_total: sys.total_memory(),
            swap_used,
            swap_total,
            disk_read_bps,
            disk_write_bps,
            disks,
            nets,
            gpu,
            temps,
            battery,
            uptime_secs: System::uptime(),
            proc_count: sys.processes().len(),
        }
    }
}

fn refresh_all(sys: &mut System, disks: &mut Disks, nets: &mut Networks, comps: &mut Components) {
    sys.refresh_cpu_specifics(CpuRefreshKind::everything());
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    disks.refresh_list();
    disks.refresh();
    nets.refresh_list();
    nets.refresh();
    comps.refresh_list();
    comps.refresh();
}

/// 60 秒聚合器：产出分钟级历史记录
struct MinuteAcc {
    start_ts: i64,
    n: u32,
    cpu_sum: f64,
    cpu_max: f64,
    mem_sum: f64,
    mem_max: f64,
    gpu_sum: f64,
    gpu_max: f64,
    gpu_n: u32,
    rx_sum: f64,
    rx_max: f64,
    tx_sum: f64,
    tx_max: f64,
    rx_bytes: u64,
    tx_bytes: u64,
    disk_r_sum: f64,
    disk_w_sum: f64,
}

impl MinuteAcc {
    fn new() -> Self {
        Self {
            start_ts: 0,
            n: 0,
            cpu_sum: 0.0,
            cpu_max: 0.0,
            mem_sum: 0.0,
            mem_max: 0.0,
            gpu_sum: 0.0,
            gpu_max: 0.0,
            gpu_n: 0,
            rx_sum: 0.0,
            rx_max: 0.0,
            tx_sum: 0.0,
            tx_max: 0.0,
            rx_bytes: 0,
            tx_bytes: 0,
            disk_r_sum: 0.0,
            disk_w_sum: 0.0,
        }
    }

    fn push(&mut self, s: &Sample) {
        if self.n == 0 {
            self.start_ts = ((s.ts / 60_000) * 60_000) as i64;
        }
        self.n += 1;
        self.cpu_sum += s.cpu_total as f64;
        self.cpu_max = self.cpu_max.max(s.cpu_total as f64);
        let mem_pct = if s.mem_total > 0 {
            s.mem_used as f64 / s.mem_total as f64 * 100.0
        } else {
            0.0
        };
        self.mem_sum += mem_pct;
        self.mem_max = self.mem_max.max(mem_pct);
        if let Some(g) = &s.gpu {
            self.gpu_sum += g.util as f64;
            self.gpu_max = self.gpu_max.max(g.util as f64);
            self.gpu_n += 1;
        }
        let rx: u64 = s.nets.iter().map(|n| n.rx_bps).sum();
        let tx: u64 = s.nets.iter().map(|n| n.tx_bps).sum();
        self.rx_sum += rx as f64;
        self.rx_max = self.rx_max.max(rx as f64);
        self.rx_bytes += rx;
        self.tx_sum += tx as f64;
        self.tx_max = self.tx_max.max(tx as f64);
        self.tx_bytes += tx;
        self.disk_r_sum += s.disk_read_bps as f64;
        self.disk_w_sum += s.disk_write_bps as f64;
    }

    fn ready(&self) -> bool {
        self.n >= 60
    }

    fn take(&mut self) -> history::MinuteStat {
        let n = self.n.max(1) as f64;
        let stat = history::MinuteStat {
            ts: self.start_ts,
            cpu_avg: self.cpu_sum / n,
            cpu_max: self.cpu_max,
            mem_avg: self.mem_sum / n,
            mem_max: self.mem_max,
            gpu_avg: if self.gpu_n > 0 {
                Some(self.gpu_sum / self.gpu_n as f64)
            } else {
                None
            },
            gpu_max: if self.gpu_n > 0 {
                Some(self.gpu_max)
            } else {
                None
            },
            net_rx_avg: self.rx_sum / n,
            net_tx_avg: self.tx_sum / n,
            net_rx_bytes: self.rx_bytes as i64,
            net_tx_bytes: self.tx_bytes as i64,
            disk_r_avg: self.disk_r_sum / n,
            disk_w_avg: self.disk_w_sum / n,
        };
        *self = MinuteAcc::new();
        stat
    }
}

/// Windows：用 GlobalMemoryStatusEx 读取「提交内存」（内存 + 页面文件），
/// sysinfo 在 Windows 上的 swap 读取不可靠（恒为 0）
#[cfg(windows)]
fn commit_charge() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{
        GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };
    unsafe {
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 && ms.ullTotalPageFile > 0 {
            Some((
                ms.ullTotalPageFile - ms.ullAvailPageFile,
                ms.ullTotalPageFile,
            ))
        } else {
            None
        }
    }
}

fn run(app: tauri::AppHandle) {
    // NVML 句柄只在采样线程内使用，不跨线程共享
    let nvml = Nvml::init().ok();

    let mut sys = System::new_all();
    let mut disks = Disks::new_with_refreshed_list();
    let mut nets = Networks::new_with_refreshed_list();
    let mut comps = Components::new_with_refreshed_list();
    // 先刷一次并等一个周期，让 CPU/网速/磁盘 IO 的差分有基准
    refresh_all(&mut sys, &mut disks, &mut nets, &mut comps);
    std::thread::sleep(Duration::from_secs(1));

    let mut acc = MinuteAcc::new();

    loop {
        let sample = {
            let state = app.state::<AppState>();
            let mut sys_guard = state
                .sys
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            refresh_all(&mut sys_guard, &mut disks, &mut nets, &mut comps);

            let gpu = nvml.as_ref().and_then(read_gpu);

            #[cfg(windows)]
            let swap = commit_charge();
            #[cfg(not(windows))]
            let swap: Option<(u64, u64)> = None;

            let sample = Sample::collect(&sys_guard, &disks, &nets, &comps, gpu, swap, read_battery());

            *state
                .latest
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sample.clone());
            let mut hist = state
                .history
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            hist.push_back(sample.clone());
            while hist.len() > HISTORY_CAP {
                hist.pop_front();
            }
            sample
        };

        let _ = tauri::Emitter::emit(&app, "metrics", &sample);

        // ETW 每进程网速差值
        let interval_ms = {
            let state = app.state::<AppState>();
            state
                .sample_interval
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        if crate::nettrace::active() {
            crate::nettrace::tick(&app, interval_ms.max(250));
        } else {
            // 非管理员:TCP 连接字节统计差值(仅 TCP 流量)
            crate::tcpspeed::tick(&app, interval_ms.max(250));
        }

        // 告警评估
        crate::alerts::evaluate(&app, &sample);

        // 分钟级历史落库
        acc.push(&sample);
        if acc.ready() {
            let stat = acc.take();
            let state = app.state::<AppState>();
            let guard = state
                .history_db
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(db) = guard.as_ref() {
                db.insert(&stat);
            }
        }

        // 采样间隔可调（低功耗模式），下限 250ms
        let interval = {
            let state = app.state::<AppState>();
            state
                .sample_interval
                .load(std::sync::atomic::Ordering::Relaxed)
        };
        std::thread::sleep(Duration::from_millis(interval.max(250) as u64));
    }
}
