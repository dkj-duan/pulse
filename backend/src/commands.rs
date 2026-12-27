use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use sysinfo::{Pid, System};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;

use crate::AppState;
use crate::alerts::AlertConfig;
use crate::config::{self, AppSettings};
use crate::history::SpikeSnapshot;
use crate::history::{HistoryDb, HistorySummary, MinuteStat};
use crate::netstat::ConnInfo;
use crate::sampler::Sample;
use crate::startup::StartupItem;

pub fn fmt_bytes_short(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaticInfo {
    pub host_name: String,
    pub os: String,
    pub kernel: String,
    pub cpu_brand: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub app_version: String,
    pub is_admin: bool,
}

#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub mem_trend: &'static str,
    #[serde(default)]
    pub mem_growth_bytes: i64,
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
    pub path: Option<String>,
    /// 磁盘读速率（字节/秒，距上次刷新的增量）
    pub disk_read: Option<u64>,
    /// 磁盘写速率（字节/秒）
    pub disk_write: Option<u64>,
    /// 是否拥有可见的顶层窗口（用于区分「应用」）
    pub has_window: bool,
    /// 应用显示名(窗口标题 > exe 文件描述 > 进程名)
    pub display: Option<String>,
    /// ETW 每进程网速(B/s);未启用时为 0
    pub net_rx: u64,
    pub net_tx: u64,
    pub status: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetail {
    #[serde(default)]
    company: Option<String>,
    #[serde(default)]
    mem_trend: &'static str,
    #[serde(default)]
    mem_growth_bytes: i64,
    #[serde(default)]
    product_name: Option<String>,
    #[serde(default)]
    signer_status: &'static str,
    #[serde(default)]
    priority: &'static str,
    #[serde(default)]
    affinity_mask: u64,
    #[serde(default)]
    affinity_mask_hex: String,
    #[serde(default)]
    system_affinity_mask_hex: String,
    #[serde(default)]
    logical_cores: usize,
    pid: u32,
    parent_pid: Option<u32>,
    parent_name: Option<String>,
    name: String,
    display: Option<String>,
    description: Option<String>,
    path: Option<String>,
    cmd: Vec<String>,
    cwd: Option<String>,
    start_time_secs: u64,
    run_time_secs: u64,
    cpu: f32,
    mem: u64,
    virtual_mem: u64,
    disk_read: Option<u64>,
    disk_write: Option<u64>,
    net_rx: u64,
    net_tx: u64,
    status: &'static str,
    suspended: bool,
    connections: Vec<ConnInfo>,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state
        .settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}
#[tauri::command]
pub fn update_settings(app: AppHandle, patch: serde_json::Value) -> Result<AppSettings, String> {
    config::update(&app, |s| s.patch(patch))
}
#[tauri::command]
pub fn apply_profile(app: AppHandle, profile: String) -> Result<AppSettings, String> {
    config::update(&app, |s| s.apply_profile(&profile))
}
#[tauri::command]
pub fn set_ui_demand(state: State<'_, AppState>, main_visible: bool, process_view: bool) {
    state.ui_demand.set(main_visible, process_view);
    if !process_view {
        state
            .process_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }
}
#[tauri::command]
pub fn get_spike_snapshots(
    state: State<'_, AppState>,
    start_ms: i64,
    end_ms: i64,
) -> Vec<SpikeSnapshot> {
    state
        .history_db
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()
        .map(|db| db.spike_snapshots(start_ms, end_ms))
        .unwrap_or_default()
}
#[tauri::command]
pub async fn show_main_window(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::ensure_main_window(&app))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn get_latest(state: State<'_, AppState>) -> Option<Sample> {
    state
        .latest
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

#[tauri::command]
pub fn get_history(state: State<'_, AppState>, seconds: u32) -> Vec<crate::sampler::HistoryPoint> {
    let hist = state
        .history
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        .saturating_sub(seconds as u64 * 1000);
    let count = hist.iter().rev().take_while(|s| s.ts >= cutoff).count();
    let step = count.div_ceil(720).max(1);
    let mut samples: Vec<_> = hist
        .iter()
        .rev()
        .take(count)
        .step_by(step)
        .cloned()
        .collect();
    samples.reverse();
    samples
}

fn process_status(p: &sysinfo::Process, suspended: bool) -> &'static str {
    use sysinfo::ProcessStatus;
    if suspended {
        return "suspended";
    }
    match p.status() {
        ProcessStatus::Run => "running",
        ProcessStatus::Idle | ProcessStatus::Sleep => "sleeping",
        ProcessStatus::Stop => "suspended",
        _ => "other",
    }
}

impl AppState {
    pub fn network_rates(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<u32, (u64, u64)>> {
        let map = if crate::nettrace::active() {
            &self.net_bps
        } else {
            &self.tcp_bps
        };
        map.lock().unwrap_or_else(|p| p.into_inner())
    }
}

#[tauri::command]
pub async fn get_processes(
    app: AppHandle,
    sort_by: String,
    desc: Option<bool>,
) -> Result<Vec<ProcInfo>, String> {
    tauri::async_runtime::spawn_blocking(move || processes(&app.state::<AppState>(), sort_by, desc))
        .await
        .map_err(|e| e.to_string())
}

// 只保留进程页上次应答。首次请求、失序、丢帧、窗口重建均可通过版本号自动全量恢复。
#[derive(Default)]
pub struct ProcessCache {
    revision: u32,
    rows: HashMap<u32, ProcInfo>,
}

#[derive(Serialize)]
pub struct ProcessDelta {
    revision: u32,
    reset: bool,
    removed: Vec<u32>,
    rows: Vec<ProcInfo>,
    metrics: Vec<ProcessMetrics>,
}

// 顺序对应 ProcessPage.vue 的 ProcessMetrics。只有读数变化时不重发路径、厂商、标题。
#[derive(Serialize)]
struct ProcessMetrics(
    u32,
    f32,
    u64,
    Option<u64>,
    Option<u64>,
    u64,
    u64,
    &'static str,
    i64,
);

impl ProcessCache {
    pub fn clear(&mut self) {
        self.rows = HashMap::new();
        self.revision = self.revision.wrapping_add(1);
    }

    fn update(&mut self, since: Option<u32>, list: Vec<ProcInfo>) -> ProcessDelta {
        let reset = since != Some(self.revision) || self.revision == 0;
        self.revision = self.revision.wrapping_add(1);
        let mut delta = ProcessDelta {
            revision: self.revision,
            reset,
            removed: Vec::new(),
            rows: Vec::new(),
            metrics: Vec::new(),
        };
        let mut next = HashMap::with_capacity(list.len());
        for row in list {
            match self.rows.remove(&row.pid) {
                Some(old) if !reset && old == row => (),
                Some(old)
                    if !reset
                        && old.name == row.name
                        && old.path == row.path
                        && old.parent_pid == row.parent_pid
                        && old.display == row.display
                        && old.has_window == row.has_window
                        && old.company == row.company
                        && old.status == row.status =>
                {
                    delta.metrics.push(ProcessMetrics(
                        row.pid,
                        row.cpu,
                        row.mem,
                        row.disk_read,
                        row.disk_write,
                        row.net_rx,
                        row.net_tx,
                        row.mem_trend,
                        row.mem_growth_bytes,
                    ));
                }
                _ => delta.rows.push(row.clone()),
            }
            next.insert(row.pid, row);
        }
        if !reset {
            delta.removed.extend(self.rows.keys());
        }
        self.rows = next;
        delta
    }
}

#[tauri::command]
pub async fn get_process_delta(app: AppHandle, since: Option<u32>) -> Result<ProcessDelta, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let list = processes(&state, "unsorted".into(), Some(false));
        let mut cache = state
            .process_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        cache.update(since, list)
    })
    .await
    .map_err(|e| e.to_string())
}

