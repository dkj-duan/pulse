//! 仅在自动情景的边界切换。空闲启动时保留上次手动选择。
use crate::{
    config::{self, AppSettings},
    sampler::BatterySample,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Scene {
    Fullscreen,
    Battery,
    #[default]
    Idle,
}

#[derive(Default)]
pub struct AutoProfileTracker {
    candidate: Option<(Scene, Instant)>,
    stable: Scene,
    last_profile: Option<String>,
    manual: Option<Scene>,
}

impl AutoProfileTracker {
    fn step(
        &mut self,
        now: Instant,
        fullscreen: bool,
        battery: bool,
        s: &AppSettings,
    ) -> Option<(String, &'static str)> {
        let cfg = &s.auto_profile;
        if !cfg.enabled {
            *self = Self::default();
            return None;
        }
        let scene = if cfg.fullscreen_to_gaming && fullscreen {
            Scene::Fullscreen
        } else if cfg.battery_to_saver && battery {
            Scene::Battery
        } else {
            Scene::Idle
        };
        if self
            .last_profile
            .as_ref()
            .is_some_and(|v| v != &s.active_profile)
        {
            self.manual = Some(scene);
        }
        self.last_profile = Some(s.active_profile.clone());
        let since = match self.candidate {
            Some((prev, t)) if prev == scene => t,
            _ => {
                self.candidate = Some((scene, now));
                return None;
            }
        };
        if now.duration_since(since) < Duration::from_secs(3) {
            return None;
        }
        if self.manual != Some(scene) {
            self.manual = None;
        }
        if scene == self.stable {
            return None;
        }
        self.stable = scene;
        let (target, reason) = match scene {
            Scene::Fullscreen => ("gaming", "fullscreen"),
            Scene::Battery => ("battery", "battery"),
            Scene::Idle => (cfg.restore_profile.as_str(), "restore"),
        };
        if self.manual.is_some() || s.active_profile == target {
            return None;
        }
        self.last_profile = Some(target.into());
        Some((target.into(), reason))
    }

    pub fn evaluate(
        &mut self,
        app: &AppHandle,
        battery: Option<&BatterySample>,
        settings: &AppSettings,
    ) {
        let full = settings.auto_profile.enabled
            && settings.auto_profile.fullscreen_to_gaming
            && fullscreen();
        let previous = self.stable;
        if let Some((profile, reason)) = self.step(
            Instant::now(),
            full,
            battery.is_some_and(|b| !b.ac_online),
            settings,
        ) {
            let switched = config::update(app, |live| {
                // 不覆盖检查与写入之间的手动操作。
                if live.active_profile != settings.active_profile
                    || live.auto_profile != settings.auto_profile
                {
                    return Err("情景配置已改变".into());
                }
                live.apply_profile(&profile)
            });
            if switched.is_ok() {
                let _ = app.emit(
                    "auto-profile-switched",
                    serde_json::json!({"profile":profile,"reason":reason}),
                );
            } else {
                self.stable = previous;
                self.last_profile = Some(settings.active_profile.clone());
                self.candidate = None;
            }
        }
    }
}

#[cfg(windows)]
fn fullscreen() -> bool {
    use std::sync::OnceLock;
    use windows_sys::Win32::{System::LibraryLoader::*, UI::WindowsAndMessaging::*};
    type Query = unsafe extern "system" fn(*mut i32) -> i32;
    static QUERY: OnceLock<Option<Query>> = OnceLock::new();
    unsafe {
        let Some(query) = QUERY.get_or_init(|| {
            // 函数指针与库均保留至进程结束。
            let lib = LoadLibraryExW(
                windows_sys::w!("shell32.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if lib.is_null() {
                return None;
            }
            let f = GetProcAddress(lib, c"SHQueryUserNotificationState".as_ptr().cast())?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Query,
            >(f))
        }) else {
            return false;
        };
        let mut state = 0;
        if query(&mut state) != 0 || !matches!(state, 2 | 3) {
            return false;
        }
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        if hwnd.is_null()
            || hwnd == GetDesktopWindow()
            || hwnd == GetShellWindow()
            || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            || pid == std::process::id()
        {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        !matches!(
            String::from_utf16_lossy(&class[..n as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}
#[cfg(not(windows))]
fn fullscreen() -> bool {
    false
}

#[test]
fn debounce_manual_override_and_restore() {
    let mut t = AutoProfileTracker::default();
    let mut s = AppSettings::default();
    let start = Instant::now();
    let mut step = |secs, full, batt, s: &AppSettings| {
        t.step(start + Duration::from_secs(secs), full, batt, s)
    };
    assert_eq!(step(0, true, true, &s), None);
    assert_eq!(step(2, false, true, &s), None);
    assert_eq!(step(3, true, true, &s), None);
    assert_eq!(step(5, true, true, &s), None);
    assert_eq!(
        step(6, true, true, &s),
        Some(("gaming".into(), "fullscreen"))
    );
    s.apply_profile("debug").unwrap();
    assert_eq!(step(7, true, true, &s), None);
    assert_eq!(step(20, true, true, &s), None);
    assert_eq!(step(21, false, true, &s), None);
    assert_eq!(
        step(24, false, true, &s),
        Some(("battery".into(), "battery"))
    );
    s.apply_profile("battery").unwrap();
    assert_eq!(step(26, false, false, &s), None);
    assert_eq!(
        step(29, false, false, &s),
        Some(("default".into(), "restore"))
    );
    s.apply_profile("debug").unwrap();
    assert_eq!(step(40, false, false, &s), None);
    assert_eq!(step(42, true, false, &s), None);
    s.apply_profile("battery").unwrap();
    assert_eq!(step(44, true, false, &s), None);
    assert_eq!(step(46, true, false, &s), None);
}
