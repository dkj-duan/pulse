use std::{
    collections::{HashMap, VecDeque},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use serde::Serialize;
use sysinfo::{Components, CpuRefreshKind, DiskKind, Disks, Networks, ProcessesToUpdate, System};
use tauri::{Emitter, Manager};

use crate::AppState;
use crate::history;

/// 环形缓冲容量：默认 1 秒一个采样点，保留 3600 点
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
    #[serde(default)]
    pub read_bps: u64,
    #[serde(default)]
    pub write_bps: u64,
    #[serde(default)]
    pub active_pct: f64,
    #[serde(default)]
    pub disk_instance: Option<String>,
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
    pub fan_pct: Option<u32>,
    pub source: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FanSample {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub rpm: u32,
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
pub struct TopProcBrief {
    pub pid: u32,
    pub name: String,
    pub display: Option<String>,
    pub cpu: f32,
    pub mem: u64,
    pub disk_bps: u64,
    pub net_bps: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetTick<'a> {
    ts: u64,
    cpu_total: f32,
    mem_pct: f64,
    mem_used: u64,
    mem_total: u64,
    #[serde(default)]
    gpu_name: Option<&'a str>,
    #[serde(default)]
    gpu_count: usize,
    gpu_util: Option<u32>,
    gpu_temp: Option<u32>,
    gpu_mem_pct: Option<f64>,
    net_rx_bps: u64,
    net_tx_bps: u64,
    disk_read_bps: u64,
    disk_write_bps: u64,
    disk_active_pct: f64,
    uptime_secs: u64,
    proc_count: usize,
    battery: &'a Option<BatterySample>,
    profile: &'a str,
}

#[derive(Clone, Serialize, Default)]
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
    pub disk_source: &'static str,
    pub disk_active_pct: f64,
    pub disk_read_bps: u64,
    pub disk_write_bps: u64,
    pub disks: Vec<DiskSample>,
    pub nets: Vec<NetSample>,
    pub gpu: Option<GpuSample>,
    #[serde(default)]
    pub gpus: Vec<GpuSample>,
    #[serde(default)]
    pub fans: Vec<FanSample>,
    #[serde(default)]
    pub cpu_power_watts: Option<f64>,
    #[serde(default)]
    pub sensor_source: &'static str,
    pub temps: Vec<TempSample>,
    pub battery: Option<BatterySample>,
    pub uptime_secs: u64,
    pub proc_count: usize,
    pub top_procs: Vec<TopProcBrief>,
    pub profile: String,
}

// 只保留概览曲线依赖的字段，连续采样复用设备名称。空 Vec::clear()
// 会保留上一帧的分配，不能用清空 Sample 的方式保存历史。
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryPoint {
    pub ts: u64,
    cpu_total: f32,
    disk_read_bps: u64,
    disk_write_bps: u64,
    nets: Box<[NetRate]>,
    gpus: Box<[GpuRate]>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NetRate {
    name: std::sync::Arc<str>,
    rx_bps: u64,
    tx_bps: u64,
}

#[derive(Clone, Serialize)]
struct GpuRate {
    name: std::sync::Arc<str>,
    util: u32,
}

impl HistoryPoint {
    fn new(s: &Sample, prev: Option<&Self>) -> Self {
        Self {
            ts: s.ts,
            cpu_total: s.cpu_total,
            disk_read_bps: s.disk_read_bps,
            disk_write_bps: s.disk_write_bps,
            nets: s
                .nets
                .iter()
                .map(|n| NetRate {
                    name: prev
                        .and_then(|p| p.nets.iter().find(|a| *a.name == n.name))
                        .map_or_else(|| n.name.as_str().into(), |a| a.name.clone()),
                    rx_bps: n.rx_bps,
                    tx_bps: n.tx_bps,
                })
                .collect(),
            gpus: s
                .gpus
                .iter()
                .enumerate()
                .map(|(i, g)| GpuRate {
                    name: prev
                        .and_then(|p| p.gpus.get(i))
                        .filter(|a| *a.name == g.name)
                        .map_or_else(|| g.name.as_str().into(), |a| a.name.clone()),
                    util: g.util,
                })
                .collect(),
        }
    }
}

pub fn start(app: tauri::AppHandle) {
    std::thread::spawn(move || run(app));
}

pub fn rate(bytes: u64, dt_secs: f64) -> u64 {
    (bytes as f64 / dt_secs).round() as u64
}

fn kind_str(k: DiskKind) -> String {
    match k {
        DiskKind::HDD => "HDD".into(),
        DiskKind::SSD => "SSD".into(),
        _ => "未知".into(),
    }
}

fn read_gpu(nvml: &Nvml, index: u32, pdh: &[GpuSample]) -> Option<GpuSample> {
    let dev = nvml.device_by_index(index).ok()?;
    let name = dev.name().ok()?;
    let fallback = pdh
        .iter()
        .find(|g| g.name.trim().eq_ignore_ascii_case(name.trim()));
    let util = dev.utilization_rates().ok();
    let mem = dev.memory_info().ok();
    let temp = dev.temperature(TemperatureSensor::Gpu).unwrap_or(0);
    let power_mw = dev.power_usage().unwrap_or(0);
    Some(GpuSample {
        name,
        util: util.map_or_else(|| fallback.map_or(0, |g| g.util), |u| u.gpu.min(100)),
        fan_pct: dev.fan_speed(0).ok(),
        source: "nvml",
        mem_used: mem
            .as_ref()
            .map_or_else(|| fallback.map_or(0, |g| g.mem_used), |m| m.used),
        mem_total: mem.map_or_else(|| fallback.map_or(0, |g| g.mem_total), |m| m.total),
        temp,
        power_watts: power_mw as f32 / 1000.0,
    })
}

fn read_gpus(nvml: Option<&Nvml>, pdh: &[GpuSample]) -> Vec<GpuSample> {
    let mut gpus = Vec::new();
    if let Some(nvml) = nvml {
        gpus.extend((0..nvml.device_count().unwrap_or(0)).filter_map(|i| read_gpu(nvml, i, pdh)));
    }
    for gpu in pdh {
        if !gpus
            .iter()
            .any(|g| g.name.trim().eq_ignore_ascii_case(gpu.name.trim()))
        {
            gpus.push(gpu.clone());
        }
    }
    gpus
}

fn selected_gpu(gpus: &[GpuSample], selected: usize) -> Option<GpuSample> {
    gpus.get(selected).or(gpus.first()).cloned()
}

impl Sample {
    pub fn mem_pct(&self) -> f64 {
        if self.mem_total == 0 {
            0.
        } else {
            100. * self.mem_used as f64 / self.mem_total as f64
        }
    }
    pub fn net(&self) -> (u64, u64) {
        self.nets.iter().fold((0u64, 0u64), |(rx, tx), n| {
            (rx.saturating_add(n.rx_bps), tx.saturating_add(n.tx_bps))
        })
    }
    fn widget_tick(&self) -> WidgetTick<'_> {
        let gpu = self.gpu.as_ref();
        let (net_rx_bps, net_tx_bps) = self.net();
        WidgetTick {
            ts: self.ts,
            cpu_total: self.cpu_total,
            mem_pct: self.mem_pct(),
            mem_used: self.mem_used,
            mem_total: self.mem_total,
            gpu_name: gpu.map(|g| g.name.as_str()),
            gpu_count: self.gpus.len(),
            gpu_util: gpu.map(|g| g.util),
            gpu_temp: gpu.filter(|g| g.temp > 0).map(|g| g.temp),
            gpu_mem_pct: gpu
                .filter(|g| g.mem_total > 0)
                .map(|g| 100. * g.mem_used as f64 / g.mem_total as f64),
            net_rx_bps,
            net_tx_bps,
            disk_read_bps: self.disk_read_bps,
            disk_write_bps: self.disk_write_bps,
            disk_active_pct: self.disk_active_pct,
            uptime_secs: self.uptime_secs,
            proc_count: self.proc_count,
            battery: &self.battery,
            profile: &self.profile,
        }
    }

    fn spikes(
        &self,
        now: Instant,
        last: &mut HashMap<&'static str, Instant>,
    ) -> Vec<history::SpikeSnapshot> {
        let (rx, tx) = self.net();
        let mut spikes = Vec::new();
        for (kind, value, threshold, label) in [
            ("cpu", self.cpu_total as f64, 80., "CPU"),
            ("mem", self.mem_pct(), 85., "内存"),
            (
                "disk",
                self.disk_read_bps.saturating_add(self.disk_write_bps) as f64,
                200. * 1048576.,
                "磁盘",
            ),
            ("net", rx.saturating_add(tx) as f64, 50. * 1048576., "网络"),
        ] {
            if value < threshold
                || last
                    .get(kind)
                    .is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60))
            {
                continue;
            }
            let summary = if matches!(kind, "cpu" | "mem") {
                format!("{label} 峰值 {value:.0}%")
            } else {
                format!(
                    "{label}峰值 {}/s",
                    crate::commands::fmt_bytes_short(value as u64)
                )
            };
            spikes.push(history::SpikeSnapshot::new(self, kind, value, summary));
            last.insert(kind, now);
        }
        spikes
    }
}