// 网络连接页仅需有连接的进程身份，不触发内存趋势、全进程排序或速率传输。
#[derive(Serialize)]
pub struct ProcessOwner {
    pid: u32,
    name: String,
    path: Option<String>,
    display: Option<String>,
}

#[tauri::command]
pub fn get_process_owners(state: State<'_, AppState>, pids: Vec<u32>) -> Vec<ProcessOwner> {
    let windows = crate::winlist::app_windows();
    let sys = state.sys.lock().unwrap_or_else(|p| p.into_inner());
    let mut owners: Vec<_> = pids
        .into_iter()
        .filter_map(|pid| {
            let p = sys.process(Pid::from_u32(pid))?;
            Some(ProcessOwner {
                pid,
                name: p.name().to_string_lossy().into_owned(),
                path: p.exe().map(|path| path.to_string_lossy().into_owned()),
                display: windows.titles.get(&pid).cloned(),
            })
        })
        .collect();
    drop(sys);
    for owner in &mut owners {
        if owner.display.is_none() && windows.pids.contains(&owner.pid) {
            owner.display = owner
                .path
                .as_deref()
                .and_then(crate::verinfo::file_description);
        }
    }
    owners
}

#[tauri::command]
pub fn get_process_ports() -> Vec<(u32, BTreeSet<u16>)> {
    let mut by_pid = HashMap::<u32, BTreeSet<u16>>::new();
    for c in crate::netstat::get_connections() {
        for addr in [c.local, c.remote] {
            if let Some((_, port)) = addr.rsplit_once(':')
                && let Ok(n) = port.parse::<u16>()
                && n != 0
            {
                by_pid.entry(c.pid).or_default().insert(n);
            }
        }
    }
    by_pid.into_iter().collect()
}

