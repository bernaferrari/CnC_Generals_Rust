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
use parking_lot::Mutex;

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
            Self::Gpui(g) => g.state.lock().visible = visible,
        }
    }

    pub fn is_visible(&self) -> Option<bool> {
        match self {
            Self::Winit(w) => w.is_visible(),
            #[cfg(gpui_menu_native)]
            Self::Gpui(g) => Some(g.state.lock().visible),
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

/// Borrow the AppKit view only while its window handle is live on the UI thread.
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "the borrowed NSView cannot outlive the AppKit window handle")]
pub(super) fn appkit_view(
    handle: WindowHandle<'_>,
    _main: objc2::MainThreadMarker,
) -> Option<&objc2_app_kit::NSView> {
    let raw_window_handle::RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: The borrowed AppKit handle guarantees a live, non-null NSView.
    // The returned reference is tied to its lifetime and NSView cannot cross threads.
    Some(unsafe { handle.ns_view.cast::<objc2_app_kit::NSView>().as_ref() })
}

/// One observation from GPUI. Never pair a resized width with the previous
/// height or the scale of a different display.
#[cfg(gpui_menu_native)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WindowMetrics {
    pub size: PhysicalSize<u32>,
    pub scale: f64,
    pub fullscreen: bool,
}

#[cfg(gpui_menu_native)]
impl WindowMetrics {
    pub(super) fn new(width: u32, height: u32, scale: f64, fullscreen: bool) -> Self {
        Self {
            size: PhysicalSize::new(width.max(1), height.max(1)),
            scale: scale.max(0.5),
            fullscreen,
        }
    }
}

#[cfg(gpui_menu_native)]
struct WindowState {
    metrics: WindowMetrics,
    visible: bool,
    cursor_visible: bool,
    cursor: Option<CursorIcon>,
    pending_title: Option<String>,
    pending_fullscreen_toggle: bool,
}

/// The window's shared metrics live as long as the engine and the host.
#[cfg(gpui_menu_native)]
pub struct GpuiNativeHostWindow {
    #[cfg(target_os = "macos")]
    wgpu_ns_view: Option<game_client::platform::appkit::AppKitHandle<objc2_app_kit::NSView>>,
    state: Mutex<WindowState>,
}

#[cfg(gpui_menu_native)]
#[allow(unsafe_code)]
impl GpuiNativeHostWindow {
    pub(super) fn portable(width: u32, height: u32, scale: f64) -> Arc<Self> {
        Arc::new(Self::new(width, height, scale))
    }

    pub(super) fn offscreen(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.wgpu_ns_view.is_none();
        #[cfg(not(target_os = "macos"))]
        true
    }

/// Attach a layer-backed Metal view below GPUI, leaving hit-testing to GPUI.
    /// Pass the borrowed handle from `window.window_handle()` on the AppKit
    /// thread. This replaces the raw NSView pointer used by older hosts.
    #[cfg(target_os = "macos")]
    pub fn attach_below_gpui_view(
        handle: WindowHandle<'_>,
        phys_width: u32,
        phys_height: u32,
        scale_factor: f64,
    ) -> Result<Arc<Self>, String> {
        use objc2::{MainThreadMarker, MainThreadOnly};
        use objc2_app_kit::{
            NSAutoresizingMaskOptions as Resize, NSView, NSViewLayerContentsRedrawPolicy,
            NSWindowOrderingMode,
        };

        let main = MainThreadMarker::new()
            .ok_or("GPUI AppKit NSView attach must run on the macOS main thread")?;
        let gpui =
            appkit_view(handle, main).ok_or("GPUI Metal compositor requires an AppKit view")?;
        // SAFETY: The host keeps its view hierarchy alive during window setup.
        // No events are pumped between borrowing GPUI's view and retaining its parent.
        let parent = unsafe { gpui.superview() };
        let parent = parent.ok_or("GPUI NSView has no superview contentView")?;
        let view = NSView::initWithFrame(NSView::alloc(main), parent.bounds());
        view.setAutoresizingMask(Resize::ViewWidthSizable | Resize::ViewHeightSizable);
        view.setWantsLayer(true);
        view.setLayerContentsRedrawPolicy(NSViewLayerContentsRedrawPolicy::DuringViewResize);
        parent.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(gpui));