/// 按真实经过时间加权，跨分钟时先提交前一个桶。
#[derive(Default)]
struct MinuteAcc {
    start_ts: i64,
    elapsed: f64,
    cpu_sum: f64,
    cpu_max: f64,
    mem_sum: f64,
    mem_max: f64,
    gpu_sum: f64,
    gpu_max: f64,
    gpu_secs: f64,
    rx_bytes: u64,
    tx_bytes: u64,
    disk_r_sum: f64,
    disk_w_sum: f64,
}
impl MinuteAcc {
    fn push(&mut self, s: &Sample, dt_secs: f64) -> Option<history::MinuteStat> {
        let minute = (s.ts / 60_000 * 60_000) as i64;
        let (rx, tx) = s.net();
        let bytes = |secs: f64| {
            (
                (rx as f64 * secs).round() as u64,
                (tx as f64 * secs).round() as u64,
            )
        };
        let (rx_bytes, tx_bytes) = bytes(dt_secs);
        if self.elapsed > 0. && self.start_ts != minute {
            // 速率属于上一采样点至当前点的时间区间。分摊跨界帧，舍入差额归新分钟。
            let after = if minute == self.start_ts + 60_000 {
                ((s.ts % 60_000) as f64 / 1000.).min(dt_secs)
            } else {
                dt_secs
            };
            let before = dt_secs - after;
            let (old_rx, old_tx) = bytes(before);
            if before > 0. {
                self.add(s, before, old_rx, old_tx);
            }
            let completed = self.stat();
            *self = Self::default();
            self.start_ts = minute;
            if after > 0. {
                self.add(s, after, rx_bytes - old_rx, tx_bytes - old_tx);
            }
            return Some(completed);
        }
        self.start_ts = minute;
        let previous = self.elapsed;
        self.add(s, dt_secs, rx_bytes, tx_bytes);
        // 壁钟停滞时也落盘。保留当前累加器，避免同分钟后续数据覆盖前段流量。
        (previous < 60. && self.elapsed >= 60.).then(|| self.stat())
    }
    fn add(&mut self, s: &Sample, dt_secs: f64, rx_bytes: u64, tx_bytes: u64) {
        self.elapsed += dt_secs;
        self.cpu_sum += s.cpu_total as f64 * dt_secs;
        self.cpu_max = self.cpu_max.max(s.cpu_total as f64);
        let mem = s.mem_pct();
        self.mem_sum += mem * dt_secs;
        self.mem_max = self.mem_max.max(mem);
        if let Some(g) = &s.gpu {
            self.gpu_secs += dt_secs;
            self.gpu_sum += g.util as f64 * dt_secs;
            self.gpu_max = self.gpu_max.max(g.util as f64);
        }
        self.rx_bytes = self.rx_bytes.saturating_add(rx_bytes);
        self.tx_bytes = self.tx_bytes.saturating_add(tx_bytes);
        self.disk_r_sum += s.disk_read_bps as f64 * dt_secs;
        self.disk_w_sum += s.disk_write_bps as f64 * dt_secs;
    }
    fn stat(&self) -> history::MinuteStat {
        let m = self;
        history::MinuteStat {
            ts: m.start_ts,
            cpu_avg: m.cpu_sum / m.elapsed,
            cpu_max: m.cpu_max,
            mem_avg: m.mem_sum / m.elapsed,
            mem_max: m.mem_max,
            gpu_avg: (m.gpu_secs > 0.).then(|| m.gpu_sum / m.gpu_secs),
            gpu_max: (m.gpu_secs > 0.).then_some(m.gpu_max),
            net_rx_avg: m.rx_bytes as f64 / m.elapsed,
            net_tx_avg: m.tx_bytes as f64 / m.elapsed,
            net_rx_bytes: m.rx_bytes as i64,
            net_tx_bytes: m.tx_bytes as i64,
            disk_r_avg: m.disk_r_sum / m.elapsed,
            disk_w_avg: m.disk_w_sum / m.elapsed,
        }
    }
}

