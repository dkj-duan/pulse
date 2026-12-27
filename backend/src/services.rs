//! Windows 系统服务：枚举（SCM）与启动/停止控制。
//! 枚举普通权限即可；启停通常需要管理员权限，失败时返回可读错误。

use serde::Serialize;
#[cfg(windows)]
use windows_sys::Win32::System::Services::*;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub name: String,
    pub display: String,
    pub state: String,
    pub running: bool,
    pub pid: u32,
    pub start_type: String,
}

#[cfg(windows)]
fn state_text(code: u32) -> (&'static str, bool) {
    // 返回代码,前端按 locale 映射文案
    match code {
        SERVICE_RUNNING => ("running", true),
        SERVICE_STOPPED => ("stopped", false),
        SERVICE_START_PENDING => ("start_pending", false),
        SERVICE_STOP_PENDING => ("stop_pending", true),
        SERVICE_PAUSE_PENDING => ("pause_pending", true),
        SERVICE_PAUSED => ("paused", true),
        _ => ("other", false),
    }
}

#[cfg(windows)]
fn start_type_text(code: u32) -> &'static str {
    match code {
        SERVICE_AUTO_START => "auto",
        SERVICE_DEMAND_START => "manual",
        SERVICE_DISABLED => "disabled",
        SERVICE_BOOT_START => "boot",
        SERVICE_SYSTEM_START => "system",
        _ => "other",
    }
}

#[cfg(windows)]
unsafe fn pwstr_to_string(p: *const u16) -> String {
    unsafe {
        let mut len = 0usize;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

#[cfg(windows)]
pub fn get_services() -> Vec<ServiceInfo> {
    unsafe {
        let scm = OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        );
        if scm.is_null() {
            return Vec::new();
        }

        // ExW 版本带 PROCESS 信息（含 PID）：先取所需字节数，再取全部 WIN32 服务
        let mut needed = 0u32;
        let mut returned = 0u32;
        let mut resume = 0u32;
        let _ = EnumServicesStatusExW(
            scm,
            SC_STATUS_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            std::ptr::null_mut(),
            0,
            &mut needed,
            &mut returned,
            &mut resume,
            std::ptr::null(),
        );
        if needed == 0 {
            CloseServiceHandle(scm);
            return Vec::new();
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = EnumServicesStatusExW(
            scm,
            SC_STATUS_PROCESS_INFO,
            SERVICE_WIN32,
            SERVICE_STATE_ALL,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut needed,
            &mut returned,
            &mut resume,
            std::ptr::null(),
        );
        if ok == 0 {
            CloseServiceHandle(scm);
            return Vec::new();
        }

        let mut out: Vec<ServiceInfo> = Vec::with_capacity(returned as usize);
        let base = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
        for i in 0..returned as usize {
            let entry = base.add(i).read_unaligned();
            let (state, running) = state_text(entry.ServiceStatusProcess.dwCurrentState);
            out.push(ServiceInfo {
                name: pwstr_to_string(entry.lpServiceName),
                display: pwstr_to_string(entry.lpDisplayName),
                state: state.into(),
                running,
                pid: entry.ServiceStatusProcess.dwProcessId,
                start_type: "未知".into(),
            });
        }
        CloseServiceHandle(scm);

        // 启动类型：逐个 QueryServiceConfigW（约两百个，总耗时毫秒级）
        let scm2 = OpenSCManagerW(
            std::ptr::null(),
            std::ptr::null(),
            SC_MANAGER_ENUMERATE_SERVICE,
        );
        if scm2.is_null() {
            return out;
        }
        for info in out.iter_mut() {
            let name_w: Vec<u16> = info.name.encode_utf16().chain(std::iter::once(0)).collect();
            let h = OpenServiceW(scm2, name_w.as_ptr(), SERVICE_QUERY_CONFIG);
            if h.is_null() {
                continue;
            }
            let mut needed = 0u32;
            let _ = QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut needed);
            if needed > 0 {
                let mut cfg_buf = vec![0u8; needed as usize];
                if QueryServiceConfigW(
                    h,
                    cfg_buf.as_mut_ptr().cast(),
                    cfg_buf.len() as u32,
                    &mut needed,
                ) != 0
                {
                    let cfg = *(cfg_buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                    info.start_type = start_type_text(cfg.dwStartType).into();
                }
            }
            CloseServiceHandle(h);
        }
        CloseServiceHandle(scm2);
        out
    }
}

#[cfg(windows)]
pub fn control_service(name: &str, action: &str) -> Result<(), String> {
    unsafe {
        // 启停服务需要管理员的 SCM 句柄
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_ALL_ACCESS);
        if scm.is_null() {
            return Err("控制系统服务需要管理员权限（请以管理员身份运行 Pulse）".into());
        }
        let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let h = OpenServiceW(
            scm,
            name_w.as_ptr(),
            SERVICE_START | SERVICE_STOP | SERVICE_QUERY_STATUS,
        );
        if h.is_null() {
            CloseServiceHandle(scm);
            return Err(format!("无法打开服务 {name}（可能权限不足）"));
        }
        let result = (|| match action {
            "start" | "restart" => {
                if action == "restart" {
                    let mut st: SERVICE_STATUS = std::mem::zeroed();
                    if QueryServiceStatus(h, &mut st) == 0 {
                        return Err(format!("查询服务 {name} 状态失败"));
                    }
                    if !matches!(st.dwCurrentState, SERVICE_STOPPED | SERVICE_STOP_PENDING)
                        && ControlService(h, SERVICE_CONTROL_STOP, &mut st) == 0
                    {
                        return Err(format!("停止服务 {name} 失败"));
                    }
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                    while st.dwCurrentState != SERVICE_STOPPED {
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        if remaining.is_zero() {
                            return Err(format!("等待服务 {name} 停止超时"));
                        }
                        std::thread::sleep(remaining.min(std::time::Duration::from_millis(100)));
                        if QueryServiceStatus(h, &mut st) == 0 {
                            return Err(format!("查询服务 {name} 状态失败"));
                        }
                    }
                }

                if StartServiceW(h, 0, std::ptr::null()) == 0 {
                    return Err(format!("启动服务 {name} 失败（可能权限不足或已在运行）"));
                }
                Ok(())
            }
            "stop" => {
                let mut st: SERVICE_STATUS = std::mem::zeroed();
                if ControlService(h, SERVICE_CONTROL_STOP, &mut st) == 0 {
                    return Err(format!("停止服务 {name} 失败（可能权限不足或已停止）"));
                }
                Ok(())
            }
            _ => Err("未知操作".into()),
        })();
        CloseServiceHandle(h);
        CloseServiceHandle(scm);
        result
    }
}

#[cfg(not(windows))]
pub fn get_services() -> Vec<ServiceInfo> {
    Vec::new()
}
#[cfg(not(windows))]
pub fn control_service(_: &str, _: &str) -> Result<(), String> {
    Err("此系统不支持服务管理".into())
}
