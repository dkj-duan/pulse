//! 检测拥有可见顶层窗口的进程（用于区分「应用」和「后台进程」）。

/// 可见应用窗口枚举结果:pids = 有「应用窗口」的进程;titles = 窗口标题(取最长的)
#[cfg(windows)]
pub struct AppWindows {
    pub pids: std::collections::HashSet<u32>,
    pub titles: std::collections::HashMap<u32, String>,
}

/// 与任务管理器对齐的应用窗口判定:
/// 顶层 + 可见 + 有标题 + 无 owner + 非 toolwindow + 未被 DWM 遮蔽。
/// msedgewebview2 等辅助进程的隐藏/owned 窗口会被此规则排除。
#[cfg(windows)]
pub fn app_windows() -> AppWindows {
    use std::collections::{HashMap, HashSet};

    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowTextLengthW,
        GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
    };

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam as *mut AppWindows);
        if IsWindowVisible(hwnd) == 0 || GetWindowTextLengthW(hwnd) <= 0 {
            return 1;
        }
        // 无 owner 的顶层窗口才算(owned 窗口是对话框/悬浮工具之流)
        if !GetWindow(hwnd, GW_OWNER).is_null() {
            return 1;
        }
        // toolwindow(托盘悬浮类)不产生任务栏按钮,不算应用窗口
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW) != 0 {
            return 1;
        }
        // DWM 遮蔽(挂起的 UWP 宿主)不算
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if hr != 0 || cloaked == 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                let mut title_buf = [0u16; 256];
                let n = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), 256) as usize;
                let title = String::from_utf16_lossy(&title_buf[..n.min(256)]);
                out.pids.insert(pid);
                // 记录最长的标题(主窗口的标题通常最长)
                match out.titles.get_mut(&pid) {
                    Some(t) => {
                        if title.len() > t.len() {
                            *t = title;
                        }
                    }
                    None => {
                        out.titles.insert(pid, title);
                    }
                }
            }
        }
        1
    }

    let mut out = AppWindows {
        pids: HashSet::new(),
        titles: HashMap::new(),
    };
    unsafe {
        EnumWindows(Some(callback), &mut out as *mut AppWindows as LPARAM);
    }
    eprintln!("[winlist] 枚举: {} 个应用窗口 / {} 个标题", out.pids.len(), out.titles.len());
    out
}

#[cfg(not(windows))]
pub struct AppWindows {
    pub pids: std::collections::HashSet<u32>,
    pub titles: std::collections::HashMap<u32, String>,
}

#[cfg(not(windows))]
pub fn app_windows() -> AppWindows {
    AppWindows {
        pids: std::collections::HashSet::new(),
        titles: std::collections::HashMap::new(),
    }
}

/// 兼容旧调用(网络页等只需 pid 集合)
#[cfg(windows)]
pub fn visible_window_pids() -> std::collections::HashSet<u32> {
    app_windows().pids
}

#[cfg(not(windows))]
pub fn visible_window_pids() -> std::collections::HashSet<u32> {
    std::collections::HashSet::new()
}

#[cfg(not(windows))]
pub fn visible_window_pids() -> std::collections::HashSet<u32> {
    std::collections::HashSet::new()
}

/// 主显示器刷新率（Hz）
#[cfg(windows)]
pub fn refresh_rate() -> Option<f32> {
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    };

    unsafe {
        let mut dm: DEVMODEW = std::mem::zeroed();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
            let f = dm.dmDisplayFrequency as f32;
            // 59.94/29.97/119.88 这类小数刷新率取整
            if (f - 59.94).abs() < 0.6 {
                Some(60.0)
            } else if (f - 29.97).abs() < 0.6 {
                Some(30.0)
            } else if (f - 119.88).abs() < 0.6 {
                Some(120.0)
            } else if (f - 23.976).abs() < 0.6 {
                Some(24.0)
            } else {
                Some(f)
            }
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn refresh_rate() -> Option<f32> {
    None
}