/// Windows：用 GlobalMemoryStatusEx 读取「提交内存」（内存 + 页面文件），
/// sysinfo 在 Windows 上的 swap 读取不可靠（恒为 0）
#[cfg(windows)]
fn commit_charge() -> Option<(u64, u64)> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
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

#[cfg(not(windows))]
fn commit_charge() -> Option<(u64, u64)> {
    None
}

const SLOW: Duration = Duration::from_secs(5);

fn sensors() -> (Vec<DiskSample>, Vec<TempSample>) {
    let disks = Disks::new_with_refreshed_list()
        .list()
        .iter()
        .map(|d| DiskSample {
            name: d.name().to_string_lossy().into_owned(),
            mount: d.mount_point().to_string_lossy().into_owned(),
            fs: d.file_system().to_string_lossy().into_owned(),
            kind: kind_str(d.kind()),
            total: d.total_space(),
            free: d.available_space(),
            read_bps: 0,
            write_bps: 0,
            active_pct: 0.,
            disk_instance: None,
        })
        .collect();
    let temps = Components::new_with_refreshed_list()
        .list()
        .iter()
        .filter(|c| c.temperature() > 0. && c.temperature() < 150.)
        .map(|c| TempSample {
            label: c.label().to_owned(),
            celsius: c.temperature(),
        })
        .collect();
    (disks, temps)
}

