mod alerts;
mod auto_profile;
mod commands;
mod config;
mod ext_sensors;
mod history;
mod icons;
mod netstat;
mod nettrace;
mod ntutil;
mod pdh_win;
mod report;
mod sampler;
mod services;
mod startup;
#[cfg(windows)]
mod tcpspeed;
mod tray_icon;
#[cfg(not(windows))]
mod tcpspeed {
    pub fn tick(_: &crate::AppState, _: f64) {}
}
mod updater;
mod verinfo;
mod widget_fx;
mod winlist;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::Instant;

use sysinfo::System;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

use alerts::AlertConfig;
use history::HistoryDb;

pub struct UiDemand {
    main_visible: AtomicBool,
    process_view: AtomicBool,
}
impl UiDemand {
    fn visible(&self) -> bool {
        self.main_visible.load(Ordering::Relaxed) || self.process_view.load(Ordering::Relaxed)
    }
    fn set(&self, visible: bool, process: bool) {
        self.main_visible.store(visible, Ordering::Relaxed);
        self.process_view.store(process, Ordering::Relaxed);
    }
}

pub struct AppState {
    pub settings: Mutex<config::AppSettings>,
    pub ui_demand: UiDemand,
    pub main_hide_gen: AtomicU64,
    pub proc_mem_history: Mutex<HashMap<u32, sampler::MemoryPoints>>,
    pub sampler_thread: OnceLock<std::thread::Thread>,
    pub suspended_pids: Mutex<HashSet<u32>>,
    pub process_cache: Mutex<commands::ProcessCache>,
    pub process_stats: Mutex<HashMap<u32, sampler::ProcessStats>>,
    pub sys: Mutex<System>,
    pub latest: Mutex<Option<sampler::Sample>>,
    pub history: Mutex<VecDeque<sampler::HistoryPoint>>,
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
    pub net_totals: RwLock<HashMap<u32, (AtomicU64, AtomicU64)>>,
    /// 上 tick 的累计快照(差值基线)
    pub net_prev: Mutex<HashMap<u32, (u64, u64, Instant)>>,
    /// 每 tick 速率(pid -> (rx_bps, tx_bps))
    pub net_bps: Mutex<HashMap<u32, (u64, u64)>>,
    /// 检查更新后暂存的 Update 对象(供安装命令使用)
    pub pending_update: Mutex<Option<tauri_plugin_updater::Update>>,
    /// TCP EStats 累计基线(非管理员网速路径)
    #[cfg(windows)]
    pub tcp_prev: Mutex<HashMap<crate::tcpspeed::ConnKey, (u64, u64)>>,
    /// TCP EStats 每 tick 速率(pid -> (rx, tx))
    pub tcp_bps: Mutex<HashMap<u32, (u64, u64)>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            settings: Mutex::new(config::AppSettings::default()),
            main_hide_gen: AtomicU64::new(0),
            proc_mem_history: Mutex::new(HashMap::new()),
            ui_demand: UiDemand {
                main_visible: AtomicBool::new(true),
                process_view: AtomicBool::new(false),
            },
            suspended_pids: Mutex::new(HashSet::new()),
            sampler_thread: OnceLock::new(),
            process_cache: Mutex::default(),
            process_stats: Mutex::new(HashMap::new()),
            sys: Mutex::new(System::new()),
            latest: Mutex::new(None),
            history: Mutex::new(VecDeque::new()),
            alert_config: Mutex::new(AlertConfig::default()),
            cpu_high_since: Mutex::new(None),
            alert_cooldowns: Mutex::new(HashMap::new()),
            history_db: Mutex::new(None),
            sample_interval: AtomicU32::new(1000),
            net_totals: RwLock::new(HashMap::new()),
            net_prev: Mutex::new(HashMap::new()),
            net_bps: Mutex::new(HashMap::new()),
            pending_update: Mutex::new(None),
            #[cfg(windows)]
            tcp_prev: Mutex::new(HashMap::new()),
            tcp_bps: Mutex::new(HashMap::new()),
        }
    }
}

fn low_memory_target(window: &tauri::WebviewWindow) {
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, ICoreWebView2_19,
        };
        use windows_core::Interface;
        // 在 WebView 所属 STA 调用，旧运行时缺少 _19 时保持默认行为。
        let _ = window.with_webview(|webview| unsafe {
            if let Ok(core) = webview.controller().CoreWebView2()
                && let Ok(v19) = core.cast::<ICoreWebView2_19>()
            {
                let _ = v19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
            }
        });
    }
    #[cfg(not(windows))]
    let _ = window;
}

