mod alerts;
mod commands;
mod history;
mod icons;
mod netstat;
mod nettrace;
mod ntutil;
mod sampler;
mod services;
mod startup;
mod tcpspeed;
mod verinfo;
mod updater;
mod winlist;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use sysinfo::System;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use alerts::AlertConfig;
use history::HistoryDb;

pub struct AppState {
    pub sys: Mutex<System>,
    pub latest: Mutex<Option<sampler::Sample>>,
    pub history: Mutex<VecDeque<sampler::Sample>>,
    pub alert_config: Mutex<AlertConfig>,
    /// CPU 持续超阈的起始时刻（告警用）
    pub cpu_high_since: Mutex<Option<Instant>>,
    /// 告警规则冷却表
    pub alert_cooldowns: Mutex<HashMap<String, Instant>>,
    /// 分钟级历史数据库（打开失败时为 None，历史功能自动降级）
    pub history_db: Mutex<Option<HistoryDb>>,
    /// 采样间隔（毫秒，低功耗模式可调），下限 250
    pub sample_interval: AtomicU32,
    /// ETW 累计字节数(pid -> (rx, tx))
    pub net_totals: Mutex<HashMap<u32, (u64, u64)>>,
    /// 上 tick 的累计快照(差值基线)
    pub net_prev: Mutex<HashMap<u32, (u64, u64)>>,
    /// 每 tick 速率(pid -> (rx_bps, tx_bps))
    pub net_bps: Mutex<HashMap<u32, (u64, u64)>>,
    /// 检查更新后暂存的 Update 对象(供安装命令使用)
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// TCP EStats 累计基线(非管理员网速路径)
    pub tcp_prev: Mutex<HashMap<crate::tcpspeed::ConnKey, (u64, u64)>>,
    /// TCP EStats 每 tick 速率(pid -> (rx, tx))
    pub tcp_bps: Mutex<HashMap<u32, (u64, u64)>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            sys: Mutex::new(System::new_all()),
            latest: Mutex::new(None),
            history: Mutex::new(VecDeque::with_capacity(sampler::HISTORY_CAP + 1)),
            alert_config: Mutex::new(AlertConfig::default()),
            cpu_high_since: Mutex::new(None),
            alert_cooldowns: Mutex::new(HashMap::new()),
            history_db: Mutex::new(None),
            sample_interval: AtomicU32::new(1000),
            net_totals: Mutex::new(HashMap::new()),
            net_prev: Mutex::new(HashMap::new()),
            net_bps: Mutex::new(HashMap::new()),
            pending_update: Mutex::new(None),
            tcp_prev: Mutex::new(HashMap::new()),
            tcp_bps: Mutex::new(HashMap::new()),
        }
    }
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn toggle_widget(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("widget") {
        let visible = win.is_visible().unwrap_or(false);
        let _ = if visible { win.hide() } else { win.show() };
    }
}

