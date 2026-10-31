use serde::Serialize;
use std::sync::atomic::Ordering;
use sysinfo::{Pid, System};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;

use crate::alerts::AlertConfig;
use crate::history::{HistoryDb, HistorySummary, MinuteStat};
use crate::netstat::ConnInfo;
use crate::startup::StartupItem;
use crate::sampler::Sample;
use crate::AppState;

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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcInfo {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
    pub path: Option<String>,
    /// 磁盘读速率（字节/秒，距上次刷新的增量）
    pub disk_read: u64,
    /// 磁盘写速率（字节/秒）
    pub disk_write: u64,
    /// 是否拥有可见的顶层窗口（用于区分「应用」）
    pub has_window: bool,
    /// 应用显示名(窗口标题 > exe 文件描述 > 进程名)
    pub display: Option<String>,
    /// ETW 每进程网速(B/s);未启用时为 0
    pub net_rx: u64,
    pub net_tx: u64,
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
pub fn get_history(state: State<'_, AppState>, seconds: u32) -> Vec<Sample> {
    let hist = state
        .history
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cutoff = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        .saturating_sub(seconds as u64 * 1000);
    let picked: Vec<Sample> = hist.iter().filter(|s| s.ts >= cutoff).cloned().collect();
    drop(hist);
    downsample(picked, 720)
}

fn downsample(mut samples: Vec<Sample>, max_points: usize) -> Vec<Sample> {
    if samples.len() <= max_points {
        return samples;
    }
    let step = samples.len().div_ceil(max_points);
    samples = samples.into_iter().step_by(step).collect();
    samples
}

#[tauri::command]
pub fn get_processes(state: State<'_, AppState>, sort_by: String, desc: Option<bool>) -> Vec<ProcInfo> {
    let sys = state
        .sys
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // sysinfo 的进程 CPU 是单核归一化（16 线程最多 1600%），
    // 这里除以核心数，与任务管理器「整机占用」口径对齐（最多 100%）
    let ncpu = sys.cpus().len().max(1) as f32;
    // 网速来源:管理员走 ETW(全量),否则 TCP EStats(仅 TCP)
    let net_bps = if crate::nettrace::active() {
        state
            .net_bps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    } else {
        state
            .tcp_bps
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    };
    // 内存口径对齐任务管理器(专用工作集);查询失败回退 sysinfo 的 RSS
    let pws = crate::ntutil::private_working_sets();
    let app_windows = crate::winlist::app_windows();
    let window_pids = &app_windows.pids;
    let titles = &app_windows.titles;
    let mut list: Vec<ProcInfo> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            let io = p.disk_usage();
            let (net_rx, net_tx) = net_bps
                .get(&pid.as_u32())
                .copied()
                .unwrap_or((0, 0));
            ProcInfo {
                pid: pid.as_u32(),
                parent_pid: p.parent().map(|x| x.as_u32()),
                name: p.name().to_string_lossy().into_owned(),
                cpu: p.cpu_usage() / ncpu,
                mem: pws.get(&pid.as_u32()).copied().unwrap_or_else(|| p.memory()),
                path: p.exe().map(|e| e.to_string_lossy().into_owned()),
                disk_read: io.read_bytes,
                disk_write: io.written_bytes,
                has_window: window_pids.contains(&pid.as_u32()),
                display: if window_pids.contains(&pid.as_u32()) {
                    titles
                        .get(&pid.as_u32())
                        .cloned()
                        .or_else(|| {
                            p.exe()
                                .and_then(|e| crate::verinfo::file_description(&e.to_string_lossy()))
                        })
                } else {
                    None
                },
                net_rx,
                net_tx,
            }
        })
        .collect();
    let app_count = list.iter().filter(|p| p.has_window).count();
    eprintln!("[get_processes] 总 {} 个进程,{} 个有窗口(枚举 {} 个)", list.len(), app_count, window_pids.len());
    let desc = desc.unwrap_or(true);
    match sort_by.as_str() {
        "mem" => list.sort_by(|a, b| b.mem.cmp(&a.mem)),
        "name" => {
            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            if desc {
                list.reverse();
            }
        }
        "pid" => {
            list.sort_by_key(|p| p.pid);
            if desc {
                list.reverse();
            }
        }
        // 默认按 CPU 排序
        _ => list.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal)),
    }
    list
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
pub fn suspend_process(pid: u32) -> Result<(), String> {
    crate::ntutil::suspend_process(pid)
}

#[tauri::command]
pub fn resume_process(pid: u32) -> Result<(), String> {
    crate::ntutil::resume_process(pid)
}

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
    let sys = state
        .sys
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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
pub fn set_alert_config(state: State<'_, AppState>, config: AlertConfig) {
    *state
        .alert_config
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = config;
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
pub fn control_service(name: String, action: String) -> Result<(), String> {
    crate::services::control_service(&name, &action)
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
    let ms = interval_ms.clamp(250, 10_000);
    let state = app.state::<AppState>();
    state.sample_interval.store(ms, Ordering::Relaxed);
    // 持久化到数据目录 pulse-config.json
    let dir = crate::resolve_data_dir(&app);
    let file = dir.join("pulse-config.json");
    let mut v: serde_json::Value = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    v["sampleIntervalMs"] = serde_json::json!(ms);
    std::fs::write(&file, v.to_string()).map_err(|e| format!("写入配置失败：{e}"))?;
    Ok(ms)
}

#[tauri::command]
pub fn set_widget_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    let win = app
        .get_webview_window("widget")
        .ok_or_else(|| "悬浮窗未创建".to_string())?;
    if visible {
        win.show().map_err(|e| e.to_string())
    } else {
        win.hide().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn set_widget_click_through(app: AppHandle, enabled: bool) -> Result<(), String> {
    let win = app
        .get_webview_window("widget")
        .ok_or_else(|| "悬浮窗未创建".to_string())?;
    win.set_ignore_cursor_events(enabled)
        .map_err(|e| e.to_string())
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

    let old_dir = crate::resolve_data_dir(&app);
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
            if from.exists() && from != to {
                if std::fs::rename(&from, &to).is_err() {
                    std::fs::copy(&from, &to).map_err(|e| format!("迁移数据失败：{e}"))?;
                    let _ = std::fs::remove_file(&from);
                }
            }
        }
    }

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
