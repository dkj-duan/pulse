//! Minimal Windows.UI.Composition ABI projection (Windows SDK, 1903+).
//! Keep COM pointers on the UI thread. A single visual under the webview
//! clips the host backdrop itself, even where the webview is transparent.
use std::{ffi::c_void, ptr, sync::OnceLock};
use windows_core::{
    HRESULT, IInspectable_Vtbl, IUnknown, IUnknown_Vtbl, Interface, Result, RuntimeName,
    imp::{IGenericFactory, define_interface},
};
use windows_sys::Win32::Foundation::HWND;

type Raw = *mut c_void;
type Create = unsafe extern "system" fn(Raw, *mut Raw) -> HRESULT;
type Set<T> = unsafe extern "system" fn(Raw, T) -> HRESULT;

#[repr(C)]
#[derive(Clone, Copy)]
struct Vec2(f32, f32);

define_interface!(
    DesktopInterop,
    DesktopVtbl,
    0x29e691fa_4567_4dca_b319_d0f207eb6807
);
#[repr(C)]
pub struct DesktopVtbl {
    base: IUnknown_Vtbl,
    create_target: unsafe extern "system" fn(Raw, HWND, i32, *mut Raw) -> HRESULT,
}

define_interface!(
    Compositor,
    CompositorVtbl,
    0xb403ca50_7f8c_4e83_985f_cc45060036d8
);
impl RuntimeName for Compositor {
    const NAME: &'static str = "Windows.UI.Composition.Compositor";
}
#[repr(C)]
pub struct CompositorVtbl {
    base: IInspectable_Vtbl,
    unused: [usize; 16],
    sprite: Create,
}

define_interface!(
    Compositor3,
    BrushVtbl,
    0xc9dd8ef0_6eb1_4e3c_a658_675d9c64d4ab
);
#[repr(C)]
pub struct BrushVtbl {
    base: IInspectable_Vtbl,
    host_backdrop: Create,
}

define_interface!(
    Compositor5,
    GeometryVtbl,
    0x48ea31ad_7fcd_4076_a79c_90cc4b852c9b
);
#[repr(C)]
pub struct GeometryVtbl {
    base: IInspectable_Vtbl,
    unused: [usize; 14],
    rounded_rect: Create,
}

define_interface!(
    Compositor6,
    ClipVtbl,
    0x7a38b2bd_cec8_4eeb_830f_d8d07aedebc3
);
#[repr(C)]
pub struct ClipVtbl {
    base: IInspectable_Vtbl,
    unused: usize,
    clip_geometry: unsafe extern "system" fn(Raw, Raw, *mut Raw) -> HRESULT,
}

define_interface!(
    RoundedRect,
    RectVtbl,
    0x8770c822_1d50_4b8b_b013_7c9a0e46935f
);
#[repr(C)]
pub struct RectVtbl {
    base: IInspectable_Vtbl,
    radius: usize,
    set_radius: Set<Vec2>,
    offset: usize,
    set_offset: Set<Vec2>,
    size: usize,
    set_size: Set<Vec2>,
}

define_interface!(Target, TargetVtbl, 0xa1bea8ba_d726_4663_8129_6b5e7927ffa6);
#[repr(C)]
pub struct TargetVtbl {
    base: IInspectable_Vtbl,
    root: usize,
    set_root: Set<Raw>,
}

define_interface!(Sprite, SpriteVtbl, 0x08e05581_1ad1_4f97_9757_402d76e4233b);
#[repr(C)]
pub struct SpriteVtbl {
    base: IInspectable_Vtbl,
    brush: usize,
    set_brush: Set<Raw>,
}

define_interface!(Visual, VisualVtbl, 0x117e202d_a859_4c89_873b_c2aa566788e3);
#[repr(C)]
pub struct VisualVtbl {
    base: IInspectable_Vtbl,
    unused: [usize; 5],
    set_border_mode: Set<i32>,
    unused2: [usize; 3],
    set_clip: Set<Raw>,
    unused3: [usize; 20],
    set_size: Set<Vec2>,
}

define_interface!(
    Clip,
    IInspectable_Vtbl,
    0x1ccd2a52_cfc7_4ace_9983_146bb8eb6a3c
);
define_interface!(
    Geometry,
    IInspectable_Vtbl,
    0xe985217c_6a17_4207_abd8_5fd3dd612a9d
);
define_interface!(
    Brush,
    IInspectable_Vtbl,
    0xab0d7608_30c0_40e9_b568_b60a6bd1fb46
);