/// 历史数据目录：默认 app_data_dir，可被 data-location.json 覆盖（自定义存储位置）
pub fn resolve_data_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    use std::path::PathBuf;

    let base = match app.path().app_data_dir() {
        Ok(p) => p,
        Err(_) => return std::env::temp_dir().join("pulse"),
    };
    let marker = base.join("data-location.json");
    if let Ok(txt) = std::fs::read_to_string(&marker) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
            if let Some(dir) = v.get("dataDir").and_then(|d| d.as_str()) {
                let p = PathBuf::from(dir);
                if !p.as_os_str().is_empty() && std::fs::create_dir_all(&p).is_ok() {
                    return p;
                }
            }
        }
    }
    base
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    use tauri_plugin_global_shortcut::ShortcutState;
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    match shortcut.to_string().as_str() {
                        // Ctrl+Alt+P：显示 / 隐藏主窗口
                        "ctrl+alt+p" => {
                            if let Some(win) = app.get_webview_window("main") {
                                let visible = win.is_visible().unwrap_or(false);
                                if visible && win.is_focused().unwrap_or(false) {
                                    let _ = win.hide();
                                } else {
                                    let _ = win.show();
                                    let _ = win.unminimize();
                                    let _ = win.set_focus();
                                }
                            }
                        }
                        // Ctrl+Alt+W：显示 / 隐藏悬浮窗
                        "ctrl+alt+w" => toggle_widget(app),
                        _ => {}
                    }
                })
                .build(),
        )
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::get_latest,
            commands::get_history,
            commands::get_processes,
            commands::kill_process,
            commands::suspend_process,
            commands::resume_process,
            commands::kill_process_tree,
            commands::open_file_location,
            commands::get_system_static,
            commands::set_autostart,
            commands::get_autostart,
            commands::set_alert_config,
            commands::get_history_range,
            commands::get_history_summary,
            commands::export_history_csv,
            commands::get_startup_items,
            commands::get_alert_log,
            commands::clear_alert_log,
            commands::set_startup_enabled,
            commands::get_netstat_connections,
            commands::get_services,
            commands::control_service,
            commands::nettrace_available,
            updater::check_updates,
            updater::install_update,
            updater::install_update_available,
            commands::set_widget_visible,
            commands::set_widget_click_through,
            commands::is_widget_visible,
            commands::ping_latency,
            commands::get_refresh_rate,
            commands::get_data_dir,
            commands::set_data_dir,
            commands::get_sample_config,
            commands::set_sample_interval,
            icons::get_icons
        ])
        .setup(|app| {
            // 打开历史数据库（支持自定义数据存储位置）
            let data_dir = resolve_data_dir(app.handle());
            let _ = std::fs::create_dir_all(&data_dir);

            // 采样间隔：pulse-config.json 覆盖默认 1s
            if let Ok(txt) = std::fs::read_to_string(data_dir.join("pulse-config.json")) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                    if let Some(ms) = v.get("sampleIntervalMs").and_then(|x| x.as_u64()) {
                        let ms = (ms as u32).clamp(250, 10_000);
                        app.state::<AppState>()
                            .sample_interval
                            .store(ms, Ordering::Relaxed);
                    }
                }
            }

            // 全局快捷键（冲突时忽略，不影响其余功能）
            {
                use tauri_plugin_global_shortcut::GlobalShortcutExt as _;
                let gs = app.global_shortcut();
                let _ = gs.register("ctrl+alt+p");
                let _ = gs.register("ctrl+alt+w");
            }
            if let Ok(db) = HistoryDb::open(&data_dir.join("pulse-history.db")) {
                *app.state::<AppState>()
                    .history_db
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = Some(db);
            }

            // 桌面悬浮小组件窗口
            let _widget = WebviewWindowBuilder::new(
                app,
                "widget",
                WebviewUrl::App("index.html?view=widget".into()),
            )
            .title("Pulse")
            .inner_size(232.0, 96.0)
            .decorations(false)
            .transparent(true)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .shadow(false)
            .build()?;

            sampler::start(app.handle().clone());

            // 管理员身份时启动 ETW 每进程网速跟踪
            nettrace::start(app.handle().clone());

            let show_item = MenuItem::with_id(app, "open", "显示主窗口", true, None::<&str>)?;
            let widget_item =
                MenuItem::with_id(app, "widget", "显示 / 隐藏悬浮窗", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 Pulse", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &widget_item, &quit_item])?;

            TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().expect("missing window icon").clone())
                .tooltip("Pulse · 系统监控")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main(app),
                    "widget" => toggle_widget(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    // 左键单击托盘图标：显示/隐藏主窗口
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(win) = app.get_webview_window("main") {
                            let visible = win.is_visible().unwrap_or(false);
                            if visible && win.is_focused().unwrap_or(false) {
                                let _ = win.hide();
                            } else {
                                show_main(app);
                            }
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // 点关闭按钮 = 最小化到托盘，从托盘菜单才能真正退出
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" || window.label() == "widget" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
