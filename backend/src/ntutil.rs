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

/// 每进程专用工作集(任务管理器默认「内存」列口径)。
/// NtQuerySystemInformation(SystemProcessInformation) 一次拿全,WorkingSetPrivateSize
/// 在 windows-sys 的结构体里是保留区,按 x64 ABI 偏移(入口 +8)读取。
#[cfg(windows)]
pub fn private_working_sets() -> std::collections::HashMap<u32, u64> {
    use std::collections::HashMap;
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;
    const SYSTEM_PROCESS_INFORMATION_CLASS: i32 = 5; // SystemProcessInformation
    const STATUS_INFO_LENGTH_MISMATCH: i32 = -1_073_741_820;

    let mut map: HashMap<u32, u64> = HashMap::new();
    let mut len: usize = 1 << 20;
    loop {
        let mut buf = vec![0u8; len];
        let mut need: u32 = 0;
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION_CLASS,
                buf.as_mut_ptr() as *mut core::ffi::c_void,
                len as u32,
                &mut need,
            )
        };
        if status == 0 {
            // 遍历链表:x64 ABI —— UniqueProcessId 在入口偏移 0x48,
            // WorkingSetPrivateSize 在偏移 0x08(windows-sys 结构体该字段在保留区)
            let mut off = 0usize;
            while off + 0x50 <= len {
                let entry = unsafe { &*(buf.as_ptr().add(off) as *const SYSTEM_PROCESS_INFORMATION) };
                let next = entry.NextEntryOffset as usize;
                let pid = entry.UniqueProcessId as isize;
                if pid > 0 && (pid as usize) < 0x10_0000 {
                    let pws = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off + 0x08) as *const i64) };
                    if pws > 0 {
                        map.insert(pid as u32, pws as u64);
                    }
                }
                if next == 0 {
                    break;
                }
                off += next;
            }
            return map;
        }
        if status == STATUS_INFO_LENGTH_MISMATCH {
            len = (need as usize).max(len * 2);
            continue;
        }
        return map;
    }
}

#[cfg(not(windows))]
pub fn private_working_sets() -> std::collections::HashMap<u32, u64> {
    std::collections::HashMap::new()
}

pub fn suspend_process(pid: u32) -> Result<(), String> {
    nt_call(pid, b"NtSuspendProcess\0")
}

pub fn resume_process(pid: u32) -> Result<(), String> {
    nt_call(pid, b"NtResumeProcess\0")
}