/// 校验父进程 PID 未被操作系统复用（父进程启动时间不能晚于子进程）
fn valid_parent_pid(sys: &System, p: &sysinfo::Process) -> Option<u32> {
    let ppid = p.parent()?;
    if ppid == p.pid() {
        return None;
    }
    if let Some(parent) = sys.process(ppid) {
        let p_start = parent.start_time();
        let c_start = p.start_time();
        if p_start > 0 && c_start > 0 && p_start > c_start {
            return None;
        }
    }
    Some(ppid.as_u32())
}

pub fn processes(state: &AppState, sort_by: String, desc: Option<bool>) -> Vec<ProcInfo> {
    let windows = crate::winlist::app_windows();
    let rates = state.network_rates().clone();
    let suspended = state
        .suspended_pids
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let sys = state.sys.lock().unwrap_or_else(|p| p.into_inner());
    let ncpu = sys.cpus().len().max(1) as f32;
    let stats = state
        .process_stats
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let history = state
        .proc_mem_history
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let mut list: Vec<_> = sys
        .processes()
        .values()
        .map(|p| {
            let pid = p.pid().as_u32();
            let stat = stats.get(&pid);
            let disk = stat.and_then(|s| s.disk);
            let (net_rx, net_tx) = rates.get(&pid).copied().unwrap_or_default();
            let (mem_trend, mem_growth_bytes) = history
                .get(&pid)
                .map(crate::sampler::analyze_mem_trend)
                .unwrap_or(("stable", 0));
            ProcInfo {
                company: None,
                mem_trend,
                mem_growth_bytes,
                pid,
                parent_pid: valid_parent_pid(&sys, p),
                name: p.name().to_string_lossy().into_owned(),
                cpu: (p.cpu_usage() / ncpu).clamp(0., 100.),
                mem: stat.map_or_else(|| p.memory(), |s| s.mem),
                path: p.exe().map(|path| path.to_string_lossy().into_owned()),
                disk_read: disk.map(|v| v.0),
                disk_write: disk.map(|v| v.1),
                has_window: windows.pids.contains(&pid),
                display: windows.titles.get(&pid).cloned(),
                net_rx,
                net_tx,
                status: process_status(p, suspended.contains(&pid)),
            }
        })
        .collect();
    drop(history);
    drop(stats);
    drop(sys);
    for row in &mut list {
        if let Some(path) = row.path.as_deref() {
            let meta = crate::verinfo::metadata(path);
            row.company = meta.company;
            if row.has_window && row.display.is_none() {
                row.display = meta.description;
            }
        }
    }
    match sort_by.as_str() {
        "unsorted" => return list,
        "mem" => list.sort_by_key(|p| p.mem),
        "name" => list.sort_by_cached_key(|p| p.name.to_lowercase()),
        "pid" => list.sort_by_key(|p| p.pid),
        "disk" => list.sort_by_key(|p| {
            p.disk_read
                .unwrap_or_default()
                .saturating_add(p.disk_write.unwrap_or_default())
        }),
        "net" => list.sort_by_key(|p| p.net_rx.saturating_add(p.net_tx)),
        _ => list.sort_by(|a, b| a.cpu.total_cmp(&b.cpu)),
    }
    if desc.unwrap_or(true) {
        list.reverse();
    }
    list
}

