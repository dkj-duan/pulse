//! The desktop widget is a transparent, frameless WebView2. Only the backdrop
//! is composited by Windows; glyphs, tint and highlights stay in the webview.
use crate::config::{AppSettings, WidgetConfig};
use tauri::WebviewWindow;

pub fn sync(win: &WebviewWindow, settings: &AppSettings) {
    let dark = match settings.widget.theme_style.as_str() {
        "auto" => match settings.theme_mode.as_str() {
            "auto" => matches!(win.theme(), Ok(tauri::Theme::Dark)),
            mode => mode == "dark",
        },
        style => style != "frost",
    };
    apply_widget_surface(win, &settings.widget, dark);
}

#[cfg(not(windows))]
fn apply_widget_surface(_: &WebviewWindow, _: &WidgetConfig, _: bool) {}
#[cfg(not(windows))]
pub fn watch_window(_: &WebviewWindow) {}

#[cfg(windows)]
use native::apply_widget_surface;
#[cfg(windows)]
pub use native::watch_window;

#[cfg(windows)]
mod composition;

#[cfg(windows)]
mod native {
    use super::*;
    use composition::Backdrop;
    use std::{cell::RefCell, sync::OnceLock};
    use tauri::WindowEvent;
    use windows_sys::Win32::{
        Foundation::HWND,
        System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
    };

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionData {
        attribute: u32,
        policy: *mut AccentPolicy,
        size: usize,
    }
    type SetComposition = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;

    fn composition_api() -> Option<SetComposition> {
        static API: OnceLock<Option<SetComposition>> = OnceLock::new();
        // SAFETY: user32 is already loaded by the window runtime for its entire
        // lifetime. Resolve the optional export with its Win32 ABI only once.
        *API.get_or_init(|| unsafe {
            let module = GetModuleHandleA(c"user32.dll".as_ptr().cast());
            if module.is_null() {
                return None;
            }
            let proc = GetProcAddress(module, c"SetWindowCompositionAttribute".as_ptr().cast())?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                SetComposition,
            >(proc))
        })
    }

    thread_local! {
        static BACKDROP: RefCell<Option<Surface>> = const { RefCell::new(None) };
    }

    // Geometry lives beside the visual so a resize never waits for a
    // settings writer (and never drops the final animated resize event).
    struct Surface {
        backdrop: Backdrop,
        radius: f64,
        enabled: bool,
    }

    fn enable_host(hwnd: HWND, enable: bool, dark: bool) -> bool {
        // DWMWA_USE_HOSTBACKDROPBRUSH on Windows 11. On Windows 10 request
        // ACCENT_ENABLE_HOSTBACKDROP instead. Never blur the whole HWND:
        // SetWindowRgn does not clip that layer on modern DWM.
        type DwmSet = unsafe extern "system" fn(HWND, u32, *const i32, u32) -> i32;
        // SAFETY: these system modules remain loaded while the window exists.
        unsafe {
            let module = GetModuleHandleA(c"dwmapi.dll".as_ptr().cast());
            if !module.is_null()
                && let Some(proc) = GetProcAddress(module, c"DwmSetWindowAttribute".as_ptr().cast())
            {
                let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, DwmSet>(proc);
                let _ = set(hwnd, 20, &i32::from(dark), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
                if set(hwnd, 17, &i32::from(enable), 4) >= 0 {
                    return true;
                }
            }
            let Some(set) = composition_api() else {
                return false;
            };
            let mut policy = AccentPolicy {
                state: if enable { 5 } else { 0 },
                flags: 0,
                color: 0,
                animation: 0,
            };
            let mut data = CompositionData {
                attribute: 19,
                policy: &mut policy,
                size: size_of::<AccentPolicy>(),
            };
            set(hwnd, &mut data) != 0
        }
    }

    fn resize(win: &WebviewWindow, surface: &Surface) {
        let (Ok(size), Ok(dpi)) = (win.inner_size(), win.scale_factor()) else {
            return;
        };
        let limit = size.width.min(size.height) as f64 / 2.;
        let radius = (surface.radius * dpi).min(limit);
        let _ = surface
            .backdrop
            .resize(size.width as f32, size.height as f32, radius as f32);
    }

    pub(super) fn apply_widget_surface(win: &WebviewWindow, cfg: &WidgetConfig, dark: bool) {
        let widget = win.clone();
        let glass = cfg.surface == "glass";
        let radius = if cfg.mode == "pill" {
            f64::INFINITY
        } else {
            cfg.font_scale
                * match cfg.radius.as_str() {
                    "sharp" => 8.,
                    "round" => 20.,
                    _ => 14.,
                }
        };
        let _ = win.run_on_main_thread(move || {
            let Ok(hwnd) = widget.hwnd() else {
                return;
            };
            BACKDROP.with_borrow_mut(|slot| {
                if !glass {
                    if let Some(surface) = slot
                        && surface.enabled
                    {
                        let _ = surface.backdrop.show(false);
                        surface.enabled = false;
                        enable_host(hwnd.0, false, dark);
                    }
                    return;
                }
                if !enable_host(hwnd.0, true, dark) {
                    return;
                }
                if slot.is_none() {
                    match Backdrop::new(hwnd.0) {
                        Ok(backdrop) => {
                            *slot = Some(Surface {
                                backdrop,
                                radius,
                                enabled: false,
                            })
                        }
                        Err(e) => {
                            eprintln!("Widget composition: {e}");
                            enable_host(hwnd.0, false, dark);
                            return;
                        }
                    }
                }
                if let Some(surface) = slot {
                    surface.radius = radius;
                    resize(&widget, surface);
                    if !surface.enabled {
                        surface.enabled = surface.backdrop.show(true).is_ok();
                    }
                }
            });
        });
    }

    pub fn watch_window(win: &WebviewWindow) {
        let widget = win.clone();
        win.on_window_event(move |event| match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                BACKDROP.with(|slot| {
                    if let Ok(state) = slot.try_borrow()
                        && let Some(surface) = state.as_ref()
                        && surface.enabled
                    {
                        resize(&widget, surface);
                    }
                });
            }
            WindowEvent::Destroyed => BACKDROP.with_borrow_mut(|slot| *slot = None),
            _ => {}
        });
    }
}
