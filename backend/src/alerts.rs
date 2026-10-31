//! 性能告警：按配置在采样循环里评估，触发 Windows 通知，每条规则带冷却时间。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::sampler::Sample;
use crate::AppState;

/// 每条规则触发后的冷却时间
const COOLDOWN: Duration = Duration::from_secs(300);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertConfig {
    pub enabled: bool,
    pub cpu_enabled: bool,
    pub cpu_pct: f32,
    pub cpu_secs: u32,
    pub mem_enabled: bool,
    pub mem_pct: f32,
    pub disk_enabled: bool,
    pub disk_free_gb: f32,
    pub gpu_temp_enabled: bool,
    pub gpu_temp: u32,
    pub net_daily_enabled: bool,
    pub net_daily_gb: f32,
    pub proc_cpu_enabled: bool,
    pub proc_cpu_pct: f32,
}

impl Default for AlertConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cpu_enabled: true,
            cpu_pct: 90.0,
            cpu_secs: 10,
            mem_enabled: true,
            mem_pct: 90.0,
            disk_enabled: true,
            disk_free_gb: 10.0,
            gpu_temp_enabled: true,
            gpu_temp: 85,
            net_daily_enabled: false,
            net_daily_gb: 10.0,
            proc_cpu_enabled: false,
            proc_cpu_pct: 80.0,
        }
    }
}

pub fn evaluate(app: &AppHandle, sample: &Sample) {
    let cfg = {
        let state = app.state::<AppState>();
        state
            .alert_config
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    };
    if !cfg.enabled {
        return;
    }
    let now = Instant::now();
    let mut cooldowns = {
        let state = app.state::<AppState>();
        state
            .alert_cooldowns
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    };

    // CPU 持续过高
    if cfg.cpu_enabled {
        let state = app.state::<AppState>();
        let mut since = state
            .cpu_high_since
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if sample.cpu_total >= cfg.cpu_pct {
            let start = since.get_or_insert(now);
            if now.duration_since(*start).as_secs() >= cfg.cpu_secs as u64
                && !cooling(&cooldowns, "cpu", now)
            {
                fire(
                    app,
                    "cpu",
                    "CPU 占用过高",
                    &format!(
                        "CPU 已持续 {} 秒超过 {:.0}%（当前 {:.0}%）",
                        cfg.cpu_secs, cfg.cpu_pct, sample.cpu_total
                    ),
                );
                cooldowns.insert("cpu".into(), now);
                *since = None;
            }
        } else {
            *since = None;
        }
    }

    // 内存
    if cfg.mem_enabled && sample.mem_total > 0 {
        let pct = sample.mem_used as f32 / sample.mem_total as f32 * 100.0;
        if pct >= cfg.mem_pct && !cooling(&cooldowns, "mem", now) {
            fire(
                app,
                "mem",
                "内存告急",
                &format!("内存使用率已达 {:.1}%（{} / {}）", pct,
                    crate::commands::fmt_bytes_short(sample.mem_used),
                    crate::commands::fmt_bytes_short(sample.mem_total)),
            );
            cooldowns.insert("mem".into(), now);
        }
    }

    // 磁盘剩余空间
    if cfg.disk_enabled {
        for d in &sample.disks {
            if d.total == 0 {
                continue;
            }
            let free_gb = d.free as f64 / 1073741824.0;
            if free_gb <= cfg.disk_free_gb as f64
                && !cooling(&cooldowns, &format!("disk:{}", d.mount), now)
            {
                fire(
                    app,
                    &format!("disk:{}", d.mount),
                    "磁盘空间不足",
                    &format!(
                        "{} 剩余仅 {:.1} GB（阈值 {:.0} GB）",
                        d.mount, free_gb, cfg.disk_free_gb
                    ),
                );
                cooldowns.insert(format!("disk:{}", d.mount), now);
            }
        }
    }

    // GPU 温度
    if cfg.gpu_temp_enabled {
        if let Some(g) = &sample.gpu {
            if g.temp >= cfg.gpu_temp && !cooling(&cooldowns, "gpu-temp", now) {
                fire(
                    app,
                    "gpu-temp",
                    "GPU 温度过高",
                    &format!("{} 温度 {}°C（阈值 {}°C）", g.name, g.temp, cfg.gpu_temp),
                );
                cooldowns.insert("gpu-temp".into(), now);
            }
        }
    }

    // 每日流量配额（当日累计收发流量，按分钟历史求和）
    if cfg.net_daily_enabled {
        let day = day_start_ms();
        let state = app.state::<AppState>();
        let guard = state
            .history_db
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(db) = guard.as_ref() {
            let total = db.net_bytes_since(day);
            if total as f64 >= cfg.net_daily_gb as f64 * 1073741824.0
                && !cooling(&cooldowns, "net-daily", now)
            {
                cooldowns.insert("net-daily".into(), now);
                fire(
                    app,
                    "net-daily",
                    "每日流量告警",
                    &format!(
                        "当日累计流量已达 {}（阈值 {} GB）",
                        crate::commands::fmt_bytes_short(total),
                        cfg.net_daily_gb
                    ),
                );
            }
        }
    }

    // 单进程 CPU 占用（整机归一化口径，任务管理器同源）
    if cfg.proc_cpu_enabled {
        let state = app.state::<AppState>();
        let sys = state
            .sys
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let ncpu = sys.cpus().len().max(1) as f32;
        let top = sys
            .processes()
            .values()
            .map(|p| (p.cpu_usage() / ncpu, p.name().to_string_lossy().into_owned()))
            .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        drop(sys);
        if let Some((usage, name)) = top {
            if usage >= cfg.proc_cpu_pct && !cooling(&cooldowns, "proc-cpu", now) {
                cooldowns.insert("proc-cpu".into(), now);
                fire(
                    app,
                    "proc-cpu",
                    "进程 CPU 占用过高",
                    &format!(
                        "{} 占用 {:.0}%（阈值 {:.0}%）",
                        name, usage, cfg.proc_cpu_pct
                    ),
                );
            }
        }
    }

    let state = app.state::<AppState>();
    *state
        .alert_cooldowns
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = cooldowns;
}

/// 当地今天 0 点的毫秒时间戳
fn day_start_ms() -> i64 {
    use chrono::{Datelike, Local, TimeZone};
    let now = Local::now();
    Local
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .single()
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

fn cooling(cooldowns: &HashMap<String, Instant>, key: &str, now: Instant) -> bool {
    cooldowns
        .get(key)
        .map(|t| now.duration_since(*t) < COOLDOWN)
        .unwrap_or(false)
}

fn fire(app: &AppHandle, rule: &str, title: &str, body: &str) {
    let _ = app
        .notification()
        .builder()
        .title(title)
        .body(body)
        .show();
    // 告警落库（同分钟只留最后一条）
    let state = app.state::<AppState>();
    let guard = state
        .history_db
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if let Some(db) = guard.as_ref() {
        db.log_alert(crate::history::now_ms_i64(), rule, body);
    }
}