#[tauri::command]
pub async fn get_process_detail(app: AppHandle, pid: u32) -> Result<ProcessDetail, String> {
    tauri::async_runtime::spawn_blocking(move || process_detail(&app.state::<AppState>(), pid))
        .await
        .map_err(|e| e.to_string())?
}

fn process_detail(state: &AppState, pid: u32) -> Result<ProcessDetail, String> {
    let id = Pid::from_u32(pid);
    let (affinity, system) = crate::ntutil::get_process_affinity(pid).unwrap_or_default();
    let priority = crate::ntutil::get_process_priority(pid);
    let (mem_trend, mem_growth_bytes) = state
        .proc_mem_history
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&pid)
        .map(crate::sampler::analyze_mem_trend)
        .unwrap_or(("stable", 0));
    let suspended = state
        .suspended_pids
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(&pid);
    let (net_rx, net_tx) = state.network_rates().get(&pid).copied().unwrap_or_default();
    let mut sys = state.sys.lock().unwrap_or_else(|p| p.into_inner());
    if sys.cpus().is_empty() {
        sys.refresh_cpu_list(sysinfo::CpuRefreshKind::new());
    }
    if sys.process(id).is_none() {
        sys.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[id]),
            false,
            crate::sampler::process_refresh(),
        );
    }
    let p = sys
        .process(id)
        .ok_or_else(|| format!("进程 {pid} 不存在或已退出"))?;
    let stat = state
        .process_stats
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(&pid)
        .copied();
    let disk = stat.and_then(|s| s.disk);
    let status = process_status(p, suspended);
    let mut detail = ProcessDetail {
        priority,
        company: None,
        product_name: None,
        signer_status: "unknown",
        affinity_mask: affinity & ((1u64 << 53) - 1),
        affinity_mask_hex: format!("{affinity:#x}"),
        system_affinity_mask_hex: format!("{system:#x}"),
        logical_cores: sys.cpus().len(),
        mem_trend,
        mem_growth_bytes,
        pid,
        parent_pid: valid_parent_pid(&sys, p),
        parent_name: valid_parent_pid(&sys, p)
            .and_then(|x| sys.process(Pid::from_u32(x)))
            .map(|q| q.name().to_string_lossy().into_owned()),
        name: p.name().to_string_lossy().into_owned(),
        path: p.exe().map(|path| path.to_string_lossy().into_owned()),
        display: None,
        description: None,
        cmd: p
            .cmd()
            .iter()
            .map(|v| v.to_string_lossy().into_owned())
            .collect(),
        cwd: p.cwd().map(|path| path.to_string_lossy().into_owned()),
        start_time_secs: p.start_time(),
        run_time_secs: p.run_time(),
        cpu: (p.cpu_usage() / sys.cpus().len().max(1) as f32).clamp(0., 100.),
        mem: stat.map_or_else(|| p.memory(), |s| s.mem),
        virtual_mem: p.virtual_memory(),
        disk_read: disk.map(|v| v.0),
        disk_write: disk.map(|v| v.1),
        net_rx,
        net_tx,
        status,
        suspended: status == "suspended",
        connections: Vec::new(),
    };
    drop(sys);
    // 仅按需查询命令行和工作目录，避免重置采样线程的 CPU/IO 差分基准。
    if detail.cmd.is_empty() || detail.cwd.is_none() {
        use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        let mut extra = System::new();
        extra.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[id]),
            true,
            ProcessRefreshKind::new()
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always),
        );
        if let Some(p) = extra
            .process(id)
            .filter(|p| p.start_time() == detail.start_time_secs)
        {
            if !p.cmd().is_empty() {
                detail.cmd = p
                    .cmd()
                    .iter()
                    .map(|v| v.to_string_lossy().into_owned())
                    .collect();
            }
            if let Some(path) = p.cwd() {
                detail.cwd = Some(path.to_string_lossy().into_owned());
            }
        }
    }
    if let Some(path) = detail.path.as_deref() {
        let meta = crate::verinfo::metadata(path);
        detail.description = meta.description;
        detail.company = meta.company;
        detail.product_name = meta.product_name;
        detail.signer_status = crate::verinfo::verify_signature(path);
    }
    detail.display = crate::winlist::app_windows()
        .titles
        .remove(&pid)
        .or_else(|| detail.description.clone());
    detail.connections = crate::netstat::get_connections()
        .into_iter()
        .filter(|c| c.pid == pid)
        .collect();
    Ok(detail)
}