        let mut host = Self::new(phys_width, phys_height, scale_factor);
        host.wgpu_ns_view = Some(game_client::platform::appkit::AppKitHandle::new(
            view,
            NSView::removeFromSuperview,
        ));
        Ok(Arc::new(host))
    }

    fn new(phys_width: u32, phys_height: u32, scale_factor: f64) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            wgpu_ns_view: None,
            state: Mutex::new(WindowState {
                metrics: WindowMetrics::new(phys_width, phys_height, scale_factor, false),
                visible: true,
                cursor_visible: true,
                cursor: None,
                pending_title: None,
                pending_fullscreen_toggle: false,
            }),
        }
    }

    pub(super) fn metrics(&self) -> WindowMetrics {
        self.state.lock().metrics
    }

    pub fn update_metrics(&self, width: u32, height: u32, scale: f64, fullscreen: bool) {
        self.publish_metrics(WindowMetrics::new(width, height, scale, fullscreen));
    }

    pub(super) fn publish_metrics(&self, metrics: WindowMetrics) {
        self.state.lock().metrics = metrics;
    }

    pub fn inner_size(&self) -> PhysicalSize<u32> {
        self.metrics().size
    }

    pub fn scale_factor(&self) -> f64 {
        self.metrics().scale
    }

    pub fn set_pending_title(&self, title: &str) {
        self.state.lock().pending_title = Some(title.to_owned());
    }

    pub fn take_pending_title(&self) -> Option<String> {
        self.state.lock().pending_title.take()
    }

    pub fn set_pending_cursor(&self, cursor: CursorIcon) {
        self.state.lock().cursor = Some(cursor);
    }

    pub fn current_cursor(&self) -> Option<CursorIcon> {
        self.state.lock().cursor
    }

    pub fn set_cursor_visible(&self, visible: bool) {
        self.state.lock().cursor_visible = visible;
    }

    pub fn is_cursor_visible(&self) -> bool {
        self.state.lock().cursor_visible
    }

    pub fn is_fullscreen(&self) -> bool {
        self.metrics().fullscreen
    }

    pub fn request_fullscreen(&self, want: bool) {
        let mut state = self.state.lock();
        if want != state.metrics.fullscreen {
            state.pending_fullscreen_toggle = true;
        }
    }

    pub fn take_pending_fullscreen_toggle(&self) -> bool {
        std::mem::take(&mut self.state.lock().pending_fullscreen_toggle)
    }

    pub fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        #[cfg(not(target_os = "macos"))]
        return Err(HandleError::Unavailable);
        #[cfg(target_os = "macos")]
        {
            use raw_window_handle::{AppKitWindowHandle, RawWindowHandle};
            let view = self
                .wgpu_ns_view
                .as_ref()
                .and_then(|view| view.get())
                .ok_or(HandleError::Unavailable)?;
            let ptr = std::ptr::NonNull::from(view).cast();
            let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(ptr));
            // SAFETY: The host retains the view until after the handle borrow ends.
            Ok(unsafe { WindowHandle::borrow_raw(raw) })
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

#[cfg(all(test, gpui_menu_native))]
#[test]
fn portable_windows_publish_coherent_sizes_and_keep_requests_local() {
    let host = GpuiNativeHostWindow::portable(800, 600, 1.0);
    let other = GpuiNativeHostWindow::portable(0, 0, 0.0);
    let first = host.metrics();
    let next = WindowMetrics::new(2880, 1800, 2.0, true);
    let reader = Arc::clone(&host);
    let worker = std::thread::spawn(move || {
        for _ in 0..10_000 {
            let sample = reader.metrics();
            assert!(sample == first || sample == next);
        }
        reader.set_pending_title("ready");
    });
    for _ in 0..1000 {
        host.update_metrics(2880, 1800, 2.0, true);
        host.update_metrics(800, 600, 1.0, false);
    }
    worker.join().unwrap();
    assert_eq!(host.take_pending_title().as_deref(), Some("ready"));
    assert_eq!(host.take_pending_title(), None);
    assert_eq!(other.take_pending_title(), None);
    assert_eq!(other.inner_size(), PhysicalSize::new(1, 1));
    assert_eq!(other.scale_factor(), 0.5);
}