// WebviewWindow::hide 只隐藏宿主窗口，WebView2 仍会合成不可见的动画帧。
// 同步控制器可见性，让页面收到 visibilitychange 并暂停轮询。保留热唤醒。
fn set_window_visible(win: &tauri::WebviewWindow, visible: bool) -> tauri::Result<()> {
    if visible {
        win.as_ref().show()?;
        win.show()
    } else {
        win.hide()?;
        let _ = win.as_ref().hide();
        Ok(())
    }
}

fn ensure_main_window(app: &tauri::AppHandle) -> Result<(), String> {
    // 仅由后台线程调用。串行化托盘和悬浮窗的并发唤醒，避免重复创建同名窗口。
    static WAKE: Mutex<()> = Mutex::new(());
    let _guard = WAKE.lock().unwrap_or_else(|p| p.into_inner());
    app.state::<AppState>()
        .main_hide_gen
        .fetch_add(1, Ordering::SeqCst);
    let win = if let Some(win) = app.get_webview_window("main") {
        win
    } else {
        let cfg = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "main")
            .ok_or("缺少主窗口配置")?;
        let window = WebviewWindowBuilder::from_config(app, cfg)
            .and_then(|b| b.build())
            .map_err(|e| e.to_string())?;
        low_memory_target(&window);
        window
    };
    set_window_visible(&win, true)
        .and_then(|_| win.unminimize())
        .and_then(|_| win.set_focus())
        .map_err(|e| e.to_string())?;
    app.state::<AppState>()
        .ui_demand
        .main_visible
        .store(true, Ordering::Relaxed);
    Ok(())
}

fn hide_main(app: &tauri::AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    if set_window_visible(&win, false).is_err() {
        return;
    }
    let state = app.state::<AppState>();
    state.ui_demand.set(false, false);
    state
        .process_cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
    let generation = state
        .main_hide_gen
        .fetch_add(1, Ordering::SeqCst)
        .wrapping_add(1);
    let seconds = state
        .settings
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .idle_destroy_main_secs;
    if seconds == 0 {
        return;
    }
    let app = app.clone();
    let _ = std::thread::Builder::new()
        .name("pulse-idle".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(seconds.into()));
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let state = handle.state::<AppState>();
                if state.main_hide_gen.load(Ordering::SeqCst) == generation
                    && state
                        .settings
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .idle_destroy_main_secs
                        == seconds
                    && let Some(win) = handle.get_webview_window("main")
                    && matches!(win.is_visible(), Ok(false))
                {
                    let _ = win.destroy();
                    ntutil::trim_self();
                }
            });
        });
}

fn wake_main(app: &tauri::AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = ensure_main_window(&app) {
            eprintln!("打开主窗口失败：{e}");
        }
    });
}

fn toggle_main(app: &tauri::AppHandle) {
    if app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false))
    {
        hide_main(app);
    } else {
        wake_main(app);
    }
}

fn toggle_widget(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("widget") {
        let next = !win.is_visible().unwrap_or(false);
        let _ = commands::set_widget_visible(app.clone(), next);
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
    if let Ok(txt) = std::fs::read_to_string(&marker)
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt)
        && let Some(dir) = v.get("dataDir").and_then(|d| d.as_str())
    {
        let p = PathBuf::from(dir);
        if !p.as_os_str().is_empty() && std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    base
}

#[cfg(windows)]
fn configure_webview2_memory() {
    // 必须在任何线程及 WebView2 创建前设置；
    // 软件合成，GPU 服务与浏览器共享进程。保留渲染器隔离。
    // + 关闭 Edge 扩展/同步/后台网络，大幅压缩桌面常驻内存。
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        let args = concat!(
            "--disable-gpu --in-process-gpu ",
            "--renderer-process-limit=1 ",
            "--disable-extensions ",
            "--disable-sync ",
            "--disable-background-networking ",
            "--disable-component-update ",
            "--disable-default-apps ",
            "--disable-features=Translate,msEdgeAccountConsistency,OptimizationHints,InterestFeedContentSuggestions,MediaRouter ",
            "--js-flags=--max-old-space-size=64"
        );
        // SAFETY: 此时为 main 线程入口最前端，尚未派生任何工作线程
        unsafe {
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", args);
        }
    }
}