#[tauri::command]
pub fn set_process_priority(pid: u32, priority: String) -> Result<(), String> {
    crate::ntutil::set_process_priority(pid, &priority)
}

#[tauri::command]
pub fn set_process_affinity(pid: u32, mask_hex: String) -> Result<(), String> {
    let text = mask_hex.trim();
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("无效的十六进制掩码".into());
    }
    let mask = u64::from_str_radix(hex, 16).map_err(|_| "掩码超出 64 位范围")?;
    crate::ntutil::set_process_affinity(pid, mask)
}

#[tauri::command]
pub fn trim_process_memory(pid: u32) -> Result<crate::ntutil::TrimMemoryResult, String> {
    crate::ntutil::trim_process_memory(pid)
}

#[tauri::command]
pub fn kill_process(state: State<'_, AppState>, pid: u32) -> Result<bool, String> {
    let sys = state
        .sys
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match sys.process(Pid::from_u32(pid)) {
        Some(process) => Ok(process.kill()),
        None => Err(format!("进程 {pid} 不存在或已退出")),
    }
}

#[tauri::command]
pub fn suspend_process(state: State<'_, AppState>, pid: u32) -> Result<(), String> {
    if pid == std::process::id() {
        return Err("无法挂起 Pulse 自身".into());
    }
    let mut suspended = state
        .suspended_pids
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if !suspended.contains(&pid) {
        crate::ntutil::suspend_process(pid)?;
        suspended.insert(pid);
    }
    Ok(())
}

#[tauri::command]
pub fn resume_process(state: State<'_, AppState>, pid: u32) -> Result<(), String> {
    let mut suspended = state
        .suspended_pids
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    crate::ntutil::resume_process(pid)?;
    suspended.remove(&pid);
    Ok(())
}

#[cfg(not(windows))]
#[tauri::command]
pub fn kill_process_tree(pid: u32) -> Result<(), String> {
    Err(format!("此系统不支持结束进程树 {pid}"))
}
#[cfg(not(windows))]
#[tauri::command]
pub fn open_file_location(path: String) -> Result<(), String> {
    Err(format!("此系统不支持定位文件 {path}"))
}

#[cfg(windows)]
#[tauri::command]
pub fn kill_process_tree(pid: u32) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW：避免 taskkill 闪黑框
    let out = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("启动 taskkill 失败：{e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("结束进程树 {pid} 失败（可能权限不足）"))
    }
}

#[cfg(windows)]
#[tauri::command]
pub fn open_file_location(path: String) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let p = path.trim();
    if p.is_empty() {
        return Err("该进程没有可执行文件路径".into());
    }
    // explorer /select 需要未加引号的标志 + 引号路径，用 raw_arg 精确控制
    std::process::Command::new("explorer")
        .raw_arg(format!("/select,\"{p}\""))
        .spawn()
        .map_err(|e| format!("打开资源管理器失败：{e}"))?;
    Ok(())
}

#[tauri::command]
pub fn get_system_static(state: State<'_, AppState>) -> StaticInfo {
    let mut sys = state
        .sys
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if sys.cpus().is_empty() {
        sys.refresh_cpu_list(sysinfo::CpuRefreshKind::new());
    }
    let cpus = sys.cpus();
    StaticInfo {
        host_name: System::host_name().unwrap_or_else(|| "未知".into()),
        os: System::long_os_version().unwrap_or_else(|| "未知".into()),
        kernel: System::kernel_version().unwrap_or_else(|| "未知".into()),
        cpu_brand: cpus
            .first()
            .map(|c| c.brand().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "未知".into()),
        physical_cores: sys.physical_core_count().unwrap_or(0),
        logical_cores: cpus.len(),
        is_admin: crate::nettrace::is_admin(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    }
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable().map_err(|e| e.to_string())
    } else {
        autolaunch.disable().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_alert_config(app: AppHandle, config: AlertConfig) {
    if let Err(e) = config::update(&app, |s| {
        s.alert = config;
        Ok(())
    }) {
        eprintln!("告警设置未保存：{e}");
    }
}

#[tauri::command]
pub fn get_history_range(
    state: State<'_, AppState>,
    start_ms: i64,
    end_ms: i64,
) -> Vec<MinuteStat> {
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some(db) => db.range(start_ms, end_ms),
        None => Vec::new(),
    }
}

#[tauri::command]
pub fn get_history_summary(state: State<'_, AppState>, start_ms: i64) -> HistorySummary {
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some(db) => db.summary(start_ms),
        None => HistorySummary {
            avg_cpu: 0.0,
            max_cpu: 0.0,
            avg_mem: 0.0,
            max_mem: 0.0,
            rx_total: 0,
            tx_total: 0,
            minutes: 0,
        },
    }
}

