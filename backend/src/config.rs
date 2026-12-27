//! 持久配置。所有 IPC 和托盘修改都经过同一个写入路径。
use crate::{AppState, alerts::AlertConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path, sync::atomic::Ordering};
use tauri::{AppHandle, Emitter, Manager};

const FILE: &str = "pulse-settings.json";
pub const DEFAULT_UPDATE_ENDPOINT: &str =
    "https://gitee.com/duan_kangjia/pulse/raw/master/deploy/latest.json";
pub const FALLBACK_UPDATE_ENDPOINT: &str =
    "https://github.com/dkj-duan/pulse/releases/latest/download/latest.json";

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AutoProfileConfig {
    pub enabled: bool,
    pub fullscreen_to_gaming: bool,
    pub battery_to_saver: bool,
    pub restore_profile: String,
}

impl Default for AutoProfileConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            fullscreen_to_gaming: true,
            battery_to_saver: true,
            restore_profile: "default".into(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetConfig {
    pub bar_items: Vec<String>,
    pub mode: String,
    pub surface: String,
    pub theme_style: String,
    pub accent_color: String,
    pub radius: String,
    pub items: Vec<String>,
    pub ping_host: String,
    pub show_spark: bool,
    pub opacity: f64,
    pub font_scale: f64,
    pub click_through: bool,
    pub locked: bool,
    pub dock: String,
    pub pos_x: Option<f64>,
    pub pos_y: Option<f64>,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            mode: "card".into(),
            surface: "glass".into(),
            theme_style: "auto".into(),
            accent_color: String::new(),
            radius: "normal".into(),
            bar_items: ["cpu", "mem", "gpu", "net"].map(String::from).into(),
            items: ["cpu", "mem", "gpu", "net"].map(String::from).into(),
            ping_host: "223.5.5.5".into(),
            show_spark: true,
            opacity: 0.88,
            font_scale: 1.0,
            click_through: false,
            locked: false,
            dock: "none".into(),
            pos_x: None,
            pos_y: None,
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OverviewLayout {
    pub hidden_cards: Vec<String>,
    pub compact_cores: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub version: u32,
    pub theme_mode: String,
    pub locale: String,
    pub sample_interval_ms: u32,
    pub active_profile: String,
    pub selected_gpu_index: usize,
    pub tray_dynamic_icon: bool,
    pub idle_destroy_main_secs: u32,
    pub auto_profile: AutoProfileConfig,
    pub update_endpoint: String,
    pub overview: OverviewLayout,
    pub widget: WidgetConfig,
    pub alert: AlertConfig,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: 3,
            theme_mode: "auto".into(),
            locale: "zh".into(),
            sample_interval_ms: 1000,
            active_profile: "default".into(),
            selected_gpu_index: 0,
            tray_dynamic_icon: false,
            idle_destroy_main_secs: 30,
            auto_profile: AutoProfileConfig::default(),
            update_endpoint: DEFAULT_UPDATE_ENDPOINT.into(),
            overview: OverviewLayout::default(),
            widget: WidgetConfig::default(),
            alert: AlertConfig::default(),
        }
    }
}

pub fn merge_json(target: &mut Value, patch: Value) {
    match (target, patch) {
        (Value::Object(dst), Value::Object(src)) => {
            for (key, val) in src {
                merge_json(dst.entry(key).or_insert(Value::Null), val);
            }
        }
        (dst, src) => *dst = src,
    }
}