pub fn run() {
    #[cfg(windows)]
    configure_webview2_memory();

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
                    use tauri_plugin_global_shortcut::{Code, Modifiers};
                    let mods = Modifiers::CONTROL | Modifiers::ALT;
                    if shortcut.matches(mods, Code::KeyP) {
                        toggle_main(app);
                    } else if shortcut.matches(mods, Code::KeyW) {
                        toggle_widget(app);
                    }
                })
                .build(),
        )
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::update_settings,
            commands::apply_profile,
            commands::set_ui_demand,
            commands::get_process_detail,
            commands::get_spike_snapshots,
            commands::show_main_window,
            commands::get_latest,
            commands::get_history,
            commands::get_processes,
            commands::get_process_delta,
            commands::get_process_ports,
            commands::get_process_owners,
            commands::set_process_priority,
            commands::set_process_affinity,
            commands::trim_process_memory,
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
            commands::export_diagnostic_report,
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

            let settings = config::AppSettings::load(&data_dir);
            let state = app.state::<AppState>();
            settings.sync_runtime(&state);
            *state.settings.lock().unwrap_or_else(|p| p.into_inner()) = settings.clone();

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
            let cfg = &settings.widget;
            // 与 WidgetView.size 一致，避免加载时短暂裁切。
            let (width, height): (f64, f64) = match cfg.mode.as_str() {
                "pill" => (224., if cfg.show_spark { 82. } else { 58. }),
                "ring" => (216., 104.),
                "bar" => (
                    38. + cfg
                        .bar_items
                        .iter()
                        .map(|key| {
                            14. + match key.as_str() {
                                "net" => 94.,
                                "ping" => 76.,
                                "temp" => 68.,
                                "disk" => 60.,
                                _ => 54.,
                            }
                        })
                        .sum::<f64>(),
                    34.,
                ),
                _ => (
                    252.,
                    44. + if cfg.show_spark { 62. } else { 0. } + cfg.items.len() as f64 * 23.,
                ),
            };
            // 透明 webview 由 WidgetView 使用 settings.widget.opacity 绘制背景，文字保持清晰。
            let widget =
                WebviewWindowBuilder::new(app, "widget", WebviewUrl::App("widget.html".into()))
                    .title("Pulse")
                    .inner_size(
                        (width * cfg.font_scale).ceil(),
                        (height * cfg.font_scale).ceil(),
                    )
                    .decorations(false)
                    .transparent(true)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .resizable(false)
                    .shadow(false)
                    .build()?;

            low_memory_target(&widget);
            widget_fx::sync(&widget, &settings);
            widget_fx::watch_window(&widget);
            if let Some(main) = app.get_webview_window("main") {
                low_memory_target(&main);
            }
            widget.set_ignore_cursor_events(cfg.click_through)?;
            if let (Some(x), Some(y)) = (cfg.pos_x, cfg.pos_y) {
                let _ = widget.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
            }
            sampler::start(app.handle().clone());

            // 管理员身份时启动 ETW 每进程网速跟踪
            nettrace::start(app.handle().clone());

            let show_item = MenuItem::with_id(app, "open", "显示主窗口", true, None::<&str>)?;
            let widget_item =
                MenuItem::with_id(app, "widget", "显示 / 隐藏悬浮窗", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "退出 Pulse", true, None::<&str>)?;
            let profiles = tauri::menu::Submenu::new(app, "情景模式", true)?;
            for (id, label) in [
                ("default", "默认"),
                ("gaming", "游戏"),
                ("battery", "节能"),
                ("debug", "调试"),
            ] {
                profiles.append(&MenuItem::with_id(app, id, label, true, None::<&str>)?)?;
            }
            let menu = Menu::with_items(app, &[&show_item, &widget_item, &profiles, &quit_item])?;

            TrayIconBuilder::with_id("main-tray")
                .icon(
                    app.default_window_icon()
                        .expect("missing window icon")
                        .clone(),
                )
                .tooltip("Pulse · 系统监控")
                .menu(&menu)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        wake_main(app);
                    }
                    id @ ("default" | "gaming" | "battery" | "debug") => {
                        if let Err(e) = config::update(app, |s| s.apply_profile(id)) {
                            eprintln!("情景模式切换失败：{e}");
                        }
                    }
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
                        toggle_main(tray.app_handle());
                    }
                })
                .build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            // 点关闭按钮 = 最小化到托盘，从托盘菜单才能真正退出
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && (window.label() == "main" || window.label() == "widget")
            {
                api.prevent_close();
                if window.label() == "main" {
                    hide_main(window.app_handle());
                } else {
                    let _ = commands::set_widget_visible(window.app_handle().clone(), false);
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