#[tauri::command]
pub async fn export_diagnostic_report(
    app: AppHandle,
    path: String,
    format: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || crate::report::export(&app, path, &format))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn export_history_csv(
    state: State<'_, AppState>,
    path: String,
    start_ms: i64,
    end_ms: i64,
) -> Result<u32, String> {
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some(db) => db.export_csv(std::path::Path::new(&path), start_ms, end_ms),
        None => Err("历史数据库未就绪".into()),
    }
}

#[tauri::command]
pub fn get_alert_log(state: State<'_, AppState>, limit: u32) -> Vec<crate::history::AlertEntry> {
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some(db) => db.alert_log(limit),
        None => Vec::new(),
    }
}

#[tauri::command]
pub fn clear_alert_log(state: State<'_, AppState>) {
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(db) = guard.as_ref() {
        db.clear_alert_log();
    }
}

#[tauri::command]
pub fn get_startup_items() -> Vec<StartupItem> {
    crate::startup::get_startup_items()
}

#[tauri::command]
pub fn set_startup_enabled(source: String, name: String, enabled: bool) -> Result<(), String> {
    crate::startup::set_enabled(&source, &name, enabled)
}

#[tauri::command]
pub fn get_netstat_connections() -> Vec<ConnInfo> {
    crate::netstat::get_connections()
}

#[tauri::command]
pub fn get_services() -> Vec<crate::services::ServiceInfo> {
    crate::services::get_services()
}

#[tauri::command]
pub async fn control_service(name: String, action: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || crate::services::control_service(&name, &action))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleConfig {
    pub interval_ms: u32,
}

#[tauri::command]
pub fn get_sample_config(app: AppHandle) -> SampleConfig {
    let state = app.state::<AppState>();
    SampleConfig {
        interval_ms: state
            .sample_interval
            .load(std::sync::atomic::Ordering::Relaxed),
    }
}

#[tauri::command]
pub fn set_sample_interval(app: AppHandle, interval_ms: u32) -> Result<u32, String> {
    config::update(&app, |s| {
        s.sample_interval_ms = interval_ms;
        Ok(())
    })
    .map(|s| s.sample_interval_ms)
}

#[tauri::command]
pub fn set_widget_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let win = app
        .get_webview_window("widget")
        .ok_or_else(|| "悬浮窗未创建".to_string())?;
    crate::set_window_visible(&win, visible).map_err(|e| e.to_string())?;
    let _ = tauri::Emitter::emit(&app, "widget-visibility", visible);
    Ok(())
}

#[tauri::command]
pub fn set_widget_click_through(app: AppHandle, enabled: bool) -> Result<(), String> {
    config::update(&app, |s| {
        s.widget.click_through = enabled;
        Ok(())
    })
    .map(|_| ())
}

#[tauri::command]
pub fn is_widget_visible(app: AppHandle) -> bool {
    app.get_webview_window("widget")
        .map(|w| w.is_visible().unwrap_or(false))
        .unwrap_or(false)
}

#[tauri::command]
pub fn nettrace_available() -> bool {
    crate::nettrace::active()
}

