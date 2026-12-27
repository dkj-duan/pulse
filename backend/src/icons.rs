use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Mutex;

use base64::Engine as _;

/// 缓存上限：覆盖常见可见应用进程，避免长期驻留过多 Base64 PNG
const CACHE_CAP: usize = 256;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

#[tauri::command]
pub fn get_icons(paths: Vec<String>) -> HashMap<String, Option<String>> {
    let mut guard = CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() > CACHE_CAP {
        map.clear();
    }

    let mut out: HashMap<String, Option<String>> = HashMap::new();
    let mut missing: Vec<String> = Vec::new();
    for p in &paths {
        match map.get(p) {
            Some(v) => {
                out.insert(p.clone(), v.clone());
            }
            None => missing.push(p.clone()),
        }
    }
    for p in missing {
        let v = extract_and_encode(&p);
        map.insert(p.clone(), v.clone());
        out.insert(p, v);
    }
    out
}

#[cfg(windows)]
fn extract_and_encode(exe: &str) -> Option<String> {
    use windows_sys::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, DIB_RGB_COLORS,
    };
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

    unsafe {
        let wide: Vec<u16> = exe.encode_utf16().chain(std::iter::once(0)).collect();
        let mut info: SHFILEINFOW = std::mem::zeroed();
        let res = SHGetFileInfoW(
            wide.as_ptr(),
            0,
            &mut info,
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || info.hIcon.is_null() {
            return None;
        }
        let hicon = info.hIcon;

        let mut ii: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut ii) == 0 {
            DestroyIcon(hicon);
            return None;
        }

        // 位图尺寸
        let mut bm: BITMAP = std::mem::zeroed();
        let ok = GetObjectW(
            ii.hbmColor,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bm as *mut BITMAP as *mut _,
        );
        let (w, h) = if ok != 0 {
            (bm.bmWidth.max(0) as u32, bm.bmHeight.max(0) as u32)
        } else {
            (0, 0)
        };
        if w == 0 || h == 0 || w > 512 || h > 512 {
            DeleteObject(ii.hbmColor);
            DeleteObject(ii.hbmMask);
            DestroyIcon(hicon);
            return None;
        }

        // 读出 32 位 BGRA 像素（top-down）
        let hdc = GetDC(std::ptr::null_mut());
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0, // BI_RGB
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [std::mem::zeroed()],
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            hdc,
            ii.hbmColor,
            0,
            h,
            buf.as_mut_ptr() as *mut _,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(std::ptr::null_mut(), hdc);
        DeleteObject(ii.hbmColor);
        DeleteObject(ii.hbmMask);
        DestroyIcon(hicon);
        if lines == 0 {
            return None;
        }

        // BGRA -> RGBA；无 alpha 通道的旧图标当作不透明
        let mut has_alpha = false;
        for px in buf.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            if px[3] != 0 {
                has_alpha = true;
            }
        }
        if !has_alpha {
            for px in buf.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }

        let img = image::RgbaImage::from_raw(w, h, buf)?;
        let mut png: Vec<u8> = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        Some(format!("data:image/png;base64,{b64}"))
    }
}

#[cfg(not(windows))]
fn extract_and_encode(_exe: &str) -> Option<String> {
    None
}