#[derive(Default)]
struct Processes {
    count: usize,
    last_memory: Option<Instant>,
    starts: HashMap<u32, u64>,
    #[cfg(windows)]
    previous: HashMap<u32, crate::ntutil::ProcessCounters>,
    top: Vec<TopProcBrief>,
    io: (u64, u64),
}
pub type MemoryPoints = VecDeque<(i64, u64)>;

pub fn analyze_mem_trend(points: &MemoryPoints) -> (&'static str, i64) {
    if points.len() < 6 {
        return ("stable", 0);
    }
    let first = points[0].1;
    let growth = points[points.len() - 1]
        .1
        .saturating_sub(first)
        .min(i64::MAX as u64) as i64;
    let up = points
        .iter()
        .zip(points.iter().skip(1))
        .filter(|(a, b)| b.1 > a.1)
        .count();
    let ratio = up as f64 / (points.len() - 1) as f64;
    const MB: i64 = 1024 * 1024;
    let trend = if ratio >= 0.72
        && (growth >= 24 * MB || (growth >= 12 * MB && growth as f64 >= first as f64 * 0.18))
    {
        "leaking"
    } else if ratio >= 0.65 && growth >= 8 * MB {
        "rising"
    } else {
        "stable"
    };
    (trend, growth)
}

#[derive(Clone, Copy, Default)]
pub struct ProcessStats {
    pub mem: u64,
    pub disk: Option<(u64, u64)>,
}

pub(crate) fn process_refresh() -> sysinfo::ProcessRefreshKind {
    let kind = sysinfo::ProcessRefreshKind::new()
        .with_memory()
        .with_cpu()
        .with_exe(sysinfo::UpdateKind::OnlyIfNotSet);
    #[cfg(not(windows))]
    let kind = kind.with_disk_usage();
    kind
}

#[cfg(windows)]
fn disk_rates(
    prev: Option<&crate::ntutil::ProcessCounters>,
    now: &crate::ntutil::ProcessCounters,
    dt: f64,
) -> Option<(u64, u64)> {
    let (r, w) = now.disk?;
    let (pr, pw) = prev.filter(|p| p.created == now.created)?.disk?;
    Some((
        rate(r.saturating_sub(pr), dt),
        rate(w.saturating_sub(pw), dt),
    ))
}