impl AppSettings {
    fn normalize(&mut self) -> Result<(), String> {
        if !matches!(self.theme_mode.as_str(), "auto" | "light" | "dark")
            || !matches!(self.locale.as_str(), "zh" | "en")
            || !matches!(
                self.active_profile.as_str(),
                "default" | "gaming" | "battery" | "debug"
            )
            || !matches!(
                self.auto_profile.restore_profile.as_str(),
                "default" | "gaming" | "battery" | "debug"
            )
            || !matches!(self.widget.mode.as_str(), "card" | "pill" | "bar" | "ring")
            || !matches!(self.widget.surface.as_str(), "glass" | "frosted" | "solid")
            || !matches!(
                self.widget.theme_style.as_str(),
                "auto" | "obsidian" | "frost" | "midnight" | "emerald"
            )
            || !matches!(self.widget.radius.as_str(), "sharp" | "normal" | "round")
            || !matches!(self.widget.dock.as_str(), "none" | "left" | "right")
        {
            return Err("主题、语言、情景模式或悬浮窗配置无效".into());
        }
        let color = &self.widget.accent_color;
        if !color.is_empty()
            && !color
                .strip_prefix('#')
                .is_some_and(|rgb| rgb.len() == 6 && rgb.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("强调色应为 #RRGGBB 或留空".into());
        }
        let items = &self.widget.items;
        if items.is_empty()
            || items.iter().enumerate().any(|(i, k)| {
                items[..i].contains(k)
                    || !matches!(
                        k.as_str(),
                        "cpu"
                            | "mem"
                            | "gpu"
                            | "net"
                            | "temp"
                            | "disk"
                            | "ping"
                            | "battery"
                            | "hz"
                            | "uptime"
                            | "procs"
                    )
            })
        {
            return Err("卡片需选择不同的有效指标".into());
        }
        let items = &self.widget.bar_items;
        if !(2..=5).contains(&items.len())
            || items.iter().enumerate().any(|(i, k)| {
                items[..i].contains(k)
                    || !matches!(
                        k.as_str(),
                        "cpu" | "mem" | "gpu" | "net" | "temp" | "disk" | "ping" | "battery"
                    )
            })
        {
            return Err("极简条需选择 2 至 5 项不同的有效指标".into());
        }
        if self.idle_destroy_main_secs != 0 {
            self.idle_destroy_main_secs = self.idle_destroy_main_secs.clamp(15, 600);
        }
        if self.version < 3 {
            // v3 起托盘默认使用新拟人化项目图标（可随时在设置中开启双柱动态仪表）
            self.tray_dynamic_icon = false;
        }
        self.version = 3;
        if self.update_endpoint.trim().is_empty()
            || self.update_endpoint.contains("pulse-update.example.com")
        {
            self.update_endpoint = DEFAULT_UPDATE_ENDPOINT.into();
        }
        self.sample_interval_ms = self.sample_interval_ms.clamp(250, 10000);
        self.widget.opacity = self.widget.opacity.clamp(0.35, 1.0);
        self.widget.font_scale = self.widget.font_scale.clamp(0.85, 1.2);
        Ok(())
    }

    pub fn patch(&mut self, patch: Value) -> Result<(), String> {
        if !patch.is_object() {
            return Err("配置应为 JSON 对象".into());
        }
        let mut value = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        merge_json(&mut value, patch);
        *self = serde_json::from_value(value).map_err(|e| format!("配置格式无效：{e}"))?;
        Ok(())
    }

