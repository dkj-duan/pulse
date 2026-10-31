//! ETW 内核网络事件 → 每进程实时网速。
//! 消费 Microsoft-Windows-Kernel-Network 提供程序（事件 10=发送 / 11=接收），
//! 按进程累计字节数到 AppState.net_totals；采样线程每 tick 计算差值得速率。
//! 开启 ETW 内核跟踪会话需要管理员权限；未提权时静默降级（功能整体不可用）。

use std::sync::atomic::{AtomicBool, Ordering};

use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::schema_locator::SchemaLocator;
use ferrisetw::trace::UserTrace;
use ferrisetw::EventRecord;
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
fn handle_event(app: &tauri::AppHandle, record: &EventRecord, locator: &SchemaLocator) {
    let eid = record.event_id();
    // 10 = 发送, 11 = 接收
    if eid != 10 && eid != 11 {
        return;
    }
    let schema = match locator.event_schema(record) {
        Ok(s) => s,
        Err(_) => return,
    };
    let parser = Parser::create(record, &schema);
    let pid: u32 = match parser.try_parse("ProcessId") {
        Ok(v) => v,
        Err(_) => return,
    };
    let size: u64 = match parser.try_parse::<u32>("size") {
        Ok(v) => v as u64,
        Err(_) => return,
    };
    let state = app.state::<AppState>();
    let mut totals = state
        .net_totals
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let entry = totals.entry(pid).or_insert((0u64, 0u64));
    if eid == 11 {
        entry.0 = entry.0.saturating_add(size);
    } else {
        entry.1 = entry.1.saturating_add(size);
    }
}

/// 管理员身份时启动常驻跟踪会话；事件量大,回调里只做最小聚合
pub fn start(app: tauri::AppHandle) {
    if !is_admin() {
        return;
    }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let event_app = app.clone();
        let callback =
            move |record: &EventRecord, locator: &SchemaLocator| {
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
            Ok((_trace, _handle)) => {
                // 常驻:Trace 句柄不 drop(否则会话停止),由进程生命周期持有
                std::mem::forget(_trace);
                TRACE_ACTIVE.store(true, Ordering::Relaxed);
            }
            Err(e) => {
                eprintln!("[pulse] ETW 网络跟踪启动失败:{e:?}");
            }
        }
    });
}

/// 采样线程每 tick 调用:由累计字节数差值计算本周期速率(B/s)
pub fn tick(app: &tauri::AppHandle, interval_ms: u32) {
    if !active() {
        return;
    }
    let secs = (interval_ms as f64 / 1000.0).max(0.001);
    let state = app.state::<AppState>();
    let totals = state
        .net_totals
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let mut prev = state.net_prev.lock().unwrap_or_else(|p| p.into_inner());
    let mut bps = state.net_bps.lock().unwrap_or_else(|p| p.into_inner());
    bps.clear();
    for (pid, (rx, tx)) in &totals {
        let (prx, ptx) = prev.get(pid).copied().unwrap_or((*rx, *tx));
        let drx = rx.saturating_sub(prx);
        let dtx = tx.saturating_sub(ptx);
        bps.insert(*pid, ((drx as f64 / secs) as u64, (dtx as f64 / secs) as u64));
    }
    *prev = totals;
}
