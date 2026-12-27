//! ntdll 动态加载：挂起 / 恢复进程（NtSuspendProcess / NtResumeProcess）。
//! 按需 GetProcAddress，不引入额外的链接依赖。

#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::*;

#[cfg(windows)]
type NtSuspendResume = unsafe extern "system" fn(process: HANDLE) -> i32;

/// 打开进程并在句柄上执行操作，统一处理权限错误
#[cfg(windows)]
fn with_process<T>(
    pid: u32,
    rights: u32,
    f: impl FnOnce(HANDLE) -> Result<T, String>,
) -> Result<T, String> {
    unsafe {
        let handle = OpenProcess(rights, 0, pid);
        if handle.is_null() {
            return Err(format!("无法打开进程 {pid}（可能权限不足或已退出）"));
        }
        let result = f(handle);
        let _ = CloseHandle(handle);
        result
    }
}

#[cfg(windows)]
fn nt_call(pid: u32, name: &[u8]) -> Result<(), String> {
    with_process(pid, PROCESS_SUSPEND_RESUME, |handle| unsafe {
        let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
        let module = GetModuleHandleW(ntdll.as_ptr());
        if module.is_null() {
            return Err("加载 ntdll 失败".into());
        }
        let addr = GetProcAddress(module, name.as_ptr());
        let f: NtSuspendResume = match addr {
            Some(a) => {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, NtSuspendResume>(a)
            }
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
            while off + size_of::<SYSTEM_PROCESS_INFORMATION>() <= len {
                let entry = unsafe {
                    buf.as_ptr()
                        .add(off)
                        .cast::<SYSTEM_PROCESS_INFORMATION>()
                        .read_unaligned()
                };
                let next = entry.NextEntryOffset as usize;
                let pid = entry.UniqueProcessId as isize;
                if pid > 0 && u32::try_from(pid).is_ok() {
                    let pws = unsafe {
                        std::ptr::read_unaligned(buf.as_ptr().add(off + 0x08) as *const i64)
                    };
                    if pws >= 0 {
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

#[cfg(not(windows))]
fn nt_call(_: u32, _: &[u8]) -> Result<(), String> {
    Err("此系统不支持挂起或恢复进程".into())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrimMemoryResult {
    #[serde(default)]
    pub before_bytes: u64,
    #[serde(default)]
    pub after_bytes: u64,
    #[serde(default)]
    pub freed_bytes: u64,
}

#[cfg(windows)]
const PRIORITIES: [(&str, u32); 6] = [
    ("idle", IDLE_PRIORITY_CLASS),
    ("below_normal", BELOW_NORMAL_PRIORITY_CLASS),
    ("normal", NORMAL_PRIORITY_CLASS),
    ("above_normal", ABOVE_NORMAL_PRIORITY_CLASS),
    ("high", HIGH_PRIORITY_CLASS),
    ("realtime", REALTIME_PRIORITY_CLASS),
];

#[cfg(windows)]
fn check(result: i32) -> Result<(), String> {
    if result == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
pub fn get_process_priority(pid: u32) -> &'static str {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, |h| {
        let class = unsafe { GetPriorityClass(h) };
        Ok(PRIORITIES
            .iter()
            .find(|(_, v)| *v == class)
            .map_or("normal", |p| p.0))
    })
    .unwrap_or("normal")
}

#[cfg(windows)]
pub fn set_process_priority(pid: u32, level: &str) -> Result<(), String> {
    let &(_, class) = PRIORITIES
        .iter()
        .find(|(key, _)| *key == level)
        .ok_or("无效的进程优先级")?;
    with_process(pid, PROCESS_SET_INFORMATION, |h| {
        check(unsafe { SetPriorityClass(h, class) })
    })
}

#[cfg(windows)]
fn affinity(h: HANDLE) -> Result<(usize, usize), String> {
    let (mut current, mut system) = (0, 0);
    check(unsafe { GetProcessAffinityMask(h, &mut current, &mut system) })?;
    Ok((current, system))
}

#[cfg(windows)]
pub fn get_process_affinity(pid: u32) -> Option<(u64, u64)> {
    with_process(pid, PROCESS_QUERY_LIMITED_INFORMATION, affinity)
        .ok()
        .map(|(p, s)| (p as u64, s as u64))
}

#[cfg(windows)]
pub fn set_process_affinity(pid: u32, mask: u64) -> Result<(), String> {
    let mask = usize::try_from(mask).map_err(|_| "掩码超出平台范围")?;
    with_process(
        pid,
        PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION,
        |h| {
            let (_, system) = affinity(h)?;
            if mask == 0 || mask & !system != 0 {
                return Err("请选择有效的 CPU 核心".into());
            }
            check(unsafe { SetProcessAffinityMask(h, mask) })
        },
    )
}

#[cfg(windows)]
pub fn trim_process_memory(pid: u32) -> Result<TrimMemoryResult, String> {
    with_process(pid, PROCESS_QUERY_INFORMATION | PROCESS_SET_QUOTA, |h| {
        let read = || {
            private_working_sets()
                .get(&pid)
                .copied()
                .ok_or("读取专用工作集失败")
        };
        let before_bytes = read()?;
        check(unsafe { windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(h) })?;
        let after_bytes = read()?;
        Ok(TrimMemoryResult {
            before_bytes,
            after_bytes,
            freed_bytes: before_bytes.saturating_sub(after_bytes),
        })
    })
}
#[cfg(not(windows))]
pub fn get_process_priority(_: u32) -> &'static str {
    "normal"
}
#[cfg(not(windows))]
pub fn set_process_priority(_: u32, _: &str) -> Result<(), String> {
    Err("此系统不支持调整优先级".into())
}
#[cfg(not(windows))]
pub fn get_process_affinity(_: u32) -> Option<(u64, u64)> {
    None
}
#[cfg(not(windows))]
pub fn set_process_affinity(_: u32, _: u64) -> Result<(), String> {
    Err("此系统不支持调整 CPU 亲和性".into())
}
#[cfg(not(windows))]
pub fn trim_process_memory(_: u32) -> Result<TrimMemoryResult, String> {
    Err("此系统不支持修剪工作集".into())
}

#[cfg(windows)]
#[test]
fn live_process_controls() {
    let pid = std::process::id();
    let (mask, system) = get_process_affinity(pid).unwrap();
    assert_eq!(mask & !system, 0);
    assert!(set_process_affinity(pid, 0).is_err());
    assert!(set_process_priority(pid, "invalid").is_err());
    assert!(private_working_sets().contains_key(&pid));
}

#[cfg(windows)]
#[test]
fn control_disposable_child() {
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    // 独立运行此用例，避免修改并行测试所在进程的优先级、核心和工作集。
    const CHILD: &str = "PULSE_TEST_CONTROLS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "ntutil::control_disposable_child", "--nocapture"])
            .env(CHILD, "1")
            .stdin(Stdio::null())
            .creation_flags(0x08000000)
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let pid = std::process::id();
    let (mask, _) = get_process_affinity(pid).unwrap();
    let core = mask.isolate_lowest_one();
    set_process_affinity(pid, core).unwrap();
    assert_eq!(get_process_affinity(pid).unwrap().0, core);
    set_process_priority(pid, "below_normal").unwrap();
    assert_eq!(get_process_priority(pid), "below_normal");
    let result = trim_process_memory(pid).unwrap();
    assert_eq!(
        result.freed_bytes,
        result.before_bytes.saturating_sub(result.after_bytes)
    );
}