    pub fn apply_profile(&mut self, profile: &str) -> Result<(), String> {
        self.sample_interval_ms = match profile {
            "default" => {
                self.widget.mode = "card".into();
                self.widget.click_through = false;
                1000
            }
            "gaming" => {
                self.widget.mode = "bar".into();
                self.widget.click_through = true;
                self.widget.opacity = 0.72;
                2000
            }
            "battery" => {
                self.widget.show_spark = false;
                3000
            }
            "debug" => {
                self.widget.mode = "card".into();
                self.widget.show_spark = true;
                self.widget.click_through = false;
                500
            }
            _ => return Err("未知情景模式".into()),
        };
        self.alert.enabled = profile != "gaming";
        self.active_profile = profile.into();
        Ok(())
    }

    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        if path.exists() {
            return fs::read(path)
                .map_err(|e| e.to_string())
                .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).map_err(|e| e.to_string()))
                .and_then(|mut s| {
                    s.normalize()?;
                    Ok(s)
                })
                .unwrap_or_else(|e| {
                    eprintln!("读取配置失败：{e}");
                    Self::default()
                });
        }
        let mut settings = Self::default();
        if let Some(ms) = fs::read(dir.join("pulse-config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.get("sampleIntervalMs")?.as_u64())
        {
            settings.sample_interval_ms = ms.clamp(250, 10000) as u32;
        }
        if let Err(e) = settings.save(dir) {
            eprintln!("{e}")
        }
        settings
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
        fs::create_dir_all(dir)
            .and_then(|_| fs::write(&tmp, bytes))
            .and_then(|_| fs::rename(&tmp, dir.join(FILE)))
            .map_err(|e| format!("写入配置失败：{e}"))
    }

    pub fn sync_runtime(&self, state: &AppState) {
        *state.alert_config.lock().unwrap_or_else(|p| p.into_inner()) = self.alert.clone();
        if state
            .sample_interval
            .swap(self.sample_interval_ms, Ordering::Relaxed)
            != self.sample_interval_ms
            && let Some(thread) = state.sampler_thread.get()
        {
            thread.unpark();
        }
    }
}

