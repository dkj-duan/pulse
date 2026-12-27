use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::Mutex;

use base64::Engine as _;

/// 缓存上限：覆盖常见可见应用进程，避免长期驻留过多 Base64 PNG
const CACHE_CAP: usize = 128;

type CachedIcon = (String, bool, Option<String>);
static CACHE: Mutex<VecDeque<CachedIcon>> = Mutex::new(VecDeque::new());

#[tauri::command]
pub fn get_icons(paths: Vec<String>, large: Option<bool>) -> HashMap<String, Option<String>> {
    let large = large.unwrap_or(false);
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = HashMap::with_capacity(paths.len());
    for path in paths {
        if out.contains_key(&path) {
            continue;
        }
        let value = if let Some(i) = cache.iter().position(|(p, l, _)| p == &path && *l == large) {
            cache.remove(i).unwrap().2
        } else {
            if cache.len() == CACHE_CAP {
                cache.pop_front();
            }
            extract_and_encode(&path, large)
        };
        cache.push_back((path.clone(), large, value.clone()));
        out.insert(path, value);
    }
    out
}

#[cfg(windows)]
fn extract_and_encode(exe: &str, large: bool) -> Option<String> {
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
        GetObjectW, ReleaseDC,
    };
    use windows_sys::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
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
        // 列表实际显示 18px，16px Shell 小图放大会模糊。高分辨率源图先缩至
        // 24px，检查器和启动项使用 32px，避免高 DPI 下缓存超大位图。
        let side = if large { 32 } else { 24 };
        let img = if w > side || h > side {
            image::imageops::resize(&img, side, side, image::imageops::FilterType::Lanczos3)
        } else {
            img
        };
        let mut png: Vec<u8> = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png);
        Some(format!("data:image/png;base64,{b64}"))
    }
}

#[cfg(not(windows))]
fn extract_and_encode(_exe: &str, _large: bool) -> Option<String> {
    None
}
