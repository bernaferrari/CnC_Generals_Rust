//! Window host abstraction allowing `CnCGameEngine` to run inside either a
//! standard `winit::window::Window` or a single-process macOS GPUI window
//! whose AppKit `contentView` hosts a live zero-copy `wgpu` Metal subview
//! directly behind GPUI's transparent `CAMetalLayer`.

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use std::sync::Arc;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId};

#[cfg(all(gpui_menu_native, target_os = "macos"))]
use std::sync::Mutex;
#[cfg(all(gpui_menu_native, target_os = "macos"))]
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Platform window backing a `CnCGameEngine` instance.
pub enum HostWindow {
    Winit(Arc<Window>),
    #[cfg(all(gpui_menu_native, target_os = "macos"))]
    Gpui(Arc<GpuiNativeHostWindow>),
}

/// Ergonomic conversion so existing callers passing `Arc<winit::window::Window>`
/// keep compiling unchanged while GPUI callers pass `Arc<HostWindow>`.
pub trait IntoHostWindow {
    fn into_host_window(self) -> Arc<HostWindow>;
}

impl IntoHostWindow for Arc<Window> {
    fn into_host_window(self) -> Arc<HostWindow> {
        Arc::new(HostWindow::Winit(self))
    }
}

impl IntoHostWindow for Arc<HostWindow> {
    fn into_host_window(self) -> Arc<HostWindow> {
        self
    }
}

impl HostWindow {
    pub fn from_winit(window: Arc<Window>) -> Arc<Self> {
        Arc::new(Self::Winit(window))
    }

    pub fn as_winit(&self) -> Option<&Arc<Window>> {
        match self {
            Self::Winit(w) => Some(w),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => None,
        }
    }

    #[cfg(all(gpui_menu_native, target_os = "macos"))]
    pub fn as_gpui(&self) -> Option<&Arc<GpuiNativeHostWindow>> {
        match self {
            Self::Gpui(g) => Some(g),
            Self::Winit(_) => None,
        }
    }