#[tauri::command]
pub async fn ping_latency(host: String) -> Option<f64> {
    tauri::async_runtime::spawn_blocking(move || crate::netstat::icmp_ping(&host, 1000))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
pub fn get_refresh_rate() -> Option<f32> {
    crate::winlist::refresh_rate()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataDirInfo {
    pub current: String,
    pub default: String,
}

#[tauri::command]
pub fn get_data_dir(app: AppHandle) -> DataDirInfo {
    let default = app
        .path()
        .app_data_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    DataDirInfo {
        current: crate::resolve_data_dir(&app).to_string_lossy().into_owned(),
        default,
    }
}

#[tauri::command]
pub fn set_data_dir(app: AppHandle, path: String) -> Result<String, String> {
    use std::path::PathBuf;

    let trimmed = path.trim().to_string();
    if trimmed.is_empty() {
        return Err("路径不能为空".into());
    }
    let new_dir = PathBuf::from(&trimmed);
    std::fs::create_dir_all(&new_dir).map_err(|e| format!("创建目录失败：{e}"))?;

    let state = app.state::<AppState>();
    let settings = state.settings.lock().unwrap_or_else(|p| p.into_inner());
    let old_dir = crate::resolve_data_dir(&app);
    settings.save(&new_dir)?;
    let base = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("读取默认数据目录失败：{e}"))?;

    // 1. 关闭当前数据库连接（否则 Windows 上无法移动文件）
    {
        let state = app.state::<AppState>();
        *state
            .history_db
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    // 2. 迁移历史数据库文件（跨盘 rename 失败时回退 copy+delete）
    if old_dir != new_dir {
        for name in [
            "pulse-history.db",
            "pulse-history.db-wal",
            "pulse-history.db-shm",
        ] {
            let from = old_dir.join(name);
            let to = new_dir.join(name);
            if from.exists() && from != to && std::fs::rename(&from, &to).is_err() {
                std::fs::copy(&from, &to).map_err(|e| format!("迁移数据失败：{e}"))?;
                let _ = std::fs::remove_file(&from);
            }
        }
    }

    std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    // 3. 写覆盖标记（下次启动按此目录加载）
    let marker = base.join("data-location.json");
    std::fs::write(
        &marker,
        serde_json::json!({ "dataDir": new_dir.to_string_lossy() }).to_string(),
    )
    .map_err(|e| format!("写入配置失败：{e}"))?;

    // 4. 在新位置重新打开
    let db = HistoryDb::open(&new_dir.join("pulse-history.db"))?;
    *app.state::<AppState>()
        .history_db
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(db);

    Ok(new_dir.to_string_lossy().into_owned())
}

#[test]
fn process_delta_resync_and_removal() {
    let mut cache = ProcessCache::default();
    let mut row = ProcInfo {
        pid: 123,
        name: "test.exe".into(),
        parent_pid: None,
        path: None,
        company: None,
        cpu: 0.,
        mem: 123,
        disk_read: None,
        disk_write: None,
        net_rx: 0,
        net_tx: 0,
        has_window: false,
        display: None,
        status: "running",
        mem_trend: "stable",
        mem_growth_bytes: 0,
    };
    let first = cache.update(None, vec![row.clone()]);
    assert!(first.reset && first.rows.len() == 1);
    let idle = cache.update(Some(first.revision), vec![row.clone()]);
    assert!(!idle.reset && idle.rows.is_empty() && idle.metrics.is_empty());
    row.disk_read = Some(4096);
    let changed = cache.update(Some(idle.revision), vec![row.clone()]);
    assert!(changed.rows.is_empty());
    assert_eq!(changed.metrics[0].3, Some(4096));
    row.path = Some("path".into());
    let moved = cache.update(Some(changed.revision), vec![row.clone()]);
    assert_eq!(moved.rows.len(), 1);
    let lost = cache.update(Some(changed.revision), vec![row.clone()]);
    assert!(lost.reset && lost.rows.len() == 1);
    let removed = cache.update(Some(lost.revision), vec![]);
    assert_eq!(removed.removed, [123]);
    cache.clear();
    assert!(cache.update(Some(removed.revision), vec![row]).reset);
}

#[test]
fn process_detail_and_status() {
    let state = AppState::new();
    let pid = std::process::id();
    let detail = process_detail(&state, pid).unwrap();
    assert_eq!(detail.pid, pid);
    assert!(!detail.suspended);
    assert!(detail.connections.iter().all(|c| c.pid == pid));
    let json = serde_json::to_value(detail).unwrap();
    assert!(json.get("parentPid").is_some() && json.get("runTimeSecs").is_some());
    assert_eq!(json["memTrend"], "stable");
    assert!(json["affinityMaskHex"].as_str().unwrap().starts_with("0x"));
    assert!(json.get("signerStatus").is_some());
    state.suspended_pids.lock().unwrap().insert(pid);
    let detail = process_detail(&state, pid).unwrap();
    assert!(detail.suspended);
    assert_eq!(detail.status, "suspended");
    assert!(process_detail(&state, u32::MAX).is_err());
}
