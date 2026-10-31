//! ntdll 动态加载：挂起 / 恢复进程（NtSuspendProcess / NtResumeProcess）。
//! 按需 GetProcAddress，不引入额外的链接依赖。

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

type NtSuspendResume = unsafe extern "system" fn(process: HANDLE) -> i32;

/// 打开进程并在句柄上执行操作，统一处理权限错误
fn with_process(pid: u32, f: impl FnOnce(HANDLE) -> Result<(), String>) -> Result<(), String> {
    unsafe {
        let handle = OpenProcess(PROCESS_SUSPEND_RESUME, 0, pid);
        if handle.is_null() {
            return Err(format!("无法打开进程 {pid}（可能权限不足或已退出）"));
        }
        let result = f(handle);
        let _ = CloseHandle(handle);
        result
    }
}

fn nt_call(pid: u32, name: &[u8]) -> Result<(), String> {
    with_process(pid, |handle| unsafe {
        let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let module = GetModuleHandleW(ntdll.as_ptr());
        if module.is_null() {
            return Err("加载 ntdll 失败".into());
        }
        let addr = GetProcAddress(module, name.as_ptr());
        let f: NtSuspendResume = match addr {
            Some(a) => std::mem::transmute(a),
            None => return Err(format!("ntdll 缺少 {}", String::from_utf8_lossy(name))),
        };
        if f(handle) == 0 {
            Ok(())
        } else {
            Err(format!("操作进程 {pid} 失败（可能权限不足）"))
        }
    })
}

pub fn suspend_process(pid: u32) -> Result<(), String> {
    nt_call(pid, b"NtSuspendProcess\0")
}

pub fn resume_process(pid: u32) -> Result<(), String> {
    nt_call(pid, b"NtResumeProcess\0")
}
