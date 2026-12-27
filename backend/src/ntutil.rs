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

/// Windows 10+ 的 SystemProcessInformation 在每个线程数组后附带
/// SYSTEM_PROCESS_INFORMATION_EXTENSION，其前缀为 PROCESS_DISK_COUNTERS。
/// 只取文件系统归属的磁盘字节。GetProcessIoCounters 还包含管道、设备等流量。
#[derive(Clone, Copy, Default)]
pub struct ProcessCounters {
    pub private_bytes: u64,
    #[cfg(windows)]
    pub created: u64,
    #[cfg(windows)]
    pub disk: Option<(u64, u64)>,
}

#[cfg(windows)]
fn decode_processes(bytes: &[u8]) -> std::collections::HashMap<u32, ProcessCounters> {
    use windows_sys::Win32::System::WindowsProgramming::{
        SYSTEM_PROCESS_INFORMATION as Process, SYSTEM_THREAD_INFORMATION as Thread,
    };
    let mut map = std::collections::HashMap::new();
    let mut rest = bytes;
    while rest.len() >= size_of::<Process>() {
        // SAFETY: 已检查固定头长度；内核返回的条目不保证与 Vec<u8> 对齐。
        let entry = unsafe { rest.as_ptr().cast::<Process>().read_unaligned() };
        let next = entry.NextEntryOffset as usize;
        let len = if next == 0 { rest.len() } else { next };
        if len < size_of::<Process>() || len > rest.len() {
            break;
        }
        let pid = entry.UniqueProcessId as usize;
        if pid != 0
            && let Ok(pid) = u32::try_from(pid)
        {
            let record = &rest[..len];
            let field = |at: usize| u64::from_ne_bytes(record[at..at + 8].try_into().unwrap());
            let threads = (entry.NumberOfThreads as usize).saturating_mul(size_of::<Thread>());
            let ext = size_of::<Process>().saturating_add(threads);
            // 旧系统可能紧跟 ImageName，不能把名称当成计数。Win10 扩展至少 0xd8 字节。
            let name = (entry.ImageName.Buffer as usize).saturating_sub(record.as_ptr() as usize);
            let disk = (len.saturating_sub(ext) >= 0xd8
                && (entry.ImageName.Buffer.is_null()
                    || (name <= len && name.saturating_sub(ext) >= 0xd8)))
                .then(|| (field(ext), field(ext + 8)));
            map.insert(
                pid,
                ProcessCounters {
                    private_bytes: field(8),
                    created: field(32),
                    disk,
                },
            );
        }
        if next == 0 {
            break;
        }
        rest = &rest[next..];
    }
    map
}

#[cfg(windows)]
pub fn process_counters() -> std::collections::HashMap<u32, ProcessCounters> {
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    const SYSTEM_PROCESS_INFORMATION: i32 = 5;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = -1_073_741_820;
    let mut len = 1 << 20;
    loop {
        let mut buf = vec![0u8; len];
        let mut need = 0;
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION,
                buf.as_mut_ptr().cast(),
                len as u32,
                &mut need,
            )
        };
        match status {
            0 if need as usize <= len => return decode_processes(&buf[..need as usize]),
            STATUS_INFO_LENGTH_MISMATCH if len < 64 << 20 => {
                len = (need as usize).max(len * 2).min(64 << 20)
            }
            _ => return Default::default(),
        }
    }
}

#[cfg(not(windows))]
pub fn process_counters() -> std::collections::HashMap<u32, ProcessCounters> {
    Default::default()
}

#[cfg(windows)]
pub fn trim_self() {
    // 仅在启动稳定或窗口休眠时调用。伪句柄无需关闭，不扫描其他进程。
    unsafe {
        windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(GetCurrentProcess());
    }
}
#[cfg(not(windows))]
pub fn trim_self() {}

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
            process_counters()
                .get(&pid)
                .map(|v| v.private_bytes)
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
    let snapshot = process_counters();
    let entry = &snapshot[&pid];
    assert!(entry.private_bytes > 0 && entry.created > 0);
    assert!(entry.disk.is_some());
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
