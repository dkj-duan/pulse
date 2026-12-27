//! ETW 内核网络事件 → 每进程实时网速。
//! 消费 Microsoft-Windows-Kernel-Network 提供程序（事件 10=发送 / 11=接收），
//! 按进程累计字节数到 AppState.net_totals；采样线程每 tick 计算差值得速率。
//! 开启 ETW 内核跟踪会话需要管理员权限；未提权时静默降级（功能整体不可用）。

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
use ferrisetw::EventRecord;
#[cfg(windows)]
use ferrisetw::parser::Parser;
#[cfg(windows)]
use ferrisetw::provider::Provider;
#[cfg(windows)]
use ferrisetw::schema_locator::SchemaLocator;
#[cfg(windows)]
use ferrisetw::trace::{TraceTrait, UserTrace};
#[cfg(windows)]
use tauri::Manager;

use crate::AppState;

pub static TRACE_ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn is_admin() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::IsUserAnAdmin;
        IsUserAnAdmin() != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn active() -> bool {
    TRACE_ACTIVE.load(Ordering::Relaxed)
}

/// 单条内核网络事件的解析与聚合
#[cfg(windows)]
fn handle_event(app: &tauri::AppHandle, record: &EventRecord, locator: &SchemaLocator) {
    let eid = record.event_id();
    // TCP v4/v6 和 UDP v4/v6 的发送与接收事件。
    let rx = match eid {
        10 | 26 | 42 | 58 => false,
        11 | 27 | 43 | 59 => true,
        _ => return,
    };
    let schema = match locator.event_schema(record) {
        Ok(s) => s,
        Err(_) => return,
    };
    let parser = Parser::create(record, &schema);
    let pid: u32 = match parser
        .try_parse("PID")
        .or_else(|_| parser.try_parse("ProcessId"))
    {
        Ok(v) => v,
        Err(_) => return,
    };
    let size: u64 = match parser.try_parse::<u32>("size") {
        Ok(v) => v as u64,
        Err(_) => return,
    };
    let state = app.state::<AppState>();
    let totals = state.net_totals.read().unwrap_or_else(|p| p.into_inner());
    if let Some((input, output)) = totals.get(&pid) {
        (if rx { input } else { output }).fetch_add(size, Ordering::Relaxed);
        return;
    }
    drop(totals);
    let mut totals = state.net_totals.write().unwrap_or_else(|p| p.into_inner());
    let (input, output) = totals.entry(pid).or_default();
    (if rx { input } else { output }).fetch_add(size, Ordering::Relaxed);
}

#[cfg(not(windows))]
pub fn start(_: tauri::AppHandle) {}

#[cfg(windows)]
/// 管理员身份时启动常驻跟踪会话；事件量大,回调里只做最小聚合
pub fn start(app: tauri::AppHandle) {
    if !is_admin() {
        return;
    }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let event_app = app.clone();
        let callback = move |record: &EventRecord, locator: &SchemaLocator| {
            handle_event(&event_app, record, locator);
        };

        let provider = match Provider::by_name("Microsoft-Windows-Kernel-Network") {
            Ok(b) => b.add_callback(callback).build(),
            Err(e) => {
                eprintln!("[pulse] 内核网络提供程序不可用:{e:?}");
                return;
            }
        };

        // 残留的同名会话(上次进程被强杀)会致 AlreadyExist,先停掉
        let _ = std::process::Command::new("logman")
            .args(["stop", "Pulse-PerProc-Net", "-ets"])
            .creation_flags(0x0800_0000)
            .output();
        match UserTrace::new()
            .named(String::from("Pulse-PerProc-Net"))
            .enable(provider)
            .start()
        {
            Ok((mut trace, _handle)) => {
                TRACE_ACTIVE.store(true, Ordering::Relaxed);
                let result = trace.process();
                TRACE_ACTIVE.store(false, Ordering::Relaxed);
                if let Err(e) = result {
                    eprintln!("ETW 会话中断：{e:?}");
                }
            }
            Err(e) => {
                eprintln!("[pulse] ETW 网络跟踪启动失败:{e:?}");
            }
        }
    });
}

/// 采样线程每 tick 调用:由累计字节数差值计算本周期速率(B/s)
pub fn tick(state: &AppState, dt_secs: f64) {
    let now = std::time::Instant::now();
    let mut stale = Vec::new();
    let mut prev = state.net_prev.lock().unwrap_or_else(|p| p.into_inner());
    let mut rates = std::collections::HashMap::new();
    {
        let totals = state.net_totals.read().unwrap_or_else(|p| p.into_inner());
        for (&pid, (rx, tx)) in totals.iter() {
            let (a, b) = (rx.load(Ordering::Relaxed), tx.load(Ordering::Relaxed));
            let last = prev.entry(pid).or_insert((0, 0, now));
            if (a, b) != (last.0, last.1) {
                rates.insert(
                    pid,
                    (
                        crate::sampler::rate(a.saturating_sub(last.0), dt_secs),
                        crate::sampler::rate(b.saturating_sub(last.1), dt_secs),
                    ),
                );
                *last = (a, b, now);
            } else if now.duration_since(last.2).as_secs() >= 60 {
                stale.push(pid);
                last.2 = now;
            }
        }
    }
    *state.net_bps.lock().unwrap_or_else(|p| p.into_inner()) = rates;
    if !stale.is_empty() {
        let sys = state.sys.lock().unwrap_or_else(|p| p.into_inner());
        stale.retain(|pid| sys.process(sysinfo::Pid::from_u32(*pid)).is_none());
        drop(sys);
        if stale.is_empty() {
            return;
        }
        let mut totals = state.net_totals.write().unwrap_or_else(|p| p.into_inner());
        for pid in stale {
            if let (Some((a, b, _)), Some((rx, tx))) = (prev.get(&pid), totals.get(&pid)) {
                // 只删除读锁释放以来仍无增量的 PID。
                if (*a, *b) == (rx.load(Ordering::Relaxed), tx.load(Ordering::Relaxed)) {
                    totals.remove(&pid);
                    prev.remove(&pid);
                }
            }
        }
    }
}