#[repr(C)]
struct QueueOptions {
    size: u32,
    thread: u32,
    apartment: u32,
}

// Load this export lazily too. Older Win10 installations without dispatcher
// queues can still start Pulse and use the translucent fallback.
fn queue_controller() -> Option<IUnknown> {
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExA,
    };
    type CreateQueue = unsafe extern "system" fn(QueueOptions, *mut Raw) -> HRESULT;
    static API: OnceLock<Option<CreateQueue>> = OnceLock::new();
    // SAFETY: only load from System32, pinning this one reference for the
    // lifetime of the cached function pointer.
    let func = *API.get_or_init(|| unsafe {
        let module = LoadLibraryExA(
            c"CoreMessaging.dll".as_ptr().cast(),
            ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let proc = GetProcAddress(module, c"CreateDispatcherQueueController".as_ptr().cast())?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            CreateQueue,
        >(proc))
    });
    let func = func?;
    let options = QueueOptions {
        size: size_of::<QueueOptions>() as u32,
        thread: 2,    // DQTYPE_THREAD_CURRENT
        apartment: 0, // DQTAT_COM_NONE (Tauri owns the STA)
    };
    // SAFETY: the dispatcher returns one owned COM reference on success.
    create(|out| unsafe { func(options, out) }).ok()
}

fn create<T: Interface>(call: impl FnOnce(*mut Raw) -> HRESULT) -> Result<T> {
    let mut out = ptr::null_mut();
    call(&mut out).ok()?;
    if out.is_null() {
        return Err(windows_core::Error::from_hresult(HRESULT(
            0x80004003u32 as i32,
        )));
    }
    // SAFETY: each successful factory returns an owned COM reference.
    unsafe { IUnknown::from_raw(out) }.cast()
}

pub struct Backdrop {
    target: Target,
    visual: Visual,
    rect: RoundedRect,
    _compositor: Compositor,
    _queue: Option<IUnknown>,
}

impl Backdrop {
    pub fn new(hwnd: HWND) -> Result<Self> {
        // SAFETY: Tauri's STA owns the HWND and pumps the dispatcher. An
        // existing queue (WebView2) is also usable if creation is rejected.
        unsafe {
            let queue = queue_controller();
            let c: Compositor =
                windows_core::factory::<Compositor, IGenericFactory>()?.ActivateInstance()?;
            let desktop = c.cast::<DesktopInterop>()?;
            let target: Target =
                create(|out| (desktop.vtable().create_target)(desktop.as_raw(), hwnd, 0, out))?;
            let sprite: Sprite = create(|out| (c.vtable().sprite)(c.as_raw(), out))?;
            let c3 = c.cast::<Compositor3>()?;
            let brush: Brush = create(|out| (c3.vtable().host_backdrop)(c3.as_raw(), out))?;
            (sprite.vtable().set_brush)(sprite.as_raw(), brush.as_raw()).ok()?;
            let c5 = c.cast::<Compositor5>()?;
            let rect: RoundedRect = create(|out| (c5.vtable().rounded_rect)(c5.as_raw(), out))?;
            let geometry = rect.cast::<Geometry>()?;
            let c6 = c.cast::<Compositor6>()?;
            let clip: Clip =
                create(|out| (c6.vtable().clip_geometry)(c6.as_raw(), geometry.as_raw(), out))?;
            let visual = sprite.cast::<Visual>()?;
            (visual.vtable().set_border_mode)(visual.as_raw(), 1).ok()?; // Soft
            (visual.vtable().set_clip)(visual.as_raw(), clip.as_raw()).ok()?;
            Ok(Self {
                target,
                visual,
                rect,
                _compositor: c,
                _queue: queue,
            })
        }
    }

    pub fn show(&self, enabled: bool) -> Result<()> {
        let root = if enabled {
            self.visual.as_raw()
        } else {
            ptr::null_mut()
        };
        // SAFETY: the visual belongs to this target's compositor.
        unsafe { (self.target.vtable().set_root)(self.target.as_raw(), root).ok() }
    }

    pub fn resize(&self, width: f32, height: f32, radius: f32) -> Result<()> {
        let size = Vec2(width, height);
        // SAFETY: all objects were queried for these exact interfaces above.
        unsafe {
            (self.visual.vtable().set_size)(self.visual.as_raw(), size).ok()?;
            (self.rect.vtable().set_size)(self.rect.as_raw(), size).ok()?;
            (self.rect.vtable().set_radius)(self.rect.as_raw(), Vec2(radius, radius)).ok()
        }
    }
}
