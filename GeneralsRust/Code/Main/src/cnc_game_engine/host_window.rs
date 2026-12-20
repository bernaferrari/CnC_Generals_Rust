//! A winit window or the metrics and presentation target of a GPUI window.
//! Only a dedicated Metal subview may expose handles to WGPU. Portable
//! hosts leave the native swapchain exclusively in GPUI's hands.

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use std::sync::Arc;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId};

#[cfg(gpui_menu_native)]
use std::sync::Mutex;
#[cfg(gpui_menu_native)]
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

/// Platform window backing a `CnCGameEngine` instance.
pub enum HostWindow {
    Winit(Arc<Window>),
    #[cfg(gpui_menu_native)]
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
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => None,
        }
    }

    #[cfg(gpui_menu_native)]
    pub fn as_gpui(&self) -> Option<&Arc<GpuiNativeHostWindow>> {
        match self {
            Self::Gpui(g) => Some(g),
            Self::Winit(_) => None,
        }
    }

    /// A portable GPUI game is interactive even though its GPU target is offscreen.
    pub(super) fn uses_offscreen_target(&self) -> bool {
        match self {
            Self::Winit(_) => false,
            #[cfg(gpui_menu_native)]
            Self::Gpui(host) => host.offscreen(),
        }
    }

    pub fn inner_size(&self) -> PhysicalSize<u32> {
        match self {
            Self::Winit(w) => w.inner_size(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.inner_size(),
        }
    }

    pub fn outer_size(&self) -> PhysicalSize<u32> {
        match self {
            Self::Winit(w) => w.outer_size(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.inner_size(),
        }
    }

    pub fn inner_position(&self) -> Result<PhysicalPosition<i32>, winit::error::NotSupportedError> {
        match self {
            Self::Winit(w) => w.inner_position(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => Ok(PhysicalPosition::new(0, 0)),
        }
    }

    pub fn outer_position(&self) -> Result<PhysicalPosition<i32>, winit::error::NotSupportedError> {
        match self {
            Self::Winit(w) => w.outer_position(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => Ok(PhysicalPosition::new(0, 0)),
        }
    }

    pub fn scale_factor(&self) -> f64 {
        match self {
            Self::Winit(w) => w.scale_factor(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.scale_factor(),
        }
    }

    pub fn id(&self) -> WindowId {
        match self {
            Self::Winit(w) => w.id(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => WindowId::dummy(),
        }
    }

    pub fn set_title(&self, title: &str) {
        match self {
            Self::Winit(w) => w.set_title(title),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.set_pending_title(title),
        }
    }

    pub fn set_cursor(&self, cursor: CursorIcon) {
        match self {
            Self::Winit(w) => w.set_cursor(cursor),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.set_pending_cursor(cursor),
        }
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        match self {
            Self::Winit(w) => w.set_cursor_visible(visible),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.set_cursor_visible(visible),
        }
    }

    pub fn set_fullscreen(&self, fullscreen: Option<Fullscreen>) {
        match self {
            Self::Winit(w) => w.set_fullscreen(fullscreen),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.request_fullscreen(fullscreen.is_some()),
        }
    }

    pub fn fullscreen(&self) -> Option<Fullscreen> {
        match self {
            Self::Winit(w) => w.fullscreen(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.is_fullscreen().then_some(Fullscreen::Borderless(None)),
        }
    }

    pub fn request_inner_size<P: Into<winit::dpi::Size>>(
        &self,
        size: P,
    ) -> Option<PhysicalSize<u32>> {
        match self {
            Self::Winit(w) => w.request_inner_size(size),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => {
                let scale = g.scale_factor().max(0.0001);
                Some(size.into().to_physical(scale))
            }
        }
    }

    pub fn request_redraw(&self) {
        match self {
            Self::Winit(w) => w.request_redraw(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => {}
        }
    }

    pub fn focus_window(&self) {
        match self {
            Self::Winit(w) => w.focus_window(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => {}
        }
    }

    pub fn set_visible(&self, visible: bool) {
        match self {
            Self::Winit(w) => w.set_visible(visible),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.visible.store(visible, Ordering::Relaxed),
        }
    }

    pub fn is_visible(&self) -> Option<bool> {
        match self {
            Self::Winit(w) => w.is_visible(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => Some(g.visible.load(Ordering::Relaxed)),
        }
    }

    pub fn is_minimized(&self) -> Option<bool> {
        match self {
            Self::Winit(w) => w.is_minimized(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => Some(false),
        }
    }

    pub fn set_outer_position(&self, pos: PhysicalPosition<i32>) {
        match self {
            Self::Winit(w) => w.set_outer_position(pos),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_) => {}
        }
    }
}

impl HasWindowHandle for HostWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        match self {
            Self::Winit(w) => w.window_handle(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => g.window_handle(),
        }
    }
}

impl HasDisplayHandle for HostWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        match self {
            Self::Winit(w) => w.display_handle(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(_g) => {
                #[cfg(target_os = "macos")]
                if !_g.offscreen() {
                    return Ok(DisplayHandle::appkit());
                }
                Err(HandleError::Unavailable)
            }
        }
    }
}

/// The window's shared metrics live as long as the engine and the host.
#[cfg(gpui_menu_native)]
pub struct GpuiNativeHostWindow {
    #[cfg(target_os = "macos")]
    wgpu_ns_view: Option<std::num::NonZeroUsize>,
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

#[cfg(gpui_menu_native)]
#[allow(unsafe_code)]
impl GpuiNativeHostWindow {
    pub(super) fn portable(width: u32, height: u32, scale: f64) -> Arc<Self> {
        Arc::new(Self::new(width, height, scale))
    }

    pub(super) fn offscreen(&self) -> bool {
        #[cfg(target_os = "macos")]
        if self.wgpu_ns_view.is_some() {
            return false;
        }
        true
    }

    #[cfg(target_os = "macos")]
    fn is_main_thread() -> bool {
        // SAFETY: `pthread_main_np` is a thread-safe Darwin libc query taking no arguments.
        unsafe { libc::pthread_main_np() == 1 }
    }

    #[cfg(target_os = "macos")]
    /// Attach a dedicated layer-backed `NSView` for `wgpu` directly below
    /// GPUI's `native_view` inside the same macOS `NSWindow`.
    ///
    /// # Safety
    /// - `gpui_ns_view` must be a non-null pointer to a valid, live Objective-C
    ///   `NSView` that remains alive for the duration of this attach call.
    /// - Must be called on the macOS AppKit main thread (returns `Err`
    ///   otherwise rather than issuing cross-thread AppKit calls).
    // SAFETY: Callers uphold `gpui_ns_view` validity and main-thread invariants above;
    // the guards below also reject null pointers and off-main-thread calls before AppKit use.
    pub unsafe fn attach_below_gpui_view(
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
        // SAFETY: Field layout matches macOS 64-bit CoreGraphics CGRect/NSRect ABI (CGFloat = f64).
        unsafe impl objc::Encode for CGRect {
            fn encode() -> objc::Encoding {
                // SAFETY: "{CGRect={CGPoint=dd}{CGSize=dd}}" is a valid Objective-C
                // type encoding matching CGRect on 64-bit macOS.
                unsafe { objc::Encoding::from_str("{CGRect={CGPoint=dd}{CGSize=dd}}") }
            }
        }

        if gpui_ns_view.is_null() {
            return Err("GPUI AppKit NSView pointer is null".to_owned());
        }
        if !Self::is_main_thread() {
            return Err("GPUI AppKit NSView attach must run on the macOS main thread".to_owned());
        }

        // SAFETY: Verified above that we are on the macOS AppKit main thread
        // and `gpui_ns_view` is non-null; the caller guarantees it points to a
        // live `NSView` for the duration of this call.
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

        let mut host = Self::new(phys_width, phys_height, scale_factor);
        host.wgpu_ns_view = std::num::NonZeroUsize::new(wgpu_view as usize);
        Ok(Arc::new(host))
    }

    fn new(phys_width: u32, phys_height: u32, scale_factor: f64) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            wgpu_ns_view: None,
            phys_width: AtomicU32::new(phys_width.max(1)),
            phys_height: AtomicU32::new(phys_height.max(1)),
            scale_factor_bits: AtomicU64::new(scale_factor.max(0.5).to_bits()),
            visible: AtomicBool::new(true),
            fullscreen: AtomicBool::new(false),
            pending_fullscreen_toggle: AtomicBool::new(false),
            cursor_visible: AtomicBool::new(true),
            pending_title: Mutex::new(None),
            pending_cursor: Mutex::new(None),
        }
    }

    pub fn update_metrics(
        &self,
        phys_width: u32,
        phys_height: u32,
        scale_factor: f64,
        is_fullscreen: bool,
    ) {
        self.phys_width.store(phys_width.max(1), Ordering::Relaxed);
        self.phys_height
            .store(phys_height.max(1), Ordering::Relaxed);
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
            self.pending_fullscreen_toggle
                .store(true, Ordering::Relaxed);
        }
    }

    pub fn take_pending_fullscreen_toggle(&self) -> bool {
        self.pending_fullscreen_toggle
            .swap(false, Ordering::Relaxed)
    }

    pub fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        #[cfg(not(target_os = "macos"))]
        return Err(HandleError::Unavailable);
        #[cfg(target_os = "macos")]
        let Some(ptr) = self
            .wgpu_ns_view
            .and_then(|address| std::ptr::NonNull::new(address.get() as *mut std::ffi::c_void))
        else {
            return Err(HandleError::Unavailable);
        };
        // SAFETY: `wgpu_ns_view` is a retained live AppKit NSView pointer valid
        // for the entire lifetime of `self`.
        #[cfg(target_os = "macos")]
        unsafe {
            Ok(WindowHandle::borrow_raw(
                raw_window_handle::RawWindowHandle::AppKit(
                    raw_window_handle::AppKitWindowHandle::new(ptr),
                ),
            ))
        }
    }
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[allow(unsafe_code)]
// SAFETY: `_dispatch_main_q` and `dispatch_async_f` match the macOS libdispatch
// ABI (linked via `libSystem`). Only used in `GpuiNativeHostWindow::drop` to
// transfer an owning `NSView*` to `release_wgpu_view_on_main` on the main queue.
unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(
        queue: *const DispatchQueue,
        context: *mut std::ffi::c_void,
        work: extern "C" fn(*mut std::ffi::c_void),
    );
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[allow(unsafe_code)]
extern "C" fn release_wgpu_view_on_main(context: *mut std::ffi::c_void) {
    use objc::runtime::Object;
    use objc::{msg_send, sel, sel_impl};
    if context.is_null() {
        return;
    }
    let view = context.cast::<Object>();
    // SAFETY: Invoked on the macOS AppKit main thread with the owning
    // `NSView*` retained by `alloc`/`initWithFrame` in `attach_below_gpui_view`
    // and transferred exactly once by `GpuiNativeHostWindow::drop`.
    unsafe {
        let _: () = msg_send![view, removeFromSuperview];
        let _: () = msg_send![view, release];
    }
}

#[cfg(all(gpui_menu_native, target_os = "macos"))]
#[allow(unsafe_code)]
impl Drop for GpuiNativeHostWindow {
    fn drop(&mut self) {
        if let Some(address) = self.wgpu_ns_view.take() {
            let ptr = address.get() as *mut std::ffi::c_void;
            if Self::is_main_thread() {
                release_wgpu_view_on_main(ptr);
            } else {
                log::warn!(
                    "GpuiNativeHostWindow dropped off main thread; dispatching NSView release to main queue"
                );
                // SAFETY: `_dispatch_main_q` is the global main dispatch queue
                // in `libSystem`; ownership of the retained `NSView*` transfers
                // once to `release_wgpu_view_on_main` on the main thread,
                // avoiding cross-thread AppKit UB.
                unsafe {
                    dispatch_async_f(&raw const _dispatch_main_q, ptr, release_wgpu_view_on_main);
                }
            }
        }
    }
}

#[cfg(all(test, gpui_menu_native))]
#[test]
fn portable_compositor_sends_native_metrics_without_leaking_the_gpui_swapchain() {
    let metrics = GpuiNativeHostWindow::portable(1920, 1200, 2.);
    let host = HostWindow::Gpui(Arc::clone(&metrics));
    assert!(host.uses_offscreen_target());
    assert!(matches!(
        host.window_handle(),
        Err(HandleError::Unavailable)
    ));
    assert!(matches!(
        host.display_handle(),
        Err(HandleError::Unavailable)
    ));
    assert_eq!(
        super::types::logical_window_extent_for_mode(&host, false),
        (960, 600)
    );
    assert_eq!(host.inner_size(), PhysicalSize::new(1920, 1200));
    host.set_fullscreen(Some(Fullscreen::Borderless(None)));
    assert!(metrics.take_pending_fullscreen_toggle());
    assert!(!metrics.take_pending_fullscreen_toggle());
    metrics.update_metrics(3840, 2160, 1.5, true);
    assert_eq!(
        super::types::logical_window_extent_for_mode(&host, false),
        (2560, 1440)
    );
    assert!(host.fullscreen().is_some());
}
