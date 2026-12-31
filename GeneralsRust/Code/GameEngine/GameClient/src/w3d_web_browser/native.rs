//! The native lifetime of a browser presentation. External browsers have no
//! window to close when the corresponding in-game control goes away.

#[cfg(target_os = "macos")]
pub(super) type Page = crate::platform::appkit::AppKitHandle<objc2_app_kit::NSWindow>;
#[cfg(not(target_os = "macos"))]
#[derive(Debug)]
pub(super) struct Page;

// A unit test must not launch an external application or start WebKit
// processes, even when a runner executes the test on the AppKit thread.
#[cfg(test)]
pub(super) fn open(_: &str, _: (i32, i32), _: (i32, i32)) -> Option<Page> {
    None
}

#[cfg(all(not(test), target_os = "macos"))]
#[expect(unsafe_code, reason = "WebKit and AppKit require main-thread creation and retained ownership")]
pub(super) fn open(url: &str, (x, y): (i32, i32), (width, height): (i32, i32)) -> Option<Page> {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSBackingStoreType, NSWindow, NSWindowStyleMask};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
    use objc2_web_kit::WKWebView;

    let main = MainThreadMarker::new()?;
    let url = NSURL::URLWithString(&NSString::from_str(url))?;
    let request = NSURLRequest::requestWithURL(&url);
    let frame = NSRect::new(
        NSPoint::new(x.into(), y.into()),
        NSSize::new(width.max(1).into(), height.max(1).into()),
    );
    // SAFETY: AppKit and WebKit run on the main thread with a valid frame and
    // request. Disable release-on-close before showing the window so its
    // Retained owner performs the only release of our allocation.
    let (webview, window) = unsafe {
        let webview = WKWebView::initWithFrame(WKWebView::alloc(main), frame);
        webview.loadRequest(&request);
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            frame,
            NSWindowStyleMask::Titled,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        (webview, window)
    };
    window.setContentView(Some(&webview));
    window.makeKeyAndOrderFront(None);
    Some(Page::new(window, |window| {
        window.orderOut(None);
        window.close();
    }))
}

#[cfg(not(any(test, target_os = "macos")))]
pub(super) fn open(url: &str, _: (i32, i32), _: (i32, i32)) -> Option<Page> {
    present_platform_page(url).then_some(Page)
}

#[cfg(all(windows, not(test)))]
fn present_platform_page(url: &str) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    // SAFETY: Both strings are NUL-terminated and live through the call.
    // ShellExecuteW accepts no parent, parameters or working directory.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("open"),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    result as isize > 32
}

#[cfg(not(any(test, windows, target_os = "macos")))]
fn present_platform_page(url: &str) -> bool {
    std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .is_ok()
}
