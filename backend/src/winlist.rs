//! 检测拥有可见顶层窗口的进程（用于区分「应用」和「后台进程」）。

#[cfg(windows)]
pub fn visible_window_pids() -> std::collections::HashSet<u32> {
    use std::collections::HashSet;

    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible,
    };

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let set = &mut *(lparam as *mut HashSet<u32>);
        // 可见 + 有标题 + 未被 DWM 遮蔽(挂起的 UWP 宿主窗口是 cloaked 状态,
        // 与任务管理器的「应用」判定对齐)
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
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
                    set.insert(pid);
                }
            }
        }
        1
    }

    let mut set: HashSet<u32> = HashSet::new();
    unsafe {
        EnumWindows(Some(callback), &mut set as *mut HashSet<u32> as LPARAM);
    }
    set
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