impl Processes {
    fn refresh(&mut self, state: &AppState, dt: f64) {
        let now = Instant::now();
        let record = self
            .last_memory
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(30));
        let counters = crate::ntutil::process_counters();
        let mut sys = state.sys.lock().unwrap_or_else(|p| p.into_inner());
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh());
        let mut stats = HashMap::with_capacity(sys.processes().len());
        for p in sys.processes().values() {
            let pid = p.pid().as_u32();
            let counter = counters.get(&pid);
            #[cfg(windows)]
            let disk = counter.and_then(|c| disk_rates(self.previous.get(&pid), c, dt));
            #[cfg(not(windows))]
            let disk = {
                let io = p.disk_usage();
                Some((rate(io.read_bytes, dt), rate(io.written_bytes, dt)))
            };
            stats.insert(
                pid,
                ProcessStats {
                    mem: counter.map_or_else(|| p.memory(), |c| c.private_bytes),
                    disk,
                },
            );
        }
        #[cfg(windows)]
        {
            self.previous = counters;
        }
        state
            .suspended_pids
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|pid| sys.process(sysinfo::Pid::from_u32(*pid)).is_some());
        self.count = sys.processes().len();
        {
            let mut history = state
                .proc_mem_history
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            history.retain(|pid, _| {
                sys.process(sysinfo::Pid::from_u32(*pid))
                    .is_some_and(|p| self.starts.get(pid) == Some(&p.start_time()))
            });
            if record {
                let ts = history::now_ms();
                self.starts.clear();
                for p in sys.processes().values() {
                    let pid = p.pid().as_u32();
                    if pid == 0 {
                        continue;
                    }
                    self.starts.insert(pid, p.start_time());
                    let points = history.entry(pid).or_default();
                    if points.len() >= 20 {
                        points.pop_front();
                    }
                    points.push_back((ts, stats[&pid].mem));
                }
                self.last_memory = Some(now);
            }
        }
        let ncpu = sys.cpus().len().max(1) as f32;
        let (mut read, mut written) = (0u64, 0u64);
        let mut top = Vec::<&sysinfo::Process>::with_capacity(6);
        for p in sys.processes().values() {
            if let Some((r, w)) = stats[&p.pid().as_u32()].disk {
                read = read.saturating_add(r);
                written = written.saturating_add(w);
            }
            if p.pid().as_u32() == 0 {
                continue;
            }
            let index = top.partition_point(|q| {
                q.cpu_usage() > p.cpu_usage()
                    || (q.cpu_usage() == p.cpu_usage() && q.pid() < p.pid())
            });
            if index < 5 {
                top.insert(index, p);
                top.truncate(5);
            }
        }
        self.io = (read, written);
        let mut paths = Vec::with_capacity(5);
        self.top = top
            .into_iter()
            .map(|p| {
                let stat = stats[&p.pid().as_u32()];
                paths.push(p.exe().map(|e| e.to_string_lossy().into_owned()));
                TopProcBrief {
                    pid: p.pid().as_u32(),
                    name: p.name().to_string_lossy().into_owned(),
                    display: None,
                    cpu: (p.cpu_usage() / ncpu).clamp(0., 100.),
                    mem: stat.mem,
                    disk_bps: stat.disk.map_or(0, |(r, w)| r.saturating_add(w)),
                    net_bps: 0,
                }
            })
            .collect();
        *state
            .process_stats
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = stats;
        drop(sys);
        for (p, path) in self.top.iter_mut().zip(paths) {
            p.display = path.as_deref().and_then(crate::verinfo::file_description);
        }
    }
    fn snapshot(&self, state: &AppState) -> Vec<TopProcBrief> {
        let mut top = self.top.clone();
        let rates = state.network_rates();
        for p in &mut top {
            if let Some(&(rx, tx)) = rates.get(&p.pid) {
                p.net_bps = rx.saturating_add(tx);
            }
        }
        top
    }
}

fn wait_interval(state: &AppState, previous: Instant, pdh: &crate::pdh_win::PdhCollector) {
    // 在预定时刻前启动异步查询，给慢计数器留出时间，采样主循环不等待返回。
    const LEAD: Duration = Duration::from_millis(50);
    let mut requested = false;
    loop {
        let interval = Duration::from_millis(
            state
                .sample_interval
                .load(Ordering::Relaxed)
                .clamp(250, 10000) as u64,
        );
        let left = interval.saturating_sub(previous.elapsed());
        if left > LEAD {
            std::thread::park_timeout(left - LEAD);
            requested = false;
            continue;
        }
        if !requested {
            pdh.request();
            requested = true;
        }
        if left.is_zero() {
            return;
        }
        // 配置更新通过 unpark 通知，按上次采样时刻重新计算截止时间。
        std::thread::park_timeout(left);
    }
}