pub fn update(
    app: &AppHandle,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<AppSettings, String> {
    let state = app.state::<AppState>();
    let mut guard = state.settings.lock().unwrap_or_else(|p| p.into_inner());
    let mut next = guard.clone();
    change(&mut next)?;
    next.normalize()?;
    let dir = crate::resolve_data_dir(app);
    next.save(&dir)?;
    if guard.widget.click_through != next.widget.click_through
        && let Some(win) = app.get_webview_window("widget")
        && let Err(e) = win.set_ignore_cursor_events(next.widget.click_through)
    {
        guard.save(&dir)?;
        return Err(format!("切换鼠标穿透失败：{e}"));
    }
    let refresh_surface = guard.theme_mode != next.theme_mode
        || guard.widget.surface != next.widget.surface
        || guard.widget.theme_style != next.widget.theme_style
        || guard.widget.radius != next.widget.radius
        || guard.widget.mode != next.widget.mode
        || guard.widget.opacity != next.widget.opacity
        || guard.widget.font_scale != next.widget.font_scale;
    next.sync_runtime(&state);
    *guard = next.clone();
    drop(guard);
    if refresh_surface && let Some(win) = app.get_webview_window("widget") {
        crate::widget_fx::sync(&win, &next);
    }
    app.emit("settings-changed", &next)
        .map_err(|e| e.to_string())?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_settings_and_new_options() {
        let mut s: AppSettings =
            serde_json::from_str(r#"{"widget":{"mode":"pill"},"autoProfile":{"enabled":false}}"#)
                .unwrap();
        assert!(
            !s.tray_dynamic_icon
                && s.auto_profile.fullscreen_to_gaming
                && s.auto_profile.battery_to_saver
        );
        assert!(!s.auto_profile.enabled);
        assert_eq!(s.idle_destroy_main_secs, 30);
        assert_eq!(s.widget.bar_items, ["cpu", "mem", "gpu", "net"]);
        s.patch(serde_json::json!({"widget":{"barItems":["temp","disk"]},"selectedGpuIndex":2,"idleDestroyMainSecs":1})).unwrap();
        s.apply_profile("gaming").unwrap();
        s.normalize().unwrap();
        assert_eq!(s.idle_destroy_main_secs, 15);
        assert_eq!(s.selected_gpu_index, 2);
        assert_eq!(s.widget.bar_items, ["temp", "disk"]);
        s.idle_destroy_main_secs = 0;
        s.normalize().unwrap();
        assert_eq!(s.idle_destroy_main_secs, 0);
        for items in [
            vec!["net"],
            vec!["cpu", "cpu"],
            vec!["mem", "bad"],
            vec!["cpu", "mem", "gpu", "temp", "disk", "net"],
        ] {
            s.widget.bar_items = items.into_iter().map(String::from).collect();
            assert!(s.normalize().is_err());
        }
    }
    #[test]
    fn widget_appearance_defaults_and_migration() {
        for value in [
            serde_json::json!({}),
            serde_json::json!({"widget":{"mode":"card","opacity":0.77}}),
        ] {
            let mut s: AppSettings = serde_json::from_value(value).unwrap();
            s.normalize().unwrap();
            assert_eq!(s.widget.mode, "card");
            assert_eq!(s.widget.surface, "glass");
            assert_eq!(s.widget.theme_style, "auto");
            assert_eq!(s.widget.radius, "normal");
            assert!(s.widget.accent_color.is_empty());
            s.patch(serde_json::json!({"widget":{
                "mode":"ring", "themeStyle":"emerald", "surface":"solid",
                "accentColor":"#A08bcD", "radius":"round", "items":["net","cpu"]
            }}))
            .unwrap();
            s.normalize().unwrap();
            assert_eq!(s.widget.items, ["net", "cpu"]);
            assert_eq!(s.widget.accent_color, "#A08bcD");
            assert_eq!(s.widget.theme_style, "emerald");
            assert_eq!(s.widget.mode, "ring");
            assert_eq!(s.widget.surface, "solid");
            assert_eq!(s.widget.radius, "round");
        }
    }

    #[test]
    fn invalid_widget_appearance() {
        for (field, value) in [
            ("mode", "circle"),
            ("themeStyle", "dark"),
            ("surface", "acrylic"),
            ("radius", "0"),
            ("accentColor", "fff"),
            ("accentColor", "#abc"),
            ("accentColor", "112233"),
            ("accentColor", "#aa44ff00"),
            ("accentColor", "#00ffxz"),
            ("accentColor", "#中123"),
        ] {
            let mut s = AppSettings::default();
            s.patch(serde_json::json!({"widget":{(field):value}}))
                .unwrap();
            assert!(s.normalize().is_err(), "{field}: {value}");
        }
        for items in [vec![], vec!["cpu", "cpu"], vec!["bad"]] {
            let mut s = AppSettings::default();
            s.patch(serde_json::json!({"widget":{"items":items}}))
                .unwrap();
            assert!(s.normalize().is_err());
        }
    }

    #[test]
    fn migration_and_profiles() {
        let dir = std::env::current_dir()
            .unwrap()
            .join(format!("target/settings-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("pulse-config.json"), r#"{"sampleIntervalMs":800}"#).unwrap();
        let mut cfg = AppSettings::load(&dir);
        assert_eq!(cfg.sample_interval_ms, 800);
        cfg.patch(serde_json::json!({"widget":{"opacity":0.1,"posX":30,"items":["cpu"]},"alert":{"cpuPct":88}})).unwrap();
        cfg.normalize().unwrap();
        assert_eq!(cfg.widget.opacity, 0.35);
        assert_eq!(cfg.widget.items, ["cpu"]);
        assert_eq!(cfg.widget.ping_host, "223.5.5.5");
        cfg.apply_profile("gaming").unwrap();
        assert!(!cfg.alert.enabled && cfg.widget.click_through);
        assert_eq!(cfg.sample_interval_ms, 2000);
        cfg.apply_profile("battery").unwrap();
        assert!(!cfg.widget.show_spark && cfg.alert.enabled);
        cfg.apply_profile("debug").unwrap();
        assert!(cfg.widget.show_spark && !cfg.widget.click_through);
        cfg.apply_profile("default").unwrap();
        cfg.patch(serde_json::json!({"widget":{"posX":null}}))
            .unwrap();
        cfg.save(&dir).unwrap();
        let loaded = AppSettings::load(&dir);
        assert_eq!(loaded.alert.cpu_pct, 88.);
        assert_eq!(loaded.widget.pos_x, None);
        assert_eq!(loaded.sample_interval_ms, 1000);
        assert!(cfg.apply_profile("unknown").is_err());
        fs::remove_file(dir.join(FILE)).unwrap();
        fs::remove_file(dir.join("pulse-config.json")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
