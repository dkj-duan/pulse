//! exe 版本资源 FileDescription(任务管理器应用名同源)。

#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

#[cfg(windows)]
pub fn file_description(path: &str) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::Mutex;

    static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

    let mut guard = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(hit) = guard.as_ref().and_then(|m| m.get(path)) {
        return hit.clone();
    }
    let desc = file_description_uncached(path);
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() > 4000 {
        map.clear();
    }
    map.insert(path.to_string(), desc.clone());
    desc
}

#[cfg(windows)]
fn file_description_uncached(path: &str) -> Option<String> {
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
        if VerQueryValueW(data.as_ptr().cast(), query.as_ptr(), &mut lang, &mut lang_len) == 0
            || lang_len < 4
        {
            return None;
        }
        let wlang = *(lang as *const u16);
        let wcp = *(lang.add(1) as *const u16);
        let key: Vec<u16> = format!("\\StringFileInfo\\{wlang:04x}{wcp:04x}\\FileDescription")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut val: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut val_len: u32 = 0;
        if VerQueryValueW(data.as_ptr().cast(), key.as_ptr(), &mut val, &mut val_len) != 0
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
    }
}

#[cfg(not(windows))]
pub fn file_description(_path: &str) -> Option<String> {
    None
}