fn run(app: tauri::AppHandle) {
    let state = app.state::<AppState>();
    let _ = state.sampler_thread.set(std::thread::current());
    let nvml = Nvml::init().ok();
    let pdh = crate::pdh_win::PdhCollector::start();
    let mut tracker = crate::auto_profile::AutoProfileTracker::default();
    let mut tray = crate::tray_icon::TrayUpdater::default();
    let mut pdh_gpus = Vec::new();
    // CPU 和内存独立于进程表，昂贵的硬件访问、事件、数据库均不占用 sys 锁。
    let mut system = System::new();
    system.refresh_cpu_specifics(CpuRefreshKind::everything());
    let (mut disks, mut temps) = sensors();
    let mut external = crate::ext_sensors::read();
    let mut nets = Networks::new_with_refreshed_list();
    state
        .sys
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .refresh_processes_specifics(ProcessesToUpdate::All, true, process_refresh());
    let mut previous = Instant::now();
    let mut last_process = previous;
    let mut last_slow = previous;
    let mut last_prune = previous;
    let mut processes = Processes::default();
    #[cfg(windows)]
    {
        processes.previous = crate::ntutil::process_counters();
    }
    let mut cold_start = Some(previous);
    let mut acc = MinuteAcc::default();
    let mut spikes = HashMap::new();
    let mut tcp_running = false;
    loop {
        wait_interval(&state, previous, &pdh);
        let now = Instant::now();
        let dt_secs = now.duration_since(previous).as_secs_f64().clamp(0.1, 30.);
        previous = now;
        let ts = history::now_ms() as u64;

        system.refresh_cpu_specifics(CpuRefreshKind::everything());
        system.refresh_memory();
        if now.duration_since(last_slow) >= SLOW {
            // refresh_list 本身已更新网卡计数，再 refresh 会丢掉本周期的差值。
            nets.refresh_list();
            (disks, temps) = sensors();
            external = crate::ext_sensors::read();
            last_slow = now;
        } else {
            nets.refresh();
        }
        let visible = state.ui_demand.visible();
        if crate::nettrace::active() {
            crate::nettrace::tick(&state, dt_secs);
        } else if visible {
            crate::tcpspeed::tick(&state, dt_secs);
            tcp_running = true;
        }
        if tcp_running && (!visible || crate::nettrace::active()) {
            // 暂停时丢弃基线，避免恢复时把后台累计流量计入单帧。
            #[cfg(windows)]
            state
                .tcp_prev
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            state
                .tcp_bps
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            tcp_running = false;
        }
        let battery = read_battery();
        let settings = state
            .settings
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        tracker.evaluate(&app, battery.as_ref(), &settings);
        let (profile, proc_alert, selected, dynamic) = {
            let cfg = state.settings.lock().unwrap_or_else(|p| p.into_inner());
            (
                cfg.active_profile.clone(),
                cfg.alert.proc_cpu_enabled,
                cfg.selected_gpu_index,
                cfg.tray_dynamic_icon,
            )
        };
        let counters = pdh.latest();
        if !counters.gpus.is_empty() {
            pdh_gpus = counters.gpus;
        }
        let gpus = read_gpus(nvml.as_ref(), &pdh_gpus);
        let gpu = selected_gpu(&gpus, selected);
        let mut sample_disks = disks.clone();
        for disk in &mut sample_disks {
            if let Some((name, read, write, pct)) =
                crate::pdh_win::disk_for_mount(&counters.disks, &disk.mount)
            {
                disk.read_bps = read;
                disk.write_bps = write;
                disk.active_pct = pct;
                disk.disk_instance = Some(name.into());
            }
        }
        let mut sample_temps = temps.clone();
        let mut fans = Vec::new();
        let mut cpu_power_watts = None;
        let sensor_source = if let Some(ext) = &external {
            sample_temps.extend_from_slice(&ext.temps);
            fans.clone_from(&ext.fans);
            cpu_power_watts = ext.cpu_power;
            "hwinfo"
        } else if temps.is_empty() {
            "none"
        } else {
            "sysinfo"
        };
        let process_age = now.duration_since(last_process);
        if visible
            || proc_alert
            || counters.disk.is_none()
            || process_age >= SLOW
            || processes.count == 0
        {
            processes.refresh(&state, process_age.as_secs_f64().clamp(0.1, 30.));
            last_process = now;
        }
        let (disk_read_bps, disk_write_bps, disk_active_pct, disk_source) = match counters.disk {
            Some((r, w, pct)) => (r, w, pct, "pdh"),
            None => (processes.io.0, processes.io.1, 0., "process"),
        };
        let cpu_cores: Vec<_> = system
            .cpus()
            .iter()
            .map(|c| c.cpu_usage().clamp(0., 100.))
            .collect();
        let (swap_used, swap_total) =
            commit_charge().unwrap_or_else(|| (system.used_swap(), system.total_swap()));
        let sample = Sample {
            ts,
            cpu_total: cpu_cores.iter().sum::<f32>() / cpu_cores.len().max(1) as f32,
            cpu_cores,
            cpu_freq_mhz: system
                .cpus()
                .first()
                .map(|c| c.frequency())
                .unwrap_or_default(),
            mem_used: system.used_memory(),
            mem_total: system.total_memory(),
            swap_used,
            swap_total,
            disk_read_bps,
            disk_write_bps,
            disk_active_pct,
            disk_source,
            disks: sample_disks,
            temps: sample_temps,
            fans,
            cpu_power_watts,
            sensor_source,
            gpus,
            nets: nets
                .list()
                .iter()
                .map(|(name, data)| NetSample {
                    name: name.clone(),
                    rx_bps: rate(data.received(), dt_secs),
                    tx_bps: rate(data.transmitted(), dt_secs),
                    total_rx: data.total_received(),
                    total_tx: data.total_transmitted(),
                })
                .collect(),
            gpu,
            battery,
            uptime_secs: System::uptime(),
            proc_count: processes.count,
            top_procs: processes.snapshot(&state),
            profile,
        };
        {
            let mut hist = state.history.lock().unwrap_or_else(|p| p.into_inner());
            let point = HistoryPoint::new(&sample, hist.back());
            if hist.len() == HISTORY_CAP {
                hist.pop_front();
            }
            hist.push_back(point);
        }
        if visible {
            let _ = app.emit_to("main", "metrics", &sample);
        }
        let _ = app.emit_to("widget", "widget-tick", sample.widget_tick());
        tray.update(&app, &sample, dynamic);
        let stat = acc.push(&sample, dt_secs);
        let events = sample.spikes(now, &mut spikes);
        if stat.is_some() || !events.is_empty() {
            let guard = state.history_db.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(db) = guard.as_ref() {
                if let Some(stat) = stat {
                    db.insert(&stat);
                }
                for event in events {
                    db.insert_spike(&event);
                }
                if last_prune.elapsed() >= Duration::from_secs(3600) {
                    db.prune();
                    last_prune = now;
                }
            }
        }
        crate::alerts::evaluate(&app, &sample);
        *state.latest.lock().unwrap_or_else(|p| p.into_inner()) = Some(sample);
        if cold_start.is_some_and(|t| t.elapsed() >= Duration::from_secs(8)) {
            cold_start = None;
            crate::ntutil::trim_self();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(ts: u64) -> Sample {
        Sample {
            ts,
            cpu_total: 80.,
            mem_used: 85,
            mem_total: 100,
            profile: "gaming".into(),
            nets: vec![NetSample {
                name: "test".into(),
                rx_bps: 800,
                tx_bps: 100,
                total_rx: 0,
                total_tx: 0,
            }],
            ..Default::default()
        }
    }
    #[test]
    fn compact_history_keeps_only_chart_fields() {
        assert_eq!(AppState::new().history.lock().unwrap().capacity(), 0);
        let sample = sample(100);
        let first = HistoryPoint::new(&sample, None);
        let second = HistoryPoint::new(&sample, Some(&first));
        assert!(std::sync::Arc::ptr_eq(
            &first.nets[0].name,
            &second.nets[0].name
        ));
        assert!(size_of::<HistoryPoint>() < size_of::<Sample>() / 3);
        println!(
            "Sample={} HistoryPoint={}",
            size_of::<Sample>(),
            size_of::<HistoryPoint>()
        );
        let data = serde_json::to_value(second).unwrap();
        assert_eq!(data["nets"][0]["rxBps"], 800);
        assert!(data.get("topProcs").is_none());
        assert!(data["nets"][0].get("totalRx").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn disk_rate_requires_same_process_and_two_samples() {
        use crate::ntutil::ProcessCounters;
        let first = ProcessCounters {
            private_bytes: 0,
            created: 10,
            disk: Some((100, 400)),
        };
        let mut next = ProcessCounters {
            disk: Some((300, 800)),
            ..first
        };
        assert_eq!(disk_rates(None, &next, 2.), None);
        assert_eq!(disk_rates(Some(&first), &next, 2.), Some((100, 200)));
        next.created += 1;
        assert_eq!(disk_rates(Some(&first), &next, 2.), None);
        assert_eq!(
            disk_rates(Some(&first), &ProcessCounters::default(), 2.),
            None
        );
    }

    #[test]
    fn widget_gpu_selection_and_fallback() {
        let mut s = sample(0);
        let gpu = |name: &str, util| GpuSample {
            name: name.into(),
            util,
            temp: 65,
            mem_total: 400,
            mem_used: 100,
            source: "pdh",
            power_watts: 0.,
            fan_pct: None,
        };
        s.gpus = read_gpus(
            None,
            &[gpu("GPU A", 20), gpu("gpu a", 20), gpu("GPU B", 30)],
        );
        s.gpu = selected_gpu(&s.gpus, 1);
        let point = HistoryPoint::new(&s, None);
        assert_eq!(point.gpus[1].util, 30);
        assert_eq!(&*point.gpus[0].name, "GPU A");
        let tick = serde_json::to_value(s.widget_tick()).unwrap();
        assert_eq!(tick["gpuName"], "GPU B");
        assert_eq!(tick["gpuCount"], 2);
        assert_eq!(tick["gpuUtil"], 30);
        assert_eq!(tick["gpuMemPct"], 25.);
        assert_eq!(selected_gpu(&s.gpus, 3).unwrap().name, "GPU A");
        assert!(selected_gpu(&[], 0).is_none());
    }
    #[test]
    fn memory_trends() {
        let trend =
            |values: &[u64]| analyze_mem_trend(&values.iter().map(|&v| (0, v * 1048576)).collect());
        assert_eq!(trend(&[1, 20, 30, 40, 50]), ("stable", 0));
        assert_eq!(
            trend(&[200, 201, 202, 203, 204, 224]),
            ("leaking", 24 * 1048576)
        );
        assert_eq!(trend(&[50, 51, 52, 53, 54, 62]).0, "leaking");
        assert_eq!(trend(&[100, 101, 102, 103, 104, 112]).0, "rising");
        assert_eq!(trend(&[50, 90, 52, 91, 54, 92]).0, "stable");
        assert_eq!(trend(&[50, 49, 48, 47, 46, 45]), ("stable", 0));
    }
    #[test]
    fn weighted_minute_and_boundary() {
        let mut acc = MinuteAcc::default();
        assert!(acc.push(&sample(56000), 0.5).is_none());
        let mut s = sample(58000);
        s.cpu_total = 30.;
        assert!(acc.push(&s, 2.).is_none());
        let stat = acc.push(&sample(62000), 2.).unwrap();
        assert_eq!(
            (stat.ts, stat.net_rx_bytes, stat.net_tx_bytes),
            (0, 2000, 250)
        );
        assert_eq!(stat.cpu_avg, 40.);
        assert_eq!(stat.cpu_max, 80.);
        assert_eq!(acc.rx_bytes, 1600);
    }
    #[test]
    fn split_frame_conserves_bytes() {
        let mut acc = MinuteAcc::default();
        assert!(acc.push(&sample(59500), 0.5).is_none());
        let first = acc.push(&sample(61500), 2.).unwrap();
        assert_eq!(first.net_rx_bytes, 800);
        assert_eq!(acc.rx_bytes, 1200);
        assert_eq!(acc.start_ts, 60000);
    }
    #[test]
    fn intervals_integrate_same_total() {
        for ms in [250, 500, 1000, 2000, 3000, 10000] {
            let mut acc = MinuteAcc::default();
            let mut stat = None;
            for t in (0..60000).step_by(ms) {
                stat = acc.push(&sample(t), ms as f64 / 1000.);
            }
            let stat = stat.unwrap();
            assert_eq!((stat.net_rx_bytes, stat.net_tx_bytes), (48000, 6000));
            assert_eq!(rate(800 * ms as u64 / 1000, ms as f64 / 1000.), 800);
        }
    }
    #[test]
    fn live_process_order_and_etw_cleanup() {
        let state = AppState::new();
        let mut procs = Processes::default();
        procs.refresh(&state, 1.);
        assert_eq!(
            procs.top.len(),
            (procs.count
                - usize::from(
                    state
                        .sys
                        .lock()
                        .unwrap()
                        .process(sysinfo::Pid::from_u32(0))
                        .is_some()
                ))
            .min(5)
        );
        assert!(procs.top.windows(2).all(|w| w[0].cpu >= w[1].cpu));
        assert!(procs.top.iter().all(|p| (0.0..=100.0).contains(&p.cpu)));
        let pid = u32::MAX;
        state
            .net_totals
            .write()
            .unwrap()
            .insert(pid, (500u64.into(), 250u64.into()));
        crate::nettrace::tick(&state, 0.5);
        assert_eq!(state.net_bps.lock().unwrap()[&pid], (1000, 500));
        state.net_prev.lock().unwrap().get_mut(&pid).unwrap().2 -= Duration::from_secs(61);
        crate::nettrace::tick(&state, 0.5);
        assert!(state.net_totals.read().unwrap().is_empty());
        assert!(state.net_prev.lock().unwrap().is_empty());
        assert!(state.net_bps.lock().unwrap().is_empty());
    }
    #[test]
    fn spikes_and_widget() {
        let now = Instant::now();
        let mut last = HashMap::new();
        let mut s = sample(1000);
        assert_eq!(s.spikes(now, &mut last).len(), 2);
        s.disk_read_bps = 200 * 1048576;
        s.nets[0].tx_bps = 50 * 1048576;
        assert_eq!(s.spikes(now, &mut last).len(), 2);
        assert!(
            s.spikes(now + Duration::from_secs(59), &mut last)
                .is_empty()
        );
        assert_eq!(s.spikes(now + Duration::from_secs(60), &mut last).len(), 4);
        assert!(HistoryPoint::new(&s, None).gpus.is_empty());
        let tick = serde_json::to_value(s.widget_tick()).unwrap();
        assert_eq!(tick["profile"], "gaming");
        assert_eq!(tick["memPct"], 85.);
        assert!(tick["gpuMemPct"].is_null());
        assert!(tick.get("topProcs").is_none());
    }
}