    pub fn inner_size(&self) -> PhysicalSize<u32> {
        match self {
            Self::Winit(w) => w.inner_size(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.inner_size(),
        }
    }

    pub fn outer_size(&self) -> PhysicalSize<u32> {
        match self {
            Self::Winit(w) => w.outer_size(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.inner_size(),
        }
    }

    pub fn inner_position(&self) -> Result<PhysicalPosition<i32>, winit::error::NotSupportedError> {
        match self {
            Self::Winit(w) => w.inner_position(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => Ok(PhysicalPosition::new(0, 0)),
        }
    }

    pub fn outer_position(&self) -> Result<PhysicalPosition<i32>, winit::error::NotSupportedError> {
        match self {
            Self::Winit(w) => w.outer_position(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => Ok(PhysicalPosition::new(0, 0)),
        }
    }

    pub fn scale_factor(&self) -> f64 {
        match self {
            Self::Winit(w) => w.scale_factor(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.scale_factor(),
        }
    }

    pub fn id(&self) -> WindowId {
        match self {
            Self::Winit(w) => w.id(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => WindowId::dummy(),
        }
    }

    pub fn set_title(&self, title: &str) {
        match self {
            Self::Winit(w) => w.set_title(title),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.set_pending_title(title),
        }
    }

    pub fn set_cursor(&self, cursor: CursorIcon) {
        match self {
            Self::Winit(w) => w.set_cursor(cursor),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.set_pending_cursor(cursor),
        }
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        match self {
            Self::Winit(w) => w.set_cursor_visible(visible),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.set_cursor_visible(visible),
        }
    }

    pub fn set_fullscreen(&self, fullscreen: Option<Fullscreen>) {
        match self {
            Self::Winit(w) => w.set_fullscreen(fullscreen),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.request_fullscreen(fullscreen.is_some()),
        }
    }

    pub fn fullscreen(&self) -> Option<Fullscreen> {
        match self {
            Self::Winit(w) => w.fullscreen(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g
                .is_fullscreen()
                .then_some(Fullscreen::Borderless(None)),
        }
    }

    pub fn request_inner_size<P: Into<winit::dpi::Size>>(&self, size: P) -> Option<PhysicalSize<u32>> {
        match self {
            Self::Winit(w) => w.request_inner_size(size),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => {
                let scale = g.scale_factor().max(0.0001);
                Some(size.into().to_physical(scale))
            }
        }
    }

    pub fn request_redraw(&self) {
        match self {
            Self::Winit(w) => w.request_redraw(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => {}
        }
    }

    pub fn focus_window(&self) {
        match self {
            Self::Winit(w) => w.focus_window(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => {}
        }
    }

    pub fn set_visible(&self, visible: bool) {
        match self {
            Self::Winit(w) => w.set_visible(visible),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.visible.store(visible, Ordering::Relaxed),
        }
    }

    pub fn is_visible(&self) -> Option<bool> {
        match self {
            Self::Winit(w) => w.is_visible(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => Some(g.visible.load(Ordering::Relaxed)),
        }
    }

    pub fn is_minimized(&self) -> Option<bool> {
        match self {
            Self::Winit(w) => w.is_minimized(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => Some(false),
        }
    }

    pub fn set_outer_position(&self, pos: PhysicalPosition<i32>) {
        match self {
            Self::Winit(w) => w.set_outer_position(pos),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => {}
        }
    }
}

impl HasWindowHandle for HostWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        match self {
            Self::Winit(w) => w.window_handle(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(g) => g.window_handle(),
        }
    }
}

impl HasDisplayHandle for HostWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        match self {
            Self::Winit(w) => w.display_handle(),
            #[cfg(all(gpui_menu_native, target_os = "macos"))]
            Self::Gpui(_) => Ok(DisplayHandle::appkit()),
        }
    }
}

/// Live AppKit subview owned by a single-process macOS GPUI window.
///
/// The subview sits immediately below GPUI's transparent `GPUIView` inside the
/// same `NSWindow.contentView` so `wgpu`'s native Metal `CAMetalLayer` renders
/// the 3D battlefield at full speed with zero CPU copies while GPUI composites
/// crisp menus and dialogs directly over the live 3D scene.
#[cfg(all(gpui_menu_native, target_os = "macos"))]
pub struct GpuiNativeHostWindow {
    wgpu_ns_view: usize,
    phys_width: AtomicU32,
    phys_height: AtomicU32,
    scale_factor_bits: AtomicU64,
    visible: AtomicBool,
    fullscreen: AtomicBool,
    pending_fullscreen_toggle: AtomicBool,
    cursor_visible: AtomicBool,
    pending_title: Mutex<Option<String>>,
    pending_cursor: Mutex<Option<CursorIcon>>,
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[allow(unsafe_code)]
impl GpuiNativeHostWindow {
    /// Attach a dedicated layer-backed `NSView` for `wgpu` directly below
    /// GPUI's `native_view` inside the same macOS `NSWindow`.
    pub fn attach_below_gpui_view(
        gpui_ns_view: *mut std::ffi::c_void,
        phys_width: u32,
        phys_height: u32,
        scale_factor: f64,
    ) -> Result<Arc<Self>, String> {
        use objc::runtime::{Object, YES};
        use objc::{class, msg_send, sel, sel_impl};

        #[repr(C)]
        #[derive(Clone, Copy)]
        struct CGPoint {
            x: f64,
            y: f64,
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct CGSize {
            width: f64,
            height: f64,
        }
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct CGRect {
            origin: CGPoint,
            size: CGSize,
        }
        // SAFETY: Field layout matches macOS 64-bit CoreGraphics CGRect/NSRect ABI.
        unsafe impl objc::Encode for CGPoint {
            fn encode() -> objc::Encoding {
                unsafe { objc::Encoding::from_str("{CGPoint=dd}") }
            }
        }
        unsafe impl objc::Encode for CGSize {
            fn encode() -> objc::Encoding {
                unsafe { objc::Encoding::from_str("{CGSize=dd}") }
            }
        }
        unsafe impl objc::Encode for CGRect {
            fn encode() -> objc::Encoding {
                unsafe { objc::Encoding::from_str("{CGRect={CGPoint=dd}{CGSize=dd}}") }
            }
        }

        if gpui_ns_view.is_null() {
            return Err("GPUI AppKit NSView pointer is null".to_owned());
        }

        // SAFETY: Called on the macOS AppKit main thread inside `gpui::open_window`
        // with a live `GPUIView` already mounted inside `content_view`.
        let wgpu_view: *mut Object = unsafe {
            let gpui_view: *mut Object = gpui_ns_view.cast();
            let content_view: *mut Object = msg_send![gpui_view, superview];
            if content_view.is_null() {
                return Err("GPUI NSView has no superview contentView".to_owned());
            }
            let bounds: CGRect = msg_send![content_view, bounds];
            let alloc: *mut Object = msg_send![class!(NSView), alloc];
            let view: *mut Object = msg_send![alloc, initWithFrame: bounds];
            if view.is_null() {
                return Err("Failed to allocate wgpu NSView subview".to_owned());
            }
            // NSViewWidthSizable (2) | NSViewHeightSizable (16) = 18.
            let _: () = msg_send![view, setAutoresizingMask: 18u64];
            let _: () = msg_send![view, setWantsLayer: YES];
            // NSViewLayerContentsRedrawDuringViewResize = 2.
            let _: () = msg_send![view, setLayerContentsRedrawPolicy: 2isize];
            // NSWindowBelow = -1: place directly beneath GPUI's transparent view
            // so GPUI receives all hit-testing/events and composites on top.
            let _: () = msg_send![
                content_view,
                addSubview: view
                positioned: -1isize
                relativeTo: gpui_view
            ];
            view
        };

        Ok(Arc::new(Self {
            wgpu_ns_view: wgpu_view as usize,
            phys_width: AtomicU32::new(phys_width.max(1)),
            phys_height: AtomicU32::new(phys_height.max(1)),
            scale_factor_bits: AtomicU64::new(scale_factor.max(0.5).to_bits()),
            visible: AtomicBool::new(true),
            fullscreen: AtomicBool::new(false),
            pending_fullscreen_toggle: AtomicBool::new(false),
            cursor_visible: AtomicBool::new(true),
            pending_title: Mutex::new(None),
            pending_cursor: Mutex::new(None),
        }))
    }

    pub fn update_metrics(&self, phys_width: u32, phys_height: u32, scale_factor: f64, is_fullscreen: bool) {
        self.phys_width.store(phys_width.max(1), Ordering::Relaxed);
        self.phys_height.store(phys_height.max(1), Ordering::Relaxed);
        self.scale_factor_bits
            .store(scale_factor.max(0.5).to_bits(), Ordering::Relaxed);
        self.fullscreen.store(is_fullscreen, Ordering::Relaxed);
    }

    pub fn inner_size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(
            self.phys_width.load(Ordering::Relaxed),
            self.phys_height.load(Ordering::Relaxed),
        )
    }

    pub fn scale_factor(&self) -> f64 {
        f64::from_bits(self.scale_factor_bits.load(Ordering::Relaxed))
    }

    pub fn set_pending_title(&self, title: &str) {
        if let Ok(mut slot) = self.pending_title.lock() {
            *slot = Some(title.to_owned());
        }
    }

    pub fn take_pending_title(&self) -> Option<String> {
        self.pending_title.lock().ok().and_then(|mut s| s.take())
    }

    pub fn set_pending_cursor(&self, cursor: CursorIcon) {
        if let Ok(mut slot) = self.pending_cursor.lock() {
            *slot = Some(cursor);
        }
    }

    pub fn current_cursor(&self) -> Option<CursorIcon> {
        self.pending_cursor.lock().ok().and_then(|s| *s)
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        self.cursor_visible.store(visible, Ordering::Relaxed);
    }

    pub fn is_cursor_visible(&self) -> bool {
        self.cursor_visible.load(Ordering::Relaxed)
    }

    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen.load(Ordering::Relaxed)
    }

    pub fn request_fullscreen(&self, want: bool) {
        if want != self.fullscreen.load(Ordering::Relaxed) {
            self.pending_fullscreen_toggle.store(true, Ordering::Relaxed);
        }
    }

    pub fn take_pending_fullscreen_toggle(&self) -> bool {
        self.pending_fullscreen_toggle.swap(false, Ordering::Relaxed)
    }

    pub fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let Some(ptr) = std::ptr::NonNull::new(self.wgpu_ns_view as *mut std::ffi::c_void) else {
            return Err(HandleError::Unavailable);
        };
        // SAFETY: `wgpu_ns_view` is a retained live AppKit NSView pointer valid
        // for the entire lifetime of `self`.
        unsafe {
            Ok(WindowHandle::borrow_raw(RawWindowHandle::AppKit(
                raw_window_handle::AppKitWindowHandle::new(ptr),
            )))
        }
    }
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[allow(unsafe_code)]
impl Drop for GpuiNativeHostWindow {
    fn drop(&mut self) {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        let ptr = self.wgpu_ns_view as *mut Object;
        if !ptr.is_null() {
            // SAFETY: Matches the owning `alloc`/`initWithFrame` retain count.
            unsafe {
                let _: () = msg_send![ptr, removeFromSuperview];
                let _: () = msg_send![ptr, release];
            }
        }
    }
}
