//! exe 版本资源 FileDescription(任务管理器应用名同源)。

#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

#[derive(Default, Clone)]
pub struct ExeVersionMeta {
    pub description: Option<String>,
    pub company: Option<String>,
    pub product_name: Option<String>,
}

pub fn file_description(path: &str) -> Option<String> {
    metadata(path).description
}

#[cfg(windows)]
type Cache<T> = std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, T>>>;

#[cfg(windows)]
fn cached<T: Clone>(cache: &Cache<T>, path: &str, fetch: impl FnOnce() -> T) -> T {
    if let Some(hit) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(path) {
        return hit.clone();
    }
    let value = fetch();
    let mut map = cache.lock().unwrap_or_else(|p| p.into_inner());
    if map.len() >= 4096 {
        map.clear();
    }
    map.insert(path.into(), value.clone());
    value
}

#[cfg(windows)]
pub fn metadata(path: &str) -> ExeVersionMeta {
    static CACHE: Cache<ExeVersionMeta> = Cache::new(Default::default);
    cached(&CACHE, path, || read_meta(path).unwrap_or_default())
}

#[cfg(windows)]
fn read_meta(path: &str) -> Option<ExeVersionMeta> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut handle: u32 = 0;
        let size = GetFileVersionInfoSizeW(wide.as_ptr(), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(wide.as_ptr(), 0, size as u32, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        // 语言/代码页对
        let mut lang: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut lang_len: u32 = 0;
        let query: Vec<u16> = "\\VarFileInfo\\Translation"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if VerQueryValueW(
            data.as_ptr().cast(),
            query.as_ptr(),
            &mut lang,
            &mut lang_len,
        ) == 0
            || lang.is_null()
            || lang_len < 4
        {
            return None;
        }
        // Translation 包含两个 WORD。对 c_void 做 add(1) 仅前进一字节。
        let [wlang, wcp] = lang.cast::<[u16; 2]>().read_unaligned();
        let field = |name: &str| {
            let key: Vec<u16> = format!("\\StringFileInfo\\{wlang:04x}{wcp:04x}\\{name}")
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut val: *mut core::ffi::c_void = std::ptr::null_mut();
            let mut val_len: u32 = 0;
            if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut val, &mut val_len) != 0
                && !val.is_null()
                && val.cast::<u16>().is_aligned()
                && val_len > 0
            {
                let slice = std::slice::from_raw_parts(val.cast::<u16>(), val_len as usize);
                let text = String::from_utf16_lossy(slice);
                let trimmed = text.trim_end_matches('\0').trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            } else {
                None
            }
        };
        Some(ExeVersionMeta {
            description: field("FileDescription"),
            company: field("CompanyName"),
            product_name: field("ProductName"),
        })
    }
}

#[cfg(windows)]
pub fn verify_signature(path: &str) -> &'static str {
    use std::ptr::null_mut;
    use windows_sys::{
        Win32::{Foundation::*, Security::WinTrust::*, System::LibraryLoader::*},
        core::GUID,
    };
    type Verify = unsafe extern "system" fn(HWND, *mut GUID, *mut core::ffi::c_void) -> i32;
    static VERIFY: std::sync::OnceLock<Option<Verify>> = std::sync::OnceLock::new();
    static CACHE: Cache<(std::time::SystemTime, u64, &'static str)> = Cache::new(Default::default);
    let Ok(meta) = std::fs::metadata(path) else {
        return "unknown";
    };
    let Ok(modified) = meta.modified() else {
        return "unknown";
    };
    let length = meta.len();
    {
        let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(&(time, size, status)) = cache.get(path) {
            if (time, size) == (modified, length) {
                return status;
            }
            cache.remove(path);
        }
    }
    cached(&CACHE, path, || unsafe {
        let Some(verify) = VERIFY.get_or_init(|| {
            let module = LoadLibraryExW(
                windows_sys::w!("wintrust.dll"),
                null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                return None;
            }
            let f = GetProcAddress(module, c"WinVerifyTrust".as_ptr().cast())?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                Verify,
            >(f))
        }) else {
            return (modified, length, "unknown");
        };
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        let mut file: WINTRUST_FILE_INFO = std::mem::zeroed();
        file.cbStruct = size_of_val(&file) as u32;
        file.pcwszFilePath = wide.as_ptr();
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = size_of_val(&data) as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let status = verify(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast());
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        verify(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast());
        (
            modified,
            length,
            match status {
                0 => "verified",
                TRUST_E_NOSIGNATURE => "unsigned",
                _ => "unknown",
            },
        )
    })
    .2
}

#[cfg(not(windows))]
pub fn metadata(_: &str) -> ExeVersionMeta {
    ExeVersionMeta::default()
}

#[cfg(not(windows))]
pub fn verify_signature(_: &str) -> &'static str {
    "unknown"
}

#[cfg(windows)]
#[test]
fn version_resources_and_signature() {
    let path = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("cmd.exe");
    let path = path.to_str().unwrap();
    let info = metadata(path);
    assert!(info.company.is_some() && info.description.is_some() && info.product_name.is_some());
    assert!(matches!(
        verify_signature(path),
        "verified" | "unsigned" | "unknown"
    ));
    assert_eq!(verify_signature(""), "unknown");
}
